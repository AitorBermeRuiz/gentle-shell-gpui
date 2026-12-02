//! The host side: its identity, its paired devices, the pairing code, and the
//! listener that admits devices.

use super::devices::{self, Device};
use super::identity::{Identity, parse_key};
use super::pairing::{PairingLink, PendingCode, valid_host};
use super::tls::Handshake;
use super::{Connection, PROTOCOL_VERSION};
use anyhow::{Context as _, Result, anyhow, bail};
use serde_json::{Value, json};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const NOT_PAIRED: &str = "this device is not paired with this host";
const BAD_CODE: &str = "the pairing code is wrong, expired or already used";

/// How many connections may be authenticating at once; one more is closed
/// as soon as it is accepted. Authenticated connections do not count.
pub(super) const MAX_AUTHENTICATING: usize = 32;

/// How long the listener waits after a failed `accept` (out of file
/// descriptors, say) before the next one, so a failure can't spin it.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// A machine other devices reach: its identity and its device list, both in
/// the directory the caller passes, and the current pairing code.
pub struct Host {
    dir: PathBuf,
    identity: Identity,
    config: Arc<rustls::ServerConfig>,
    /// Serializes changes to the device list.
    devices: Mutex<()>,
    /// The code minted last, until it is used.
    code: Mutex<Option<PendingCode>>,
}

