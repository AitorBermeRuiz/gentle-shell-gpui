//! The session relay: what a paired device does with this machine's agent
//! tabs over its connection (the messages are `pi_rpc::remote::relay`'s).
//!
//! Every agent tab (`SessionView`) is a session from the moment it is built
//! until it is released, under its entity id. A device attached to a session
//! gets the records of the tab's backend through a tap (`PiProcess::tap`),
//! which never waits: a forwarder per attachment, on the background
//! executor, builds the snapshot and then sends each record. Requests go to
//! the backend with ids it numbers itself (`PiProcess::relay`), so they
//! never meet the window's or another device's; the forwarder gives each
//! response back its device's id. Answers to questions go through the tab,
//! like the window's, so whichever comes first wins.
//!
//! A device that does not keep up waits in its backlog, never the tab or
//! another device; one that falls [`DEVICE_BACKLOG`] records behind is
//! dropped. Messages are taken from a connection as they arrive and handled
//! at once on the UI thread, while the device is still connected: once it
//! is revoked or the host stops, what it sent and is still waiting is
//! dropped unread. A connection is served only if, when the app takes it,
//! its device is still paired and it is still open, so one revoked before
//! then is never served.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use gpui_kit::*;
use pi_rpc::PiProcess;
use pi_rpc::remote::Connection;
use pi_rpc::remote::relay::{self as wire, DeviceMessage};
use serde_json::{Value, json};

use super::Remote;
use crate::features::session::{SessionEvent, SessionView};

/// How many of a session's records may wait for one device. One that falls
/// this far behind is dropped: its connection closes.
const DEVICE_BACKLOG: usize = 256;

/// Bytes a device may have unread before its forwarder waits for it to
/// catch up, the records waiting in its backlog meanwhile.
const DEVICE_WINDOW: usize = 1024 * 1024;

/// How often a forwarder waiting for its device looks whether the backlog
/// overflowed meanwhile.
const BACKLOG_CHECK: Duration = Duration::from_millis(100);

const NOT_ATTACHED: &str = "this device is not attached to that session";
const NO_SESSION: &str = "there is no such session";

/// The sessions and the devices connected.
#[derive(Default)]
pub(super) struct Relay {
    sessions: Vec<Session>,
    peers: Vec<Peer>,
    /// Numbers peers and attachments.
    counter: u64,
}

struct Session {
    id: String,
    view: WeakEntity<SessionView>,
    window: AnyWindowHandle,
    title: String,
}

/// A connected device.
struct Peer {
    number: u64,
    connection: Arc<Connection>,
    attached: Vec<Attachment>,
}

struct Attachment {
    session: String,
    number: u64,
    /// The device's id of each request in flight, by the backend's.
    pending: Pending,
    process: Weak<PiProcess>,
    _forward: Task<()>,
}

type Pending = Arc<Mutex<HashMap<String, String>>>;

impl Relay {
    /// How many devices are connected.
    #[cfg(test)]
    pub(super) fn peers(&self) -> usize {
        self.peers.len()
    }

    /// Messages received from devices and not handled yet.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.peers
            .iter()
            .map(|peer| peer.connection.incoming().len())
            .sum()
    }

    /// Tell each device what it was attached to, then close each connection
    /// in order, so those messages reach a device that is reading.
    pub(super) fn stop(&mut self) {
        for peer in self.peers.drain(..) {
            for attachment in &peer.attached {
                let detached = wire::detached(&attachment.session, "the host stopped");
                let _ = peer.connection.send(&detached);
            }
            peer.connection.finish();
        }
    }

    /// The device with public key `key` was revoked: its connections are
    /// no longer served, so nothing it sent and is still waiting is acted
    /// on, and its attachments stop.
    pub(super) fn revoke(&mut self, key: &str) {
        self.peers.retain(|peer| peer.connection.peer_key() != key);
    }

    fn peer(&mut self, number: u64) -> Option<&mut Peer> {
        self.peers.iter_mut().find(|peer| peer.number == number)
    }

    fn sessions(&self) -> Value {
        let list: Vec<(String, String)> = self
            .sessions
            .iter()
            .map(|session| (session.id.clone(), session.title.clone()))
            .collect();
        wire::sessions(&list)
    }

    /// Send every device the session list, after it changed.
    fn announce(&self) {
        let sessions = self.sessions();
        for peer in &self.peers {
            let _ = peer.connection.send(&sessions);
        }
    }
}

