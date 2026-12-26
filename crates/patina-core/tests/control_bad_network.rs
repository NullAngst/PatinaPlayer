//! Remote control, with the sound coming out at the controller, over a
//! network that stops for a while, loses its connections or both. As Wi-Fi
//! does when somebody walks to the next room.

mod far_host;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use far_host::*;
use patina_core::audio::scope::now_nanos;
use patina_core::browse::Browser;
use patina_core::control::link::{Link, connect};
use patina_core::{Backend, Command, OutputConfig, PlayState};

const MS: Duration = Duration::from_millis(1);
const SECOND: Duration = Duration::from_secs(1);

/// A network with everything that goes between two players on it.
#[derive(Default)]
struct Net {
    /// Nothing gets across until then.
    until: Mutex<Option<Instant>>,
    open: Mutex<Vec<TcpStream>>,
}

impl Net {
    fn stall(&self, t: Duration) {
        *self.until.lock().unwrap() = Some(Instant::now() + t);
    }

    fn reset(&self) {
        for s in self.open.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    fn wait(&self) {
        while self
            .until
            .lock()
            .unwrap()
            .is_some_and(|t| Instant::now() < t)
        {
            std::thread::sleep(5 * MS);
        }
    }

    fn carry(&self, mut from: TcpStream, mut to: TcpStream) {
        let mut buf = [0; 16 * 1024];
        while let Ok(n) = from.read(&mut buf) {
            self.wait();
            if n == 0 || to.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    }

    /// A way to `to` that goes over it.
    fn to(self: &Arc<Self>, to: &str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let (net, to) = (self.clone(), to.to_string());
        std::thread::spawn(move || {
            for a in l.incoming() {
                let (net, to, a) = (net.clone(), to.clone(), a.unwrap());
                std::thread::spawn(move || {
                    net.wait();
                    let Ok(b) = TcpStream::connect(to) else {
                        return;
                    };
                    for s in [&a, &b] {
                        s.set_nodelay(true).unwrap();
                        net.open.lock().unwrap().push(s.try_clone().unwrap());
                    }
                    let (a2, b2) = (a.try_clone().unwrap(), b.try_clone().unwrap());
                    let back = net.clone();
                    std::thread::spawn(move || back.carry(b2, a2));
                    net.carry(a, b);
                });
            }
        });
        addr
    }
}

/// A player, and one that controls it and plays its sound.
struct Two {
    h: Host,
    far: Browser,
    link: Arc<Link>,
    net: Arc<Net>,
    _me: Host,
}

fn null_output() -> OutputConfig {
    OutputConfig {
        backend: Backend::Null,
        ..Default::default()
    }
}

impl Two {
    fn start() -> Two {
        let (h, me) = (Host::start(), Host::start());
        play_album(&h);
        let net = Arc::<Net>::default();
        let there = connect(&net.to(&h.addr), CODE, "tester").unwrap();
        let link = there.link.clone();
        let mut far = me.on(|b| b.go_over(there));
        until(&mut far, "the choice", |b| !controllers(b).is_empty());
        let here = far.cast_targets().remove(0);
        far.cast_to(Some(here));
        until(&mut far, "the sound", |b| b.plays_here());
        far.player.scope().set_on(true);
        let mut two = Two {
            h,
            far,
            link,
            net,
            _me: me,
        };
        two.until_heard();
        // Time to get as far ahead as it likes to be.
        two.listen(2 * SECOND);
        two
    }

    fn is_heard(&self) -> bool {
        let scope = self.far.player.scope();
        // The last there was stays there while nothing plays.
        let since = Duration::from_nanos(now_nanos().saturating_sub(scope.clock().at));
        // 5 ms of it, or so.
        let mut out = [0f32; 256];
        scope.latest(&mut out);
        since < 60 * MS && out.iter().any(|s| s.abs() > 0.001)
    }

    fn until_heard(&mut self) {
        let deadline = Instant::now() + 10 * SECOND;
        while !self.is_heard() {
            assert!(Instant::now() < deadline, "there's no sound");
            self.far.poll();
            std::thread::sleep(5 * MS);
        }
    }

    /// Go on for `t`, as the window does. The longest there was no sound.
    fn listen(&mut self, t: Duration) -> Duration {
        let end = Instant::now() + t;
        let (mut heard, mut longest) = (Instant::now(), Duration::ZERO);
        while Instant::now() < end {
            self.far.poll();
            if self.is_heard() {
                heard = Instant::now();
            }
            longest = longest.max(heard.elapsed());
            std::thread::sleep(5 * MS);
        }
        longest
    }

    /// How long until it's quiet here.
    fn until_quiet(&mut self) -> Duration {
        let start = Instant::now();
        while self.is_heard() {
            assert!(start.elapsed() < 10 * SECOND, "it goes on");
            self.far.poll();
            std::thread::sleep(5 * MS);
        }
        start.elapsed()
    }

    /// It's all as it was, on both ends.
    fn assert_fine(&mut self, what: &str) {
        assert!(self.h.on(|b| b.casting().is_some()), "{what}: it moved");
        self.until_heard();
        assert_eq!(self.far.far_over(), None, "{what}");
        assert_eq!(state(&self.h), PlayState::Playing, "{what}");
        let said = self.h.on(notes);
        let gone = said.iter().find(|n| n.contains("is gone"));
        assert_eq!(gone, None, "{what}");
    }
}

/// Seven seconds: longer than the player used to wait for its controller.
#[test]
fn a_long_stall_doesnt_move_the_sound() {
    let mut two = Two::start();
    two.net.stall(7 * SECOND);
    two.listen(8 * SECOND);
    two.assert_fine("after a long stall");
}

/// Between two access points every connection is lost at once, and new ones
/// don't get through at first.
#[test]
fn lost_connections_dont_move_the_sound() {
    let mut two = Two::start();
    for _ in 0..2 {
        two.net.reset();
        two.net.stall(1500 * MS);
        two.listen(4 * SECOND);
        two.assert_fine("after its connections were lost");
    }
}

/// A phone in a pocket: its window isn't drawn, so the sound is all it
/// asks for, and there's none while it's paused.
#[test]
fn paused_in_a_pocket_it_stays() {
    let mut two = Two::start();
    two.far.player.send(Command::Pause);
    two.until_quiet();
    let (h, net) = (&two.h, &two.net);
    for _ in 0..3 {
        std::thread::sleep(SECOND);
        net.stall(2 * SECOND);
        std::thread::sleep(3 * SECOND);
        assert!(h.on(|b| b.casting().is_some()), "it moved");
    }
    two.far.player.send(Command::Play);
    two.assert_fine("after the pause");
}

/// What's ready plays while nothing comes.
#[test]
fn a_short_stall_isnt_heard() {
    let mut two = Two::start();
    let mut quiet = Duration::ZERO;
    for _ in 0..3 {
        two.net.stall(800 * MS);
        quiet = quiet.max(two.listen(3 * SECOND));
    }
    assert!(quiet < 300 * MS, "it was quiet for {quiet:?}");
}

/// However much is ready here, a button works now.
#[test]
fn buttons_dont_wait_for_whats_ready() {
    let mut two = Two::start();
    let at = |h: &Host| h.on(|b| b.player.snapshot().position);
    two.far.player.send(Command::Pause);
    let quiet = two.until_quiet();
    assert!(quiet < 700 * MS, "paused after {quiet:?}");
    // It hears where exactly that was.
    std::thread::sleep(300 * MS);
    let paused = at(&two.h);
    std::thread::sleep(300 * MS);
    assert_eq!(at(&two.h), paused);
    two.far.player.send(Command::Play);
    two.until_heard();
    two.listen(SECOND);

    two.h.on(|b| b.player.send(Command::SetVolume(0.0)));
    let quiet = two.until_quiet();
    assert!(quiet < 700 * MS, "turned down after {quiet:?}");
    two.h.on(|b| b.player.send(Command::SetVolume(1.0)));
    two.until_heard();

    // The place in the song is the one that's heard.
    let far = |b: &Browser| b.player.snapshot().position;
    two.far.player.send(Command::Seek(10 * SECOND));
    until(&mut two.far, "the seek", |b| far(b) >= 10 * SECOND);
    two.listen(SECOND);
    let ahead = at(&two.h);
    assert!(
        ahead > 10_500 * MS && ahead < 11_800 * MS,
        "it says {ahead:?} a second after"
    );
}

/// Another app has the sound card, or headphones are changing over.
#[test]
fn an_output_that_fails_for_a_moment_is_tried_again() {
    let mut two = Two::start();
    two.link.set_output(OutputConfig {
        backend: Backend::Alsa,
        device: Some("no-such-card".into()),
        ..null_output()
    });
    two.listen(1500 * MS);
    two.link.set_output(null_output());
    two.listen(SECOND);
    two.assert_fine("with the output back");
}

/// Gone for long enough to be given up on, and back again.
#[test]
fn the_sound_goes_back_to_who_had_it() {
    let mut two = Two::start();
    two.net.reset();
    two.net.stall(8 * SECOND);
    let start = Instant::now();
    while two.h.on(|b| b.casting().is_some()) {
        assert!(start.elapsed() < 8 * SECOND, "it's given up on by then");
        two.far.poll();
        std::thread::sleep(20 * MS);
    }
    wait(&two.h, "it to play on its controller again", |b| {
        b.casting().is_some()
    });
    two.until_heard();
    assert_eq!(two.far.far_over(), None);
}

/// Away for so long that it left, and connected anew by its name.
#[test]
fn the_sound_goes_back_to_one_that_connects_anew() {
    let two = Two::start();
    let Two { h, far, net, .. } = two;
    let was = h.on(|b| b.casting()).unwrap().addr;
    net.reset();
    // Its goodbye doesn't get through.
    net.stall(8 * SECOND);
    drop(far);
    wait(&h, "it to be given up on", |b| b.casting().is_none());
    let mut other = h.control();
    until(&mut other, "itself", |b| controllers(b).len() == 1);
    wait(&h, "it to play on its controller again", |b| {
        b.casting().is_some()
    });
    assert_ne!(h.on(|b| b.casting()).unwrap().addr, was);
}

/// What was pressed while nothing got through is done after, if that's
/// still what it would do.
#[test]
fn a_pause_gets_there_in_the_end() {
    let mut two = Two::start();
    two.net.reset();
    two.net.stall(6 * SECOND);
    two.far.player.send(Command::TogglePause);
    two.listen(6500 * MS);
    wait(&two.h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
}
