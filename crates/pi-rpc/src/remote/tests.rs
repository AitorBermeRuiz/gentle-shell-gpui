//! The remote rules through the public API, over `127.0.0.1` port 0.

use super::host::MAX_AUTHENTICATING;
use super::tls::{Handshake, client_config};
use super::*;
use serde_json::json;
use std::io::{ErrorKind, Read as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A fresh directory under the system temp dir, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("pi-rpc-remote-{}-{name}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn start(dir: &Path) -> (Arc<Host>, Listener) {
    let host = Host::open(dir).unwrap();
    let listener = host.listen("127.0.0.1:0".parse().unwrap()).unwrap();
    (host, listener)
}

fn link(host: &Host, listener: &Listener, issued: SystemTime) -> PairingLink {
    host.pairing_link("127.0.0.1", listener.local_addr().port(), issued)
        .unwrap()
}

fn device(temp: &TempDir, name: &str) -> Identity {
    Identity::load_or_create(&temp.join(name)).unwrap()
}

fn reconnect(host: &Host, listener: &Listener, identity: &Identity) -> anyhow::Result<Connection> {
    connect(
        "127.0.0.1",
        listener.local_addr().port(),
        &host.identity().fingerprint(),
        identity,
    )
}

/// A TLS session to the host as `identity`, before any message.
fn raw_session(host: &Host, listener: &Listener, identity: &Identity) -> Handshake {
    let config = client_config(identity, &host.identity().fingerprint()).unwrap();
    let socket = TcpStream::connect(listener.local_addr()).unwrap();
    let name = rustls::pki_types::ServerName::from(listener.local_addr().ip());
    let tls = rustls::ClientConnection::new(config, name).unwrap();
    Handshake::complete(tls.into(), socket, Instant::now()).unwrap()
}

/// Wait up to `within` for the host to close `socket`; how long it took, or
/// `None` when it stayed open.
fn closed_within(socket: &mut TcpStream, within: Duration) -> Option<Duration> {
    socket.set_read_timeout(Some(within)).unwrap();
    let start = Instant::now();
    match socket.read(&mut [0u8; 1]) {
        Ok(0) => Some(start.elapsed()),
        Err(e) if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            Some(start.elapsed())
        }
        _ => None,
    }
}

fn error_text<T>(result: anyhow::Result<T>) -> String {
    format!("{:#}", result.err().expect("expected a refusal"))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn identity_persists_across_loads_and_is_private() {
    let temp = TempDir::new("identity");
    let dir = temp.join("nested/keys");
    let first = Identity::load_or_create(&dir).unwrap();
    let again = Identity::load_or_create(&dir).unwrap();
    assert_eq!(first.public_key(), again.public_key());
    assert_eq!(first.fingerprint(), again.fingerprint());
    // base64url of 32 bytes, and `SHA256:` + base64url of a 32-byte digest.
    assert_eq!(first.public_key().len(), 43);
    assert!(first.fingerprint().starts_with("SHA256:"));
    assert_eq!(first.fingerprint().len(), "SHA256:".len() + 43);
    // Another directory is another identity.
    let other = Identity::load_or_create(&temp.join("other")).unwrap();
    assert_ne!(first.public_key(), other.public_key());
    assert_ne!(first.fingerprint(), other.fingerprint());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir.join("identity.key")), 0o600);
        assert_eq!(mode(&dir), 0o700);
    }
}

#[test]
fn pairing_link_round_trips() {
    let temp = TempDir::new("link");
    let (host, listener) = start(&temp.join("host"));
    let minted = link(&host, &listener, SystemTime::now());
    let text = minted.to_string();
    assert!(text.starts_with("gentle-shell://pair?v=1&"), "{text}");
    assert_eq!(PairingLink::parse(&text).unwrap(), minted);
    assert_eq!(minted.host, "127.0.0.1");
    assert_eq!(minted.port, listener.local_addr().port());
    assert_eq!(minted.fingerprint, host.identity().fingerprint());
    for host in ["::1", "100.101.102.103", "my-box.tailnet.ts.net"] {
        let other = PairingLink {
            host: host.into(),
            ..minted.clone()
        };
        assert_eq!(PairingLink::parse(&other.to_string()).unwrap(), other);
    }
}

