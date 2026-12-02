//! The device side of the session relay: one of a host's sessions followed
//! through this computer's [`Connection`] to it, as a tab follows its own
//! backend. What the host sends for the session comes out as the
//! [`Incoming`] items a [`crate::PiProcess`] gives, plus three events of
//! the relay's own ([`SNAPSHOT`], [`RESOLVED`], [`RECONNECTING`]); requests
//! go out as `request` messages and come back by id, answers as `answer`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use super::Connection;
use super::relay as wire;
use crate::{Incoming, Record, Response, UiAnswer, parse_record};

/// The host's snapshot of the session: `messages` and `state` as
/// `get_messages` and `get_state` give them. Its open questions follow as
/// UI requests.
pub const SNAPSHOT: &str = "remote_snapshot";
/// The question `id` was answered, from anywhere, or ended unanswered.
pub const RESOLVED: &str = "remote_resolved";
/// The connection to the host was lost; a [`SNAPSHOT`] comes once it is back.
pub const RECONNECTING: &str = "remote_reconnecting";

/// A host's session followed from this computer.
pub struct RemoteSession {
    session: String,
    state: Mutex<Link>,
    next_id: AtomicU64,
    incoming: async_channel::Sender<Incoming>,
}

#[derive(Default)]
struct Link {
    /// Set while attached through a live connection.
    connection: Option<Arc<Connection>>,
    /// Whether the tab still follows the session: the host has not
    /// detached it, nor has the tab.
    following: bool,
    /// The host sent this attachment's snapshot. What comes for the session
    /// before it belongs to an earlier attachment (one the tab detached
    /// before attaching again), and is dropped.
    snapshot: bool,
    pending: HashMap<String, async_channel::Sender<Response>>,
}

impl RemoteSession {
    /// Follow the host's session `session`; the receiver gets what it sends.
    pub fn new(session: &str) -> (Arc<Self>, async_channel::Receiver<Incoming>) {
        let (incoming, rx) = async_channel::unbounded();
        let follower = Arc::new(Self {
            session: session.to_string(),
            state: Mutex::new(Link {
                following: true,
                ..Link::default()
            }),
            next_id: AtomicU64::new(1),
            incoming,
        });
        (follower, rx)
    }

    /// The host's id of the session.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// Whether the tab still follows the session.
    pub fn following(&self) -> bool {
        self.state.lock().unwrap().following
    }

    /// Attach through `connection`: the host answers with a fresh snapshot.
    pub fn attach(&self, connection: Arc<Connection>) {
        let mut link = self.state.lock().unwrap();
        if link.following && connection.send(&wire::attach(&self.session)).is_ok() {
            link.connection = Some(connection);
            link.snapshot = false;
        }
    }

    /// The connection to the host is gone: requests in flight fail, and
    /// the tab hears it is reconnecting.
    pub fn lost(&self) {
        let mut link = self.state.lock().unwrap();
        link.connection = None;
        link.pending.clear();
        if link.following {
            self.emit(Incoming::Event(json!({"type": RECONNECTING})));
        }
    }

    /// Act on `message`, one the host sent for this session.
    pub fn deliver(&self, message: &Value) {
        let kind = message["type"].as_str();
        {
            let mut link = self.state.lock().unwrap();
            if !link.following || !(link.snapshot || matches!(kind, Some("snapshot" | "error"))) {
                return;
            }
            link.snapshot |= kind == Some("snapshot");
        }
        match kind {
            Some("snapshot") => {
                self.emit(Incoming::Event(json!({"type": SNAPSHOT,
                    "messages": message["messages"], "state": message["state"]})));
                for question in message["questions"].as_array().into_iter().flatten() {
                    self.record(question);
                }
            }
            Some("event") => self.record(&message["record"]),
            Some("response") => {
                let id = message["id"].as_str().unwrap_or_default();
                let waiting = self.state.lock().unwrap().pending.remove(id);
                if let (Some(waiting), Ok(response)) =
                    (waiting, serde_json::from_value(message["record"].clone()))
                {
                    let _ = waiting.try_send(response);
                }
            }
            Some("resolved") => {
                self.emit(Incoming::Event(
                    json!({"type": RESOLVED, "id": message["id"]}),
                ));
            }
            Some("error") => self.refused(message),
            // Attach again at once: a session that closed, or whose agent
            // stopped and is not back, is refused, and the tab shows why; a
            // host that is stopping closes the connection, and the tab
            // attaches again once it is back.
            Some("detached") => {
                let connection = self.state.lock().unwrap().connection.take();
                if let Some(connection) = connection {
                    self.attach(connection);
                }
            }
            _ => {}
        }
    }

