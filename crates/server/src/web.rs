//! Phone access: the host's web client and its API, over plain HTTP/1.1 on
//! loopback (`127.0.0.1`, and `::1` when the machine has it), for
//! `tailscale serve --bg http://127.0.0.1:<port>/<prefix>` to put HTTPS in
//! front of on the owner's tailnet. One request per connection; the event
//! streams stay open. Every path below is served only under `/<prefix>`
//! ([`prefix`]); anything else is 404.
//!
//! - `GET /`, `/app.js`, `/app.css`, `/manifest.webmanifest`, `/sw.js`,
//!   `/icon.svg`: the client, built into the server (`crates/server/web`).
//! - `GET /api/events`: Server-Sent Events, `machines` with every machine
//!   of the hub (`hub.rs`) on connect and on every change.
//! - `GET /api/session?machine=<id>&session=<id>`: Server-Sent Events,
//!   `snapshot` `{messages,state,questions}`, then `record` per Pi record,
//!   `resolved` `{id}`, and `ended` `{reason}` last.
//! - `POST /api/command` `{machine,session,command}`: the Pi response.
//! - `POST /api/answer` `{machine,session,id,value|confirmed|cancelled}`:
//!   `{ok:true}`, or `{error}`.
//! - `GET /api/browse?machine=<id>&path=<path>`: the server's `folder`.
//! - `POST /api/open` `{machine,cwd}`: `{session}`.
//!
//! Who gets in ([`admit`]): only connections from this machine, naming it
//! (`127.0.0.1`, `localhost`, `::1`) or its tailnet (`*.ts.net`) as the
//! host, so a web page elsewhere can't reach it by renaming itself to
//! loopback. `tailscale serve` adds `Tailscale-User-Login`, which must be
//! this machine's owner in Tailscale; a request without it is served only
//! with `--web-local`, for testing on this machine. No CORS: a page of
//! another origin gets nothing. API answers are never cached. Any process on
//! this machine can send those headers, so the prefix, which only the owner
//! and `tailscale serve` know, is what keeps another account out.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

use crate::hub::{Failure, Hub};
use crate::tailnet::Tailscale;

/// The port phone access listens on unless told another.
pub const DEFAULT_PORT: u16 = 47472;

/// How often an idle event stream gets a comment, so proxies keep it and a
/// phone that left is noticed.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The longest request head, and body.
const HEAD_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 1024 * 1024;

/// How long a request may take to arrive, and a write to be taken.
const READ_DEADLINE: Duration = Duration::from_secs(10);
const WRITE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a listener sleeps with nothing to accept: its stop's wait.
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// The client, by path: its type and its bytes, from `crates/server/web/`,
/// which is committed with the server and built into it (no build step).
const FILES: [(&str, &str, &[u8]); 6] = [
    (
        "/",
        "text/html; charset=utf-8",
        include_bytes!("../web/index.html"),
    ),
    (
        "/app.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../web/app.js"),
    ),
    (
        "/app.css",
        "text/css; charset=utf-8",
        include_bytes!("../web/app.css"),
    ),
    (
        "/manifest.webmanifest",
        "application/manifest+json",
        include_bytes!("../web/manifest.webmanifest"),
    ),
    (
        "/sw.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../web/sw.js"),
    ),
    (
        "/icon.svg",
        "image/svg+xml",
        include_bytes!("../web/icon.svg"),
    ),
];

/// Phone access listening.
pub struct Running {
    pub port: u16,
    /// The secret first path segment it serves under.
    pub prefix: String,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Stop listening: once this returns, nothing listens on its port. Event
    /// streams end at their next keep-alive.
    pub fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        for thread in self.threads {
            let _ = thread.join();
        }
    }
}

/// Listen on loopback `port` for the phone, serving `hub`'s machines under
/// the prefix kept in `state`; `local`: without `Tailscale-User-Login` too
/// (`--web-local`).
pub fn start(port: u16, hub: Arc<Hub>, local: bool, state: &Path) -> Result<Running> {
    let prefix = prefix(state)?;
    let mut listeners = vec![
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .with_context(|| format!("could not listen on 127.0.0.1 port {port}"))?,
    ];
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
        Ok(listener) => listeners.push(listener),
        Err(error) => eprintln!("phone access: not on [::1]:{port}: {error}"),
    }
    let auth = Arc::new(Auth {
        local,
        prefix: prefix.clone(),
        owner: Mutex::default(),
    });
    let stop = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for listener in listeners {
        // Polled, so a stop needs no caller to wake it.
        listener.set_nonblocking(true)?;
        let (hub, auth, stop) = (hub.clone(), auth.clone(), stop.clone());
        threads.push(
            std::thread::Builder::new()
                .name("web".into())
                .spawn(move || accept(&listener, &hub, &auth, &stop))?,
        );
    }
    eprintln!("phone access: listening on 127.0.0.1 port {port}");
    Ok(Running {
        port,
        prefix,
        stop,
        threads,
    })
}