#[test]
fn malformed_pairing_links_are_rejected() {
    let fp = format!("SHA256:{}", "A".repeat(43));
    let good = format!("gentle-shell://pair?v=1&host=10.0.0.2&port=7700&code=abc_-1&fp={fp}");
    assert!(PairingLink::parse(&good).is_ok());
    let bad = [
        String::new(),
        "gentle-shell://pair?".into(),
        good.replace("gentle-shell://pair?", "https://pair?"),
        good.replace("&port=7700", ""),
        good.replace("port=7700", "port=0"),
        good.replace("port=7700", "port=70000"),
        good.replace("port=7700", "port=x"),
        good.replace("host=10.0.0.2", "host="),
        good.replace("host=10.0.0.2", "host=a/b"),
        good.replace("code=abc_-1", "code="),
        good.replace("code=abc_-1", "code=a+b"),
        good.replace(&fp, "SHA256:short"),
        good.replace(&fp, &"A".repeat(50)),
        format!("{good}&port=7700"),
        format!("{good}&extra=1"),
        format!("{good}&novalue"),
        good.replace("v=1&", ""),
        "gentle-shell://pair?v=1&host=\u{e9}&port=1&code=a&fp=b".into(),
    ];
    for link in bad {
        assert!(PairingLink::parse(&link).is_err(), "accepted {link:?}");
    }
}

#[test]
fn unknown_pairing_link_version_is_rejected() {
    let fp = format!("SHA256:{}", "A".repeat(43));
    for version in ["2", "0", "x", ""] {
        let link = format!("gentle-shell://pair?v={version}&host=h&port=1&code=c&fp={fp}");
        let error = format!("{:#}", PairingLink::parse(&link).err().unwrap());
        assert!(error.contains("version"), "{error}");
    }
}

#[test]
fn pairing_with_a_valid_code_lists_the_device_and_reconnects_without_a_code() {
    let temp = TempDir::new("pair");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let before = unix_now();
    let client = pair(&link(&host, &listener, SystemTime::now()), "Phone", &phone).unwrap();
    let devices = host.devices().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Phone");
    assert_eq!(devices[0].key, phone.public_key());
    assert!((before..=unix_now()).contains(&devices[0].added));
    assert_eq!(client.peer_key(), host.identity().public_key());

    // The host gets the authenticated connection, and both ends send freely.
    let served = listener.connections().recv_blocking().unwrap();
    assert_eq!(served.peer_key(), phone.public_key());
    served.send(&json!({"type": "event", "n": 1})).unwrap();
    client.send(&json!({"type": "request", "n": 2})).unwrap();
    assert_eq!(
        client.incoming().recv_blocking().unwrap(),
        json!({"type": "event", "n": 1})
    );
    assert_eq!(
        served.incoming().recv_blocking().unwrap(),
        json!({"type": "request", "n": 2})
    );
    drop(client);
    assert!(served.incoming().recv_blocking().is_err());

    // Later, the paired device connects with no code at all.
    let again = reconnect(&host, &listener, &phone).unwrap();
    assert_eq!(again.peer_key(), host.identity().public_key());
    let served = listener.connections().recv_blocking().unwrap();
    assert_eq!(served.peer_key(), phone.public_key());
    assert_eq!(host.devices().unwrap(), devices);
}

#[test]
fn unknown_key_without_a_code_is_refused() {
    let temp = TempDir::new("unknown");
    let (host, listener) = start(&temp.join("host"));
    let stranger = device(&temp, "stranger");
    let error = error_text(reconnect(&host, &listener, &stranger));
    assert!(error.contains("not paired"), "{error}");
    assert!(host.devices().unwrap().is_empty());
}

#[test]
fn wrong_code_is_refused_and_the_valid_code_still_works() {
    let temp = TempDir::new("wrong");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let valid = link(&host, &listener, SystemTime::now());
    let mut wrong = valid.clone();
    wrong.code = format!("x{}", &valid.code[1..]);
    let error = error_text(pair(&wrong, "Phone", &phone));
    assert!(error.contains("pairing code"), "{error}");
    assert!(host.devices().unwrap().is_empty());

    pair(&valid, "Phone", &phone).unwrap();
    assert_eq!(host.devices().unwrap().len(), 1);
}

