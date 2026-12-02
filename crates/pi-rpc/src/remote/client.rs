//! The device side: pair with a host from its link, or reach a host already
//! paired. Both pin the host key and finish with `hello`.

use super::tls::{AUTH_DEADLINE, Handshake};
use super::{Connection, Identity, PROTOCOL_VERSION, PairingLink};
use anyhow::{Context as _, Result, anyhow, bail};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::time::Instant;

/// Pair `identity` with the host in `link` under the device name `name`,
/// spending the link's code, and return the authenticated connection.
pub fn pair(link: &PairingLink, name: &str, identity: &Identity) -> Result<Connection> {
    let mut session = open(&link.host, link.port, &link.fingerprint, identity)?;
    session.send(&json!({"type": "pair", "code": link.code, "name": name}))?;
    expect(&session.receive_line()?, "paired")?;
    hello(session)
}

/// Connect `identity` to a host it paired with, at `host`:`port`, accepting
/// it only when its key's fingerprint is `fingerprint`.
pub fn connect(
    host: &str,
    port: u16,
    fingerprint: &str,
    identity: &Identity,
) -> Result<Connection> {
    hello(open(host, port, fingerprint, identity)?)
}

fn open(host: &str, port: u16, fingerprint: &str, identity: &Identity) -> Result<Handshake> {
    let start = Instant::now();
    let config = super::tls::client_config(identity, fingerprint)?;
    let mut failure = anyhow!("{host} has no address");
    let mut socket = None;
    for address in (host, port)
        .to_socket_addrs()
        .with_context(|| format!("could not resolve {host}"))?
    {
        let left = AUTH_DEADLINE.saturating_sub(start.elapsed());
        match TcpStream::connect_timeout(&address, left) {
            Ok(connected) => {
                socket = Some(connected);
                break;
            }
            Err(error) => failure = error.into(),
        }
    }
    let socket = socket
        .ok_or(failure)
        .with_context(|| format!("could not reach {host}:{port}"))?;
    let name = ServerName::from(socket.peer_addr()?.ip());
    let tls = rustls::ClientConnection::new(config, name)?;
    Handshake::complete(tls.into(), socket, start)
        .with_context(|| format!("could not open a secure connection to {host}:{port}"))
}

fn hello(mut session: Handshake) -> Result<Connection> {
    session.send(&json!({"type": "hello", "version": PROTOCOL_VERSION}))?;
    let reply = session.receive_line()?;
    expect(&reply, "hello")?;
    if reply["version"] != PROTOCOL_VERSION {
        bail!("the host speaks protocol version {}", reply["version"]);
    }
    let key = session.peer_key()?;
    session.into_connection(key)
}

/// `reply` must be of type `kind`; a refusal becomes its reason.
fn expect(reply: &Value, kind: &str) -> Result<()> {
    match reply["type"].as_str() {
        Some(found) if found == kind => Ok(()),
        Some("refused") => bail!(
            "the host refused: {}",
            reply["reason"].as_str().unwrap_or("no reason given")
        ),
        _ => bail!("the host sent an unexpected reply"),
    }
}
