//! Remote hosts: a machine running the app accepts other machines' devices
//! over the network, and a device reaches a host it paired with.
//!
//! Trust follows SSH: each host has its own Ed25519 key ([`Identity`]) and its
//! own list of paired devices ([`Device`]); each device pins the host's key
//! fingerprint when it pairs. There is no central registry and nothing here
//! assumes a particular network: the host binds whatever address the caller
//! gives (loopback, a LAN address, a Tailscale address, `0.0.0.0`).
//!
//! The transport is TLS 1.3 with raw public keys (RFC 7250): both ends present
//! their Ed25519 key, and both prove possession of it with the handshake
//! signature, which the provider verifies. The client accepts only the pinned
//! host key. The host accepts a device in its list, or an unknown key whose
//! first message is a pairing request with the current one-time code
//! ([`Host::pairing_link`]); that device is then added and the code spent.
//!
//! After TLS, both ends exchange one JSON object per line. The first lines
//! form the authentication exchange, bounded in size and in time:
//!
//! - `{"type":"pair","code":"…","name":"…"}` → `{"type":"paired"}` (pairing
//!   only), then
//! - `{"type":"hello","version":1}` → `{"type":"hello","version":1}`.
//!
//! A refused peer gets `{"type":"refused","reason":"…"}` and the connection
//! closes. After `hello` the [`Connection`] is full duplex: either end sends
//! whenever it wants.

mod client;
mod connection;
mod devices;
mod host;
mod identity;
mod pairing;
#[cfg(test)]
mod tests;
mod tls;

pub use client::{connect, pair};
pub use connection::Connection;
pub use devices::Device;
pub use host::{Host, Listener};
pub use identity::Identity;
pub use pairing::{CODE_LIFETIME, PairingLink};

use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// The protocol version both ends announce in `hello`.
pub const PROTOCOL_VERSION: u64 = 1;

/// Write `bytes` to `dir/name` atomically (a temp file renamed over it),
/// creating `dir` when missing. On Unix the file is readable by its owner
/// only (0600), and so is a directory this creates (0700).
fn write_private(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    let temp = dir.join(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