fn accept(listener: &TcpListener, hub: &Arc<Hub>, auth: &Arc<Auth>, stop: &Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        let Ok((socket, peer)) = listener.accept() else {
            std::thread::sleep(ACCEPT_PAUSE);
            continue;
        };
        if socket.set_nonblocking(false).is_err() {
            continue;
        }
        let (hub, auth, stop) = (hub.clone(), auth.clone(), stop.clone());
        let _ = std::thread::Builder::new()
            .name("web-request".into())
            .spawn(move || serve(socket, peer, &hub, &auth, &stop));
    }
}

/// Who may use phone access.
struct Auth {
    /// `--web-local`: requests without `Tailscale-User-Login` too.
    local: bool,
    prefix: String,
    /// This machine's owner's login in Tailscale, once read.
    owner: Mutex<Option<String>>,
}

impl Auth {
    fn owner(&self) -> Result<String, String> {
        if let Some(owner) = self.owner.lock().unwrap().clone() {
            return Ok(owner);
        }
        let status = Tailscale::find()
            .and_then(|tailscale| tailscale.status())
            .map_err(|error| format!("{error:#}"))?;
        if status.owner_login.is_empty() {
            return Err("this machine is tagged in Tailscale, so it has no owner to let in".into());
        }
        *self.owner.lock().unwrap() = Some(status.owner_login.clone());
        Ok(status.owner_login)
    }
}

/// The secret path prefix, 64 hex digits, owner-only in `<state>/web-prefix`;
/// made on first use, and again once that file is deleted.
fn prefix(state: &Path) -> Result<String> {
    let file = state.join("web-prefix");
    if let Ok(saved) = std::fs::read_to_string(&file) {
        let saved = saved.trim();
        if saved.len() == 64 && saved.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(saved.to_string());
        }
    }
    let prefix = crate::local::token()?;
    crate::saved::write_private(&file, &prefix).context("could not save the phone prefix")?;
    Ok(prefix)
}

/// `path` within `/<prefix>` (`/` for the prefix itself); none outside it.
fn under<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    use subtle::ConstantTimeEq as _;
    let (head, rest) = path.strip_prefix('/')?.split_at_checked(prefix.len())?;
    let rest = if rest.is_empty() { "/" } else { rest };
    let secret = bool::from(head.as_bytes().ct_eq(prefix.as_bytes()));
    (secret && rest.starts_with('/')).then_some(rest)
}

/// Whether a request from `peer` naming `host`, with the
/// `Tailscale-User-Login` `login`, is served; why not. `owner` reads this
/// machine's owner in Tailscale.
fn admit(
    peer: IpAddr,
    host: Option<&str>,
    login: Option<&str>,
    local: bool,
    owner: impl FnOnce() -> Result<String, String>,
) -> Result<(), String> {
    if !peer.is_loopback() {
        return Err("phone access answers only on this machine".into());
    }
    if !host.is_some_and(served_host) {
        return Err("phone access answers only as this machine or its tailnet name".into());
    }
    match login {
        Some(login) if login == owner()? => Ok(()),
        Some(login) => Err(format!("{login} is not this machine's owner in Tailscale")),
        None if local => Ok(()),
        None => Err("phone access answers through tailscale serve, to this machine's owner".into()),
    }
}

/// Whether `host` (a `Host` header: a name, an IPv4 or a bracketed IPv6
/// address, and maybe a port) names this machine or its tailnet.
fn served_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => match host.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
            _ => host,
        },
    };
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "127.0.0.1" | "localhost" | "::1") || name.ends_with(".ts.net")
}

/// A request as read.
struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn query(&self, name: &str) -> Option<&str> {
        self.query.get(name).map(String::as_str)
    }
}

