//! Remote control and the sound: the controlled player playing on its
//! controller, and the controller's own music meanwhile.

mod far_host;

use std::time::{Duration, Instant};

use far_host::*;
use patina_core::browse::{Browser, Change, Item, Key, Section};
use patina_core::control::link::connect;
use patina_core::control::{Client, Cmd};
use patina_core::{Command, PlayState};

/// Every frame gets across, once and in order, and is what was played.
#[test]
fn the_sound_comes_across_whole() {
    let h = Host::start();
    let c = Client::new(&h.addr, CODE).unwrap();
    let me = c.me();
    let cast = |t| c.send(&Cmd::CastTo { t }).unwrap();
    assert_eq!(c.stream(0, 100), Ok(None), "it plays there");
    cast(Some(me.clone()));
    wait(&h, "the move", |b| b.casting().is_some());
    start_album(&h);

    let (mut pcm, mut from) = (Vec::new(), 0);
    while pcm.len() < 48_000 * 2 {
        let p = c.stream(from, 9_600).unwrap().expect("it plays here");
        assert!(p.start == from || pcm.is_empty(), "nothing's missing");
        from = p.end();
        let samples = p.pcm.as_chunks().0.iter();
        pcm.extend(samples.map(|&b| i16::from_le_bytes(b)));
    }
    // A 440 Hz tone. With each sample and the one before it, the next one
    // of a sine can only be one thing.
    let left: Vec<f64> = pcm.iter().step_by(2).map(|&s| f64::from(s)).collect();
    let turn = 2.0 * (std::f64::consts::TAU * 440.0 / 48_000.0).cos();
    let off = |w: &[f64]| (w[2] - (turn * w[1] - w[0])).abs();
    let after_the_start = left[4_800..].windows(3);
    let worst = after_the_start.map(off).fold(0.0, f64::max);
    assert!(worst < 8.0, "off by {worst}");
    assert!(left.iter().any(|&s| s > 1_000.0), "it's silent");

    // Paused, there's nothing to wait for but the next thing to play.
    c.send(&Cmd::Pause {}).unwrap();
    let mut last = c.stream(from, 9_600).unwrap().unwrap();
    while !last.pcm.is_empty() {
        last = c.stream(last.end(), 9_600).unwrap().unwrap();
    }
    c.send(&Cmd::Play {}).unwrap();
    let on = c.stream(last.end(), 9_600).unwrap().unwrap();
    assert!(on.rested && on.start == last.end() && !on.pcm.is_empty());

    // Someone else doesn't get it, and neither does this one after.
    let other = Client::new(&h.addr, CODE).unwrap();
    assert_eq!(other.stream(0, 100), Ok(None));
    cast(None);
    wait(&h, "the way back", |b| b.casting().is_none());
    assert_eq!(c.stream(on.end(), 100), Ok(None));

    // It's not a device to play on for a player that isn't there.
    c.bye();
    assert!(c.stream(0, 100).is_err(), "it's done");
    h.on(move |b| b.cast_to(Some(me)));
    assert!(h.on(|b| b.casting().is_none()));
    assert!(h.on(notes).iter().any(|n| n.contains("isn't controlling")));
}

/// The choice is there while there's a controller, on both ends, and the
/// sound comes back when it leaves.
#[test]
fn it_plays_on_the_controller_while_thats_there() {
    let (h, me) = (Host::start(), Host::start());
    assert!(h.on(|b| controllers(b)).is_empty());
    play_album(&h);
    let go = || {
        let there = connect(&h.addr, CODE, "tester").unwrap();
        let mut far = me.on(|b| b.go_over(there));
        until(&mut far, "the choice", |b| !controllers(b).is_empty());
        far
    };
    let mut far = go();
    let (here, there) = (controllers(&far), h.on(|b| controllers(b)));
    assert!(here.len() == 1 && here[0].starts_with("This device"));
    assert!(there.len() == 1 && there[0].ends_with("Remote control"));

    let target = far.cast_targets().remove(0);
    far.cast_to(Some(target.clone()));
    until(&mut far, "the sound", |b| b.plays_here());
    assert_eq!(far.casting(), Some(target));
    let before = h.on(|b| b.player.snapshot().volume);
    // It takes a moment to begin.
    far.player.scope().set_on(true);
    until(&mut far, "the first of it", |b| {
        b.player.scope().clock().rate > 0
    });
    let at = h.on(|b| b.player.snapshot().position);
    std::thread::sleep(Duration::from_millis(600));
    let gone = h.on(|b| b.player.snapshot().position) - at;
    assert!(
        gone > Duration::from_millis(300) && gone < Duration::from_millis(1_200),
        "it isn't played at its own pace: {gone:?}"
    );
    // This device's volume turns it down here, and not there.
    let loudest = |b: &mut Browser| {
        let mut out = [0f32; 1024];
        b.player.scope().latest(&mut out);
        out.iter().fold(0f32, |m, s| m.max(s.abs()))
    };
    until(&mut far, "something to hear", |b| loudest(b) > 0.01);
    far.set_volume_here(0.0);
    until(&mut far, "silence", |b| loudest(b) == 0.0);
    far.set_volume_here(1.0);
    until(&mut far, "it again", |b| loudest(b) > 0.01);
    assert_eq!(h.on(|b| b.player.snapshot().volume), before);
    // What it had playing goes on, back there.
    drop(far);
    wait(&h, "the way back", |b| b.casting().is_none());
    assert_eq!(state(&h), PlayState::Playing);
    assert!(h.on(|b| controllers(b)).is_empty());

    // What was only ever heard here doesn't start playing there.
    me.on(|b| b.come_back());
    h.on(|b| b.player.send(Command::Pause));
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    let mut far = go();
    let target = far.cast_targets().remove(0);
    far.cast_to(Some(target));
    far.player.send(Command::Play);
    until(&mut far, "the sound", |b| {
        b.plays_here() && h.on(|b| b.player.snapshot().state) == PlayState::Playing
    });
    drop(far);
    wait(&h, "the way back", |b| b.casting().is_none());
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
}