/// The relay, while the app has remote access.
fn relay_mut(cx: &mut App) -> Option<&mut Relay> {
    if cx.has_global::<Remote>() {
        Some(&mut cx.global_mut::<Remote>().relay)
    } else {
        None
    }
}

/// Follow every agent tab built from now on as a session.
pub(super) fn observe_sessions(cx: &mut App) -> Subscription {
    cx.observe_new(|view: &mut SessionView, window, cx| {
        let Some(window) = window else {
            return;
        };
        let entity = cx.entity();
        let id = entity.entity_id().as_u64().to_string();
        let session = Session {
            id: id.clone(),
            view: entity.downgrade(),
            window: window.window_handle(),
            title: view.title(),
        };
        cx.subscribe_self(|view, event, cx| {
            if matches!(event, SessionEvent::ChromeChanged) {
                retitle(
                    &cx.entity().entity_id().as_u64().to_string(),
                    view.title(),
                    cx,
                );
            }
        })
        .detach();
        cx.on_release(move |_, cx| release(&id, cx)).detach();
        if let Some(relay) = relay_mut(cx) {
            relay.sessions.push(session);
            relay.announce();
        }
    })
}

fn retitle(id: &str, title: String, cx: &mut App) {
    let Some(relay) = relay_mut(cx) else {
        return;
    };
    if let Some(session) = relay.sessions.iter_mut().find(|session| session.id == id)
        && session.title != title
    {
        session.title = title;
        relay.announce();
    }
}

/// The tab `id` is gone: its devices are detached and told.
fn release(id: &str, cx: &mut App) {
    let Some(relay) = relay_mut(cx) else {
        return;
    };
    relay.sessions.retain(|session| session.id != id);
    for peer in &mut relay.peers {
        let before = peer.attached.len();
        peer.attached.retain(|attachment| attachment.session != id);
        if peer.attached.len() < before {
            let _ = peer
                .connection
                .send(&wire::detached(id, "the session closed"));
        }
    }
    relay.announce();
    cx.refresh_windows();
}

/// Serve `connection` until it closes; a new device may have paired, so
/// the device list is read again. One whose device is no longer paired, or
/// that already closed (revoked between the host authenticating it and
/// now), is dropped unserved: nothing it sent is handled.
pub(super) fn admit(connection: Connection, cx: &mut App) {
    let messages = connection.incoming();
    let remote = cx.global_mut::<Remote>();
    remote.read_devices();
    let paired = remote.devices_error.is_none()
        && remote
            .devices
            .iter()
            .any(|device| device.key == connection.peer_key());
    if !paired || messages.is_closed() {
        cx.refresh_windows();
        return;
    }
    remote.relay.counter += 1;
    let number = remote.relay.counter;
    remote.relay.peers.push(Peer {
        number,
        connection: Arc::new(connection),
        attached: Vec::new(),
    });
    cx.spawn(async move |cx| {
        while let Ok(message) = messages.recv().await {
            if !cx.update(|cx| handle(number, &message, cx)) {
                break;
            }
        }
        cx.update(|cx| {
            if let Some(relay) = relay_mut(cx) {
                relay.peers.retain(|peer| peer.number != number);
            }
            cx.refresh_windows();
        });
    })
    .detach();
    cx.refresh_windows();
}

/// Act on one message from device `number` and answer it: an error, and
/// nothing changed, when it is malformed or can't be done. `false`, and
/// nothing done, once the device is no longer connected (revoked, or the
/// host stopped).
fn handle(number: u64, message: &Value, cx: &mut App) -> bool {
    if relay_mut(cx).and_then(|relay| relay.peer(number)).is_none() {
        return false;
    }
    let reply = match DeviceMessage::parse(message) {
        Ok(parsed) => act(number, parsed, cx),
        Err(reason) => Err(reason),
    };
    let reply = match reply {
        Ok(None) => return true,
        Ok(Some(reply)) => reply,
        Err(reason) => wire::error(message, &reason),
    };
    if let Some(peer) = cx.global_mut::<Remote>().relay.peer(number) {
        let _ = peer.connection.send(&reply);
    }
    true
}