/// Read one request from `stream`; the status and why, when it can't be.
fn read(stream: &mut TcpStream) -> Result<Request, (u16, String)> {
    let bad = |why: &str| (400, why.to_string());
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head, request) = loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|_| bad("the request did not arrive"))?;
        if read == 0 {
            return Err(bad("the request ended early"));
        }
        buffer.extend_from_slice(&chunk[..read]);
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut parsed = httparse::Request::new(&mut headers);
        match parsed.parse(&buffer) {
            Ok(httparse::Status::Complete(head)) => {
                let request = Request {
                    method: parsed.method.unwrap_or_default().to_string(),
                    path: String::new(),
                    query: HashMap::new(),
                    headers: parsed
                        .headers
                        .iter()
                        .map(|header| {
                            let value = String::from_utf8_lossy(header.value).into_owned();
                            (header.name.to_string(), value)
                        })
                        .collect(),
                    body: Vec::new(),
                };
                let target = parsed.path.unwrap_or_default().to_string();
                break (head, (request, target));
            }
            Ok(httparse::Status::Partial) if buffer.len() < HEAD_LIMIT => {}
            Ok(httparse::Status::Partial) => {
                return Err((431, "the request head is too long".into()));
            }
            Err(_) => return Err(bad("not an HTTP request")),
        }
    };
    let (mut request, target) = request;
    let (path, query) = split_target(&target).ok_or_else(|| bad("a bad request path"))?;
    request.path = path;
    request.query = query;
    let length = match request.header("content-length") {
        None => 0,
        Some(length) => length
            .trim()
            .parse::<usize>()
            .map_err(|_| bad("a bad Content-Length"))?,
    };
    if length > BODY_LIMIT {
        return Err((413, format!("a body may be at most {BODY_LIMIT} bytes")));
    }
    let mut body = buffer.split_off(head);
    while body.len() < length {
        let read = stream
            .read(&mut chunk)
            .map_err(|_| bad("the body did not arrive"))?;
        if read == 0 {
            return Err(bad("the body ended early"));
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    request.body = body;
    Ok(request)
}

/// A request target's path and its query's fields, decoded.
fn split_target(target: &str) -> Option<(String, HashMap<String, String>)> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut fields = HashMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        fields.insert(decode(key)?, decode(value)?);
    }
    Some((decode(path)?, fields))
}

/// `text` with its `%XX` escapes and `+` decoded; none when they aren't
/// UTF-8 or are cut short.
fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Answer one request on `stream`.
fn serve(mut stream: TcpStream, peer: SocketAddr, hub: &Hub, auth: &Auth, stop: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(READ_DEADLINE));
    let _ = stream.set_write_timeout(Some(WRITE_DEADLINE));
    let request = match read(&mut stream) {
        Ok(request) => request,
        Err((status, why)) => {
            let _ = reply(&mut stream, status, &json!({"error": why}));
            return;
        }
    };
    let Some(path) = under(&request.path, &auth.prefix) else {
        let _ = reply(&mut stream, 404, &json!({"error": "not found"}));
        return;
    };
    let admitted = admit(
        peer.ip(),
        request.header("host"),
        request.header("tailscale-user-login"),
        auth.local,
        || auth.owner(),
    );
    if let Err(why) = admitted {
        eprintln!("phone access: refused {} {path}: {why}", request.method);
        let _ = reply(&mut stream, 403, &json!({"error": why}));
        return;
    }
    // `/<prefix>` alone: the client's relative URLs need the trailing slash.
    if request.path.len() == auth.prefix.len() + 1 {
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 308 Permanent Redirect\r\nLocation: /{}/\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n",
                auth.prefix
            )
            .as_bytes(),
        );
        return;
    }
    let answered = match (request.method.as_str(), path) {
        ("GET", "/api/events") => {
            events(stream, hub, stop);
            return;
        }
        ("GET", "/api/session") => {
            session(stream, hub, &request, stop);
            return;
        }
        ("POST", "/api/command") => command(hub, &request),
        ("POST", "/api/answer") => answer(hub, &request),
        ("GET", "/api/browse") => browse(hub, &request),
        ("POST", "/api/open") => open(hub, &request),
        (_, "/api/events" | "/api/session" | "/api/browse")
        | (_, "/api/command" | "/api/answer" | "/api/open") => {
            Err((405, "that method is not served there".into()))
        }
        (_, path) if path.starts_with("/api/") => Err((404, "no such API".into())),
        ("GET", path) => {
            let _ = match FILES.iter().find(|(served, _, _)| *served == path) {
                Some((_, kind, bytes)) => send(&mut stream, 200, kind, bytes, false),
                None => send(
                    &mut stream,
                    404,
                    "text/plain; charset=utf-8",
                    b"not found",
                    false,
                ),
            };
            return;
        }
        _ => Err((405, "that method is not served there".into())),
    };
    let _ = match answered {
        Ok(body) => reply(&mut stream, 200, &body),
        Err((status, why)) => reply(&mut stream, status, &json!({"error": why})),
    };
}

