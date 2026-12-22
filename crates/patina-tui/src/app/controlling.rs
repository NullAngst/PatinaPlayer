//! Controlling another player: finding one, and its app taking this
//! terminal's screen until you exit. This device's own app keeps running
//! behind it.
//!
//! Drawing and keys don't know which of the two is showing. They ask
//! [`App::b`], which is either this device's own browser or one standing
//! for the other player's (see `patina_core::browse::far`). What belongs
//! to this device either way (its colours, media keys) goes through
//! [`App::home`].

use super::*;
use patina_core::control::Found as Player;
use patina_core::control::link::{Connected, connect};

/// This device's own app while another one has the screen.
pub struct Home {
    b: Browser,
    queue_sel: usize,
}

/// A row of the list of players to control.
#[derive(Debug, Clone)]
pub enum PlayerRow {
    Found(Player),
    /// Still looking: not a choice.
    Looking,
    /// Type an address.
    Type,
}

/// A player being called on, off the drawing thread.
pub(super) struct Calling {
    addr: String,
    code: String,
    name: String,
    rx: crossbeam_channel::Receiver<Result<Connected, String>>,
}

const EXIT_FIRST: &str = "Exit remote control first (Ctrl+X), then pick another player";

impl App {
    /// This device's own app, whichever one is on screen.
    pub fn home(&self) -> &Browser {
        self.home.as_ref().map_or(&self.b, |h| &h.b)
    }

    pub fn home_mut(&mut self) -> &mut Browser {
        self.home.as_mut().map_or(&mut self.b, |h| &mut h.b)
    }

    /// Players on this network, to pick one.
    pub(super) fn open_players(&mut self) {
        if self.b.is_far() {
            return self.b.note(EXIT_FIRST);
        }
        self.b.look_for_players();
        self.modal = Modal::PickPlayer {
            rows: self.player_rows(),
            selected: 0,
            shown: self.b.control_generation,
        };
    }

    fn player_rows(&self) -> Vec<PlayerRow> {
        let found = self.b.players_found();
        let mut rows: Vec<PlayerRow> = found.into_iter().map(PlayerRow::Found).collect();
        if self.b.players_looking() {
            rows.push(PlayerRow::Looking);
        }
        rows.push(PlayerRow::Type);
        rows
    }