fn act(number: u64, message: DeviceMessage, cx: &mut App) -> Result<Option<Value>, String> {
    let relay = &mut cx.global_mut::<Remote>().relay;
    match message {
        DeviceMessage::List => Ok(Some(relay.sessions())),
        DeviceMessage::Attach { session } => attach(number, session, cx).map(|()| None),
        DeviceMessage::Detach { session } => {
            let peer = relay.peer(number).ok_or(NOT_ATTACHED)?;
            let at = peer
                .attached
                .iter()
                .position(|attachment| attachment.session == session)
                .ok_or(NOT_ATTACHED)?;
            peer.attached.remove(at);
            Ok(Some(wire::detached(&session, "the device detached")))
        }
        DeviceMessage::Request {
            session,
            id,
            command,
        } => {
            let attachment = relay
                .peer(number)
                .and_then(|peer| peer.attached.iter().find(|a| a.session == session))
                .ok_or(NOT_ATTACHED)?;
            let process = attachment
                .process
                .upgrade()
                .ok_or("that session's agent stopped")?;
            // Held while the command is written, so its response can't reach
            // the forwarder before its id is known.
            let mut pending = attachment.pending.lock().unwrap();
            let ours = process.relay(command).map_err(|err| format!("{err:#}"))?;
            pending.insert(ours, id);
            Ok(None)
        }
        DeviceMessage::Answer {
            session,
            id,
            answer,
        } => {
            let attached = relay
                .peer(number)
                .is_some_and(|peer| peer.attached.iter().any(|a| a.session == session));
            if !attached {
                return Err(NOT_ATTACHED.into());
            }
            let found = relay.sessions.iter().find(|s| s.id == session);
            let (view, window) = found
                .and_then(|s| Some((s.view.upgrade()?, s.window)))
                .ok_or(NO_SESSION)?;
            window
                .update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| view.answer_remote(&id, answer, window, cx))
                })
                .map_err(|_| NO_SESSION.to_string())?
                .map(|()| None)
                .map_err(str::to_string)
        }
    }
}

/// Attach device `number` to `session`: a tap on its backend, and the
/// requests whose answers make the snapshot, all before any record is
/// forwarded.
fn attach(number: u64, session: String, cx: &mut App) -> Result<(), String> {
    let relay = &mut cx.global_mut::<Remote>().relay;
    let peer = relay.peer(number).ok_or(NOT_ATTACHED)?;
    if peer.attached.iter().any(|a| a.session == session) {
        return Err("this device is already attached to that session".into());
    }
    let connection = peer.connection.clone();
    let view = relay
        .sessions
        .iter()
        .find(|s| s.id == session)
        .and_then(|s| s.view.upgrade())
        .ok_or(NO_SESSION)?;
    let process = view
        .read(cx)
        .process()
        .ok_or("that session's agent is not running")?;
    let (sink, records) = async_channel::bounded(DEVICE_BACKLOG);
    process.tap(sink);
    let asked = (|| {
        let messages = process.relay(json!({"type": "get_messages"}))?;
        anyhow::Ok((messages, process.relay(json!({"type": "get_state"}))?))
    })();
    let (messages, state) = asked.map_err(|err| format!("{err:#}"))?;
    let relay = &mut cx.global_mut::<Remote>().relay;
    relay.counter += 1;
    let serial = relay.counter;
    let pending = Pending::default();
    let forwarder = Forwarder {
        session: session.clone(),
        connection,
        records,
        pending: pending.clone(),
        process: Arc::downgrade(&process),
        executor: cx.background_executor().clone(),
    };
    let forward = cx.spawn(async move |cx| {
        let end = cx.background_spawn(forwarder.run(messages, state)).await;
        cx.update(|cx| ended(number, serial, end, cx));
    });
    if let Some(peer) = cx.global_mut::<Remote>().relay.peer(number) {
        peer.attached.push(Attachment {
            session,
            number: serial,
            pending,
            process: Arc::downgrade(&process),
            _forward: forward,
        });
    }
    Ok(())
}

/// Why a forwarder stopped.
enum End {
    /// The device fell [`DEVICE_BACKLOG`] records behind, or its
    /// connection closed.
    Behind,
    /// The session's backend stopped.
    Stopped,
}

/// Attachment `serial` of device `number` stopped forwarding: a device that
/// fell behind is dropped, and one whose session's backend stopped is told.
fn ended(number: u64, serial: u64, end: End, cx: &mut App) {
    let Some(relay) = relay_mut(cx) else {
        return;
    };
    let Some(peer) = relay.peer(number) else {
        return;
    };
    let Some(at) = peer.attached.iter().position(|a| a.number == serial) else {
        return;
    };
    let attachment = peer.attached.remove(at);
    match end {
        End::Stopped => {
            let detached = wire::detached(&attachment.session, "the session's agent stopped");
            let _ = peer.connection.send(&detached);
        }
        End::Behind => relay.peers.retain(|peer| peer.number != number),
    }
    cx.refresh_windows();
}

