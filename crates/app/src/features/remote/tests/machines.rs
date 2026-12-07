//! Machines this computer reaches: added from Add a machine's one field (a
//! pairing link or a server's address), saved, kept connected, renamed and
//! removed. The other machine is a host in this test
//! process, over 127.0.0.1.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gentle_core::remote_machines::{self, Machine as Saved};
use gpui_kit::TestAppContext;
use pi_rpc::remote::{CODE_LIFETIME, Connection, Host, Identity, Listener, PairingLink};
use serde_json::json;

use super::super::{MachineState, Remote, add_machine, get, remove_machine, rename_machine};
use super::{Scratch, free_port};

/// Another machine hosting, with its own identity and devices.
pub(super) struct Other {
    pub(super) host: Arc<Host>,
    port: u16,
    listener: Option<Listener>,
    /// Its owner confirms every device that asks to pair.
    confirms: bool,
}

impl Other {
    pub(super) fn new(scratch: &Scratch, name: &str) -> Self {
        Self::owned(scratch, name, true)
    }

    /// One whose owner answers by hand ([`Host::decide`]).
    fn asking(scratch: &Scratch, name: &str) -> Self {
        Self::owned(scratch, name, false)
    }

    fn owned(scratch: &Scratch, name: &str, confirms: bool) -> Self {
        let host = Host::open(&scratch.0.join(name)).unwrap();
        let port = free_port();
        let mut other = Self {
            host,
            port,
            listener: None,
            confirms,
        };
        other.listen();
        other
    }

    pub(super) fn listen(&mut self) {
        let address = (Ipv4Addr::LOCALHOST, self.port).into();
        let listener = self.host.listen(address).unwrap();
        if self.confirms {
            let (owner, requests) = (self.host.clone(), listener.requests());
            std::thread::spawn(move || {
                while requests.recv_blocking().is_ok() {
                    if let Some(request) = owner.request() {
                        owner.decide(&request.key, true);
                    }
                }
            });
        }
        self.listener = Some(listener);
    }

    /// Stop hosting: the listener goes, and connections it had not handed
    /// over with it.
    pub(super) fn stop(&mut self) {
        self.listener = None;
    }

    fn link_issued(&self, issued: SystemTime) -> String {
        self.host
            .pairing_link("127.0.0.1", self.port, issued)
            .unwrap()
            .to_string()
    }

    pub(super) fn link(&self) -> String {
        self.link_issued(SystemTime::now())
    }

    /// The next connection this machine admits.
    pub(super) fn admitted(&self, cx: &mut TestAppContext) -> Connection {
        let connections = self.listener.as_ref().unwrap().connections();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(connection) = connections.try_recv() {
                return connection;
            }
            assert!(Instant::now() < deadline, "nothing connected");
            tick(cx);
        }
    }
}

/// Run the app a little, past its reconnect timers too, while the
/// network's threads work.
fn tick(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(5));
}

fn wait_for(cx: &mut TestAppContext, what: &str, done: impl Fn(&Remote) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        tick(cx);
        if cx.update(|cx| done(get(cx).unwrap())) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
    }
}

fn start(scratch: &Scratch, cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    scratch.start(cx);
}

fn states(cx: &mut TestAppContext) -> Vec<MachineState> {
    cx.update(|cx| {
        get(cx)
            .unwrap()
            .machines()
            .iter()
            .map(|machine| machine.state.clone())
            .collect()
    })
}

fn saved(scratch: &Scratch) -> Vec<Saved> {
    std::fs::read_to_string(scratch.0.join("remote/machines.json"))
        .map(|text| remote_machines::parse(&text).unwrap())
        .unwrap_or_default()
}

fn add_error(cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| get(cx).unwrap().add_machine_error().map(str::to_string))
}

/// Add `link` and wait for the attempt to end; its error, if any.
fn add(link: &str, cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| add_machine(link, "laptop", cx));
    wait_for(cx, "the pairing", |remote| !remote.adding_machine());
    add_error(cx)
}

fn connected(cx: &mut TestAppContext) {
    wait_for(cx, "connected", |remote| {
        remote
            .machines()
            .iter()
            .all(|machine| machine.state == MachineState::Connected)
    });
}

#[gpui_kit::test]
fn adding_a_machine_pairs_saves_it_and_reconnects_at_the_next_start(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-add");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");

    assert_eq!(add(&other.link(), cx), None);
    connected(cx);
    let fingerprint = other.host.identity().fingerprint();
    let expected = Saved {
        name: "127.0.0.1".into(),
        host: "127.0.0.1".into(),
        port: other.port,
        fingerprint: fingerprint.clone(),
    };
    assert_eq!(saved(&scratch), std::slice::from_ref(&expected));
    // The other machine knows this computer by the name given and by the
    // identity next to the machine list.
    let me = Identity::load_or_create(&scratch.0.join("remote")).unwrap();
    let devices = other.host.devices().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(
        (devices[0].name.as_str(), devices[0].key.as_str()),
        ("laptop", me.public_key().as_str())
    );

    // The next start reads the list and connects without pairing again.
    scratch.start(cx);
    cx.update(|cx| {
        let machines = get(cx).unwrap().machines();
        assert_eq!(machines.len(), 1);
        assert_eq!(machines[0].saved, expected);
    });
    connected(cx);
}

