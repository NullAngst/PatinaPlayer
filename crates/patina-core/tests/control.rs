//! Remote control end to end: a server on a real player, driven by the
//! client over HTTP on this machine.
//!
//! Needs the `ffmpeg` command on PATH to make the fixtures.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command as Proc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use patina_core::audio::output::{Backend, OutputConfig};
use patina_core::control::{App, Ask, Client, Cmd, Control, Server};
use patina_core::{Command, PlayState, Player, PlayerConfig};

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the browser gives the server, and the end it reads.
fn app() -> (App, crossbeam_channel::Receiver<Ask>) {
    let (asks, rx) = crossbeam_channel::unbounded();
    let app = App {
        asks,
        waker: Default::default(),
        library: Default::default(),
        away: Default::default(),
    };
    (app, rx)
}

fn control(player: Player, app: App) -> Option<Control> {
    Some(Control { player, app })
}

/// A player with nothing to play, and a server on it.
fn quiet(code: &str) -> (Player, Server, crossbeam_channel::Receiver<Ask>) {
    let player = Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        ..Default::default()
    });
    let (app, rx) = app();
    let server = Server::start(0, "den", code, control(player.clone(), app), None).unwrap();
    (player, server, rx)
}

/// Whether the server takes what `c` asks. The sound going out is all it
/// has by itself, without an app behind it.
fn let_in(c: &Client) -> Result<(), String> {
    c.sound(0).map(|_| ())
}

/// Someone on the network between the two, who writes down all that goes
/// by, each way.
struct Tap {
    addr: String,
    sent: Arc<Mutex<Vec<u8>>>,
    answered: Arc<Mutex<Vec<u8>>>,
}