/// Moves one session's records to one device.
struct Forwarder {
    session: String,
    connection: Arc<Connection>,
    records: async_channel::Receiver<Value>,
    pending: Pending,
    process: Weak<PiProcess>,
    executor: BackgroundExecutor,
}

impl Forwarder {
    /// Send the snapshot, then every record, until the device falls behind
    /// or the backend stops. `messages` and `state` are the ids of the
    /// `get_messages` and `get_state` requests sent after the tap began.
    async fn run(self, messages: String, state: String) -> End {
        match self.join(&messages, &state).await {
            Ok(()) => loop {
                let sent = match self.next().await {
                    Ok(record) => self.forward(record).await,
                    Err(end) => Err(end),
                };
                if let Err(end) = sent {
                    return end;
                }
            },
            Err(end) => end,
        }
    }

    /// Records before the `get_messages` answer are in it, except the
    /// questions, which go in the snapshot; those after it wait until the
    /// `get_state` answer completes the snapshot, then follow it.
    async fn join(&self, messages: &str, state: &str) -> Result<(), End> {
        let mut questions: Vec<Value> = Vec::new();
        let mut conversation = None;
        let mut held = Vec::new();
        loop {
            let record = self.next().await?;
            let answers = |id: &str| record["type"] == "response" && record["id"] == id;
            match &conversation {
                None if answers(messages) => {
                    conversation = Some(record["data"]["messages"].clone());
                }
                None if is_question(&record) => questions.push(record),
                None if record["type"] == "extension_ui_response" => {
                    questions.retain(|question| question["id"] != record["id"]);
                }
                None if record["type"] != "response" => {}
                Some(conversation) if answers(state) => {
                    let snapshot = wire::snapshot(
                        &self.session,
                        conversation.clone(),
                        record["data"].clone(),
                        questions,
                    );
                    self.send(&snapshot).await?;
                    for record in held {
                        self.forward(record).await?;
                    }
                    return Ok(());
                }
                _ if held.len() == DEVICE_BACKLOG => return Err(End::Behind),
                _ => held.push(record),
            }
        }
    }

    /// The next record, or why there is none: a tap closed while its
    /// backend runs was full.
    async fn next(&self) -> Result<Value, End> {
        if self.records.is_closed() && !self.stopped() {
            return Err(End::Behind);
        }
        self.records.recv().await.map_err(|_| {
            if self.stopped() {
                End::Stopped
            } else {
                End::Behind
            }
        })
    }

    fn stopped(&self) -> bool {
        self.process.upgrade().is_none_or(|process| process.ended())
    }

    /// Send `record` as the relay message it makes: a response to one of
    /// this device's requests with its id back, an answer written as
    /// `resolved`, anything else as an event. Other responses are not this
    /// device's.
    async fn forward(&self, record: Value) -> Result<(), End> {
        let message = match record["type"].as_str() {
            Some("response") => {
                let ours = record["id"].as_str().unwrap_or_default();
                let Some(id) = self.pending.lock().unwrap().remove(ours) else {
                    return Ok(());
                };
                wire::response(&self.session, &id, record)
            }
            Some("extension_ui_response") => {
                wire::resolved(&self.session, record["id"].as_str().unwrap_or_default())
            }
            _ => wire::event(&self.session, record),
        };
        self.send(&message).await
    }

    /// Send `message` once the device has caught up to [`DEVICE_WINDOW`],
    /// unless its backlog overflows first.
    async fn send(&self, message: &Value) -> Result<(), End> {
        if self.connection.unsent() > DEVICE_WINDOW {
            let caught_up = async {
                self.connection.catch_up(DEVICE_WINDOW).await;
                Ok(())
            };
            let overflowed = async {
                loop {
                    self.executor.timer(BACKLOG_CHECK).await;
                    if self.records.is_closed() && !self.stopped() {
                        return Err(End::Behind);
                    }
                }
            };
            smol::future::or(caught_up, overflowed).await?;
        }
        self.connection.send(message).map_err(|_| End::Behind)
    }
}

/// Whether `record` is a question the agent waits on: a dialog request.
fn is_question(record: &Value) -> bool {
    record["type"] == "extension_ui_request"
        && serde_json::from_value::<pi_rpc::UiRequest>(record.clone())
            .is_ok_and(|request| request.method.is_dialog())
}
