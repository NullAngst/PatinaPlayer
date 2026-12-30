//! Output On: one player's music in several rooms, each a whole app of its
//! own at the other end of a real connection.

mod bad_net;
mod far_host;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bad_net::Net;
use far_host::*;
use patina_core::browse::output_on::{OutputOnState, RoomRow};
use patina_core::browse::{Browser, Change, MOST_ROOMS};
use patina_core::cast::{Kind, Target};
use patina_core::config::Config;
use patina_core::control::play_here::Press;
use patina_core::output_on::RoomState;
use patina_core::{Command, PlayState};

/// Each of these runs two or three whole apps that keep time, so one test
/// at a time: with all of them at once, a small machine has none left.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn room(name: &'static str) -> Host {
    Host::with(move |c| {
        c.remote.name = name.into();
        c.remote.play_here = true;
    })
}

/// Check `there` on `h`, as after typing its address and code.
fn check(h: &Host, there: &Host) {
    let addr = there.addr.clone();
    h.on(move |b| b.check_room_with_code(&addr, CODE, ""));
}

fn row(s: &OutputOnState, addr: &str) -> RoomRow {
    let row = s.rooms.iter().find(|r| r.addr() == Some(addr));
    row.unwrap_or_else(|| panic!("no {addr} in {s:?}")).clone()
}

/// Wait for something about the rooms.
fn rooms(h: &Host, what: &str, f: impl Fn(&OutputOnState) -> bool) -> OutputOnState {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let s = h.on(|b| b.output_on());
        if f(&s) {
            return s;
        }
        assert!(
            Instant::now() < deadline,
            "waited too long for {what}: {s:?}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn synced(s: &OutputOnState) -> bool {
    let mut on = s.rooms.iter().filter(|r| r.checked).peekable();
    on.peek().is_some() && on.all(|r| matches!(r.state, RoomState::InSync(_)))
}

/// What a room hears: the title, whether it plays, and where it is.
fn hears(there: &Host) -> Option<(String, bool, Duration)> {
    there.on(|b| b.plays_from().map(|p| (p.song.title, p.song.playing, p.at)))
}

fn on_the_way(b: &Browser) -> bool {
    b.casting().is_some()
}

#[test]
fn the_music_plays_in_all_of_them() {
    let _one = alone();
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    play_album(&h);
    check(&h, &den);
    check(&h, &attic);
    h.on(|b| assert!(!b.is_output_on(), "checking only picks them"));
    h.on(|b| b.set_output_on(true));
    let s = rooms(&h, "all three", |s| synced(s) && s.checked() == 3);
    assert_eq!(s.count(), "3 of 5");
    assert_eq!(row(&s, &den.addr).name, "Den", "by the name it has");
    for r in s.rooms.iter().filter(|r| r.checked) {
        let RoomState::InSync(us) = r.state else {
            panic!("{r:?}")
        };
        assert!(us.abs() < 5_000, "{r:?}");
    }
    let here = h.on(|b| b.player.snapshot());
    for there in [&den, &attic] {
        let (title, playing, at) = hears(there).unwrap();
        assert!(playing && title == "Bleach Song 1");
        assert!(
            at.abs_diff(here.position) < Duration::from_millis(900),
            "{at:?} {here:?}"
        );
    }
    assert_eq!(here.cast.unwrap().name, "3 devices");

    // One room fewer, and the others don't notice.
    let before = h.on(|b| b.player.snapshot().position);
    let addr = den.addr.clone();
    h.on(move |b| {
        let t = row(&b.output_on(), &addr).to;
        b.check_room(t, false);
    });
    wait(&den, "the end of it", |b| b.guest_name().is_none());
    let s = h.on(|b| (b.output_on(), b.player.snapshot()));
    assert!(s.0.on && s.0.checked() == 2);
    assert!(s.1.state == PlayState::Playing && s.1.position >= before);

    h.on(|b| b.set_output_on(false));
    wait(&attic, "the end of it", |b| b.guest_name().is_none());
    wait(&h, "the sound here", |b| !on_the_way(b));
    let s = h.on(|b| b.output_on());
    assert!(!s.on && s.checked() == 2, "they're still checked: {s:?}");
}

#[test]
fn a_button_in_any_room_goes_for_all() {
    let _one = alone();
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    play_album(&h);
    check(&h, &den);
    check(&h, &attic);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "all three", synced);
    den.on(|b| b.press_for_guest(Press::Pause));
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    let at = h.on(|b| b.player.snapshot().position);
    for there in [&den, &attic] {
        wait(there, "the pause there", |b| {
            b.plays_from().is_some_and(|p| !p.song.playing)
        });
    }
    std::thread::sleep(Duration::from_millis(600));
    let later = h.on(|b| b.player.snapshot().position);
    assert!(
        later.abs_diff(at) < Duration::from_millis(400),
        "{at:?} {later:?}"
    );
    attic.on(|b| b.press_for_guest(Press::Play));
    wait(&h, "going on", |b| {
        b.player.snapshot().state == PlayState::Playing
    });
    let on = h.on(|b| b.player.snapshot().position);
    assert!(
        on.abs_diff(later) < Duration::from_millis(500),
        "from where it was: {later:?} {on:?}"
    );
    // A skip, too.
    attic.on(|b| b.press_for_guest(Press::Next));
    wait(&den, "the next song", |b| {
        b.plays_from()
            .is_some_and(|p| p.song.title == "Bleach Song 2")
    });
    rooms(&h, "all three again", synced);
}