#[test]
fn expired_code_is_refused() {
    let temp = TempDir::new("expired");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let issued = SystemTime::now() - CODE_LIFETIME - Duration::from_secs(1);
    let error = error_text(pair(&link(&host, &listener, issued), "Phone", &phone));
    assert!(error.contains("pairing code"), "{error}");
    assert!(host.devices().unwrap().is_empty());
}

#[test]
fn a_used_code_presented_by_a_second_key_is_refused() {
    let temp = TempDir::new("used");
    let (host, listener) = start(&temp.join("host"));
    let code = link(&host, &listener, SystemTime::now());
    let phone = device(&temp, "phone");
    let laptop = device(&temp, "laptop");
    pair(&code, "Phone", &phone).unwrap();
    let paired = host.devices().unwrap();
    let error = error_text(pair(&code, "Laptop", &laptop));
    assert!(error.contains("pairing code"), "{error}");
    assert_eq!(host.devices().unwrap(), paired);
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].key, phone.public_key());
}

#[test]
fn a_revoked_device_is_refused() {
    let temp = TempDir::new("revoked");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let laptop = device(&temp, "laptop");
    pair(&link(&host, &listener, SystemTime::now()), "Phone", &phone).unwrap();
    pair(
        &link(&host, &listener, SystemTime::now()),
        "Laptop",
        &laptop,
    )
    .unwrap();
    let laptop_entry = host.devices().unwrap()[1].clone();

    assert!(host.revoke(&phone.public_key()).unwrap());
    assert_eq!(host.devices().unwrap(), vec![laptop_entry.clone()]);
    assert!(!host.revoke(&phone.public_key()).unwrap());

    let error = error_text(reconnect(&host, &listener, &phone));
    assert!(error.contains("not paired"), "{error}");
    reconnect(&host, &listener, &laptop).unwrap();
    assert_eq!(host.devices().unwrap(), vec![laptop_entry]);
}

#[test]
fn the_client_refuses_a_host_whose_key_is_not_pinned() {
    let temp = TempDir::new("pinned");
    let (host, listener) = start(&temp.join("host"));
    let impostor = device(&temp, "impostor");
    let phone = device(&temp, "phone");
    let mut code = link(&host, &listener, SystemTime::now());
    code.fingerprint = impostor.fingerprint();
    let error = error_text(pair(&code, "Phone", &phone));
    assert!(error.contains("pinned"), "{error}");
    assert!(host.devices().unwrap().is_empty());

    let error = error_text(connect(
        "127.0.0.1",
        listener.local_addr().port(),
        &impostor.fingerprint(),
        &phone,
    ));
    assert!(error.contains("pinned"), "{error}");
}

#[test]
fn an_oversized_first_message_is_refused() {
    let temp = TempDir::new("oversized");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let code = link(&host, &listener, SystemTime::now());
    assert!(pair(&code, &"n".repeat(5000), &phone).is_err());
    assert!(host.devices().unwrap().is_empty());
    // The code was never spent.
    pair(&code, "Phone", &phone).unwrap();
    assert_eq!(host.devices().unwrap().len(), 1);
}

#[test]
fn a_pairing_link_never_shows_its_code() {
    let secret = "SeCrEtC0dE_-xyz";
    let fp = format!("SHA256:{}", "A".repeat(43));
    let code = format!("code={secret}");
    let good = format!("gentle-shell://pair?v=1&host=h&port=1&{code}&fp={fp}");
    let parsed = PairingLink::parse(&good).unwrap();
    assert_eq!(parsed.code, secret);
    let debug = format!("{parsed:?}");
    assert!(!debug.contains(secret), "{debug}");
    assert!(debug.contains(&fp), "{debug}");
    let malformed = [
        good.replace("port=1", "port=x"),
        good.replace(&code, &format!("code{secret}")),
        good.replace(&code, &format!("{secret}=1")),
        format!("{good}&{code}"),
        good.replace("v=1", &format!("v={secret}")),
        good.replace("host=h", &format!("host={secret}/")),
        good.replace(&code, &format!("{code}+")),
    ];
    for link in malformed {
        let error = format!("{:#}", PairingLink::parse(&link).expect_err("rejected"));
        assert!(!error.contains(secret), "{error}");
    }
}

