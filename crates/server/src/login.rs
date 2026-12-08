//! `login_open`, `login_input` and `login_close`: a client signs in to model
//! providers on this machine, as the app's Sign in does on its own: this
//! server starts this machine's sign-in helper (`pi_rpc::LoginHelper`, the
//! same `login-helper.mjs` the app runs, for the Gentle Shell it starts
//! agents with and under its homes), gives it the client's requests and
//! relays what it writes. So credentials land in this machine's
//! `auth.json`, never the client's. Nothing here logs a request or what a
//! helper writes: they carry API keys, codes and sign-in links.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use pi_rpc::remote::Connection;
use pi_rpc::remote::relay::{self as wire, LOGIN_HELPERS_LIMIT};
use pi_rpc::{LoginHelper, LoginRequest};

const NO_HELPER: &str = "there is no such sign-in helper";

/// The sign-in helpers running for clients.
pub struct Logins {
    open: Mutex<Vec<Open>>,
    /// Numbers each helper, so one that ends never takes a newer one by
    /// the same id with it.
    serial: AtomicU64,
    /// How long a helper runs with nothing from its client.
    idle: Duration,
}

/// One helper, open for client `client` as `id`.
struct Open {
    client: u64,
    id: String,
    serial: u64,
    helper: Arc<LoginHelper>,
    /// Each request from its client restarts its idle time; dropped with
    /// it, which ends that wait.
    touch: mpsc::Sender<()>,
}

impl Default for Logins {
    fn default() -> Self {
        Self {
            open: Mutex::default(),
            serial: AtomicU64::default(),
            idle: Duration::from_millis(wire::LOGIN_IDLE_MS),
        }
    }
}

impl Logins {
    /// Start this machine's sign-in helper for client `client` as `id`,
    /// answering on `connection`: `login_opened`, then each message it
    /// writes (`login_message`), and `login_closed` once it ends. Why not,
    /// when the client has one by that id, has as many as it may, or the
    /// helper can't start here.
    pub fn open(
        self: &Arc<Self>,
        client: u64,
        id: &str,
        connection: Arc<Connection>,
    ) -> Result<(), String> {
        {
            let open = self.open.lock().unwrap();
            let theirs = || open.iter().filter(|o| o.client == client);
            if theirs().any(|o| o.id == id) {
                return Err("a sign-in helper by that id is open".into());
            }
            if theirs().count() >= LOGIN_HELPERS_LIMIT {
                return Err(format!(
                    "at most {LOGIN_HELPERS_LIMIT} sign-in helpers may be open at once"
                ));
            }
        }
        // As agents start here: the account's home, the server's
        // `gentle-shell` and its homes. Each client's messages are handled
        // one at a time, so no other open of its can pass the checks above
        // meanwhile.
        let home = crate::host::folder("~")?;
        let (helper, messages) = pi_rpc::resolve_backend(&home)
            .and_then(|spec| LoginHelper::spawn_relayed(&spec, &pi_rpc::resolve_homes()))
            .map_err(|error| format!("{error:#}"))?;
        let serial = self.serial.fetch_add(1, Ordering::SeqCst);
        let (touch, touched) = mpsc::channel();
        self.open.lock().unwrap().push(Open {
            client,
            id: id.to_string(),
            serial,
            helper: Arc::new(helper),
            touch,
        });
        // Before anything it writes.
        let _ = connection.send(&wire::login_opened(id));
        let (logins, id) = (self.clone(), id.to_string());
        let relayed = std::thread::Builder::new()
            .name("login-relay".into())
            .spawn(move || {
                while let Ok(message) = messages.recv_blocking() {
                    let _ = connection.send(&wire::login_message(&id, &message));
                }
                // It exited, or was stopped: gone either way.
                drop(logins.remove(|o| o.serial == serial));
                let _ = connection.send(&wire::login_closed(&id));
            });
        let (logins, idle) = (Arc::downgrade(self), self.idle);
        let watched = relayed.and_then(|_| {
            std::thread::Builder::new()
                .name("login-idle".into())
                .spawn(move || {
                    if idles(&touched, idle)
                        && let Some(logins) = logins.upgrade()
                    {
                        eprintln!(
                            "a sign-in helper stopped after {} minutes without its client",
                            idle.as_secs() / 60
                        );
                        drop(logins.remove(|o| o.serial == serial));
                    }
                })
        });
        if let Err(error) = watched {
            drop(self.remove(|o| o.serial == serial));
            return Err(format!("could not start the sign-in helper: {error}"));
        }
        Ok(())
    }

    /// Give client `client`'s helper `id` `request`; why not when it has
    /// none by that id, or the helper no longer reads.
    pub fn input(&self, client: u64, id: &str, request: &LoginRequest) -> Result<(), String> {
        let helper = {
            let open = self.open.lock().unwrap();
            let found = open
                .iter()
                .find(|o| o.client == client && o.id == id)
                .ok_or(NO_HELPER)?;
            let _ = found.touch.send(());
            found.helper.clone()
        };
        helper
            .request(request)
            .map_err(|_| "the sign-in helper stopped".to_string())
    }

    /// Stop client `client`'s helper `id` (`login_closed` follows); why
    /// not when it has none by that id.
    pub fn close(&self, client: u64, id: &str) -> Result<(), String> {
        let closed = self.remove(|o| o.client == client && o.id == id);
        if closed.is_empty() {
            return Err(NO_HELPER.into());
        }
        Ok(())
    }

    /// Stop every helper of client `client`: its connection closed.
    pub fn detach(&self, client: u64) {
        drop(self.remove(|o| o.client == client));
    }

    /// Take the helpers `which` names out of the list, stopped once the
    /// caller drops them (outside the lock: stopping one waits for it).
    fn remove(&self, which: impl Fn(&Open) -> bool) -> Vec<Open> {
        let mut open = self.open.lock().unwrap();
        let (gone, kept) = std::mem::take(&mut *open).into_iter().partition(which);
        *open = kept;
        gone
    }
}

/// Wait while `touched` hears from the client within `idle` of the last
/// time: `true` once it doesn't, `false` once its helper is gone (the
/// sender dropped).
fn idles(touched: &mpsc::Receiver<()>, idle: Duration) -> bool {
    loop {
        match touched.recv_timeout(idle) {
            Ok(()) => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => return true,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A helper whose client keeps asking stays; one whose client goes
    /// quiet for the idle time is stopped; one already gone isn't waited on.
    #[test]
    fn a_helper_idles_only_once_its_client_goes_quiet() {
        let idle = Duration::from_millis(200);
        let (touch, touched) = mpsc::channel();
        let waiting = std::thread::spawn(move || idles(&touched, idle));
        for _ in 0..5 {
            std::thread::sleep(idle / 2);
            touch.send(()).unwrap();
        }
        let started = std::time::Instant::now();
        assert!(waiting.join().unwrap(), "quiet past the idle time");
        assert!(started.elapsed() >= idle / 2);

        let (touch, touched) = mpsc::channel::<()>();
        drop(touch);
        assert!(!idles(&touched, Duration::from_secs(60)));
    }
}