#[test]
fn whoever_joins_late_finds_its_place() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "this one", synced);
    check(&h, &den);
    rooms(&h, "both", |s| synced(s) && s.checked() == 2);
}

#[test]
fn there_are_only_so_many_at_once() {
    let _one = alone();
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    h.on(|b| b.change_setting(&MOST_ROOMS, Change::Step(-3)));
    assert_eq!(h.on(|b| b.output_on().max), 2);
    check(&h, &den);
    check(&h, &attic);
    let s = h.on(|b| b.output_on());
    assert!(s.is_full() && s.checked() == 2);
    assert!(!row(&s, &attic.addr).checked);
    assert!(h.on(notes).iter().any(|n| n.starts_with("2 of 2")));
    h.on(|b| b.change_setting(&MOST_ROOMS, Change::Step(-9)));
    assert_eq!(h.on(|b| b.output_on().max), 2, "no fewer");
    h.on(|b| b.change_setting(&MOST_ROOMS, Change::Step(99)));
    let max = Config::load_from(&h.config).unwrap().output_on.max_devices;
    assert_eq!(max, 10, "and no more");
}

/// In both lists, with all that was known of it, until it's put back.
#[test]
fn a_forgotten_device_is_gone_everywhere() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    check(&h, &den);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "both", |s| synced(s) && s.checked() == 2);
    let addr = den.addr.clone();
    let to = move |b: &mut Browser| row(&b.output_on(), &addr).to;
    let t = to.clone();
    h.on(move |b| {
        let t = t(b);
        b.tune_room(t, 40, -120)
    });
    let addr = den.addr.clone();
    h.on(move |b| b.forget_play_device(&addr));
    wait(&den, "the end of it", |b| b.guest_name().is_none());
    let text = std::fs::read_to_string(&h.config).unwrap();
    assert!(!text.contains(CODE) && !text.contains(&den.addr), "{text}");
    assert!(h.on(|b| b.known_addrs().is_empty() && b.cast_targets().is_empty()));
    assert!(h.on(|b| b.output_on().on), "the rest plays on");
    h.on(|b| b.undo());
    let r = row(&h.on(|b| b.output_on()), &den.addr);
    assert_eq!((r.volume, r.delay_ms, r.checked), (40, -120, false));
    assert!(!r.needs_code);
}

#[test]
fn a_wrong_code_costs_only_the_code() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    check(&h, &den);
    let addr = den.addr.clone();
    h.on(move |b| {
        let t = row(&b.output_on(), &addr).to;
        b.tune_room(t, 70, 33);
    });
    den.on(|b| {
        b.new_remote_code();
    });
    h.on(|b| b.set_output_on(true));
    let addr = den.addr.clone();
    let s = rooms(&h, "the refusal", move |s| row(s, &addr).needs_code);
    let r = row(&s, &den.addr);
    assert_eq!((r.volume, r.delay_ms, r.checked), (70, 33, false));
    assert!(s.on, "this one plays");
    assert!(h.on(notes).iter().any(|n| n.contains("wrong code")));
}