    /// The host refused a message: a request's caller gets the reason; a
    /// refused attach ends the session here.
    fn refused(&self, message: &Value) {
        let reason = message["message"].as_str().unwrap_or("refused").to_string();
        let Some(id) = message["id"].as_str() else {
            self.end(format!("The other machine refused this session: {reason}."));
            return;
        };
        let waiting = self.state.lock().unwrap().pending.remove(id);
        if let Some(waiting) = waiting {
            let _ = waiting.try_send(Response {
                id: Some(id.to_string()),
                command: String::new(),
                success: false,
                data: Value::Null,
                error: Some(reason),
            });
        }
    }

    /// The session is no longer followed: the tab shows it stopped, with why.
    pub fn end(&self, why: String) {
        let mut link = self.state.lock().unwrap();
        link.following = false;
        link.connection = None;
        link.pending.clear();
        self.emit(Incoming::Stderr(why));
        self.emit(Incoming::Exited(None));
    }

    /// One of the session's own records, as its backend wrote it.
    fn record(&self, record: &Value) {
        let Ok(line) = serde_json::to_vec(record) else {
            return;
        };
        match parse_record(&line) {
            Ok(Record::Ui(request)) => self.emit(Incoming::Ui(request)),
            Ok(Record::Event(event)) => self.emit(Incoming::Event(event)),
            _ => {}
        }
    }

    fn emit(&self, item: Incoming) {
        let _ = self.incoming.try_send(item);
    }

    /// Send `command` to the session; the future resolves to its response.
    pub fn request(&self, command: Value) -> impl Future<Output = Result<Response>> + use<> {
        let sent = self.send_request(command);
        async move {
            let response = sent?
                .recv()
                .await
                .map_err(|_| anyhow!("the connection to the other machine was lost"))?;
            if response.success {
                Ok(response)
            } else {
                Err(anyhow!(
                    "{}",
                    response.error.unwrap_or_else(|| "command failed".into())
                ))
            }
        }
    }

    fn send_request(&self, command: Value) -> Result<async_channel::Receiver<Response>> {
        let id = format!("d-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let mut link = self.state.lock().unwrap();
        let connection = link
            .connection
            .clone()
            .ok_or_else(|| anyhow!("not connected to the other machine"))?;
        let (tx, rx) = async_channel::bounded(1);
        link.pending.insert(id.clone(), tx);
        if let Err(error) = connection.send(&wire::request(&self.session, &id, command)) {
            link.pending.remove(&id);
            return Err(error);
        }
        Ok(rx)
    }

    /// Answer the question `id`; the host resolves it for everyone.
    pub fn respond_ui(&self, id: &str, answer: UiAnswer) -> Result<()> {
        let connection = self.state.lock().unwrap().connection.clone();
        connection
            .ok_or_else(|| anyhow!("not connected to the other machine"))?
            .send(&wire::answer_to(&self.session, id, &answer))
    }

    /// Stop following the session: the host is told, and nothing more comes.
    pub fn detach(&self) {
        let mut link = self.state.lock().unwrap();
        link.following = false;
        if let Some(connection) = link.connection.take() {
            let _ = connection.send(&wire::detach(&self.session));
        }
        link.pending.clear();
    }
}

impl Drop for RemoteSession {
    fn drop(&mut self) {
        self.detach();
    }
}
