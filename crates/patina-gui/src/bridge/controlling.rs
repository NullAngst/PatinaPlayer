//! Controlling another player: its app takes this window's place, drawn
//! here with this device's own look, until you exit. This device's own app
//! keeps running behind it.
//!
//! The rest of the window doesn't know which of the two it's showing. It
//! asks [`State::b`] for everything, and that's either this device's own
//! browser or one standing for the other player's (see
//! `patina_core::browse::far`). What belongs to this device whatever the
//! window shows (its theme, the sidebar's width, the tray, media keys)
//! goes through [`State::home`].

use super::*;
use patina_core::config::AppearanceConfig;
use patina_core::control::link::{Connected, connect};

/// This device's own app while another one has the window, and where the
/// window was in it.
pub(super) struct Home {
    b: Browser,
    scroll_mem: HashMap<String, [f32; 3]>,
    queue_sel: usize,
}

/// A player being called on, off the window's thread.
pub(super) struct Calling {
    addr: String,
    code: String,
    name: String,
    rx: crossbeam_channel::Receiver<Result<Connected, String>>,
}

impl State {
    /// This device's own app, whichever one the window shows.
    pub(super) fn home(&self) -> &Browser {
        self.home.as_ref().map_or(&self.b, |h| &h.b)
    }

    pub(super) fn home_mut(&mut self) -> &mut Browser {
        self.home.as_mut().map_or(&mut self.b, |h| &mut h.b)
    }

    /// How this window looks, which is up to this device.
    pub(super) fn look(&self) -> &AppearanceConfig {
        &self.home().config.appearance
    }

    /// The name of the player being controlled, while one is.
    pub(super) fn there(&self) -> Option<String> {
        self.b.link().map(|l| l.name().to_string())
    }

    /// A question about a file, which is on the device being controlled.
    pub(super) fn on_there(&self, label: &str) -> String {
        match self.there() {
            Some(n) => format!("{label}, on {n}"),
            None => label.to_string(),
        }
    }

    /// A typed path. One for the other device goes as it is: "~" is a
    /// different folder there.
    pub(super) fn typed_path(&self, t: &str) -> PathBuf {
        if self.b.is_far() {
            PathBuf::from(t.trim())
        } else {
            patina_core::config::expand_tilde(t.trim())
        }
    }

    /// Call on the player at `addr`. Its app comes up once it answers.
    pub(super) fn connect_player(&mut self, addr: &str, code: &str, name: &str) {
        if self.home.is_some() {
            return self.b.note(EXIT_FIRST);
        }
        let name = name.trim_end_matches(" (last time)").to_string();
        self.b.note(format!("Connecting to {name}…"));
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (a, c) = (addr.to_string(), code.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(connect(&a, &c));
        });
        self.calling = Some(Calling {
            addr: addr.to_string(),
            code: code.to_string(),
            name,
            rx,
        });
    }

    /// Every tick: a call that was answered, the app behind this one, and
    /// what the other player has for this device rather than its app.
    pub(super) fn controlling_tick(&mut self, ui: &AppWindow) {
        if let Some(c) = &self.calling
            && let Ok(r) = c.rx.try_recv()
            && let Some(c) = self.calling.take()
        {
            self.answered(ui, c, r);
        }
        if let Some(h) = &mut self.home {
            h.b.poll();
        }
        if let Some(code) = self.b.take_far_code()
            && let Some(l) = self.b.link()
        {
            self.home_mut().remember_player(&l.addr(), &code);
        }
        if let Some(url) = self.b.take_far_page() {
            patina_core::browse::lastfm::open_url(&url);
        }
        if let Some(why) = self.b.far_over() {
            self.exit_remote(ui);
            self.b.error(why);
        }
    }

    fn answered(&mut self, ui: &AppWindow, c: Calling, r: Result<Connected, String>) {
        match r {
            Ok(other) => {
                self.b.remember_player(&other.link.addr(), &c.code);
                let name = other.link.name().to_string();
                self.enter_remote(ui, other);
                self.b.note(format!("Controlling {name}"));
            }
            Err(e) if e == patina_core::control::WRONG_CODE => {
                self.b
                    .error(format!("{} says that's the wrong code", c.name));
                self.ask_player_code(ui, c.addr, c.name);
            }
            Err(e) => self.b.error(format!("Can't control {}: {e}", c.name)),
        }
    }

    pub(super) fn ask_player_code(&mut self, ui: &AppWindow, addr: String, name: String) {
        open_text(
            ui,
            &format!("Control {name}"),
            "Its code (Settings, Other devices, on that one)",
            "",
            None,
            "Connect",
        );
        self.dlg = Dlg::PlayerCode(addr, name);
    }

    /// Put another player's app in this window.
    fn enter_remote(&mut self, ui: &AppWindow, other: Connected) {
        self.keep_scroll(ui);
        let b = std::mem::replace(&mut self.b, Browser::controlling(other));
        // The visualizer draws from the other player from here on.
        b.player.scope().set_on(false);
        self.home = Some(Home {
            b,
            scroll_mem: std::mem::take(&mut self.scroll_mem),
            queue_sel: self.queue_sel,
        });
        self.queue_sel = 0;
        self.app_changed(ui);
    }

    /// Back to this device's own app, where it was left.
    pub(super) fn exit_remote(&mut self, ui: &AppWindow) {
        let Some(h) = self.home.take() else { return };
        self.b = h.b;
        self.scroll_mem = h.scroll_mem;
        self.queue_sel = h.queue_sel;
        self.app_changed(ui);
    }

    /// The window shows another app now: nothing on screen, or kept to
    /// draw it quickly, is about this one.
    fn app_changed(&mut self, ui: &AppWindow) {
        self.art = ArtCache::new(self.b.link());
        self.snap = self.b.player.snapshot();
        self.follow = true;
        self.loading_shown = false;
        for shown in [
            &mut self.last_gen,
            &mut self.last_side_gen,
            &mut self.last_queue_ver,
            &mut self.cast_shown,
            &mut self.players_shown,
        ] {
            *shown = u64::MAX;
        }
        self.level_key.clear();
        self.rows_sig = None;
        self.rows_playing = None;
        self.rows_cache.clear();
        self.queue_rows.clear();
        self.row_art.clear();
        self.row_shown.clear();
        self.hero_wait = None;
        self.queue_art.clear();
        self.queue_shown.clear();
        self.blur_key = None;
        self.search_q = None;
        self.fresh_view = false;
        self.marking = false;
        self.queue_marking = false;
        self.lifted = None;
        self.queue_lifted = None;
        // A question left open was the other app's to ask.
        self.dlg = Dlg::None;
        self.smart_edit = None;
        self.sheet_for = None;
        self.plex_shown = self.b.plex_generation();
        self.folder_pick = None;
        self.eq_pick = None;
        self.import_pick = None;
        self.cover_file_pick = None;
        self.covers = CoverPicker {
            seq: self.covers.seq + 1,
            ..Default::default()
        };
        self.close_info(ui);
        self.dismiss_toast(ui);
        ui.set_dialog(0);
        ui.set_sheet_open(false);
        ui.set_drawer_open(false);
        ui.set_np_open(false);
        ui.set_search_text(SharedString::new());
        ui.set_remote(self.home.is_some());
        ui.set_app_title(ss(match self.there() {
            Some(n) => format!("PatinaPlayer, controlling {n}"),
            None => "PatinaPlayer".into(),
        }));
        ui.invoke_focus_root();
    }
}

pub(super) const EXIT_FIRST: &str =
    "Exit remote control first (at the bottom of the sidebar), then pick another player";
