//! Puts what plays on the screen, and passes on what's pressed.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use patina_core::control::play_here::{Playing, Press};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::TvWindow;
use crate::stage::{self, Stage};
use crate::tv::Tv;

/// How often the screen has to be brought up to date.
pub const TICK: Duration = Duration::from_millis(250);
/// Where the TV is on the network rarely changes.
const LOOK_AROUND: Duration = Duration::from_secs(5);
/// How long a cover may be on its way before the song is shown without.
const COVER_COMES: Duration = Duration::from_secs(2);
/// How long everything stays in one spot, and the spots it goes to.
const STAY: Duration = Duration::from_secs(90);
const SPOTS: [(f32, f32); 8] = [
    (0.0, 0.0),
    (6.0, -4.0),
    (-5.0, -6.0),
    (-7.0, 3.0),
    (2.0, 7.0),
    (7.0, 5.0),
    (-2.0, -7.0),
    (4.0, 1.0),
];

/// On stage from the first word of a song until its cover. No key's that.
const NOTHING: &str = "nothing";

/// What's shown, for the rest of the system: a TV's own controls show it
/// too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub length_ms: u64,
}

/// A stage, and the cover it was made for.
type Made = (String, Stage);

pub struct Screen {
    ui: TvWindow,
    tv: Rc<RefCell<Tv>>,
    /// Which cover the stage was made for: empty for none, and None for the
    /// waiting screen.
    on_stage: Option<String>,
    made: (Sender<Made>, Receiver<Made>),
    /// One at a time: they take a lot of memory for a moment.
    making: Option<JoinHandle<()>>,
    /// Since when there's no cover for what plays.
    bare: Option<Instant>,
    looked: Option<Instant>,
    moved: Instant,
    spot: usize,
}

impl Screen {
    pub fn new(ui: TvWindow, tv: Tv, leave: impl Fn() + 'static) -> Self {
        let tv = Rc::new(RefCell::new(tv));
        ui.set_stage(Image::from_rgb8(stage::waiting()));
        ui.set_name(tv.borrow().name.as_str().into());
        show_pin(&ui, tv.borrow().pin());
        for (on, press) in [
            (Connect::Toggle, Press::Toggle),
            (Connect::Skip, Press::Next),
            (Connect::Back, Press::Previous),
        ] {
            let tv = tv.clone();
            let f = move || tv.borrow().press(press);
            match on {
                Connect::Toggle => ui.on_toggle(f),
                Connect::Skip => ui.on_skip(f),
                Connect::Back => ui.on_back_up(f),
            }
        }
        let (t, w) = (tv.clone(), ui.as_weak());
        ui.on_set_pin(move |pin| {
            t.borrow_mut().set_pin(&pin);
            show_pin(&w.unwrap(), t.borrow().pin());
        });
        let (t, w) = (tv.clone(), ui.as_weak());
        ui.on_new_pin(move || {
            t.borrow_mut().new_pin();
            show_pin(&w.unwrap(), t.borrow().pin());
        });
        ui.on_leave(leave);
        Self {
            ui,
            tv,
            on_stage: None,
            made: mpsc::channel(),
            making: None,
            bare: None,
            looked: None,
            moved: Instant::now(),
            spot: 0,
        }
    }

    /// Show how things are now. Says what plays, if anything does.
    pub fn tick(&mut self) -> Option<Shown> {
        self.drift();
        self.look_around();
        let playing = self.tv.borrow().playing();
        self.set_stage(playing.as_ref());
        self.ui.set_playing_here(playing.is_some());
        let p = playing?;
        let s = &p.song;
        let ui = &self.ui;
        ui.set_from(p.name.as_str().into());
        // Nothing yet, for the moment between connecting and the song.
        ui.set_song(if s.title.is_empty() {
            "Connected".into()
        } else {
            s.title.as_str().into()
        });
        ui.set_artist(s.artist.as_str().into());
        ui.set_album(s.album.as_str().into());
        ui.set_next(s.next.as_str().into());
        ui.set_paused(!s.playing && !s.title.is_empty());
        ui.set_live(s.live);
        let length = Duration::from_millis(s.length_ms);
        // By whole seconds: a finer bar would have it drawn all the time.
        let at = Duration::from_secs(p.at.as_secs());
        ui.set_progress(if length.is_zero() {
            0.0
        } else {
            at.as_secs_f32() / length.as_secs_f32()
        });
        ui.set_at(clock(at));
        ui.set_length(if length.is_zero() {
            SharedString::default()
        } else {
            clock(length)
        });
        Some(Shown {
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            playing: s.playing,
            length_ms: s.length_ms,
        })
    }