/// Play on has had one before.
#[test]
fn play_on_and_output_on_take_turns() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    let addr = den.addr.clone();
    h.on(move |b| b.play_on_device(&addr, CODE, ""));
    wait(&h, "the move", on_the_way);
    let r = row(&h.on(|b| b.output_on()), &den.addr);
    assert!(r.known && !r.checked && !r.needs_code, "{r:?}");
    let t = r.to.clone();
    h.on(move |b| b.check_room(t, true));
    h.on(|b| b.set_output_on(true));
    rooms(&h, "both", |s| synced(s) && s.checked() == 2);
    let t = r.to.unwrap();
    h.on(move |b| b.cast_to(Some(t)));
    wait(&h, "the one device", |b| {
        b.casting().is_some_and(|t| t.name == "Den") && !b.is_output_on()
    });
    wait(&den, "the music", |b| {
        b.plays_from().is_some_and(|p| p.song.playing)
    });
    h.on(|b| {
        let s = b.output_on();
        assert_eq!(s.checked(), 2, "what was checked stays: {s:?}");
    });
}

#[test]
fn one_that_goes_away_costs_only_itself() {
    let _one = alone();
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    play_album(&h);
    check(&h, &den);
    check(&h, &attic);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "all three", synced);
    // Ended over there: it's out.
    den.on(|b| b.end_guest());
    let addr = den.addr.clone();
    let s = rooms(&h, "it to be out", move |s| !row(s, &addr).checked);
    assert!(s.on);
    rooms(&h, "the other two", |s| synced(s) && s.checked() == 2);
}

/// Wi-Fi that drops out in one room is no matter to the others.
#[test]
fn one_out_of_reach_says_so_and_is_back_in_step() {
    let _one = alone();
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    let net = Arc::<Net>::default();
    let far = net.to(&den.addr);
    play_album(&h);
    check(&h, &attic);
    let to = far.clone();
    h.on(move |b| b.check_room_with_code(&to, CODE, ""));
    h.on(|b| b.set_output_on(true));
    rooms(&h, "all three", |s| synced(s) && s.checked() == 3);
    net.stall(Duration::from_secs(6));
    let s = rooms(&h, "it to be missed", |s| {
        row(s, &far).state == RoomState::Connecting
    });
    let state = row(&s, &attic.addr).state;
    assert!(matches!(state, RoomState::InSync(_)), "{state:?}");
    rooms(&h, "all three again", |s| synced(s) && s.checked() == 3);
}

#[test]
fn clicks_make_the_music_wait() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    check(&h, &den);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "both", synced);
    let at = h.on(|b| {
        b.set_test_clicks(true);
        b.player.snapshot().position
    });
    std::thread::sleep(Duration::from_secs(2));
    let s = rooms(&h, "clicks in step", synced);
    assert!(s.clicks);
    h.on(|b| b.set_test_clicks(false));
    wait(&h, "the music", |b| {
        b.player.snapshot().state == PlayState::Playing
    });
    std::thread::sleep(Duration::from_millis(300));
    let now = h.on(|b| b.player.snapshot().position);
    // A block of sound sooner or later is no matter.
    assert!(
        now + Duration::from_millis(100) >= at && now < at + Duration::from_secs(2),
        "{at:?} {now:?}"
    );
    rooms(&h, "both again", synced);
}

/// From a phone that controls the player.
#[test]
fn a_controller_picks_the_rooms() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    let mut me = h.control();
    until(&mut me, "the rooms", |b| b.output_on().can);
    me.check_room_with_code(&den.addr, CODE, "");
    me.set_output_on(true);
    until(&mut me, "both", |b| {
        synced(&b.output_on()) && b.output_on().checked() == 2
    });
    assert!(h.on(|b| b.is_output_on()) && !me.is_room_here());
    me.set_output_on(false);
    until(&mut me, "the end", |b| !b.is_output_on());
}

