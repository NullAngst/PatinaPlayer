//! Remote control end to end: a server on a real player, driven by the
//! client over HTTP on this machine.
//!
//! Needs the `ffmpeg` command on PATH to make the fixtures.

use std::process::Command as Proc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use patina_core::audio::output::{Backend, OutputConfig};
use patina_core::control::{App, Client, Cmd, Server};
use patina_core::{Command, Player, PlayerConfig};

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the browser gives the server, and the end it reads.
fn app(loved: Option<bool>) -> (App, crossbeam_channel::Receiver<patina_core::control::Ask>) {
    let (asks, rx) = crossbeam_channel::unbounded();
    let app = App {
        asks,
        waker: Default::default(),
        loved: Arc::new(Mutex::new(loved)),
        library: Default::default(),
    };
    (app, rx)
}

#[test]
fn another_player_sees_and_steers_this_one() {
    let dir = std::env::temp_dir().join(format!("patina-control-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut songs = Vec::new();
    for (i, f) in [440, 550, 660].iter().enumerate() {
        let p = dir.join(format!("{i}.flac"));
        let st = Proc::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg(format!("sine=frequency={f}:duration=30"))
            .args(["-metadata", &format!("title=Tone {f}"), "-c:a", "flac"])
            .arg(&p)
            .status()
            .expect("ffmpeg must be installed to run this test");
        assert!(st.success());
        songs.push(p);
    }
    let player = Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        fade_ms: 0,
        ..Default::default()
    });
    player.send(Command::SetQueue {
        paths: songs,
        start: 0,
    });
    let (app, rx) = app(Some(false));
    let server = Server::start(player.clone(), 0, "424242", app).unwrap();
    let addr = format!("127.0.0.1:{}", server.port());

    // The wrong code gets nowhere.
    let bad = Client::new(&addr, "000000").unwrap();
    assert_eq!(bad.state().unwrap_err(), "wrong code");

    let c = Client::new(&addr, "424242").unwrap();
    wait_for("the first song", || c.state().unwrap().title == "Tone 440");
    let s = c.state().unwrap();
    assert_eq!(s.state, "playing");
    assert_eq!(s.duration_ms / 1000, 30);
    assert_eq!(s.loved, Some(false));
    assert!(!s.art.is_empty());

    c.send(&Cmd::Toggle {}).unwrap();
    wait_for("pause", || c.state().unwrap().state == "paused");
    c.send(&Cmd::Next {}).unwrap();
    wait_for("the next song", || c.state().unwrap().title == "Tone 550");

    let q = c.queue().unwrap();
    assert_eq!(
        q.items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
        ["Tone 440", "Tone 550", "Tone 660"]
    );
    c.send(&Cmd::PlayEntry { id: q.items[2].id }).unwrap();
    wait_for("the picked song", || c.state().unwrap().title == "Tone 660");

    c.send(&Cmd::Volume { value: 0.25 }).unwrap();
    wait_for("the volume", || {
        (c.state().unwrap().volume - 0.25).abs() < 1e-6
    });

    // The heart is the browser's to do.
    c.send(&Cmd::Love {}).unwrap();
    let ask = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(ask.cmd, Some(Cmd::Love {})));
    assert!(ask.sync.is_none());

    drop(server);
    player.send(Command::Quit);
    let _ = std::fs::remove_dir_all(dir);
}

/// A new code, or a restart on the same port, works on the first try.
/// Dropping a server used to leave its port held for a moment, so starting
/// it again right away failed with "address in use".
#[test]
fn a_new_code_and_a_restart_take_effect_at_once() {
    let player = Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        ..Default::default()
    });
    let (app, _rx) = app(None);
    let server = Server::start(player.clone(), 0, "111111", app.clone()).unwrap();
    let port = server.port();
    let addr = format!("127.0.0.1:{port}");
    assert!(Client::new(&addr, "111111").unwrap().state().is_ok());

    server.set_code("222222");
    assert_eq!(
        Client::new(&addr, "111111").unwrap().state().unwrap_err(),
        "wrong code"
    );
    assert!(Client::new(&addr, "222222").unwrap().state().is_ok());

    drop(server);
    let again = Server::start(player, port, "333333", app)
        .expect("the port should be free as soon as the old server is dropped");
    assert!(Client::new(&addr, "333333").unwrap().state().is_ok());
    drop(again);
}
