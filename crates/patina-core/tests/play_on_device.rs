//! Playing on another PatinaPlayer that lets others do that: the sound and
//! what it's from go there, and the buttons pressed there come back.

mod far_host;

use std::sync::Arc;
use std::time::{Duration, Instant};

use far_host::*;
use patina_core::audio::output::{Backend, OutputConfig};
use patina_core::cast::{Kind, Target};
use patina_core::control::play_here::Press;
use patina_core::control::{Client, PLAY_ONLY, Receiver, Server};
use patina_core::{Command, PlayState};

fn open_to_others() -> Host {
    Host::with(|c| {
        c.remote.name = "Den".into();
        c.remote.play_here = true;
    })
}

/// Pick `there` on `h`, as after typing its address and code.
fn play_on(h: &Host, there: &str, code: &'static str) {
    let there = there.to_string();
    h.on(move |b| b.play_on_device(&there, code, ""));
}

fn goes_there(h: &Host) {
    wait(h, "the move", |b| {
        b.casting().is_some_and(|t| t.kind == Kind::Patina)
    });
}

fn heard(there: &Host, title: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let on = move |b: &mut patina_core::browse::Browser| {
        b.plays_from()
            .is_some_and(|p| p.song.title == title && p.song.playing && p.at > Duration::ZERO)
    };
    while !there.on(on) {
        assert!(Instant::now() < deadline, "waited too long for {title}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_music_plays_there() {
    let (h, there) = (Host::start(), open_to_others());
    // What it plays itself makes way.
    play_album(&there);
    play_album(&h);
    play_on(&h, &there.addr, CODE);
    goes_there(&h);
    heard(&there, "Bleach Song 1");
    wait(&there, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    assert_eq!(
        there.on(|b| b.guest_name()),
        h.on(|b| { Some(b.config.remote.player_name().to_string()) })
    );
    assert_eq!(h.on(|b| b.casting().unwrap().name), "Den");
    let song = there.on(|b| b.plays_from().unwrap().song);
    assert_eq!(
        (
            song.artist.as_str(),
            song.album.as_str(),
            song.next.as_str()
        ),
        ("Nirvana", "Bleach", "Bleach Song 2")
    );
    assert!(song.length_ms > 19_000, "{song:?}");

    // At its own pace, once it has begun.
    let began = h.on(|b| b.player.snapshot().position);
    let mut at = began;
    while at < began + Duration::from_millis(100) {
        std::thread::sleep(Duration::from_millis(20));
        at = h.on(|b| b.player.snapshot().position);
    }
    std::thread::sleep(Duration::from_millis(800));
    let gone = h.on(|b| b.player.snapshot().position) - at;
    assert!(
        gone > Duration::from_millis(500) && gone < Duration::from_millis(1_400),
        "it isn't played at its own pace: {gone:?}"
    );

    // The buttons there.
    there.on(|b| b.press_for_guest(Press::Next));
    heard(&there, "Bleach Song 2");
    there.on(|b| b.press_for_guest(Press::Toggle));
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    // Paused for longer than it takes to be given up on.
    std::thread::sleep(Duration::from_secs(16));
    assert!(
        there
            .on(|b| b.plays_from())
            .is_some_and(|p| !p.song.playing)
    );
    there.on(|b| b.press_for_guest(Press::Toggle));
    heard(&there, "Bleach Song 2");

    // And back here, playing on. The code is known from now on.
    let den = h.on(|b| b.casting().unwrap());
    h.on(|b| b.cast_to(None));
    wait(&there, "the end", |b| b.guest_name().is_none());
    wait(&h, "it here", |b| b.casting().is_none());
    assert_eq!(state(&h), PlayState::Playing);
    let d = den.clone();
    assert!(!h.on(move |b| b.needs_code(&d)));
    assert!(h.on(|b| b.cast_targets()).contains(&den));
    h.on(move |b| b.cast_to(Some(den)));
    goes_there(&h);
    heard(&there, "Bleach Song 2");
}

/// Playing something on the device itself takes it back.
#[test]
fn its_owner_has_the_last_word() {
    let (h, there) = (Host::start(), open_to_others());
    play_album(&h);
    play_on(&h, &there.addr, CODE);
    goes_there(&h);
    heard(&there, "Bleach Song 1");
    play_album(&there);
    wait(&h, "the end", |b| b.casting().is_none());
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    assert!(there.on(|b| b.guest_name()).is_none());
    assert_eq!(state(&there), PlayState::Playing);
    assert!(h.on(notes).iter().any(|n| n.contains("Not playing on Den")));

    // And so does the button for it.
    h.on(|b| b.player.send(Command::Play));
    play_on(&h, &there.addr, CODE);
    goes_there(&h);
    heard(&there, "Bleach Song 1");
    there.on(|b| b.end_guest());
    wait(&h, "the end", |b| b.casting().is_none());
}

#[test]
fn a_wrong_code_or_a_closed_door_says_so() {
    let (h, there, shut) = (Host::start(), open_to_others(), Host::start());
    let said = |h: &Host, what: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !h.on(notes).iter().any(|n| n.contains(what)) {
            assert!(Instant::now() < deadline, "nobody said {what:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    play_on(&h, &there.addr, "00000000");
    said(&h, "wrong code");
    play_on(&h, &shut.addr, CODE);
    said(&h, "Let others play here");
    assert!(h.on(|b| b.casting()).is_none());
    let t = Target {
        kind: Kind::Patina,
        name: "Den".into(),
        addr: there.addr.clone(),
    };
    assert!(h.on(move |b| b.needs_code(&t)));
}

/// It answers, but nothing can come out of it.
#[test]
fn a_device_without_a_working_sound_card_is_reported() {
    let receiver = Arc::new(Receiver::new(OutputConfig {
        backend: Backend::Alsa,
        device: Some("no-such-card".into()),
        ..Default::default()
    }));
    let server = Server::start(0, "Den", CODE, None, Some(receiver)).unwrap();
    let h = Host::start();
    play_album(&h);
    play_on(&h, &format!("127.0.0.1:{}", server.port()), CODE);
    goes_there(&h);
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.on(|b| b.casting()).is_some() {
        assert!(Instant::now() < deadline, "it never said so");
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = h.on(notes);
    assert!(
        said.iter().any(|n| n.contains("Not playing on")),
        "{said:?}"
    );
}

/// The code that's kept is for the other one, so this one's is asked for.
#[test]
fn two_devices_with_one_name_have_their_own_codes() {
    let h = Host::start();
    let (a, b) = (open_to_others(), open_to_others());
    play_on(&h, &a.addr, CODE);
    goes_there(&h);
    let second = Target {
        kind: Kind::Patina,
        name: "Den".into(),
        addr: format!("127.0.0.1:{}", b.addr.rsplit_once(':').unwrap().1),
    };
    let t = second.clone();
    assert!(!h.on(move |b| b.needs_code(&t)));
    b.on(|b| b.new_remote_code());
    let t = second.clone();
    h.on(move |b| b.cast_to(Some(t)));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let t = second.clone();
        if h.on(move |b| b.needs_code(&t)) {
            break;
        }
        assert!(Instant::now() < deadline, "it never asked");
        std::thread::sleep(Duration::from_millis(20));
    }
    let first = Target {
        addr: a.addr.clone(),
        ..second
    };
    assert!(!h.on(move |b| b.needs_code(&first)));
}

/// A device that's only for playing on: a TV, or a server in a cupboard.
#[test]
fn a_device_that_only_plays() {
    let receiver = Arc::new(Receiver::new(OutputConfig {
        backend: Backend::Null,
        ..Default::default()
    }));
    let server = Server::start(0, "TV", CODE, None, Some(receiver.clone())).unwrap();
    let addr = format!("127.0.0.1:{}", server.port());
    let c = Client::new(&addr, CODE).unwrap();
    assert_eq!(c.sound(0).unwrap_err(), PLAY_ONLY);

    let h = Host::start();
    play_album(&h);
    play_on(&h, &addr, CODE);
    goes_there(&h);
    let deadline = Instant::now() + Duration::from_secs(10);
    let title = || receiver.playing().map(|p| p.song.title);
    while title().as_deref() != Some("Bleach Song 1") {
        assert!(Instant::now() < deadline, "it doesn't say what plays");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Something comes out.
    receiver.scope().set_on(true);
    let mut out = [0f32; 1024];
    while out.iter().all(|s| *s == 0.0) {
        assert!(Instant::now() < deadline, "it's silent");
        std::thread::sleep(Duration::from_millis(20));
        receiver.scope().latest(&mut out);
    }

    // Gone for good, the music waits here.
    drop(server);
    let deadline = Instant::now() + Duration::from_secs(25);
    while h.on(|b| b.casting()).is_some() {
        assert!(Instant::now() < deadline, "it never noticed");
        std::thread::sleep(Duration::from_millis(50));
    }
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
}
