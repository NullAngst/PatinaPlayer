//! A phone's own media volume as the player's: the slider, the volume
//! buttons and a player controlling it from elsewhere are one volume.

mod far_host;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use far_host::*;
use patina_core::audio::output::null::NullOutput;
use patina_core::cast::Target;
use patina_core::level::{LevelConfig, LevelMode};
use patina_core::player::{DeviceVolume, Hooks, OutputFactory, Snapshot};
use patina_core::{Command, Player, PlayerConfig};

/// A phone's media volume, in its 15 steps.
#[derive(Debug, Clone)]
struct Phone(Arc<Mutex<f64>>);

impl Phone {
    fn at(volume: f64) -> Self {
        let p = Phone(Arc::default());
        p.set(volume);
        p
    }
}

impl DeviceVolume for Phone {
    fn get(&self) -> Option<f64> {
        Some(*self.0.lock().unwrap())
    }

    fn set(&self, volume: f64) {
        *self.0.lock().unwrap() = (volume * 15.0).round() / 15.0;
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn player_until(p: &Player, what: &str, f: impl Fn(&Snapshot) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !f(&p.snapshot()) {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_controller_moves_the_phones_volume_and_sees_it_move() {
    let phone = Phone::at(0.8);
    let h = Host::on_a_phone(Arc::new(phone.clone()));
    let mut c = h.control();
    until(&mut c, "the phone's volume", |b| {
        close(b.player.snapshot().volume, 0.8)
    });

    c.player.send(Command::SetVolume(0.4));
    until(&mut c, "the phone to turn down", |_| {
        close(phone.get().unwrap(), 0.4)
    });
    // On the phone's own slider too.
    wait(&h, "the slider there", |b| {
        close(b.player.snapshot().volume, 0.4)
    });

    // The phone's volume buttons.
    phone.set(0.6);
    until(&mut c, "the slider to follow the buttons", |b| {
        close(b.player.snapshot().volume, 0.6)
    });
}

#[test]
fn starting_leaves_the_phones_volume_and_the_sound_alone() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("a.flac");
    make(&song, 1, &[]);
    let phone = Phone::at(0.6);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let to = heard.clone();
    let output: OutputFactory =
        Box::new(move |_, r| Ok(Box::new(NullOutput::start(r, Some(to.clone())))));
    let p = Player::spawn_with(
        PlayerConfig {
            // What Starting volume says, which is for the desktop.
            volume: 0.5,
            fade_ms: 0,
            leveling: LevelConfig {
                mode: LevelMode::Off,
                ..Default::default()
            },
            ..Default::default()
        },
        Hooks {
            output: Some(output),
            device_volume: Some(Arc::new(phone.clone())),
            ..Default::default()
        },
    );
    p.send(Command::SetVolume(0.4));
    p.send(Command::SetQueue {
        paths: vec![song.clone()],
        start: 0,
    });
    player_until(&p, "it to play", |_| heard.lock().unwrap().len() > 40_000);
    assert!(close(phone.get().unwrap(), 0.4));
    // The phone turns it down, so it leaves here as loud as it is: ffmpeg's
    // tone is an eighth of full scale.
    let loudest = heard
        .lock()
        .unwrap()
        .iter()
        .fold(0f64, |a: f64, s: &f64| a.max(s.abs()));
    assert!((loudest - 0.125).abs() < 0.002, "{loudest}");
    p.send(Command::Quit);
}

#[test]
fn another_device_it_plays_on_has_a_volume_of_its_own() {
    let phone = Phone::at(0.6);
    let p = Player::spawn_with(
        PlayerConfig::default(),
        Hooks {
            device_volume: Some(Arc::new(phone.clone())),
            ..Default::default()
        },
    );
    player_until(&p, "the phone's", |s| s.device_volume);
    assert!(close(p.snapshot().volume, 0.6));

    // Nothing plays, so nothing is connected to.
    p.send(Command::SetCast(Target::snapcast("127.0.0.1:9")));
    player_until(&p, "the other device's", |s| {
        !s.device_volume && close(s.volume, 1.0)
    });
    p.send(Command::SetVolume(0.2));
    player_until(&p, "it to turn down", |s| close(s.volume, 0.2));
    assert!(close(phone.get().unwrap(), 0.6), "the phone's was moved");

    p.send(Command::SetCast(None));
    player_until(&p, "the phone's again", |s| {
        s.device_volume && close(s.volume, 0.6)
    });
    p.send(Command::Quit);
}
