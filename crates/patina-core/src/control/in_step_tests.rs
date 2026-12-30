//! A made-up sound card, in made-up time: hours of playing take a moment,
//! and it's known to the sample what was heard when.

use super::*;
use crate::output_on::timeline::Stamp;

const S: i64 = 1_000_000_000;
const MS: i64 = 1_000_000;

/// A sound card that runs `ppm` too fast, and takes `latency` to be heard.
struct Card {
    hand: Hand,
    score: Score,
    rate: u32,
    ppm: f64,
    latency: i64,
    /// How far off it is when it says when it's heard.
    noise: i64,
    began: i64,
    made: u64,
    dice: u64,
    /// When each bit was heard, and which frame that began with. None for
    /// silence.
    log: Vec<(i64, Option<f64>)>,
    sound: Vec<f64>,
}

impl Card {
    fn new(rate: u32, ppm: f64, latency: i64, noise: i64) -> Card {
        Card {
            hand: Hand::new(rate).unwrap(),
            score: Score::default(),
            rate,
            ppm,
            latency,
            noise,
            began: heard::now(),
            made: 0,
            dice: 7,
            log: Vec::new(),
            sound: Vec::new(),
        }
    }

    /// When the next frame is really heard.
    fn when(&self) -> i64 {
        let true_rate = f64::from(self.rate) * (1.0 + self.ppm / 1e6);
        self.began + self.latency + (self.made as f64 / true_rate * 1e9) as i64
    }

    fn step(&mut self) {
        self.dice = self.dice.wrapping_mul(6_364_136_223_846_793_005) + 1;
        let off = (self.dice >> 33) as i64 % (2 * self.noise + 1) - self.noise;
        let t = self.when();
        let mut out = Vec::new();
        self.hand.make(&mut self.score, t + off, &mut out);
        let n = out.len() / 2;
        // Begun in here: that's where it ends less what it made.
        let pos = self.hand.playing.then(|| {
            let step = f64::from(RATE) / f64::from(self.rate);
            self.hand.bend.pos() - CHUNK as f64 * step
        });
        let skipped = if self.hand.playing { n - CHUNK } else { 0 };
        let at = t + ns(skipped as f64, self.rate);
        self.log.push((at, pos));
        self.made += n as u64;
        self.sound.extend(out);
    }

    fn until(&mut self, t: i64) {
        while self.when() < t {
            self.step();
        }
    }

    /// The most any bit heard from `t` on was off from `line`.
    fn worst(&self, line: Line, from: i64) -> i64 {
        let of = |(t, pos): &(i64, Option<f64>)| (t - line.due_of(pos.unwrap_or(-1e9))).abs();
        let all = self.log.iter().filter(|l| l.0 >= from);
        all.map(of).max().expect("something was heard")
    }
}

fn piece(start: u64, frames: u64, line: Line) -> Piece {
    let pcm = (start..start + frames).flat_map(|i| {
        let s = ((i as f64 * 0.05).sin() * 16_000.0) as i16;
        let b = s.to_le_bytes();
        [b[0], b[1], b[0], b[1]]
    });
    Piece {
        start,
        marked: true,
        stamp: Some(Stamp {
            line: Some(line),
            stop: None,
        }),
        pcm: pcm.collect(),
        ..Piece::default()
    }
}

/// Feed `c` for `secs` seconds from the start of `line`.
fn play(c: &mut Card, line: Line, secs: u64) {
    let rate = u64::from(RATE);
    for i in 0..secs {
        let at = line.frame + i * rate;
        // Straight in: made-up time runs far ahead of the clock.
        let mut p = piece(at, rate, line);
        if i > 0 {
            p.stamp = Some(Stamp::default());
        }
        c.score.take(&p);
        c.until(line.due_of(at as f64 + rate as f64 / 2.0));
    }
}

fn line(c: &Card, frame: u64, after: i64) -> Line {
    Line {
        id: 1 + frame as u32,
        frame,
        due: c.began + after,
    }
}

/// Two rooms with nothing in common but the line.
#[test]
fn different_sound_cards_play_as_one() {
    for (rate, ppm, latency, noise) in [
        (48_000, 100.0, 40 * MS, 0),
        (48_000, -100.0, 180 * MS, 2 * MS),
        (44_100, 60.0, 90 * MS, MS),
        (96_000, -300.0, 20 * MS, MS / 2),
    ] {
        let mut c = Card::new(rate, ppm, latency, noise);
        let l = line(&c, 0, 700 * MS);
        play(&mut c, l, 20);
        let from = |s: i64| l.due + s * S;
        let end = c.log.iter().rposition(|x| x.1.is_some()).unwrap();
        c.log.truncate(end);
        let first = c.worst(l, from(0));
        let settled = c.worst(l, from(12));
        assert!(first < 4 * MS, "{rate} {ppm}: {first} ns at first");
        assert!(settled < MS / 2, "{rate} {ppm}: {settled} ns after a while");
        let off = c.score.off.unwrap();
        assert!(off.abs() < MS, "it knows: {off}");
    }
}

