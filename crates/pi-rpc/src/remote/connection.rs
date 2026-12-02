//! An authenticated, full-duplex connection: either end sends a JSON object
//! whenever it wants while the other's arrive on a channel.
//!
//! Two threads per connection, like the Pi child's readers in `lib.rs`. The
//! reader blocks on the socket and decrypts; [`Connection::send`] encrypts on
//! the caller's thread; a writer thread puts the encrypted bytes on the wire.
//! The TLS state is shared under a mutex held only to encrypt or decrypt,
//! never across a socket read or write, so a send never waits for the peer to
//! say something and a slow peer never blocks the reader. Encrypted records
//! are queued while that lock is held, so they leave in the order they were
//! made.

use anyhow::{Result, anyhow};
use serde_json::Value;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};

/// The longest line accepted after authentication, newline excluded: room
/// for a large session event, still a bound.
const LINE_LIMIT: usize = 32 * 1024 * 1024;

/// An authenticated connection to a host or from a device. Dropping it
/// closes the connection.
pub struct Connection {
    peer_key: String,
    tls: Arc<Mutex<rustls::Connection>>,
    outgoing: async_channel::Sender<Vec<u8>>,
    incoming: async_channel::Receiver<Value>,
}

impl Connection {
    /// Start the reader and writer threads. `received` is plaintext already
    /// read during authentication and not yet consumed.
    pub(super) fn start(
        mut tls: rustls::Connection,
        socket: TcpStream,
        received: Vec<u8>,
        peer_key: String,
    ) -> Result<Self> {
        socket.set_read_timeout(None)?;
        socket.set_write_timeout(None)?;
        // Encrypted bytes go to our own queue right away, so rustls needs no
        // limit of its own on what is waiting to be written.
        tls.set_buffer_limit(None);
        let tls = Arc::new(Mutex::new(tls));
        let (outgoing, to_write) = async_channel::unbounded::<Vec<u8>>();
        let (deliver, incoming) = async_channel::unbounded();

        let mut writer = socket.try_clone()?;
        std::thread::Builder::new()
            .name("remote-write".into())
            .spawn(move || {
                while let Ok(bytes) = to_write.recv_blocking() {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown(Shutdown::Both);
            })?;

        let reader = socket;
        {
            let tls = tls.clone();
            let outgoing = outgoing.clone();
            std::thread::Builder::new()
                .name("remote-read".into())
                .spawn(move || {
                    read_lines(reader, &tls, &outgoing, received, &deliver);
                })?;
        }

        Ok(Self {
            peer_key,
            tls,
            outgoing,
            incoming,
        })
    }

    /// The peer's public key, in [`super::Identity::public_key`]'s text form.
    pub fn peer_key(&self) -> &str {
        &self.peer_key
    }

    /// Every JSON object the peer sends, in order. The channel closes when the
    /// connection ends.
    pub fn incoming(&self) -> async_channel::Receiver<Value> {
        self.incoming.clone()
    }

    /// Send `message` as one line. Never waits for the peer.
    pub fn send(&self, message: &Value) -> Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        let mut tls = self.tls.lock().unwrap();
        tls.writer().write_all(&line)?;
        queue_records(&mut tls, &self.outgoing)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Say goodbye after everything already sent; the writer thread sends
        // what is queued, then shuts the socket, which ends the reader too.
        if let Ok(mut tls) = self.tls.lock() {
            tls.send_close_notify();
            let _ = queue_records(&mut tls, &self.outgoing);
        }
        self.outgoing.close();
    }
}

/// Queue every encrypted record `tls` has for the writer thread.
fn queue_records(
    tls: &mut rustls::Connection,
    outgoing: &async_channel::Sender<Vec<u8>>,
) -> Result<()> {
    let mut bytes = Vec::new();
    while tls.wants_write() {
        tls.write_tls(&mut bytes)?;
    }
    if !bytes.is_empty() {
        outgoing
            .try_send(bytes)
            .map_err(|_| anyhow!("the connection is closed"))?;
    }
    Ok(())
}

/// Decrypt what the socket brings and deliver each line as a JSON object,
/// until the peer closes, the socket fails, or the peer breaks the protocol.
fn read_lines(
    mut socket: TcpStream,
    tls: &Mutex<rustls::Connection>,
    outgoing: &async_channel::Sender<Vec<u8>>,
    mut pending: Vec<u8>,
    deliver: &async_channel::Sender<Value>,
) {
    let mut chunk = vec![0u8; 16 * 1024];
    let mut plain = vec![0u8; 16 * 1024];
    let mut open = true;
    // Lines already received (some may be left from authentication) go out
    // before the next read, and before stopping.
    while deliver_lines(&mut pending, deliver) && open && pending.len() <= LINE_LIMIT {
        let read = match socket.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        let mut tls = tls.lock().unwrap();
        let mut data = &chunk[..read];
        while open && !data.is_empty() {
            open = tls.read_tls(&mut data).is_ok() && tls.process_new_packets().is_ok();
            loop {
                match tls.reader().read(&mut plain) {
                    Ok(0) => open = false,
                    Ok(n) => {
                        pending.extend_from_slice(&plain[..n]);
                        continue;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => open = false,
                }
                break;
            }
        }
        // Whatever TLS answers on its own (a key update, an alert).
        open &= queue_records(&mut tls, outgoing).is_ok();
    }
    // Ends the writer thread as well, and makes later sends fail.
    outgoing.close();
    let _ = socket.shutdown(Shutdown::Both);
}

/// Deliver every complete line in `pending`; `false` once a line is not a
/// JSON object, is too long, or nobody listens any more.
fn deliver_lines(pending: &mut Vec<u8>, deliver: &async_channel::Sender<Value>) -> bool {
    while let Some(end) = pending.iter().position(|b| *b == b'\n') {
        let line: Vec<u8> = pending.drain(..=end).collect();
        let message = serde_json::from_slice::<Value>(&line[..end])
            .ok()
            .filter(|message| end <= LINE_LIMIT && message.is_object());
        let Some(message) = message else {
            return false;
        };
        if deliver.send_blocking(message).is_err() {
            return false;
        }
    }
    true
}
