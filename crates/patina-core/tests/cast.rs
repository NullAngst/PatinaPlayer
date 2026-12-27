//! Playing on another device, end to end, with a stand-in snapserver: a
//! TCP listener here that takes what a snapserver's TCP source would.
//!
//! Needs the `ffmpeg` command on PATH to make the fixture.

mod common;

use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command as Proc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use patina_core::audio::output::{Backend, OutputConfig};
use patina_core::cast::{Kind, Target};
use patina_core::{Command, PlayState, Player, PlayerConfig};

/// A 440 Hz tone. At 44.1 kHz on purpose: it goes out resampled to 48 kHz.
fn tone(song: &Path, secs: u32) {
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
        .arg(format!(
            "sine=frequency=440:sample_rate=44100:duration={secs}"
        ))
        .args(["-c:a", "flac"])
        .arg(song)
        .status()
        .expect("ffmpeg must be installed to run this test");
    assert!(st.success());
}

fn player() -> Player {
    Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        fade_ms: 0,
        volume: 1.0,
        ..Default::default()
    })
}

/// There's one session at a time, for the whole process.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The next connection the snapserver gets.
fn next_connection(server: &TcpListener, player: &Player) -> TcpStream {
    server.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let sock = loop {
        match server.accept() {
            Ok((s, _)) => break s,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => panic!("never connected ({e}): {:?}", player.snapshot()),
        }
    };
    sock.set_nonblocking(false).unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    sock
}

/// Frames of sound, not silence, in what comes until it stays quiet for
/// half a second.
fn heard(sock: &mut TcpStream) -> usize {
    let (mut loud, mut quiet) = (0, 0);
    let mut block = [0u8; 3840];
    while loud == 0 || quiet < 24_000 {
        sock.read_exact(&mut block).unwrap();
        for f in block.as_chunks::<4>().0 {
            if i16::from_le_bytes([f[0], f[1]]).unsigned_abs() > 100 {
                loud += 1;
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
    }
    loud
}

/// A snapserver that restarts takes its connections with it. The music
/// waits for it, and goes on where it was.
#[test]
fn a_snapserver_that_restarts_gets_the_rest_of_the_song() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("tone.flac");
    tone(&song, 6);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let player = player();
    let target = Target::snapcast(&addr.to_string()).unwrap();
    player.send(Command::SetCast(Some(target.clone())));
    player.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    let mut first = next_connection(&server, &player);
    let mut second_of_it = vec![0u8; 48_000 * 4];
    first.read_exact(&mut second_of_it).unwrap();
    drop(first);
    drop(server);
    std::thread::sleep(Duration::from_secs(2));

    let server = TcpListener::bind(addr).unwrap();
    let mut again = next_connection(&server, &player);
    assert_eq!(player.snapshot().cast, Some(target));
    let rest = heard(&mut again) as f64 / 48_000.0;
    // A tone is under the limit near its zero crossings: a few percent.
    assert!((4.2..5.2).contains(&rest), "{rest} seconds of the last 5");
    player.send(Command::Quit);
}

/// One that doesn't come back leaves the song here, paused where it was.
#[test]
fn a_snapserver_thats_gone_doesnt_lose_the_place() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("tone.flac");
    tone(&song, 60);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let player = player();
    let target = Target::snapcast(&server.local_addr().unwrap().to_string()).unwrap();
    player.send(Command::SetCast(Some(target)));
    player.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    let mut sock = next_connection(&server, &player);
    let mut first = vec![0u8; 48_000 * 4 * 2];
    sock.read_exact(&mut first).unwrap();
    drop((sock, server));
    let deadline = Instant::now() + Duration::from_secs(25);
    while player.snapshot().cast.is_some() {
        assert!(Instant::now() < deadline, "it never gave up");
        std::thread::sleep(Duration::from_millis(20));
    }
    let s = player.snapshot();
    assert_eq!(s.state, PlayState::Paused);
    let at = s.position.as_secs_f64();
    assert!((1.5..5.0).contains(&at), "at {at}");
    assert!(s.last_error.is_some());
    player.send(Command::Quit);
}

/// A DLNA renderer that does as it's told, but for fetching the stream.
/// What it was told, and what it says it has on.
#[derive(Default)]
struct Renderer {
    told: Mutex<Vec<String>>,
    on: Mutex<String>,
}

impl Renderer {
    fn start() -> (Arc<Renderer>, Target) {
        let r = Arc::new(Renderer::default());
        let me = r.clone();
        let base = common::serve(Arc::new(move |q| me.answer(q)));
        let target = Target {
            kind: Kind::Dlna,
            name: "Kitchen".into(),
            addr: format!("{base}/description.xml"),
        };
        (r, target)
    }