/// The other machine's owner sees this computer ask, with the code it shows
/// here, and confirms it; or declines it, and nothing is saved.
#[gpui_kit::test]
fn this_computer_shows_the_code_the_other_machines_owner_confirms(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-confirm");
    start(&scratch, cx);
    let other = Other::asking(&scratch, "studio");
    cx.update(|cx| add_machine(&other.link(), "laptop", cx));
    wait_for(cx, "the code", |remote| remote.confirming().is_some());
    let request = other.host.request().unwrap();
    let shown = cx.update(|cx| get(cx).unwrap().confirming().map(str::to_string));
    assert_eq!(shown.as_deref(), Some(request.code.as_str()));
    assert_eq!(request.name, "laptop");
    assert!(cx.update(|cx| get(cx).unwrap().adding_machine()));
    assert!(saved(&scratch).is_empty());

    assert!(other.host.decide(&request.key, true));
    wait_for(cx, "the pairing", |remote| !remote.adding_machine());
    cx.update(|cx| {
        let remote = get(cx).unwrap();
        assert_eq!(remote.add_machine_error(), None);
        assert_eq!(remote.confirming(), None);
    });
    assert_eq!(saved(&scratch).len(), 1);

    // Declined: nothing saved, and why.
    let declining = Other::asking(&scratch, "attic");
    cx.update(|cx| add_machine(&declining.link(), "laptop", cx));
    wait_for(cx, "the code", |remote| remote.confirming().is_some());
    let request = declining.host.request().unwrap();
    assert!(declining.host.decide(&request.key, false));
    wait_for(cx, "the refusal", |remote| !remote.adding_machine());
    let error = add_error(cx).unwrap();
    assert!(error.contains("declined"), "{error}");
    cx.update(|cx| assert_eq!(get(cx).unwrap().confirming(), None));
    assert_eq!(saved(&scratch).len(), 1);
}

#[gpui_kit::test]
fn a_bad_link_is_refused_in_plain_words_and_nothing_is_saved(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-bad-link");
    start(&scratch, cx);
    cx.update(|cx| add_machine("gentle-shell://pair?code=x", "laptop", cx));
    assert_eq!(
        add_error(cx).as_deref(),
        Some(
            "That isn't a pairing link. Copy the whole link the other machine shows, \
             starting with gentle-shell://pair."
        )
    );
    cx.update(|cx| assert!(get(cx).unwrap().machines().is_empty()));
    assert!(saved(&scratch).is_empty());
}

#[gpui_kit::test]
fn an_expired_code_is_refused_in_plain_words(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-expired");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    let stale = other.link_issued(SystemTime::now() - CODE_LIFETIME - Duration::from_secs(1));
    assert_eq!(
        add(&stale, cx).as_deref(),
        Some(
            "The pairing code is wrong, expired or already used. Create a new code on \
             the other machine and paste its link."
        )
    );
    assert!(saved(&scratch).is_empty());
    assert!(other.host.devices().unwrap().is_empty());
}

#[gpui_kit::test]
fn an_unreachable_machine_is_refused_in_plain_words(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-unreachable");
    start(&scratch, cx);
    let mut other = Other::new(&scratch, "studio");
    let link = other.link();
    other.stop();
    let error = add(&link, cx).expect("an error");
    assert!(
        error.starts_with(&format!(
            "Couldn't reach 127.0.0.1:{}. Check that the other machine is on, hosting \
             and reachable from this network.",
            other.port
        )),
        "{error}"
    );
    assert!(saved(&scratch).is_empty());
}

#[test]
fn a_protocol_error_reports_the_reply_not_an_unreachable_machine() {
    let target = Saved {
        name: "Studio".into(),
        host: "studio.test".into(),
        port: 4321,
        fingerprint: String::new(),
    };
    for (pairing, reason) in [
        (false, "the host speaks protocol version 2"),
        (true, "the host sent an unexpected reply"),
    ] {
        let error = anyhow::anyhow!(reason);
        assert_eq!(
            super::super::machines::failure(&error, &target, pairing),
            MachineState::Refused(format!("Couldn't connect to studio.test:4321: {reason}."))
        );
    }
}