impl Host {
    /// Open the host whose identity (`identity.key`) and device list
    /// (`devices.json`) live in `dir`, creating the identity on first use.
    pub fn open(dir: &Path) -> Result<Arc<Self>> {
        let identity = Identity::load_or_create(dir)?;
        let config = super::tls::server_config(&identity)?;
        Ok(Arc::new(Self {
            dir: dir.to_owned(),
            identity,
            config,
            devices: Mutex::default(),
            code: Mutex::default(),
        }))
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// The paired devices, oldest first.
    pub fn devices(&self) -> Result<Vec<Device>> {
        let _guard = self.devices.lock().unwrap();
        devices::list(&self.dir)
    }

    /// Add the device with public key `key` (in
    /// [`Identity::public_key`]'s form). A key already listed stays as it is.
    pub fn add_device(&self, name: &str, key: &str, added: SystemTime) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a device needs a name");
        }
        if parse_key(key).is_none() {
            bail!("{key:?} is not a device key");
        }
        let added = added
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _guard = self.devices.lock().unwrap();
        devices::add(
            &self.dir,
            Device {
                name: name.into(),
                key: key.into(),
                added,
            },
        )
    }

    /// Remove the device with public key `key`, and only it; `false` when no
    /// device has it. Its next connection is refused.
    pub fn revoke(&self, key: &str) -> Result<bool> {
        let _guard = self.devices.lock().unwrap();
        devices::remove(&self.dir, key)
    }

    /// Mint a one-time pairing code, issued at `issued` and valid for
    /// [`super::CODE_LIFETIME`], and return the link that carries it to a
    /// device dialing `address`:`port`. Replaces a code not used yet.
    pub fn pairing_link(
        &self,
        address: &str,
        port: u16,
        issued: SystemTime,
    ) -> Result<PairingLink> {
        if !valid_host(address) {
            bail!("{address:?} is not an address or host name");
        }
        if port == 0 {
            bail!("a pairing link needs a port");
        }
        let pending = PendingCode::mint(issued)?;
        let link = PairingLink {
            host: address.into(),
            port,
            code: pending.code().into(),
            fingerprint: self.identity.fingerprint(),
        };
        *self.code.lock().unwrap() = Some(pending);
        Ok(link)
    }

    /// Listen on `address` (any address and port the caller chooses; port 0
    /// picks one). Each device that authenticates arrives on
    /// [`Listener::connections`]; a refused one never does.
    pub fn listen(self: &Arc<Self>, address: SocketAddr) -> Result<Listener> {
        let listener =
            TcpListener::bind(address).with_context(|| format!("could not listen on {address}"))?;
        let local_addr = listener.local_addr()?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (admitted, connections) = async_channel::unbounded();
        let host = self.clone();
        let stop = stopped.clone();
        // Connections still authenticating. Only this thread adds to it.
        let authenticating = Arc::new(AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("remote-listen".into())
            .spawn(move || {
                for socket in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(socket) = socket else {
                        std::thread::sleep(ACCEPT_PAUSE);
                        continue;
                    };
                    if authenticating.load(Ordering::SeqCst) >= MAX_AUTHENTICATING {
                        drop(socket);
                        continue;
                    }
                    authenticating.fetch_add(1, Ordering::SeqCst);
                    let start = Instant::now();
                    let host = host.clone();
                    let admitted = admitted.clone();
                    let slots = authenticating.clone();
                    let spawned = std::thread::Builder::new()
                        .name("remote-admit".into())
                        .spawn(move || {
                            let result = host.admit(socket, start);
                            slots.fetch_sub(1, Ordering::SeqCst);
                            if let Ok(connection) = result {
                                let _ = admitted.send_blocking(connection);
                            }
                        });
                    if spawned.is_err() {
                        authenticating.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            })?;
        Ok(Listener {
            local_addr,
            connections,
            stopped,
        })
    }

    /// Authenticate the peer on `socket`, accepted at `start`, within
    /// [`super::tls::AUTH_DEADLINE`].
    fn admit(&self, socket: TcpStream, start: Instant) -> Result<Connection> {
        let tls = rustls::ServerConnection::new(self.config.clone())?;
        let mut session = Handshake::complete(tls.into(), socket, start)?;
        let key = session.peer_key()?;
        let mut message = session.receive_line()?;
        // Decided once the first line is in, so a device revoked while the
        // host waited for that line is refused.
        let known = self.devices()?.iter().any(|device| device.key == key);
        if message["type"] == "pair" {
            if !known && let Err(reason) = self.redeem(&key, &message) {
                return Err(refuse(&mut session, reason));
            }
            session.send(&json!({"type": "paired"}))?;
            message = session.receive_line()?;
        } else if !known {
            return Err(refuse(&mut session, NOT_PAIRED));
        }
        if message["type"] != "hello" {
            return Err(refuse(&mut session, "expected hello"));
        }
        if message["version"] != PROTOCOL_VERSION {
            return Err(refuse(
                &mut session,
                &format!("this host speaks protocol version {PROTOCOL_VERSION}"),
            ));
        }
        session.send(&json!({"type": "hello", "version": PROTOCOL_VERSION}))?;
        session.into_connection(key)
    }

    /// Add the device with `key` when `request` carries the pending code,
    /// and spend the code. Otherwise nothing changes.
    fn redeem(&self, key: &str, request: &Value) -> Result<(), &'static str> {
        let name = request["name"].as_str().unwrap_or_default();
        let code = request["code"].as_str().unwrap_or_default();
        let mut pending = self.code.lock().unwrap();
        if !pending
            .as_ref()
            .is_some_and(|pending| pending.accepts(code, SystemTime::now()))
        {
            return Err(BAD_CODE);
        }
        if name.trim().is_empty() {
            return Err("pairing needs a device name");
        }
        self.add_device(name, key, SystemTime::now())
            .map_err(|_| "the host could not save this device")?;
        *pending = None;
        Ok(())
    }
}

/// Tell the peer why it is refused; the error for the host's side.
fn refuse(session: &mut Handshake, reason: &str) -> anyhow::Error {
    let _ = session.send(&json!({"type": "refused", "reason": reason}));
    anyhow!("refused: {reason}")
}

/// A listening host. Dropping it stops accepting; connections already
/// admitted stay open.
pub struct Listener {
    local_addr: SocketAddr,
    connections: async_channel::Receiver<Connection>,
    stopped: Arc<AtomicBool>,
}

impl Listener {
    /// The address and port actually bound.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Every connection that authenticated, as it does.
    pub fn connections(&self) -> async_channel::Receiver<Connection> {
        self.connections.clone()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // A blocked accept only returns for a connection: make one, so the
        // listening thread sees the flag and closes the socket.
        let ip = match self.local_addr {
            SocketAddr::V4(address) if address.ip().is_unspecified() => Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(address) if address.ip().is_unspecified() => Ipv6Addr::LOCALHOST.into(),
            address => address.ip(),
        };
        let _ = TcpStream::connect_timeout(
            &SocketAddr::new(ip, self.local_addr.port()),
            Duration::from_secs(1),
        );
    }
}
