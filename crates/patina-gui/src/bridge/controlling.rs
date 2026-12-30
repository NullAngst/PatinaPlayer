//! Controlling another player: its app takes this window's place, with its
//! own theme, until you exit. The layout stays this device's. This device's own app keeps
//! running behind it.
//!
//! The rest of the window doesn't know which of the two it's showing. It
//! asks [`State::b`] for everything, and that's either this device's own
//! browser or one standing for the other player's (see
//! `patina_core::browse::far`). What belongs to this device whatever the
//! window shows (closing it to the tray) goes through [`State::home`], and
//! what goes with the sound (media keys, the tray) through
//! [`State::heard`].

use super::*;
use patina_core::browse::far::Called;
use patina_core::control::link::Connected;

/// This device's own app while another one has the window, and where the
/// window was in it.
pub(super) struct Home {
    pub(super) b: Browser,
    scroll_mem: HashMap<String, [f32; 3]>,
    queue_sel: usize,
    library_section: Section,
    page_before: Section,
}

impl State {
    /// This device's own app, whichever one the window shows.
    pub(super) fn home(&self) -> &Browser {
        self.home.as_ref().map_or(&self.b, |h| &h.b)
    }

    pub(super) fn home_mut(&mut self) -> &mut Browser {
        self.home.as_mut().map_or(&mut self.b, |h| &mut h.b)
    }

    /// The app that's heard on this device, for the media keys: its own, or
    /// the one it controls while that plays here.
    pub(super) fn heard(&self) -> &Browser {
        if self.b.plays_here() {
            &self.b
        } else {
            self.home()
        }
    }

    pub(super) fn heard_mut(&mut self) -> &mut Browser {
        if self.b.plays_here() {
            &mut self.b
        } else {
            self.home_mut()
        }
    }

    /// The name of the player being controlled, while one is.
    pub(super) fn there(&self) -> Option<String> {
        self.b.link().map(|l| l.name())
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

    /// Straight over to another player, if this one is set to that: the
    /// page that says so shows before the window's own app does.
    pub(super) fn start_remote(&mut self, ui: &AppWindow) {
        if let Some(name) = self.b.call_on_start() {
            self.starting = true;
            ui.invoke_cross_wait(ss(name));
        }
    }

    /// Stay here after all.
    pub(super) fn dont_start_remote(&mut self, ui: &AppWindow) {
        self.b.hang_up();
        self.dismiss_toast(ui);
    }

    /// Every tick: a call that was answered, and the app behind this one.
    pub(super) fn controlling_tick(&mut self, ui: &AppWindow) {
        match self.b.called() {
            Some(Called::Ready(c)) => self.enter_remote(ui, *c),
            Some(Called::WrongCode { addr, name }) => self.ask_player_code(ui, addr, name),
            None => {}
        }
        if self.starting && !self.b.calling() {
            self.starting = false;
            if self.home.is_none() {
                ui.invoke_cross_give_up();
            }
        }
        if let Some(h) = &mut self.home
            && let Some(why) = h.b.poll_behind(&mut self.b)
        {
            self.exit_remote(ui);
            self.b.error(why);
        }
    }

    pub(super) fn ask_player_code(&mut self, ui: &AppWindow, addr: String, name: String) {
        open_text(
            ui,
            &format!("Control {name}"),
            "Its code",
            "",
            None,
            "Connect",
        );
        ui.set_dlg_note(ss(CODE_WHERE));
        self.dlg = Dlg::PlayerCode(addr, name);
    }

    /// Put another player's app in this window.
    fn enter_remote(&mut self, ui: &AppWindow, other: Connected) {
        self.keep_scroll(ui);
        let name = other.link.name();
        let mut far = self.b.go_over(other);
        let look = &self.b.config.appearance;
        far.keep_look(look.layout, look.mini_player);
        let b = std::mem::replace(&mut self.b, far);
        // The visualizer draws from the other player from here on.
        b.player.scope().set_on(false);
        self.home = Some(Home {
            b,
            scroll_mem: std::mem::take(&mut self.scroll_mem),
            queue_sel: self.queue_sel,
            library_section: self.library_section,
            page_before: self.page_before,
        });
        self.queue_sel = 0;
        self.app_changed(ui);
        ui.invoke_cross(true, ss(name));
    }

    /// Back to this device's own app, where it was left.
    pub(super) fn exit_remote(&mut self, ui: &AppWindow) {
        let Some(h) = self.home.take() else { return };
        let name = self.there().unwrap_or_default();
        self.b = h.b;
        self.b.come_back();
        self.scroll_mem = h.scroll_mem;
        self.queue_sel = h.queue_sel;
        self.library_section = h.library_section;
        self.page_before = h.page_before;
        self.app_changed(ui);
        ui.invoke_cross(false, ss(name));
    }

    /// The window shows another app now: nothing on screen, or kept to
    /// draw it quickly, is about this one.
    fn app_changed(&mut self, ui: &AppWindow) {
        self.art = ArtCache::new(self.b.link());
        self.snap = self.b.player.snapshot();
        self.follow = true;
        self.seeking = None;
        self.loading_shown = false;
        for shown in [
            &mut self.last_gen,
            &mut self.last_side_gen,
            &mut self.last_queue_ver,
            &mut self.cast_shown,
            &mut self.rooms_shown,
            &mut self.players_shown,
        ] {
            *shown = u64::MAX;
        }
        self.level_key.clear();
        self.rows_sig = None;
        self.rows_playing = None;
        self.rows_cache.clear();
        self.queue_rows.clear();
        self.queue_built = None;
        self.row_art.clear();
        self.row_shown.clear();
        self.hero_wait = None;
        self.queue_art.clear();
        self.queue_shown.clear();
        self.blur_key = None;
        self.system_checked = None;
        self.search_q = None;
        self.fresh_view = false;
        self.marking = false;
        self.queue_marking = false;
        self.lifted = None;
        self.queue_lifted = None;
        // A question left open was the other app's to ask.
        self.dlg = Dlg::None;
        self.smart_edit = None;
        self.menu_on = None;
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
        self.show_there(ui);
        ui.invoke_focus_root();
    }

    /// Put the name of the player being controlled wherever it shows.
    pub(super) fn show_there(&self, ui: &AppWindow) {
        let there = self.there();
        ui.set_remote_name(ss(there.as_deref().unwrap_or_default()));
        ui.set_app_title(ss(match there {
            Some(n) => format!("PatinaPlayer, controlling {n}"),
            None => "PatinaPlayer".into(),
        }));
    }
}

/// Where the code of another player is.
const CODE_WHERE: &str = "It's in that one's Settings, under Remote control.";

pub(super) const EXIT_FIRST: &str =
    "Exit remote control first (it's with your views), then pick another player";