/// A Google TV is there as itself and as a Chromecast.
#[test]
fn the_same_box_isnt_checked_twice() {
    let _one = alone();
    let h = Host::start();
    let t = |kind, addr: &str| Target {
        kind,
        name: "TV".into(),
        addr: addr.into(),
    };
    let (cast, app) = (t(Kind::Chromecast, "10.9.9.9:8009"), "10.9.9.9:7373");
    let c = cast.clone();
    h.on(move |b| b.check_room(Some(c), true));
    assert!(row(&h.on(|b| b.output_on()), &cast.addr).checked);
    h.on(move |b| b.check_room_with_code(app, CODE, "TV"));
    let s = h.on(|b| b.output_on());
    assert!(!row(&s, &cast.addr).checked && row(&s, app).checked);
}

/// Stopped, and played again: nothing stays behind.
#[test]
fn after_a_stop_it_plays_again() {
    let _one = alone();
    let (h, den) = (Host::start(), room("Den"));
    play_album(&h);
    check(&h, &den);
    h.on(|b| b.set_output_on(true));
    rooms(&h, "both", synced);
    h.on(|b| b.player.send(Command::Stop));
    wait(&h, "the stop", |b| {
        b.player.snapshot().state == PlayState::Stopped
    });
    std::thread::sleep(Duration::from_millis(500));
    h.on(|b| b.player.send(Command::Play));
    wait(&den, "the music", |b| {
        b.plays_from()
            .is_some_and(|p| p.song.playing && p.at > Duration::ZERO)
    });
    rooms(&h, "both again", synced);
    h.on(|b| {
        let s = b.output_on();
        assert_eq!(s.checked(), 2, "what was checked stays: {s:?}");
    });
}

/// Two rooms on one real sound system, whose sound is recorded: the test
/// clicks of one, set to be 50 ms late, come 50 ms after the other's. Needs
/// a PipeWire with one sink and nothing else playing (see ci.yml).
#[test]
#[ignore = "needs a PipeWire of its own"]
fn pipewire_rooms_are_where_they_say() {
    let _one = alone();
    use patina_core::browse::Key;
    const RATE: usize = 48_000;
    let (h, den, attic) = (Host::start(), room("Den"), room("Attic"));
    for there in [&den, &attic] {
        there.on(|b| b.change_setting(&Key::Backend, Change::Choose(1)));
    }
    std::thread::sleep(Duration::from_millis(500));
    h.on(|b| b.check_room(None, false));
    check(&h, &den);
    check(&h, &attic);
    let addr = attic.addr.clone();
    h.on(move |b| {
        let t = row(&b.output_on(), &addr).to;
        b.tune_room(t, 100, 50);
        b.set_test_clicks(true);
    });
    rooms(&h, "both", |s| synced(s) && s.checked() == 2);
    std::thread::sleep(Duration::from_secs(12));
    let file = h.root.join("heard.wav");
    let mut rec = std::process::Command::new("pw-record")
        .args(["-P", "{ stream.capture.sink=true }", "--rate", "48000"])
        .args(["--channels", "1", "--format", "s16"])
        .arg(&file)
        .spawn()
        .expect("pw-record is installed");
    std::thread::sleep(Duration::from_secs(12));
    let _ = std::process::Command::new("kill")
        .args(["-INT", &rec.id().to_string()])
        .status();
    let _ = rec.wait();
    let wav = std::fs::read(&file).unwrap();
    let pcm = wav[44..].as_chunks::<2>().0.iter();
    let pcm: Vec<i32> = pcm.map(|s| i16::from_le_bytes(*s).into()).collect();
    // Where each click begins.
    let mut at: Vec<usize> = Vec::new();
    for (i, s) in pcm.iter().enumerate() {
        if s.abs() > 2000 && at.last().is_none_or(|l| i - l > RATE / 50) {
            at.push(i);
        }
    }
    let gaps: Vec<f64> = at
        .windows(2)
        .map(|w| (w[1] - w[0]) as f64 * 1000.0 / RATE as f64)
        .filter(|ms| *ms < 500.0)
        .collect();
    println!("from one room to the other, in ms: {gaps:.2?}");
    assert!(gaps.len() >= 8, "{at:?}");
    let worst = gaps.iter().map(|g| (g - 50.0).abs()).fold(0.0, f64::max);
    assert!(worst < 1.0, "off by {worst} ms: {gaps:?}");
}