type Answer = Result<Value, (u16, String)>;

/// `request`'s body as a JSON object.
fn body(request: &Request) -> Result<Value, (u16, String)> {
    serde_json::from_slice::<Value>(&request.body)
        .ok()
        .filter(Value::is_object)
        .ok_or((400, "the body must be a JSON object".into()))
}

/// `value[field]`, text.
fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str, (u16, String)> {
    value[field]
        .as_str()
        .ok_or_else(|| (400, format!("{field} must be text")))
}

/// What a failure answers: a refusal is the machine's answer.
fn failed(failure: Failure) -> Answer {
    match failure {
        Failure::Unknown(why) => Err((404, why)),
        Failure::Unreachable(why) => Err((502, why)),
        Failure::Refused(why) => Ok(json!({"error": why})),
    }
}

fn command(hub: &Hub, request: &Request) -> Answer {
    let body = body(request)?;
    let (machine, session) = (text(&body, "machine")?, text(&body, "session")?);
    if !body["command"].is_object() {
        return Err((400, "command must be a JSON object".into()));
    }
    hub.command(machine, session, body["command"].clone())
        .or_else(failed)
}

fn answer(hub: &Hub, request: &Request) -> Answer {
    let body = body(request)?;
    let (machine, session) = (text(&body, "machine")?, text(&body, "session")?);
    match hub.answer(machine, session, text(&body, "id")?, &body) {
        Ok(()) => Ok(json!({"ok": true})),
        Err(failure) => failed(failure),
    }
}

fn browse(hub: &Hub, request: &Request) -> Answer {
    let machine = request
        .query("machine")
        .ok_or((400, "machine is missing".to_string()))?;
    hub.browse(machine, request.query("path").unwrap_or_default())
        .or_else(failed)
}

fn open(hub: &Hub, request: &Request) -> Answer {
    let body = body(request)?;
    match hub.open(text(&body, "machine")?, text(&body, "cwd")?) {
        Ok(session) => Ok(json!({"session": session})),
        Err(failure) => failed(failure),
    }
}

/// `GET /api/events`: the machines now, then again on every change.
fn events(mut stream: TcpStream, hub: &Hub, stop: &AtomicBool) {
    let changes = hub.watch();
    if open_stream(&mut stream).is_err() {
        return;
    }
    let mut sent = Value::Null;
    loop {
        let machines = hub.machines();
        if machines != sent {
            if event(&mut stream, "machines", &machines).is_err() {
                return;
            }
            sent = machines;
        }
        match changes.recv_timeout(KEEP_ALIVE) {
            Ok(()) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if keep_alive(&mut stream).is_err() {
                    return;
                }
            }
            // The hub stopped: this machine stepped down.
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if stop.load(Ordering::SeqCst) {
            return;
        }
    }
}

/// `GET /api/session`: one session's snapshot, then its records, until it
/// ends, the phone leaves or phone access stops.
fn session(mut stream: TcpStream, hub: &Hub, request: &Request, stop: &AtomicBool) {
    let (Some(machine), Some(session)) = (request.query("machine"), request.query("session"))
    else {
        let _ = reply(
            &mut stream,
            400,
            &json!({"error": "machine and session are needed"}),
        );
        return;
    };
    if open_stream(&mut stream).is_err() {
        return;
    }
    let ended = |stream: &mut TcpStream, reason: &str| {
        let _ = event(stream, "ended", &json!({"reason": reason}));
    };
    let watching = match hub.view(machine, session) {
        Ok(watching) => watching,
        Err(Failure::Unknown(why) | Failure::Unreachable(why) | Failure::Refused(why)) => {
            ended(&mut stream, &why);
            return;
        }
    };
    let snapshot = &watching.snapshot;
    let first = json!({"messages": snapshot["messages"], "state": snapshot["state"],
        "questions": snapshot["questions"]});
    if event(&mut stream, "snapshot", &first).is_err() {
        return;
    }
    loop {
        let sent = match watching.records.recv_timeout(KEEP_ALIVE) {
            Ok(message) => match message["type"].as_str() {
                Some("event") => event(&mut stream, "record", &message["record"]),
                Some("resolved") => event(&mut stream, "resolved", &json!({"id": message["id"]})),
                Some("detached") => {
                    ended(
                        &mut stream,
                        message["reason"].as_str().unwrap_or("detached"),
                    );
                    return;
                }
                Some("error") => {
                    ended(
                        &mut stream,
                        message["message"].as_str().unwrap_or("refused"),
                    );
                    return;
                }
                _ => Ok(()),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => keep_alive(&mut stream),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                ended(&mut stream, "the connection to the machine closed");
                return;
            }
        };
        if sent.is_err() || stop.load(Ordering::SeqCst) {
            return;
        }
    }
}