#[gpui_kit::test]
fn another_key_than_the_links_is_refused_in_plain_words(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-wrong-key");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    let impostor = Identity::load_or_create(&scratch.0.join("impostor")).unwrap();
    let mut link = PairingLink::parse(&other.link()).unwrap();
    link.fingerprint = impostor.fingerprint();
    assert_eq!(
        add(&link.to_string(), cx).as_deref(),
        Some(
            "The machine that answered isn't the one that made this link: its key doesn't \
             match. Nothing was saved."
        )
    );
    assert!(saved(&scratch).is_empty());
    assert!(other.host.devices().unwrap().is_empty());
}

#[gpui_kit::test]
fn a_machine_that_no_longer_knows_this_computer_shows_refused(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-revoked");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    assert_eq!(add(&other.link(), cx), None);
    connected(cx);

    let me = Identity::load_or_create(&scratch.0.join("remote")).unwrap();
    other.host.revoke(&me.public_key()).unwrap();
    wait_for(cx, "refused", |remote| {
        matches!(remote.machines()[0].state, MachineState::Refused(_))
    });
    assert_eq!(
        states(cx),
        [MachineState::Refused(
            "The other machine refused: this device is not paired with this host.".into()
        )]
    );
}

#[gpui_kit::test]
fn a_refused_admission_shows_its_reason_and_is_tried_again(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-refused");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    cx.update(|cx| add_machine(&other.link(), "laptop", cx));
    // As the relay does when it can't read its device list.
    let first = other.admitted(cx);
    first
        .send(&json!({"type": "refused", "reason": "try again"}))
        .unwrap();
    first.finish();
    wait_for(cx, "refused", |remote| {
        remote.machines().first().map(|machine| &machine.state)
            == Some(&MachineState::Refused(
                "The other machine refused: try again.".into(),
            ))
    });
    // Retryable: it connects again by itself.
    let _second = other.admitted(cx);
    connected(cx);
}

#[gpui_kit::test]
fn a_machine_follows_its_host_going_away_and_coming_back(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-live");
    start(&scratch, cx);
    let mut other = Other::new(&scratch, "studio");
    cx.update(|cx| add_machine(&other.link(), "laptop", cx));
    let connection = other.admitted(cx);
    connected(cx);

    other.stop();
    drop(connection);
    wait_for(cx, "unreachable", |remote| {
        matches!(remote.machines()[0].state, MachineState::Unreachable(_))
    });

    other.listen();
    connected(cx);
}

#[gpui_kit::test]
fn removing_a_machine_forgets_it_and_closes_its_connection(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-remove");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    cx.update(|cx| add_machine(&other.link(), "laptop", cx));
    let connection = other.admitted(cx);
    connected(cx);

    let fingerprint = other.host.identity().fingerprint();
    cx.update(|cx| remove_machine(&fingerprint, cx));
    cx.update(|cx| {
        let remote = get(cx).unwrap();
        assert!(remote.machines().is_empty());
        assert_eq!(remote.machines_error(), None);
    });
    assert!(saved(&scratch).is_empty());
    let incoming = connection.incoming();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !incoming.is_closed() {
        let _ = incoming.try_recv();
        assert!(Instant::now() < deadline, "the connection stayed open");
        tick(cx);
    }
    // Gone after a restart too.
    scratch.start(cx);
    cx.update(|cx| assert!(get(cx).unwrap().machines().is_empty()));
}

#[gpui_kit::test]
fn renaming_a_machine_saves_its_new_name(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-rename");
    start(&scratch, cx);
    let other = Other::new(&scratch, "studio");
    assert_eq!(add(&other.link(), cx), None);
    let fingerprint = other.host.identity().fingerprint();

    cx.update(|cx| rename_machine(&fingerprint, "  Studio  ", cx))
        .unwrap();
    assert_eq!(
        cx.update(|cx| rename_machine(&fingerprint, " ", cx)),
        Err("Enter a name.")
    );
    cx.update(|cx| assert_eq!(get(cx).unwrap().machines()[0].saved.name, "Studio"));
    assert_eq!(saved(&scratch)[0].name, "Studio");
}

#[gpui_kit::test]
fn adding_a_server_already_listed_says_so_and_keeps_one(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-server-again");
    let listed = gentle_core::remote_machines::ServerAddress::parse("tailscale://build-box")
        .unwrap()
        .machine();
    std::fs::create_dir_all(scratch.0.join("remote")).unwrap();
    std::fs::write(
        scratch.0.join("remote/machines.json"),
        remote_machines::to_text(std::slice::from_ref(&listed)),
    )
    .unwrap();
    start(&scratch, cx);
    let before = cx.update(|cx| get(cx).unwrap().adds());

    // The same server, its default port spelled out this time, in the
    // field a pairing link also goes in.
    cx.update(|cx| add_machine("tailscale://build-box:47471", "laptop", cx));
    cx.update(|cx| {
        let remote = get(cx).unwrap();
        assert!(!remote.adding_machine());
        assert_eq!(remote.add_machine_error(), None);
        assert_eq!(
            remote.added_machine(),
            Some("build-box is already in your machines.")
        );
        assert_eq!(remote.adds(), before + 1);
        assert_eq!(remote.machines().len(), 1);
    });
    assert_eq!(saved(&scratch), vec![listed]);
}