    fn answer(&self, q: &common::Request) -> common::Response {
        let xml = |s: String| common::Response::bytes("text/xml", s.into_bytes());
        let Some((_, action)) = q.headers.get("soapaction").and_then(|a| a.split_once('#')) else {
            return xml(
                "<root><device><deviceType>urn:x:device:MediaRenderer:1</deviceType>\
                 <friendlyName>Kitchen</friendlyName><serviceList><service>\
                 <serviceType>urn:x:service:AVTransport:1</serviceType>\
                 <controlURL>/avt</controlURL></service></serviceList></device></root>"
                    .into(),
            );
        };
        let action = action.trim_matches('"').to_string();
        let body = String::from_utf8_lossy(&q.body).into_owned();
        if action == "SetAVTransportURI" {
            let uri = body.split("<CurrentURI>").nth(1).unwrap();
            *self.on.lock().unwrap() = uri.split('<').next().unwrap().into();
        }
        self.told.lock().unwrap().push(action);
        let on = self.on.lock().unwrap();
        xml(format!("<r><CurrentURI>{on}</CurrentURI></r>"))
    }

    fn told(&self, what: &str) -> usize {
        let told = self.told.lock().unwrap();
        told.iter().filter(|t| *t == what).count()
    }

    fn wait_for(&self, what: &str, times: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.told(what) < times {
            assert!(Instant::now() < deadline, "no {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Somebody else may have put music of their own on it since.
#[test]
fn a_renderer_that_plays_something_else_isnt_stopped() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("tone.flac");
    tone(&song, 30);
    for taken in [false, true] {
        let (r, target) = Renderer::start();
        let player = player();
        player.send(Command::SetCast(Some(target)));
        player.send(Command::SetQueue {
            paths: vec![song.clone()],
            start: 0,
        });
        r.wait_for("Play", 1);
        let before = r.told("Stop");
        if taken {
            *r.on.lock().unwrap() = "http://10.0.0.2/theirs.mp3".into();
        }
        player.send(Command::SetCast(None));
        r.wait_for("GetMediaInfo", 1);
        if taken {
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(r.told("Stop"), before);
        } else {
            r.wait_for("Stop", before + 1);
        }
        player.send(Command::Quit);
    }
}

#[test]
fn a_song_plays_on_a_snapserver_at_48k_and_comes_back_after() {
    let _one = one_at_a_time();
    let dir = std::env::temp_dir().join(format!("patina-cast-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let song = dir.join("tone.flac");
    tone(&song, 2);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let player = player();
    let target = Target::snapcast(&format!("127.0.0.1:{port}")).unwrap();
    player.send(Command::SetCast(Some(target.clone())));
    player.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });

    let mut sock = next_connection(&server, &player);
    // A second and a half of it, at 4 bytes a frame.
    let want = 48_000 * 4 * 3 / 2;
    let mut got = vec![0u8; want];
    let started = Instant::now();
    sock.read_exact(&mut got).unwrap();
    // In real time, not as fast as it decodes.
    assert!(started.elapsed() > Duration::from_millis(1200));

    let snap = player.snapshot();
    assert_eq!(snap.cast.as_ref(), Some(&target));
    assert!(
        snap.output
            .as_deref()
            .is_some_and(|o| o.contains("Snapcast")),
        "{:?}",
        snap.output
    );

    // A 440 Hz tone at 48 kHz crosses zero about 880 times a second; at
    // 44.1 kHz read as 48 kHz it would be about 958.
    let left: Vec<i16> = got
        .as_chunks::<4>()
        .0
        .iter()
        .map(|f| i16::from_le_bytes([f[0], f[1]]))
        .collect();
    let loud = left.iter().filter(|s| s.unsigned_abs() > 1000).count();
    assert!(loud > left.len() / 4, "mostly silence");
    let start = left.iter().position(|s| s.unsigned_abs() > 1000).unwrap();
    let second = &left[start..start + 48_000.min(left.len() - start)];
    let crossings = second
        .windows(2)
        .filter(|w| (w[0] < 0) != (w[1] < 0))
        .count() as f64
        * 48_000.0
        / second.len() as f64;
    assert!(
        (crossings - 880.0).abs() < 20.0,
        "{crossings} crossings a second"
    );

    // Back here: the snapserver's connection closes.
    player.send(Command::SetCast(None));
    let mut rest = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf = [0u8; 65536];
    loop {
        match sock.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => rest.extend_from_slice(&buf[..n]),
            Err(e) => panic!("the connection stayed open: {e}"),
        }
        assert!(Instant::now() < deadline, "the connection stayed open");
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while player.snapshot().cast.is_some() {
        assert!(Instant::now() < deadline, "still casting");
        std::thread::sleep(Duration::from_millis(20));
    }
    player.send(Command::Quit);
    let _ = std::fs::remove_dir_all(dir);
}