fn open_stream(stream: &mut TcpStream) -> std::io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\
          Connection: close\r\n\r\n",
    )?;
    stream.flush()
}

/// One Server-Sent Event: `name` with `data` as one line of JSON.
fn event(stream: &mut TcpStream, name: &str, data: &Value) -> std::io::Result<()> {
    stream.write_all(format!("event: {name}\ndata: {data}\n\n").as_bytes())?;
    stream.flush()
}

fn keep_alive(stream: &mut TcpStream) -> std::io::Result<()> {
    stream.write_all(b": keep-alive\n\n")?;
    stream.flush()
}

/// Answer with `body` as JSON, never cached.
fn reply(stream: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    send(
        stream,
        status,
        "application/json",
        body.to_string().as_bytes(),
        true,
    )
}

fn send(
    stream: &mut TcpStream,
    status: u16,
    kind: &str,
    body: &[u8],
    no_store: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Bad Gateway",
    };
    let cache = if no_store {
        "Cache-Control: no-store\r\n"
    } else {
        ""
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{cache}\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_named_as_itself_or_its_tailnet_gets_in() {
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        let owner = || Ok("me@example.com".to_string());
        let local = Some("127.0.0.1:47472");
        // The owner through tailscale serve.
        assert!(
            admit(
                loopback,
                Some("box.tail1.ts.net"),
                Some("me@example.com"),
                false,
                owner
            )
            .is_ok()
        );
        assert!(
            admit(
                "::1".parse().unwrap(),
                Some("[::1]:47472"),
                Some("me@example.com"),
                false,
                owner
            )
            .is_ok()
        );
        // Someone else, or nobody without --web-local.
        assert_eq!(
            admit(loopback, local, Some("you@example.com"), true, owner),
            Err("you@example.com is not this machine's owner in Tailscale".into())
        );
        assert!(admit(loopback, local, None, false, owner).is_err());
        assert!(admit(loopback, Some("localhost:47472"), None, true, owner).is_ok());
        // Not from this machine, or a page renamed to loopback.
        assert!(admit("100.64.0.2".parse().unwrap(), local, None, true, owner).is_err());
        assert!(admit(loopback, Some("evil.example:47472"), None, true, owner).is_err());
        assert!(admit(loopback, None, None, true, owner).is_err());
        // Tailscale can't say who owns the machine: nobody.
        let unknown = || Err("tagged".to_string());
        assert!(admit(loopback, local, Some("me@example.com"), false, unknown).is_err());
    }

    #[test]
    fn a_request_target_is_decoded_into_its_path_and_fields() {
        let (path, query) =
            split_target("/api/session?machine=ssh%3A%2F%2Fme%40box&session=a1+b").unwrap();
        assert_eq!(path, "/api/session");
        assert_eq!(query["machine"], "ssh://me@box");
        assert_eq!(query["session"], "a1 b");
        assert_eq!(split_target("/").unwrap().1.len(), 0);
        assert!(split_target("/api/browse?path=%E2%28").is_none());
        assert!(split_target("/api/browse?path=%4").is_none());
    }

    #[test]
    fn the_client_is_built_in_and_asks_for_its_files_under_the_prefix() {
        for (path, _, bytes) in FILES {
            assert!(!bytes.is_empty(), "{path} is empty");
        }
        let index = String::from_utf8(FILES[0].2.to_vec()).unwrap();
        assert!(index.contains("src=\"app.js\""), "{index}");
        assert!(index.contains("href=\"app.css\""), "{index}");
    }
}