/// Set to, it plays on whoever starts controlling it. What that one was
/// playing itself waits.
#[test]
fn it_can_play_on_the_controller_from_the_start() {
    let (h, me) = (Host::start(), Host::start());
    play_album(&h);
    play_album(&me);
    let there = connect(&h.addr, CODE, "tester").unwrap();
    let mut far = me.on(|b| b.go_over(there));
    until(&mut far, "the choice", |b| !controllers(b).is_empty());
    assert!(far.casting().is_none(), "off unless it's turned on");
    open(&mut far, Section::Settings);
    far.change_setting(&Key::RemoteStream, Change::Step(1));
    assert!(h.on(|b| b.config.remote.stream_to_controller));
    let file = std::fs::read_to_string(&h.config).unwrap();
    assert!(file.contains("stream_to_controller = true"), "{file}");
    far.set_settings_groups(true);
    until(&mut far, "the row", |b| {
        let mut rows = b.level().into_iter().flat_map(|l| &l.items);
        rows.any(|i| matches!(i, Item::Setting(s) if s.key == Key::RemoteStream))
    });
    drop(far);
    me.on(|b| b.come_back());
    wait(&me, "its own to go on", |b| {
        b.player.snapshot().state == PlayState::Playing
    });

    // The front end polls both, from the one that stays behind.
    let there = connect(&h.addr, CODE, "tester").unwrap();
    let far = me.on(|b| {
        let mut far = b.go_over(there);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !far.plays_here() || b.player.snapshot().state != PlayState::Paused {
            assert!(Instant::now() < deadline, "its own should wait");
            assert_eq!(b.poll_behind(&mut far), None);
            far.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        far
    });
    assert_eq!(state(&h), PlayState::Playing);
    drop(far);
    me.on(|b| b.come_back());
    wait(&me, "its own to go on", |b| {
        b.player.snapshot().state == PlayState::Playing
    });
}

/// Set to, this device's own music waits while another player's app is in
/// its place, and goes on after. What was paused stays that way.
#[test]
fn its_own_music_can_wait() {
    let (h, me) = (Host::start(), Host::start());
    play_album(&me);
    // A while of controlling the other one. What its own does meanwhile.
    let control = || {
        let there = connect(&h.addr, CODE, "tester").unwrap();
        let mut far = me.on(|b| b.go_over(there));
        me.on(move |b| {
            for _ in 0..30 {
                assert_eq!(b.poll_behind(&mut far), None);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let own = state(&me);
        me.on(|b| b.come_back());
        std::thread::sleep(Duration::from_millis(200));
        (own, state(&me))
    };
    use PlayState::{Paused, Playing};
    assert_eq!(control(), (Playing, Playing), "unless it's turned on");

    me.on(|b| {
        b.switch(Section::Settings);
        b.set_settings_groups(true);
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        let mut after =
            rows.skip_while(|i| !matches!(i, Item::Setting(s) if s.key == Key::RemotePause));
        assert!(after.next().is_some());
        let next = after.next();
        assert!(!matches!(next, Some(Item::Setting(_))), "it's the last one");
        b.change_setting(&Key::RemotePause, Change::Toggle);
    });
    let file = std::fs::read_to_string(&me.config).unwrap();
    assert!(file.contains("pause_when_controlling = true"), "{file}");
    assert_eq!(control(), (Paused, Playing));
    me.on(|b| b.player.send(Command::Pause));
    wait(&me, "the pause", |b| b.player.snapshot().state == Paused);
    assert_eq!(control(), (Paused, Paused));
}
