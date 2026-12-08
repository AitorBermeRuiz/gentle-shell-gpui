//! The client end of `exec` ([`super::relay::Exec`]): run a program on the
//! machine at the other end of a [`Connection`] to its `gentle-shell-server`
//! and wait for how it ended.
//!
//! Whoever reads the connection hands every message to [`Execs::deliver`]
//! first, which takes the answers to execs, and calls [`Execs::lost`] once
//! the connection ends; a caller waits in [`Execs::run`] on a thread of its
//! own (it blocks) for its own answer.
//! Ask only a server whose `hello` says it runs exec
//! ([`super::plain::runs_exec`]); an older one answers "unknown message
//! type".

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use serde_json::Value;

use super::Connection;
use super::relay::{self as wire, Exec, ExecOutput};

/// How long past an exec's own time its answer may take to arrive: its
/// output on the way, up to two [`wire::EXEC_OUTPUT_LIMIT`] streams.
const ANSWER_MARGIN: Duration = Duration::from_secs(30);

/// Why a run ended without an answer once its connection was lost.
pub const LOST: &str = "the connection to the machine was lost";

/// The execs one machine connection has in flight, by id.
#[derive(Default)]
pub struct Execs {
    next: AtomicU64,
    pending: Mutex<Pending>,
}

#[derive(Default)]
struct Pending {
    waiting: HashMap<String, mpsc::SyncSender<Result<ExecOutput, String>>>,
    /// The connection ended ([`Execs::lost`]).
    lost: bool,
}

impl Execs {
    /// Run `exec` on the server `connection` reaches and wait, blocking, for
    /// how it ended: up to its own time and [`ANSWER_MARGIN`]. An `Err`
    /// says why it didn't run or finish, in the server's words, that no
    /// answer came, or that the connection was lost ([`LOST`]). Never
    /// send it again by itself after an `Err`: it may have run.
    pub fn run(&self, connection: &Connection, exec: &Exec) -> Result<ExecOutput, String> {
        self.run_within(connection, exec, exec.timeout() + ANSWER_MARGIN)
    }