#[test]
fn it_begins_on_the_very_frame() {
    let mut c = Card::new(48_000, 0.0, 30 * MS, 0);
    let l = line(&c, 5000, 700 * MS);
    play(&mut c, l, 1);
    let silent = c.sound.chunks(2).position(|f| f[0].abs() > 1e-6).unwrap();
    let due = heard::frames(l.due - c.began - 30 * MS, 48_000);
    assert!((silent as f64 - due).abs() < 8.0, "{silent} {due}");
}

/// Somebody else is already in the middle of it.
#[test]
fn joining_late_it_finds_its_place() {
    let mut c = Card::new(48_000, 0.0, 50 * MS, 0);
    let l = line(&c, 0, -10 * S);
    let at = 10 * u64::from(RATE);
    c.score.take(&piece(at, 96_000, l));
    c.until(c.began + S);
    let played: Vec<_> = c.log.iter().filter(|x| x.1.is_some()).collect();
    assert!(played.len() > 80);
    assert!(
        played
            .iter()
            .all(|(t, p)| (t - l.due_of(p.unwrap())).abs() < MS)
    );
}

#[test]
fn a_pause_stops_on_the_frame_and_goes_on_from_it() {
    let mut c = Card::new(48_000, 50.0, 60 * MS, 0);
    let l = line(&c, 0, 200 * MS);
    c.score.take(&piece(0, 96_000, l));
    c.until(l.due + S);
    let stop = 60_000;
    let mut p = piece(96_000, 0, l);
    p.paused = true;
    p.stamp = Some(Stamp {
        line: Some(l),
        stop: Some(stop),
    });
    c.score.take(&p);
    c.until(l.due + 3 * S);
    assert!(!c.hand.playing);
    let quiet = c.sound.len() / 2 - 1000;
    assert!(c.sound[quiet * 2..].iter().all(|s| *s == 0.0));
    let again = Line {
        id: 99,
        frame: stop,
        due: c.when() + 100 * MS,
    };
    let from = c.log.len();
    c.score.take(&piece(96_000, 48_000, again));
    c.until(again.due + S);
    let first = c.log[from..]
        .iter()
        .find_map(|x| Some((x.0, x.1?)))
        .unwrap();
    assert!((first.1 - stop as f64).abs() <= 1.0, "{first:?}");
    assert!((first.0 - again.due).abs() < MS / 10);
}

#[test]
fn a_skip_fades_and_waits_for_the_next_one() {
    let mut c = Card::new(48_000, 0.0, 60 * MS, 0);
    let l = line(&c, 0, 200 * MS);
    c.score.take(&piece(0, 96_000, l));
    c.until(l.due + S);
    let next = Line {
        id: 5,
        frame: 100_000,
        due: c.when() + 500 * MS,
    };
    let mut p = piece(100_000, 48_000, next);
    p.cut = true;
    c.score.take(&p);
    let from = c.sound.len();
    c.until(next.due + 100 * MS);
    let after = &c.sound[from..];
    let jump = after.windows(4).map(|w| (w[2] - w[0]).abs());
    assert!(jump.fold(0.0, f64::max) < 0.05, "it clicks");
    let got =
        c.log.iter().rev().take(3).all(|(t, p)| {
            p.is_some_and(|p| p >= 100_000.0 && (t - next.due_of(p)).abs() < MS / 10)
        });
    assert!(got, "{:?}", c.log.last());
}

/// The sound stops coming for a while, and then there's plenty again.
#[test]
fn after_running_dry_its_back_in_place() {
    let mut c = Card::new(48_000, 0.0, 60 * MS, 0);
    let l = line(&c, 0, 200 * MS);
    c.score.take(&piece(0, 48_000, l));
    c.until(l.due + 4 * S);
    assert!(!c.hand.playing);
    let was = c.score.ahead;
    c.score.take(&piece(48_000, 5 * 48_000, l));
    assert!(c.score.ahead > was, "it keeps more from now on");
    c.until(l.due + 5 * S);
    let (t, pos) = *c.log.last().unwrap();
    assert!((t - l.due_of(pos.unwrap())).abs() < MS / 10);
}

/// A little is caught up with, a lot jumped over.
#[test]
fn a_delay_somebody_sets_takes_effect() {
    for (by, within) in [(2 * MS, 12), (40 * MS, 3), (-300 * MS, 3)] {
        let mut c = Card::new(48_000, 0.0, 60 * MS, 0);
        let l = line(&c, 0, 200 * MS);
        play(&mut c, l, 5);
        let moved = Line {
            due: l.due + by,
            ..l
        };
        let from = c.when();
        c.score.lines[0] = moved;
        let more = piece(5 * 48_000, 20 * 48_000, moved);
        c.score.stop = None;
        c.score.take(&Piece {
            stamp: Some(Stamp::default()),
            ..more
        });
        c.until(from + (within + 3) * S);
        let w = c.worst(moved, from + within * S);
        assert!(w < MS / 2, "{by}: still {w} ns off");
    }
}