impl Tap {
    fn on(server: &Server) -> Tap {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let port = server.port();
        let (sent, answered) = <(Arc<Mutex<Vec<u8>>>, Arc<Mutex<Vec<u8>>>)>::default();
        let (up, down) = (sent.clone(), answered.clone());
        let pass = |mut from: TcpStream, mut to: TcpStream, seen: Arc<Mutex<Vec<u8>>>| {
            std::thread::spawn(move || {
                let mut b = [0; 4096];
                while let Ok(n @ 1..) = from.read(&mut b) {
                    seen.lock().unwrap().extend_from_slice(&b[..n]);
                    if to.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
                let _ = to.shutdown(std::net::Shutdown::Write);
            });
        };
        std::thread::spawn(move || {
            for a in l.incoming().flatten() {
                let Ok(b) = TcpStream::connect(("127.0.0.1", port)) else {
                    continue;
                };
                pass(a.try_clone().unwrap(), b.try_clone().unwrap(), up.clone());
                pass(b, a, down.clone());
            }
        });
        Tap {
            addr,
            sent,
            answered,
        }
    }

    fn saw(&self, what: &str) -> bool {
        [&self.sent, &self.answered].iter().any(|s| {
            let s = s.lock().unwrap();
            s.windows(what.len()).any(|w| w == what.as_bytes())
        })
    }

    /// The last encrypted request, as it went by.
    fn last_request(&self) -> Vec<u8> {
        let s = self.sent.lock().unwrap();
        let start = b"POST /api/sealed";
        let at = s.windows(start.len()).rposition(|w| w == start).unwrap();
        s[at..].to_vec()
    }
}

/// Say `request` to the server as it is, and hear the status it answers.
fn raw(server: &Server, request: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    let mut said = String::new();
    s.read_to_string(&mut said).unwrap();
    let status = said.split(' ').nth(1).unwrap().parse().unwrap();
    (status, said)
}

/// A pairing begun and not gone on with. The session it was given.
fn begin(server: &Server) -> Result<String, u16> {
    // A real half of one: the base point, with its side in front.
    let body = format!(r#"{{"share":"41{}"}}"#, "58".to_string() + &"66".repeat(31));
    let (status, said) = raw(
        server,
        format!(
            "POST /api/pair HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
    if status != 200 {
        return Err(status);
    }
    let id = said.split(r#""session":""#).nth(1).unwrap();
    Ok(id.split('"').next().unwrap().to_string())
}

/// A message sealed with who knows what.
fn garbage(session: &str) -> Vec<u8> {
    let head =
        format!("POST /api/sealed HTTP/1.1\r\nX-Session: {session}\r\nContent-Length: 40\r\n\r\n");
    [head.as_bytes(), &[7; 40]].concat()
}

/// A web page can send requests to a player at home, though it can't read
/// what comes back. Its tries at pairing don't count as this computer's.
#[test]
fn a_web_page_doesnt_use_up_the_tries() {
    let (_player, server, _rx) = quiet("31415926");
    let body = format!(r#"{{"share":"41{}"}}"#, "58".to_string() + &"66".repeat(31));
    for _ in 0..30 {
        let page = format!(
            "POST /api/pair HTTP/1.1\r\nOrigin: https://example.com\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        assert_eq!(raw(&server, page.as_bytes()).0, 403);
    }
    let addr = format!("127.0.0.1:{}", server.port());
    assert_eq!(let_in(&Client::new(&addr, "31415926").unwrap()), Ok(()));
}

/// Neither the code nor anything said with it can be read on the way.
#[test]
fn nothing_crosses_the_network_readable() {
    let (player, server, rx) = quiet("31415926");
    let tap = Tap::on(&server);
    let c = Client::new(&tap.addr, "31415926").unwrap();
    assert_eq!(let_in(&c), Ok(()));
    let q = "a private search".to_string();
    c.send(&Cmd::SetSearch { q }).unwrap();
    let ask = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(ask.cmd, Some(Cmd::SetSearch { q }) if q == "a private search"));

    // It does see what goes by.
    assert!(tap.saw("/api/pair") && tap.saw("/api/sealed") && tap.saw("HTTP/1.1 200"));
    for hush in [
        "31415926",
        &hex::encode("31415926"),
        "X-Code",
        "/api/scope",
        "/api/cmd",
        "set_search",
        "private",
    ] {
        assert!(!tap.saw(hush), "{hush} could be read");
    }
    player.send(Command::Quit);
}

/// What was recorded can't be sent again, or changed, and trying doesn't
/// bother whoever is really there.
#[test]
fn a_recorded_command_does_nothing() {
    let (player, server, rx) = quiet("31415926");
    let tap = Tap::on(&server);
    let c = Client::new(&tap.addr, "31415926").unwrap();
    c.send(&Cmd::Love {}).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());

    let again = tap.last_request();
    assert_eq!(raw(&server, &again).0, 400);
    let mut bent = again.clone();
    *bent.last_mut().unwrap() ^= 1;
    assert_eq!(raw(&server, &bent).0, 400);
    assert!(rx.try_recv().is_err(), "it was done a second time");

    c.send(&Cmd::Love {}).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());
    // Nor after everyone paired anew.
    server.set_code("27182818");
    assert_eq!(raw(&server, &tap.last_request()).0, 410);
    assert!(rx.try_recv().is_err());
    player.send(Command::Quit);
}

/// The way it went before, with the code in the open, is over, even with
/// the right one.
#[test]
fn nothing_is_done_unencrypted() {
    let (player, server, rx) = quiet("31415926");
    for ask in ["GET /api/state", "GET /api/art", "POST /api/cmd"] {
        let body = r#"{"cmd":"love"}"#;
        let (status, said) = raw(
            &server,
            format!(
                "{ask} HTTP/1.1\r\nX-Code: 31415926\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
        assert_eq!(status, 426, "{said}");
        assert!(said.contains("update"), "{said}");
    }
    assert!(rx.try_recv().is_err());
    player.send(Command::Quit);
}

/// Ten guesses a minute, one to a pairing, and leaving a pairing half
/// done to hide a wrong one doesn't help.
#[test]
fn guessing_gets_nowhere() {
    let (player, server, _rx) = quiet("31415926");
    let addr = format!("127.0.0.1:{}", server.port());
    // Pairing with the right code doesn't use them up.
    for _ in 0..15 {
        assert_eq!(let_in(&Client::new(&addr, "31415926").unwrap()), Ok(()));
    }
    let there = Client::new(&addr, "31415926").unwrap();
    assert_eq!(let_in(&there), Ok(()));

    let id = begin(&server).unwrap();
    assert_eq!(raw(&server, &garbage(&id)).0, 401);
    assert_eq!(raw(&server, &garbage(&id)).0, 410, "a second guess");
    for _ in 1..10 {
        begin(&server).unwrap();
    }
    assert_eq!(begin(&server), Err(429));
    let e = let_in(&Client::new(&addr, "31415926").unwrap()).unwrap_err();
    assert!(e.contains("wait a minute"), "{e}");
    // Whoever was in already doesn't notice.
    assert_eq!(let_in(&there), Ok(()));
    player.send(Command::Quit);
}

#[test]
fn another_player_steers_this_one() {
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
    let (app, rx) = app();
    let server = Server::start(0, "den", "424242", control(player.clone(), app), None).unwrap();
    let addr = format!("127.0.0.1:{}", server.port());

    // The wrong code gets nowhere.
    let bad = Client::new(&addr, "000000").unwrap();
    assert_eq!(let_in(&bad).unwrap_err(), "wrong code");

    let c = Client::new(&addr, "424242").unwrap();
    let playing = |title: &str| {
        let s = player.snapshot();
        s.state == PlayState::Playing && s.track.is_some_and(|t| t.display_title() == title)
    };
    wait_for("the first song", || playing("Tone 440"));
    c.send(&Cmd::Toggle {}).unwrap();
    wait_for("pause", || player.snapshot().state == PlayState::Paused);
    c.send(&Cmd::Next {}).unwrap();
    wait_for("the next song", || {
        let s = player.snapshot();
        s.track.is_some_and(|t| t.display_title() == "Tone 550")
    });

    let id = player.queue().play_order()[2];
    c.send(&Cmd::PlayEntry { id }).unwrap();
    wait_for("the picked song", || playing("Tone 660"));

    c.send(&Cmd::Volume { value: 0.25 }).unwrap();
    wait_for("the volume", || {
        (player.snapshot().volume - 0.25).abs() < 1e-6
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
    let (app, _rx) = app();
    let server = Server::start(
        0,
        "den",
        "111111",
        control(player.clone(), app.clone()),
        None,
    )
    .unwrap();
    let port = server.port();
    let addr = format!("127.0.0.1:{port}");
    let c = Client::new(&addr, "111111").unwrap();
    assert_eq!(let_in(&c), Ok(()));

    server.set_code("222222");
    assert_eq!(let_in(&c).unwrap_err(), "wrong code");
    assert_eq!(
        let_in(&Client::new(&addr, "111111").unwrap()).unwrap_err(),
        "wrong code"
    );
    let c = Client::new(&addr, "222222").unwrap();
    assert_eq!(let_in(&c), Ok(()));

    drop(server);
    let again = Server::start(
        port,
        "den",
        "222222",
        control(player.clone(), app.clone()),
        None,
    )
    .expect("the port should be free as soon as the old server is dropped");
    // The same code still works, without asking the person for it again.
    // The connection there was may have to fail first, as it's gone.
    wait_for("the same code to do", || let_in(&c).is_ok());
    drop(again);
    let again = Server::start(port, "den", "333333", control(player, app), None).unwrap();
    wait_for("the old code to be refused", || {
        let_in(&c).is_err_and(|e| e == "wrong code")
    });
    assert_eq!(let_in(&Client::new(&addr, "333333").unwrap()), Ok(()));
    drop(again);
}
