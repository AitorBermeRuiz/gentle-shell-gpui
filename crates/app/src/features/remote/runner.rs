//! Running a program on another machine for a tab that follows one of its
//! sessions (`exec`, `pi_rpc::remote::Execs`), or reading its Engram
//! (`engram`): a [`Runner`] is the machine's way to do it off the UI
//! thread, kept up to date with its connection by `machines.rs`.

use std::sync::{Arc, Mutex};

use pi_rpc::remote::relay::{EngramAnswer, EngramRead, Exec, ExecOutput};
use pi_rpc::remote::{Connection, Execs};

/// A machine's way to run a program there, for work off the UI thread:
/// its connection while it is up. Equal to another for the same machine.
#[derive(Clone)]
pub struct Runner {
    fingerprint: String,
    name: String,
    link: Arc<Mutex<Option<Link>>>,
}

/// A machine's connection, with the execs waiting on it.
struct Link {
    connection: Arc<Connection>,
    execs: Arc<Execs>,
}

impl Runner {
    pub(super) fn new(fingerprint: &str, name: &str) -> Self {
        Self {
            fingerprint: fingerprint.to_string(),
            name: name.to_string(),
            link: Arc::default(),
        }
    }

    /// The machine's name, as the person gave it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The machine's key fingerprint, as `machines.rs` knows it.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Run over `connection` from now on, its answers coming through
    /// `execs`; `None` while the machine is unreachable.
    pub(super) fn connect(&self, link: Option<(Arc<Connection>, Arc<Execs>)>) {
        *self.link.lock().unwrap() = link.map(|(connection, execs)| Link { connection, execs });
    }

    /// Run `exec` there and wait, blocking, for how it ended; why not (it
    /// isn't connected, it didn't answer, it lost the connection, it
    /// couldn't run it). Never sent again by itself: after an `Err` it may
    /// have run there.
    pub fn run(&self, exec: &Exec) -> Result<ExecOutput, String> {
        let (connection, execs) = self.link()?;
        execs
            .run(&connection, exec)
            .map_err(|why| format!("{}: {why}", self.name))
    }

    /// Read `read` from its Engram and wait, blocking, for what Engram
    /// answered; why not, in [`Self::run`]'s words. Ask only a machine
    /// whose server reads it (`machines.rs`).
    pub fn engram(&self, read: &EngramRead) -> Result<EngramAnswer, String> {
        let (connection, execs) = self.link()?;
        execs
            .read_engram(&connection, read)
            .map_err(|why| format!("{}: {why}", self.name))
    }

    /// Its connection and what waits on it; why not while it isn't up.
    fn link(&self) -> Result<(Arc<Connection>, Arc<Execs>), String> {
        self.link
            .lock()
            .unwrap()
            .as_ref()
            .map(|link| (link.connection.clone(), link.execs.clone()))
            .ok_or_else(|| format!("{} isn't connected", self.name))
    }

    /// A runner over `connection` for tests, its answers read on a thread
    /// of its own.
    #[cfg(test)]
    pub(crate) fn over(name: &str, connection: Connection) -> Self {
        let runner = Self::new(name, name);
        let (connection, execs) = (Arc::new(connection), Arc::new(Execs::default()));
        let (incoming, reading) = (connection.incoming(), execs.clone());
        std::thread::spawn(move || {
            while let Ok(message) = incoming.recv_blocking() {
                reading.deliver(&message);
            }
            reading.lost();
        });
        runner.connect(Some((connection, execs)));
        runner
    }
}

impl PartialEq for Runner {
    fn eq(&self, other: &Self) -> bool {
        self.fingerprint == other.fingerprint
    }
}

impl Eq for Runner {}

impl std::hash::Hash for Runner {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.fingerprint.hash(state);
    }
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Runner({})", self.name)
    }
}
