//! Remote access: this machine as a host other machines reach. On or off,
//! where it listens and the address others dial live in Configuration →
//! Remote access and in the app's `settings.json` (`remoteHost`, modeled by
//! `gentle_core::remote_host`). While it is on the app listens with
//! `pi_rpc::remote::Host`, whose identity and paired devices live in
//! `<app data dir>/remote`. The title bar shows a Host chip while it listens.
//!
//! Connections that authenticate are kept open until they close; their
//! messages are not used yet. Switching the host off, or moving it to another
//! address or port, closes them with the listener.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gentle_core::remote_host::RemoteHost;
use gpui_kit::*;
use pi_rpc::remote::{Connection, Device, Host, Listener};

use crate::shared::{data_dir, qr::Qr, themes};

#[cfg(test)]
mod tests;

/// A loopback port for a test host, free when chosen. It comes from
/// 20000-29999, which no system hands out for port 0 (the ephemeral ranges
/// start at 32768 or 49152), so tests that bind port 0 in parallel can't
/// take it between this choice and the host's listen.
#[cfg(test)]
pub(crate) fn test_port() -> u16 {
    use std::sync::atomic::{AtomicU16, Ordering};
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let start = (std::process::id() % 10_000) as u16;
    (0..10_000)
        .map(|_| 20_000 + (start + NEXT.fetch_add(1, Ordering::SeqCst)) % 10_000)
        .find(|port| std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, *port)).is_ok())
        .expect("a free port in 20000-29999")
}

/// Key of the app's `settings.json`.
const KEY: &str = "remoteHost";

/// A pairing code on screen: the link a device opens, and its QR.
pub struct Pairing {
    pub link: String,
    pub qr: Rc<Qr>,
}

pub struct Remote {
    setting: RemoteHost,
    /// `<app data dir>/remote`; `None` when the system has no data dir.
    dir: Option<PathBuf>,
    /// The app's `settings.json`, where the setting is saved.
    store: Option<PathBuf>,
    /// Opened when the host is first switched on, or at startup when it was
    /// paired before.
    host: Option<Arc<Host>>,
    listener: Option<Listener>,
    /// Why the host is not listening although it is on.
    error: Option<String>,
    /// Why the last change could not be saved: it applies until the app
    /// closes, and the saved value is read at the next start.
    save_error: Option<String>,
    /// The code minted last, or why it could not be.
    pairing: Option<Result<Pairing, String>>,
    devices: Vec<Device>,
    /// Why the device list could not be read or a device revoked.
    devices_error: Option<String>,
    /// Connections admitted and still open, each with its number.
    connections: Vec<(u64, Connection)>,
    admitted: u64,
    _accept: Task<()>,
}

impl Global for Remote {}

/// Read the saved setting and listen when it is on.
pub fn init(cx: &mut App) {
    load(
        themes::store_path(),
        data_dir::app().map(|dir| dir.join("remote")),
        cx,
    );
}

/// [`init`] with the settings file and the host's directory given.
pub(crate) fn load(store: Option<PathBuf>, dir: Option<PathBuf>, cx: &mut App) {
    let host_name = sysinfo::System::host_name().unwrap_or_default();
    let saved = store
        .as_deref()
        .and_then(|path| themes::read_key(path, KEY));
    let setting = RemoteHost::from_json(saved.as_ref(), &host_name);
    // A host paired before shows its devices even while it is off.
    let host_files_exist = dir.as_deref().is_some_and(Path::exists);
    cx.set_global(Remote {
        setting,
        dir,
        store,
        host: None,
        listener: None,
        error: None,
        save_error: None,
        pairing: None,
        devices: Vec::new(),
        devices_error: None,
        connections: Vec::new(),
        admitted: 0,
        _accept: Task::ready(()),
    });
    if host_files_exist {
        let remote = cx.global_mut::<Remote>();
        if let Err(err) = remote.open_host() {
            remote.devices_error = Some(err);
        }
        remote.read_devices();
    }
    restart(cx);
}

pub fn get(cx: &App) -> Option<&Remote> {
    cx.try_global::<Remote>()
}

/// Where this machine listens for other machines; `None` while it doesn't.
pub fn listening(cx: &App) -> Option<SocketAddr> {
    get(cx)?.listening()
}

impl Remote {
    pub fn setting(&self) -> &RemoteHost {
        &self.setting
    }

    pub fn listening(&self) -> Option<SocketAddr> {
        self.listener.as_ref().map(Listener::local_addr)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }

    pub fn pairing(&self) -> Option<&Result<Pairing, String>> {
        self.pairing.as_ref()
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn devices_error(&self) -> Option<&str> {
        self.devices_error.as_deref()
    }

    /// How many admitted connections are open.
    #[cfg(test)]
    pub fn connections(&self) -> usize {
        self.connections.len()
    }

    fn open_host(&mut self) -> Result<Arc<Host>, String> {
        if let Some(host) = &self.host {
            return Ok(host.clone());
        }
        let dir = self
            .dir
            .as_deref()
            .ok_or("This system has no data folder for the host's files.")?;
        let host = Host::open(dir).map_err(|err| format!("{err:#}"))?;
        self.host = Some(host.clone());
        Ok(host)
    }

    fn read_devices(&mut self) {
        let Some(host) = &self.host else {
            return;
        };
        match host.devices() {
            Ok(devices) => {
                self.devices = devices;
                self.devices_error = None;
            }
            Err(err) => self.devices_error = Some(format!("{err:#}")),
        }
    }

    /// Stop listening and close the connections it admitted.
    fn stop(&mut self) {
        self._accept = Task::ready(());
        self.listener = None;
        self.connections.clear();
        self.error = None;
        self.retire_code();
    }

    /// Take the code minted last off the screen so it can no longer pair.
    /// It lives in the host until it is used or expires, and the host has no
    /// way to cancel it, so a new code that is never shown replaces it:
    /// 128 random bits nobody holds. The listener and its connections keep
    /// running. When that fails, the screen says so.
    fn retire_code(&mut self) {
        if self.pairing.take().is_none() {
            return;
        }
        let Some(host) = &self.host else {
            return;
        };
        // Any valid address and port: the link is dropped.
        if let Err(err) = host.pairing_link("localhost", 1, SystemTime::now()) {
            self.pairing = Some(Err(format!(
                "The last pairing code could not be retired and works until it \
                 expires: {err:#}"
            )));
        }
    }
}

/// Save a new setting and apply it: switching on listens, switching off
/// stops, and a new address or port listens there instead. The caller has
/// validated it (`gentle_core::remote_host`).
pub fn set(setting: RemoteHost, cx: &mut App) {
    if !cx.has_global::<Remote>() {
        return;
    }
    let remote = cx.global_mut::<Remote>();
    // The same value again only matters when it is on and not listening:
    // choosing On after a failed listen tries once more.
    let retry = setting.enabled && remote.listener.is_none();
    if remote.setting == setting && !retry {
        return;
    }
    let relisten = retry
        || remote.setting.enabled != setting.enabled
        || remote.setting.socket_addr() != setting.socket_addr();
    remote.setting = setting.clone();
    // A code on screen carries the old address or port.
    remote.retire_code();
    // Written here, in order: two saves on other threads could land
    // swapped and leave the earlier choice on disk.
    if let Some(path) = &remote.store {
        remote.save_error = themes::write_key(path, KEY, setting.to_json())
            .err()
            .map(|err| err.to_string());
    }
    if relisten {
        restart(cx);
    } else {
        cx.refresh_windows();
    }
}

/// Stop listening, then listen again when the setting is on. A failure is
/// kept for Configuration to show; nothing else is tried.
fn restart(cx: &mut App) {
    let remote = cx.global_mut::<Remote>();
    remote.stop();
    let incoming = if remote.setting.enabled {
        let address = remote.setting.socket_addr();
        match remote
            .open_host()
            .and_then(|host| host.listen(address).map_err(|err| format!("{err:#}")))
        {
            Ok(listener) => {
                let incoming = listener.connections();
                remote.listener = Some(listener);
                remote.read_devices();
                Some(incoming)
            }
            Err(err) => {
                remote.error = Some(err);
                None
            }
        }
    } else {
        None
    };
    if let Some(incoming) = incoming {
        let accept = cx.spawn(async move |cx| {
            while let Ok(connection) = incoming.recv().await {
                cx.update(|cx| admit(connection, cx));
            }
        });
        cx.global_mut::<Remote>()._accept = accept;
    }
    cx.refresh_windows();
}

/// Keep `connection` open until its peer leaves; a new device may have
/// paired, so the list is read again.
fn admit(connection: Connection, cx: &mut App) {
    let messages = connection.incoming();
    let remote = cx.global_mut::<Remote>();
    remote.admitted += 1;
    let number = remote.admitted;
    remote.connections.push((number, connection));
    remote.read_devices();
    cx.spawn(async move |cx| {
        // The session relay will read these; until then they are dropped.
        while messages.recv().await.is_ok() {}
        cx.update(|cx| {
            if cx.has_global::<Remote>() {
                cx.global_mut::<Remote>()
                    .connections
                    .retain(|(n, _)| *n != number);
            }
            cx.refresh_windows();
        });
    })
    .detach();
    cx.refresh_windows();
}

/// Mint a pairing code for the address others reach this machine by and the
/// port it listens on. Only while listening.
pub fn new_pairing(cx: &mut App) {
    if !cx.has_global::<Remote>() {
        return;
    }
    let remote = cx.global_mut::<Remote>();
    let (Some(host), Some(address)) = (remote.host.clone(), remote.listening()) else {
        return;
    };
    let pairing = host
        .pairing_link(&remote.setting.reach, address.port(), SystemTime::now())
        .map_err(|err| format!("{err:#}"))
        .and_then(|link| {
            let link = link.to_string();
            let qr = Qr::new(&link).ok_or("The pairing link is too long for a QR code.")?;
            Ok(Pairing {
                link,
                qr: Rc::new(qr),
            })
        });
    remote.pairing = Some(pairing);
    cx.refresh_windows();
}

/// Remove the device with public key `key`; its live connections close.
pub fn revoke(key: &str, cx: &mut App) {
    if !cx.has_global::<Remote>() {
        return;
    }
    let remote = cx.global_mut::<Remote>();
    let Some(host) = remote.host.clone() else {
        return;
    };
    match host.revoke(key) {
        Ok(_) => remote.read_devices(),
        Err(err) => remote.devices_error = Some(format!("{err:#}")),
    }
    cx.refresh_windows();
}