    /// [`Self::run`], waiting at most `wait` for the answer.
    fn run_within(
        &self,
        connection: &Connection,
        exec: &Exec,
        wait: Duration,
    ) -> Result<ExecOutput, String> {
        let id = format!("exec-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let (answer, answered) = mpsc::sync_channel(1);
        {
            let mut pending = self.pending.lock().unwrap();
            if pending.lost {
                return Err(LOST.to_string());
            }
            pending.waiting.insert(id.clone(), answer);
        }
        if let Err(error) = connection.send(&wire::exec(&id, exec)) {
            self.pending.lock().unwrap().waiting.remove(&id);
            return Err(format!("could not send the command: {error:#}"));
        }
        let outcome = answered.recv_timeout(wait);
        self.pending.lock().unwrap().waiting.remove(&id);
        outcome.unwrap_or_else(|_| {
            Err(format!(
                "the machine didn't answer within {} ms",
                wait.as_millis()
            ))
        })
    }

    /// Give `message` to the run waiting for it, when it answers an exec.
    /// Whether it was one: `exec_result` and `exec_error` always are (one
    /// nobody waits for any more is dropped), an `error` only when it names
    /// an exec in flight.
    pub fn deliver(&self, message: &Value) -> bool {
        let Some((id, outcome)) = wire::parse_exec_answer(message) else {
            return false;
        };
        let waiting = self.pending.lock().unwrap().waiting.remove(&id);
        let ours = waiting.is_some() || message["type"] != "error";
        if let Some(waiting) = waiting {
            let _ = waiting.try_send(outcome);
        }
        ours
    }

    /// The connection ended: every run waiting ends now with [`LOST`],
    /// and so does every later one, without being sent.
    pub fn lost(&self) {
        let mut pending = self.pending.lock().unwrap();
        pending.lost = true;
        for (_, waiting) in pending.waiting.drain() {
            let _ = waiting.try_send(Err(LOST.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::Stream;
    use crate::remote::relay::{error, exec_error, exec_result};
    use serde_json::json;
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    /// Both ends of a plain connection over 127.0.0.1.
    fn pair() -> (Connection, Connection) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        (
            Connection::plain(Stream::Tcp(client), "server".into()).unwrap(),
            Connection::plain(Stream::Tcp(server), "client".into()).unwrap(),
        )
    }

    /// The app's reader: every message goes through `execs` first; the
    /// others are kept, and returned once the connection closes, when
    /// `execs` hears it was lost.
    fn read(connection: &Connection, execs: &Arc<Execs>) -> std::thread::JoinHandle<Vec<Value>> {
        let (incoming, execs) = (connection.incoming(), execs.clone());
        std::thread::spawn(move || {
            let mut others = Vec::new();
            while let Ok(message) = incoming.recv_blocking() {
                if !execs.deliver(&message) {
                    others.push(message);
                }
            }
            execs.lost();
            others
        })
    }

    fn ls() -> Exec {
        Exec {
            cwd: "/work".into(),
            argv: vec!["ls".into()],
            env: Vec::new(),
            timeout_ms: Some(2_000),
        }
    }

    #[test]
    fn a_run_waits_for_the_answer_to_its_own_exec() {
        let (client, server) = pair();
        let execs = Arc::new(Execs::default());
        let reader = read(&client, &execs);
        let output = ExecOutput {
            code: Some(0),
            stdout: "a\n".into(),
            stderr: String::new(),
            truncated: false,
        };
        let served = output.clone();
        let host = std::thread::spawn(move || {
            let incoming = server.incoming();
            let first = incoming.recv_blocking().unwrap();
            let id = first["id"].as_str().unwrap().to_string();
            assert_eq!(
                first,
                json!({"type": "exec", "id": id, "cwd": "/work", "argv": ["ls"],
                    "timeoutMs": 2_000})
            );
            // Other messages and others' answers go on to the app.
            server
                .send(&json!({"type": "sessions", "sessions": []}))
                .unwrap();
            server.send(&exec_result("someone-else", &served)).unwrap();
            server.send(&exec_result(&id, &served)).unwrap();
            let second = incoming.recv_blocking().unwrap();
            let id = second["id"].as_str().unwrap();
            server
                .send(&exec_error(id, "program not found: ls"))
                .unwrap();
            // A server from before exec.
            let third = incoming.recv_blocking().unwrap();
            server
                .send(&error(&third, "unknown message type \"exec\""))
                .unwrap();
            server
        });
        assert_eq!(execs.run(&client, &ls()), Ok(output));
        assert_eq!(
            execs.run(&client, &ls()),
            Err("program not found: ls".to_string())
        );
        assert_eq!(
            execs.run(&client, &ls()),
            Err("unknown message type \"exec\"".to_string())
        );
        drop(host.join().unwrap());
        drop(client);
        assert_eq!(
            reader.join().unwrap(),
            [json!({"type": "sessions", "sessions": []})]
        );
    }

    #[test]
    fn a_run_with_no_answer_in_time_says_so_and_forgets_it() {
        let (client, server) = pair();
        let execs = Arc::new(Execs::default());
        let _reader = read(&client, &execs);
        let started = std::time::Instant::now();
        assert_eq!(
            execs.run_within(&client, &ls(), Duration::from_millis(200)),
            Err("the machine didn't answer within 200 ms".to_string())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        let sent = server.incoming().recv_blocking().unwrap();
        // A late answer is taken, and goes nowhere.
        let late = exec_error(sent["id"].as_str().unwrap(), "late");
        assert!(execs.deliver(&late));
        assert!(execs.pending.lock().unwrap().waiting.is_empty());
    }

    #[test]
    fn a_run_fails_at_once_when_its_connection_is_lost() {
        let (client, server) = pair();
        let client = Arc::new(client);
        let execs = Arc::new(Execs::default());
        let reader = read(&client, &execs);
        let running = {
            let (client, execs) = (client.clone(), execs.clone());
            std::thread::spawn(move || {
                let started = std::time::Instant::now();
                (execs.run(&client, &ls()), started.elapsed())
            })
        };
        // The exec reached the machine; then its connection drops.
        server.incoming().recv_blocking().unwrap();
        drop(server);
        let (outcome, waited) = running.join().unwrap();
        assert_eq!(outcome, Err(LOST.to_string()));
        assert!(waited < Duration::from_secs(5), "{waited:?}");
        reader.join().unwrap();
        // Later ones too, without waiting.
        assert_eq!(execs.run(&client, &ls()), Err(LOST.to_string()));
        assert!(execs.pending.lock().unwrap().waiting.is_empty());
    }

    #[test]
    fn a_run_on_a_closed_connection_fails_at_once() {
        let (client, server) = pair();
        drop(server);
        client.finish();
        let execs = Execs::default();
        let failed = execs.run(&client, &ls()).unwrap_err();
        assert!(
            failed.starts_with("could not send the command: "),
            "{failed}"
        );
        assert!(execs.pending.lock().unwrap().waiting.is_empty());
    }
}