const ENTER: &str = "Paste a machine's pairing link, or enter its SSH address (user@host) \
                     or tailnet address (tailscale://host).";

#[gpui_kit::test]
fn the_add_field_refuses_empty_or_garbage_text_and_saves_nothing(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-garbage");
    start(&scratch, cx);
    let before = cx.update(|cx| get(cx).unwrap().adds());
    for text in ["", "  ", "hello world", "https://example.com/pair?code=x"] {
        cx.update(|cx| add_machine(text, "laptop", cx));
        cx.update(|cx| {
            let remote = get(cx).unwrap();
            assert!(!remote.adding_machine(), "{text:?}");
            assert_eq!(remote.add_machine_error(), Some(ENTER), "{text:?}");
            assert_eq!(remote.added_machine(), None, "{text:?}");
            assert_eq!(remote.adds(), before, "{text:?}");
            assert!(remote.machines().is_empty(), "{text:?}");
        });
    }
    assert!(saved(&scratch).is_empty());
}

/// The field has one outcome line: the last add's, whichever kind it was.
#[gpui_kit::test]
fn the_last_add_replaces_the_outcome_before_it(cx: &mut TestAppContext) {
    let scratch = Scratch::new("machines-one-outcome");
    let listed = gentle_core::remote_machines::ServerAddress::parse("tailscale://build-box")
        .unwrap()
        .machine();
    std::fs::create_dir_all(scratch.0.join("remote")).unwrap();
    std::fs::write(
        scratch.0.join("remote/machines.json"),
        remote_machines::to_text(std::slice::from_ref(&listed)),
    )
    .unwrap();
    start(&scratch, cx);
    let outcome = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let remote = get(cx).unwrap();
            (
                remote.add_machine_error().map(str::to_string),
                remote.added_machine().map(str::to_string),
            )
        })
    };

    cx.update(|cx| add_machine("ts://build-box", "laptop", cx));
    let added = Some("build-box is already in your machines.".to_string());
    assert_eq!(outcome(cx), (None, added.clone()));
    cx.update(|cx| add_machine("gentle-shell://pair?code=x", "laptop", cx));
    assert_eq!(
        outcome(cx),
        (
            Some(
                "That isn't a pairing link. Copy the whole link the other machine shows, \
                 starting with gentle-shell://pair."
                    .to_string()
            ),
            None
        )
    );
    cx.update(|cx| add_machine("tailscale://build-box:47471", "laptop", cx));
    assert_eq!(outcome(cx), (None, added));
    cx.update(|cx| add_machine("", "laptop", cx));
    assert_eq!(outcome(cx), (Some(ENTER.to_string()), None));
}

#[gpui_kit::test]
fn a_machine_says_who_is_connected_to_it_and_forgets_it_when_lost(cx: &mut TestAppContext) {
    use pi_rpc::remote::relay::{self, ClientInfo, Via};

    let scratch = Scratch::new("machines-clients");
    start(&scratch, cx);
    let mut other = Other::new(&scratch, "studio");
    cx.update(|cx| add_machine(&other.link(), "laptop", cx));
    let connection = other.admitted(cx);
    connected(cx);

    // Connected, this computer introduces itself and asks.
    let incoming = connection.incoming();
    let deadline = Instant::now() + Duration::from_secs(10);
    let asked = loop {
        if let Ok(message) = incoming.try_recv()
            && message["type"] == "clients"
        {
            break message;
        }
        assert!(Instant::now() < deadline, "never asked who is connected");
        tick(cx);
    };
    let name = sysinfo::System::host_name();
    assert_eq!(asked["name"].as_str(), name.as_deref().map(str::trim));

    let laptop = ClientInfo {
        id: 1,
        via: Via::Ssh,
        name: Some("laptop".into()),
        address: Some("10.0.0.5".into()),
        since: 1,
        sessions: vec!["s1".into()],
        you: true,
    };
    connection
        .send(&relay::clients(std::slice::from_ref(&laptop), 1))
        .unwrap();
    wait_for(cx, "the list", |remote| {
        remote.machines()[0].clients.as_deref() == Some(std::slice::from_ref(&laptop))
    });

    other.stop();
    drop((incoming, connection));
    wait_for(cx, "the list to go", |remote| {
        remote.machines()[0].clients.is_none()
    });
}
