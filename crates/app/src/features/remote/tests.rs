use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gentle_core::remote_host::RemoteHost;
use gpui_kit::TestAppContext;
use pi_rpc::remote::{Identity, PairingLink};

// Not a glob: GPUI exports a `test` attribute that would shadow `#[test]`.
use super::{KEY, Remote, get, listening, load, new_pairing, revoke, set};
use crate::shared::themes;

/// A fresh folder for one test's settings and host files, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "gentle-remote-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn settings(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    fn start(&self, cx: &mut TestAppContext) {
        let (store, dir) = (self.settings(), self.0.join("remote"));
        cx.update(|cx| load(Some(store), Some(dir), cx));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn free_port() -> u16 {
    super::test_port()
}

fn port_is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn on(port: u16) -> RemoteHost {
    RemoteHost {
        enabled: true,
        listen: Ipv4Addr::LOCALHOST.into(),
        port,
        reach: "127.0.0.1".into(),
    }
}

fn local(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

/// Run the app until `done` holds, while the host's threads work.
fn wait_until(cx: &mut TestAppContext, done: impl Fn(&Remote) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if cx.update(|cx| done(get(cx).unwrap())) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui_kit::test]
fn switching_on_listens_and_switching_off_frees_the_port(cx: &mut TestAppContext) {
    let scratch = Scratch::new("toggle");
    scratch.start(cx);
    cx.update(|cx| assert_eq!(listening(cx), None));

    let port = free_port();
    cx.update(|cx| set(on(port), cx));
    cx.update(|cx| assert_eq!(listening(cx), Some(local(port))));
    assert!(!port_is_free(port));
    // The host's files live in `<app data dir>/remote`.
    assert!(scratch.0.join("remote").is_dir());
    cx.run_until_parked();
    assert_eq!(
        themes::read_key(&scratch.settings(), KEY),
        Some(on(port).to_json())
    );

    // Another port: the host moves there and frees the first.
    let other = free_port();
    cx.update(|cx| {
        set(
            RemoteHost {
                port: other,
                ..on(port)
            },
            cx,
        )
    });
    cx.update(|cx| assert_eq!(listening(cx), Some(local(other))));
    assert!(port_is_free(port));

    cx.update(|cx| {
        set(
            RemoteHost {
                enabled: false,
                port: other,
                ..on(port)
            },
            cx,
        )
    });
    cx.update(|cx| assert_eq!(listening(cx), None));
    assert!(port_is_free(other));
    cx.run_until_parked();
    assert_eq!(
        themes::read_key(&scratch.settings(), KEY).unwrap()["enabled"],
        false
    );
}

#[gpui_kit::test]
fn a_host_saved_on_listens_at_startup(cx: &mut TestAppContext) {
    let scratch = Scratch::new("startup");
    let port = free_port();
    themes::write_key(&scratch.settings(), KEY, on(port).to_json()).unwrap();
    scratch.start(cx);
    cx.update(|cx| assert_eq!(listening(cx), Some(local(port))));
    assert!(!port_is_free(port));
}

#[gpui_kit::test]
fn a_failed_listen_keeps_its_error_and_nothing_listens(cx: &mut TestAppContext) {
    let scratch = Scratch::new("taken");
    scratch.start(cx);
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();

    cx.update(|cx| set(on(port), cx));
    cx.update(|cx| {
        let remote = get(cx).unwrap();
        // Never another port or address instead.
        assert_eq!(remote.listening(), None);
        let error = remote.error().expect("the error is kept");
        assert!(
            error.starts_with(&format!("could not listen on 127.0.0.1:{port}")),
            "{error}"
        );
        // The choice stays as the person made it.
        assert!(remote.setting().enabled);
    });
}

#[gpui_kit::test]
fn a_paired_device_is_listed_until_it_is_revoked(cx: &mut TestAppContext) {
    // The host's threads wake the app's tasks.
    cx.executor().allow_parking();
    let scratch = Scratch::new("pair");
    scratch.start(cx);
    let port = free_port();
    cx.update(|cx| set(on(port), cx));
    cx.update(new_pairing);
    let link = cx.update(|cx| match get(cx).unwrap().pairing() {
        Some(Ok(pairing)) => pairing.link.clone(),
        other => panic!("no pairing code: {:?}", other.map(|p| p.as_ref().err())),
    });
    let link = PairingLink::parse(&link).unwrap();
    assert_eq!((link.host.as_str(), link.port), ("127.0.0.1", port));

    let phone = Identity::load_or_create(&scratch.0.join("phone")).unwrap();
    let connection = pi_rpc::remote::pair(&link, "Phone", &phone).unwrap();
    wait_until(cx, |remote| remote.connections() == 1);
    cx.update(|cx| {
        let devices = get(cx).unwrap().devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Phone");
        assert_eq!(devices[0].key, phone.public_key());
    });

    // A connection is let go when its peer leaves.
    drop(connection);
    wait_until(cx, |remote| remote.connections() == 0);

    cx.update(|cx| revoke(&phone.public_key(), cx));
    cx.update(|cx| {
        let remote = get(cx).unwrap();
        assert!(remote.devices().is_empty());
        assert_eq!(remote.devices_error(), None);
    });
}

fn shown_link(cx: &mut TestAppContext) -> String {
    cx.update(|cx| match get(cx).unwrap().pairing() {
        Some(Ok(pairing)) => pairing.link.clone(),
        _ => panic!("no pairing code on screen"),
    })
}

#[gpui_kit::test]
fn a_code_dies_when_the_host_is_switched_off(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let scratch = Scratch::new("stale-code");
    scratch.start(cx);
    let port = free_port();
    cx.update(|cx| set(on(port), cx));
    cx.update(new_pairing);
    let link = shown_link(cx);

    // Off and on again: the code left the screen, so it must not pair.
    cx.update(|cx| {
        set(
            RemoteHost {
                enabled: false,
                ..on(port)
            },
            cx,
        )
    });
    cx.update(|cx| set(on(port), cx));
    let late = Identity::load_or_create(&scratch.0.join("late")).unwrap();
    assert!(pi_rpc::remote::pair(&PairingLink::parse(&link).unwrap(), "Late", &late).is_err());
    cx.update(|cx| assert!(get(cx).unwrap().devices().is_empty()));
}

#[gpui_kit::test]
fn switching_on_again_after_a_failed_listen_retries(cx: &mut TestAppContext) {
    let scratch = Scratch::new("retry");
    scratch.start(cx);
    let port = free_port();
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    cx.update(|cx| set(on(port), cx));
    cx.update(|cx| assert_eq!(listening(cx), None));

    // The port is free now: choosing On again listens.
    drop(busy);
    cx.update(|cx| set(on(port), cx));
    cx.update(|cx| assert_eq!(listening(cx), Some(local(port))));
}