    /// A button from somewhere else: the remote's own play and pause, or
    /// the TV's.
    pub fn press(&self, p: Press) {
        self.tv.borrow().press(p);
    }

    /// The app is closing: whoever plays here plays on by themselves.
    pub fn close(&self) {
        self.tv.borrow().show_out();
    }

    fn set_stage(&mut self, playing: Option<&Playing>) {
        while let Ok((key, stage)) = self.made.1.try_recv() {
            if self.on_stage.as_ref() == Some(&key) {
                self.ui.set_stage(Image::from_rgb8(stage));
            }
        }
        let Some(p) = playing else {
            self.bare = None;
            if self.on_stage.take().is_some() {
                self.ui.set_stage(Image::from_rgb8(stage::waiting()));
            }
            return;
        };
        if self.on_stage.is_none() {
            // The words go where the cassette was.
            self.ui.set_stage(Image::default());
            self.on_stage = Some(NOTHING.into());
        }
        let key = &p.song.cover;
        if self.on_stage.as_ref() == Some(key) {
            return;
        }
        let cover = self.tv.borrow().cover().filter(|(k, _)| k == key);
        if cover.is_some() {
            self.bare = None;
        } else if self.bare.get_or_insert_with(Instant::now).elapsed() < COVER_COMES {
            // It comes a moment after the song. What's there stays until
            // then.
            return;
        }
        let key = if cover.is_some() { key.as_str() } else { "" };
        if self.on_stage.as_deref() == Some(key) {
            return;
        }
        if self.making.as_ref().is_some_and(|m| !m.is_finished()) {
            return;
        }
        self.on_stage = Some(key.into());
        let (key, to) = (key.to_string(), self.made.0.clone());
        let made = std::thread::Builder::new()
            .name("stage".into())
            .spawn(move || {
                let cover = cover.as_ref().map(|(_, c)| c.as_slice());
                let _ = to.send((key, stage::with_cover(cover)));
            });
        self.making = made
            .inspect_err(|e| log::warn!("can't draw the cover: {e}"))
            .ok();
    }

    fn look_around(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK_AROUND) {
            return;
        }
        self.looked = Some(Instant::now());
        let tv = self.tv.borrow();
        self.ui.set_address(tv.address().into());
        self.ui.set_trouble(tv.trouble().unwrap_or_default().into());
    }

    fn drift(&mut self) {
        if self.moved.elapsed() < STAY {
            return;
        }
        self.moved = Instant::now();
        self.spot = (self.spot + 1) % SPOTS.len();
        let (x, y) = SPOTS[self.spot];
        self.ui.set_drift_x(x);
        self.ui.set_drift_y(y);
    }
}

enum Connect {
    Toggle,
    Skip,
    Back,
}

fn show_pin(ui: &TvWindow, pin: &str) {
    let digits: Vec<SharedString> = pin.chars().map(SharedString::from).collect();
    ui.set_pin_digits(ModelRc::new(VecModel::from(digits)));
    ui.set_pin(pin.into());
}

/// `3:07`, or `1:02:45`.
fn clock(t: Duration) -> SharedString {
    let s = t.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        slint::format!("{h}:{m:02}:{s:02}")
    } else {
        slint::format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let t = |s| clock(Duration::from_secs(s));
        assert_eq!(t(7), "0:07");
        assert_eq!(t(187), "3:07");
        assert_eq!(t(3765), "1:02:45");
    }
}