    pub(super) fn player_pick(&mut self, row: Option<PlayerRow>) {
        match row {
            Some(PlayerRow::Found(p)) => match self.b.player_code(&p.addr) {
                Some(code) => self.connect_player(&p.addr, &code, &p.name),
                None => self.ask_player_code(p.addr, p.name),
            },
            Some(PlayerRow::Looking) => self.open_players(),
            Some(PlayerRow::Type) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::PlayerAddr,
                    buf: self.b.config.remote.control.clone().unwrap_or_default(),
                }
            }
            None => {}
        }
    }

    pub(super) fn ask_player_code(&mut self, addr: String, name: String) {
        self.modal = Modal::Input {
            purpose: InputPurpose::PlayerCode { addr, name },
            buf: String::new(),
        };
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

    /// Every tick: the picker's search, a call that was answered, the app
    /// behind this one, and what the other player has for this device
    /// rather than its app.
    pub(super) fn controlling_tick(&mut self) {
        let generation = self.b.control_generation;
        if matches!(&self.modal, Modal::PickPlayer { shown, .. } if *shown != generation) {
            let new = self.player_rows();
            if let Modal::PickPlayer {
                rows,
                selected,
                shown,
            } = &mut self.modal
            {
                *selected = (*selected).min(new.len() - 1);
                *rows = new;
                *shown = generation;
            }
        }
        if let Some(c) = &self.calling
            && let Ok(r) = c.rx.try_recv()
            && let Some(c) = self.calling.take()
        {
            self.answered(c, r);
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
            self.exit_remote();
            self.b.error(why);
        }
    }

    fn answered(&mut self, c: Calling, r: Result<Connected, String>) {
        match r {
            Ok(other) => {
                self.b.remember_player(&other.link.addr(), &c.code);
                let name = other.link.name().to_string();
                self.enter_remote(other);
                self.b.note(format!("Controlling {name}. Ctrl+X exits"));
            }
            Err(e) if e == patina_core::control::WRONG_CODE => {
                self.b
                    .error(format!("{} says that's the wrong code", c.name));
                self.ask_player_code(c.addr, c.name);
            }
            Err(e) => self.b.error(format!("Can't control {}: {e}", c.name)),
        }
    }

    /// Put another player's app on this screen.
    fn enter_remote(&mut self, other: Connected) {
        let b = std::mem::replace(&mut self.b, Browser::controlling(other));
        self.home = Some(Home {
            b,
            queue_sel: self.queue_sel,
        });
        self.queue_sel = 0;
        self.app_changed();
    }

    /// Back to this device's own app, where it was left.
    pub(super) fn exit_remote(&mut self) {
        let Some(h) = self.home.take() else {
            return self.b.note("This is this device's own player already");
        };
        self.b = h.b;
        self.queue_sel = h.queue_sel;
        self.app_changed();
    }

    /// Another app is on screen now: an open question was the other one's
    /// to ask, and the cover showing was its song's.
    fn app_changed(&mut self) {
        self.snap = self.b.player.snapshot();
        self.modal = Modal::None;
        self.focus = Focus::Content;
        self.on_exit = false;
        self.follow = true;
        self.art.source(self.b.link());
    }

    /// Up and down the sidebar. When controlling another player, its last
    /// row leads on to the button under it that exits.
    pub(super) fn sidebar_step(&mut self, d: isize) {
        if self.on_exit {
            self.on_exit = d > 0;
            return;
        }
        let was = self.b.sidebar_sel;
        self.b.sidebar_move(d);
        self.on_exit = d > 0 && self.b.sidebar_sel == was && self.b.is_far();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patina_core::browse::{SettingsInfo, Startup};
    use patina_core::config::Config;
    use patina_core::{Backend, OutputConfig, Player, PlayerConfig};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    const CODE: &str = "13571357";

    /// A player with no library, listening for controllers or not.
    fn browser(listen: bool) -> Browser {
        let mut config = Config::default();
        config.remote.enabled = listen;
        config.remote.port = 0;
        config.remote.code = CODE.into();
        Browser::new(Startup {
            player: Player::spawn(PlayerConfig {
                output: OutputConfig {
                    backend: Backend::Null,
                    ..Default::default()
                },
                ..Default::default()
            }),
            lib: None,
            service: None,
            pod: None,
            remote: None,
            cache: None,
            mixes: None,
            level: None,
            scrobble: None,
            listenbrainz: None,
            config,
            settings_info: SettingsInfo::default(),
        })
    }

    /// This terminal, controlling a player on a thread of its own.
    fn controlling() -> App {
        let (tx, port) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let mut there = browser(true);
            tx.send(there.remote_port().expect("listening")).unwrap();
            // Ends with the test.
            loop {
                there.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let addr = format!("127.0.0.1:{}", port.recv().unwrap());
        let mut app = App::new(browser(false), ArtView::new(crate::art::Mode::Off));
        app.enter_remote(connect(&addr, CODE).unwrap());
        app
    }

    fn screen(app: &mut App, w: u16, h: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| crate::ui::draw(f, app)).unwrap();
        t.backend().buffer().clone()
    }

    fn row(b: &Buffer, y: u16, w: u16) -> String {
        (0..w).map(|x| b[(x, y)].symbol()).collect()
    }

    fn press(app: &mut App, code: KeyCode) {
        app.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn the_sidebar_says_remote_and_has_the_way_out() {
        let mut app = controlling();
        let b = screen(&mut app, 100, 40);
        assert_eq!(row(&b, 0, 24).trim(), "PatinaPlayer");
        assert_eq!(row(&b, 1, 24).trim(), "remote");
        assert_eq!(b[(1, 1)].fg, app.theme.remote);
        // The last three rows above the bar: a box round the way out.
        assert!(row(&b, 36, 24).contains("Exit remote control"));
        assert_eq!(b[(0, 35)].symbol(), "╭");
        for at in [(0, 35), (23, 37), (0, 36), (4, 36)] {
            assert_eq!(b[at].fg, app.theme.remote, "{at:?}");
        }
        app.exit_remote();
        let b = screen(&mut app, 100, 40);
        let all: String = (0..40).map(|y| row(&b, y, 24)).collect();
        assert!(!all.contains("remote"), "still there: {all}");
    }

    #[test]
    fn down_past_the_last_row_and_enter_exits() {
        let mut app = controlling();
        app.focus = Focus::Sidebar;
        for _ in 0..app.b.sidebar.len() + 1 {
            press(&mut app, KeyCode::Down);
        }
        assert!(app.on_exit);
        press(&mut app, KeyCode::Up);
        assert!(!app.on_exit, "back up to the last row");
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert!(app.home.is_none() && !app.b.is_far());
    }

    #[test]
    fn a_click_exits_and_so_does_the_key() {
        let mut app = controlling();
        screen(&mut app, 100, 40);
        app.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 10,
            row: 36,
            modifiers: KeyModifiers::NONE,
        });
        assert!(!app.b.is_far());

        let mut app = controlling();
        // With something open over the list too.
        app.modal = Modal::Help;
        app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert!(!app.b.is_far() && matches!(app.modal, Modal::None));
    }

    #[test]
    fn a_short_terminal_scrolls_the_sidebar_to_the_selection() {
        let mut app = controlling();
        app.focus = Focus::Sidebar;
        for h in [1, 3, 8, 9, 12, 24] {
            screen(&mut app, 80, h);
        }
        for _ in 0..app.b.sidebar.len() {
            press(&mut app, KeyCode::Down);
        }
        let name = match &app.b.sidebar[app.b.sidebar_sel] {
            SideEntry::Section(s) => s.label(),
            _ => panic!("the last row is a section, with no library"),
        };
        let b = screen(&mut app, 80, 14);
        let all: String = (3..9).map(|y| row(&b, y, 24)).collect();
        assert!(all.contains(name), "{name} isn't in {all}");
    }

    #[test]
    fn a_narrow_terminal_says_so_in_the_bar() {
        let mut app = controlling();
        let b = screen(&mut app, 69, 24);
        assert!(row(&b, 22, 69).contains("Ctrl+X exits"));
    }
}