#[test]
fn connections_over_the_authentication_bound_are_closed_at_once() {
    let temp = TempDir::new("bound");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    let idle: Vec<TcpStream> = (0..MAX_AUTHENTICATING)
        .map(|_| TcpStream::connect(listener.local_addr()).unwrap())
        .collect();
    let mut extra = TcpStream::connect(listener.local_addr()).unwrap();
    let closed = closed_within(&mut extra, Duration::from_secs(3));
    assert!(
        closed.is_some(),
        "the connection over the bound stayed open"
    );
    assert!(host.devices().unwrap().is_empty());

    // Their slots free as the host sees them close; then pairing works.
    drop(idle);
    let code = link(&host, &listener, SystemTime::now());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match pair(&code, "Phone", &phone) {
            Ok(_) => break,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => panic!("{error:#}"),
        }
    }
    assert_eq!(host.devices().unwrap().len(), 1);
}

#[test]
fn a_device_revoked_before_its_first_message_is_refused() {
    let temp = TempDir::new("revoked-late");
    let (host, listener) = start(&temp.join("host"));
    let phone = device(&temp, "phone");
    pair(&link(&host, &listener, SystemTime::now()), "Phone", &phone).unwrap();
    listener.connections().recv_blocking().unwrap();

    // Authenticated by TLS as a paired device, then revoked before it speaks.
    let mut session = raw_session(&host, &listener, &phone);
    assert!(host.revoke(&phone.public_key()).unwrap());
    session
        .send(&json!({"type": "hello", "version": PROTOCOL_VERSION}))
        .unwrap();
    let reply = session.receive_line().unwrap();
    assert_eq!(reply["type"], "refused", "{reply}");
    assert!(reply["reason"].as_str().unwrap().contains("not paired"));
    assert!(host.devices().unwrap().is_empty());
}

#[test]
fn concurrent_pairings_with_one_code_add_exactly_one_device() {
    let temp = TempDir::new("concurrent");
    let (host, listener) = start(&temp.join("host"));
    let code = link(&host, &listener, SystemTime::now());
    let devices: Vec<Identity> = (0..8).map(|n| device(&temp, &format!("d{n}"))).collect();
    let paired: Vec<bool> = std::thread::scope(|scope| {
        let pairings: Vec<_> = devices
            .iter()
            .map(|identity| scope.spawn(|| pair(&code, "Device", identity).is_ok()))
            .collect();
        pairings.into_iter().map(|p| p.join().unwrap()).collect()
    });
    assert_eq!(paired.iter().filter(|ok| **ok).count(), 1, "{paired:?}");
    let listed = host.devices().unwrap();
    assert_eq!(listed.len(), 1);
    let winner = paired.iter().position(|ok| *ok).unwrap();
    assert_eq!(listed[0].key, devices[winner].public_key());
}

#[test]
fn malformed_first_lines_leave_the_device_list_unchanged() {
    let temp = TempDir::new("malformed");
    let (host, listener) = start(&temp.join("host"));
    let code = link(&host, &listener, SystemTime::now());
    let stranger = device(&temp, "stranger");
    for line in [&b"garbage\n"[..], b"[1]\n", b"\n", b"{\"type\":\"list\"}\n"] {
        let mut session = raw_session(&host, &listener, &stranger);
        session.send_bytes(line).unwrap();
        // Wait for the host's answer: a refusal, or the connection closing.
        let _ = session.receive_line();
        assert!(host.devices().unwrap().is_empty());
    }
    pair(&code, "Stranger", &stranger).unwrap();
    assert_eq!(host.devices().unwrap().len(), 1);
}

#[test]
fn a_silent_peer_is_dropped_at_the_deadline() {
    let temp = TempDir::new("silent");
    let (host, listener) = start(&temp.join("host"));
    let mut silent = TcpStream::connect(listener.local_addr()).unwrap();
    let closed = closed_within(&mut silent, Duration::from_secs(15)).expect("never closed");
    assert!(
        (Duration::from_secs(9)..=Duration::from_secs(11)).contains(&closed),
        "closed after {closed:?}"
    );
    assert!(host.devices().unwrap().is_empty());
}
