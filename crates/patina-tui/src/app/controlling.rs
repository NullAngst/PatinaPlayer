//! Controlling another player: finding one, and its app taking this
//! terminal's screen until you exit. This device's own app keeps running
//! behind it.
//!
//! Drawing and keys don't know which of the two is showing. They ask
//! [`App::b`], which is either this device's own browser or one standing
//! for the other player's (see `patina_core::browse::far`). What belongs
//! to this device either way (its media keys) goes through [`App::home`].

use super::*;
use patina_core::browse::far::{Called, Heard};
use patina_core::control::Found as Player;
use patina_core::control::link::Connected;

/// This device's own app while another one has the screen.
pub struct Home {
    pub(super) b: Browser,
    queue_sel: usize,
}

/// The page between the two apps, for a moment after going over to another
/// player's or coming back, so it's clear that the screen isn't this
/// device's any more, or is again. A key goes on to the app and ends it.
pub struct Crossing {
    /// There, or back.
    pub going: bool,
    /// The other player's name.
    pub name: String,
    /// Up until the other player answers: remote control starts with the
    /// app.
    pub waiting: bool,
    since: Instant,
    started: bool,
}

const CROSSING: Duration = Duration::from_millis(700);

impl Crossing {
    fn new(going: bool, name: String) -> Self {
        Self {
            going,
            name,
            waiting: false,
            since: Instant::now(),
            started: false,
        }
    }

    /// How far along it is, 0 to 1. Out and in again while it waits.
    pub fn along(&self) -> f32 {
        let t = self.since.elapsed().as_secs_f32();
        if self.waiting {
            return (1.0 - (t * std::f32::consts::PI).cos()) / 2.0;
        }
        (t / CROSSING.as_secs_f32()).min(1.0)
    }

    /// True once, before it's first drawn.
    pub(super) fn starts(&mut self) -> bool {
        !std::mem::replace(&mut self.started, true)
    }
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

const EXIT_FIRST: &str = "Exit remote control first (Ctrl+X), then pick another player";

impl App {
    /// This device's own app, whichever one is on screen.
    pub fn home(&self) -> &Browser {
        self.home.as_ref().map_or(&self.b, |h| &h.b)
    }

    pub fn home_mut(&mut self) -> &mut Browser {
        self.home.as_mut().map_or(&mut self.b, |h| &mut h.b)
    }

    /// The player that's heard on this device, for the media keys: its
    /// own, or the one it controls while that plays here.
    pub(super) fn heard(&self) -> Heard {
        if self.b.plays_here() {
            self.b.heard()
        } else {
            self.home().heard()
        }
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
                Some(code) => self.b.call_player(&p.addr, &code, &p.name),
                None => self.ask_player_code(p.addr, p.name),
            },
            Some(PlayerRow::Looking) => self.open_players(),
            Some(PlayerRow::Type) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::PlayerAddr,
                    buf: match self.b.config.remote.players.first() {
                        Some(last) => last.addr.clone(),
                        None => String::new(),
                    },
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

    /// Straight over to another player, if this one is set to that: the
    /// page that says so shows before this one's app does.
    pub fn start_remote(&mut self) {
        if let Some(name) = self.b.call_on_start() {
            let mut c = Crossing::new(true, name);
            c.waiting = true;
            self.crossing = Some(c);
        }
    }

    /// Every tick: the picker's search, a call that was answered, and the
    /// app behind this one.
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
        match self.b.called() {
            Some(Called::Ready(c)) => self.enter_remote(*c),
            Some(Called::WrongCode { addr, name }) => self.ask_player_code(addr, name),
            None => {}
        }
        if let Some(h) = &mut self.home
            && let Some(why) = h.b.poll_behind(&mut self.b)
        {
            self.exit_remote();
            self.b.error(why);
        }
        let calling = self.b.calling();
        self.crossing.take_if(|c| {
            if c.waiting {
                !calling
            } else {
                c.along() >= 1.0
            }
        });
    }

    /// Put another player's app on this screen.
    fn enter_remote(&mut self, other: Connected) {
        let name = other.link.name();
        let far = self.b.go_over(other);
        let b = std::mem::replace(&mut self.b, far);
        self.home = Some(Home {
            b,
            queue_sel: self.queue_sel,
        });
        self.queue_sel = 0;
        self.app_changed();
        self.crossing = Some(Crossing::new(true, name));
    }

    /// Back to this device's own app, where it was left.
    pub(super) fn exit_remote(&mut self) {
        let Some(h) = self.home.take() else {
            return self.b.note("This is this device's own player already");
        };
        let far = std::mem::replace(&mut self.b, h.b);
        self.b.come_back();
        self.queue_sel = h.queue_sel;
        self.app_changed();
        let name = far.link().map(|l| l.name());
        self.crossing = Some(Crossing::new(false, name.unwrap_or_default()));
    }

    /// Another app is on screen now: an open question or a message was the
    /// other one's, and the cover showing was its song's.
    fn app_changed(&mut self) {
        self.snap = self.b.player.snapshot();
        self.modal = Modal::None;
        self.toast = None;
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
pub(super) mod tests {
    use super::*;
    use patina_core::browse::{SettingsInfo, Startup};
    use patina_core::config::Config;
    use patina_core::control::link::connect;
    use patina_core::{Backend, OutputConfig, Player, PlayerConfig};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    const CODE: &str = "13571357";

    /// A player with no library, listening for controllers or not.
    pub(in crate::app) fn browser(listen: bool) -> Browser {
        browser_with(listen, |_| {})
    }

    fn browser_with(listen: bool, change: impl FnOnce(&mut Config)) -> Browser {
        let mut config = Config::default();
        config.remote.enabled = listen;
        config.remote.port = 0;
        config.remote.code = CODE.into();
        change(&mut config);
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

    /// A player on a thread of its own, listening for controllers. Gives
    /// its address.
    fn host() -> String {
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
        format!("127.0.0.1:{}", port.recv().unwrap())
    }

    /// This terminal, controlling another player.
    fn controlling() -> App {
        let addr = host();
        let mut app = App::new(browser(false), ArtView::new(crate::art::Mode::Off));
        app.toast = Some(("Connecting…".into(), Instant::now(), false));
        app.enter_remote(connect(&addr, CODE, "here").unwrap());
        assert!(app.toast.is_none(), "that's over");
        // On to the app itself.
        app.crossing = None;
        app
    }

    /// The start of the other player's name, which is this computer's and
    /// may be too long to show whole.
    fn short_name(app: &App) -> String {
        app.b.link().unwrap().name().chars().take(8).collect()
    }

    pub(in crate::app) fn screen(app: &mut App, w: u16, h: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| crate::ui::draw(f, app)).unwrap();
        t.backend().buffer().clone()
    }

    pub(in crate::app) fn row(b: &Buffer, y: u16, w: u16) -> String {
        (0..w).map(|x| b[(x, y)].symbol()).collect()
    }

    pub(in crate::app) fn press(app: &mut App, code: KeyCode) {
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
        app.crossing = None;
        let b = screen(&mut app, 100, 40);
        // The header stays, and what's under it is the list.
        assert_eq!(row(&b, 0, 24).trim(), "PatinaPlayer");
        assert_eq!(app.sidebar_area.y, 2);
        let all: String = (0..40).map(|y| row(&b, y, 100)).collect();
        for gone in ["remote", " on ", "exits"] {
            assert!(!all.contains(gone), "{gone} is still there: {all}");
        }
    }

    /// This terminal with the player at `addr` to control from the start.
    fn starting(addr: String) -> App {
        let b = browser_with(false, |c| {
            c.remote.control_on_start = Some(addr.clone());
            c.remote.players = vec![patina_core::config::KnownPlayer {
                name: "Kitchen".into(),
                addr,
                code: CODE.into(),
            }];
        });
        let mut app = App::new(b, ArtView::new(crate::art::Mode::Off));
        app.start_remote();
        let b = screen(&mut app, 60, 20);
        let all: String = (0..20).map(|y| row(&b, y, 60)).collect();
        for said in ["Starting remote control", "Kitchen", "Any key stays"] {
            assert!(all.contains(said), "{said} isn't there: {all}");
        }
        app
    }

    #[test]
    fn it_can_start_with_another_player() {
        let mut app = starting(host());
        let until = Instant::now() + Duration::from_secs(5);
        while !app.b.is_far() {
            assert!(app.crossing.as_ref().is_some_and(|c| c.waiting));
            assert!(Instant::now() < until, "it doesn't come");
            app.controlling_tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.crossing.as_ref().is_some_and(|c| !c.waiting));

        // Nobody there: it waits, unless told not to.
        let mut app = starting("127.0.0.1:9".into());
        std::thread::sleep(Duration::from_millis(300));
        app.controlling_tick();
        assert!(app.crossing.is_some());
        press(&mut app, KeyCode::Char('3'));
        app.controlling_tick();
        assert!(app.crossing.is_none() && !app.b.calling() && !app.b.is_far());
        assert_ne!(app.b.section, Section::Albums, "the key did only that");
    }

    #[test]
    fn a_player_can_be_taken_off_the_list() {
        let mut app = starting("127.0.0.1:9".into());
        press(&mut app, KeyCode::Esc);
        app.open_players();
        let b = screen(&mut app, 80, 24);
        let all: String = (0..24).map(|y| row(&b, y, 80)).collect();
        assert!(
            all.contains("Kitchen - 127.0.0.1:9") && all.contains("[x]"),
            "{all}"
        );
        press(&mut app, KeyCode::Char('x'));
        app.controlling_tick();
        let b = screen(&mut app, 80, 24);
        let all: String = (0..24).map(|y| row(&b, y, 80)).collect();
        assert!(
            !all.contains("Kitchen") && all.contains("By address"),
            "{all}"
        );
        assert!(app.b.config.remote.control_on_start.is_none());
    }

    #[test]
    fn each_page_says_which_device_its_on() {
        let mut app = controlling();
        let name = short_name(&app);
        for (section, says) in [
            (Section::Radio, "Browsing on"),
            (Section::Queue, "The queue on"),
            (Section::Settings, "Changing settings for"),
            (Section::Eq, "Changing the EQ on"),
        ] {
            app.b.switch(section);
            // The controlled player opens it, and says so.
            let until = Instant::now() + Duration::from_secs(5);
            while app.b.section != section && Instant::now() < until {
                app.b.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            // Beside the sidebar, and without room for it.
            for (w, from) in [(100, 24), (60, 0)] {
                let b = screen(&mut app, w, 24);
                let line = row(&b, 0, w).chars().skip(from).collect::<String>();
                assert!(line.starts_with(&format!(" {says} {name}")), "{line}");
                assert!(line.ends_with("Ctrl+X exits "), "{line}");
                assert_eq!(b[(from as u16 + 1, 0)].fg, app.theme.remote);
            }
        }
    }

    #[test]
    fn nobody_controls_it_meanwhile() {
        // Call on `at`, which answers in between.
        fn call(at: &mut Browser) -> Result<Box<Connected>, String> {
            let addr = format!("127.0.0.1:{}", at.remote_port().unwrap());
            let (tx, rx) = crossbeam_channel::bounded(1);
            std::thread::spawn(move || tx.send(connect(&addr, CODE, "here").map(Box::new)));
            loop {
                at.poll();
                if let Ok(r) = rx.recv_timeout(Duration::from_millis(5)) {
                    return r;
                }
            }
        }
        let mut app = App::new(browser(true), ArtView::new(crate::art::Mode::Off));
        app.enter_remote(*call(&mut browser(true)).unwrap());
        assert_eq!(
            call(app.home_mut()).err().as_deref(),
            Some(patina_core::control::BUSY)
        );
        app.exit_remote();
        assert!(call(app.home_mut()).is_ok());
    }

    #[test]
    fn the_screen_says_it_starts_and_exits() {
        let mut app = controlling();
        let name = short_name(&app);
        for (going, says) in [
            (true, "Starting remote control"),
            (false, "Exiting remote control"),
        ] {
            app.crossing = Some(Crossing::new(going, name.clone()));
            for (w, h) in [(100, 40), (30, 2), (1, 1)] {
                let b = screen(&mut app, w, h);
                let all: String = (0..h).map(|y| row(&b, y, w)).collect();
                assert!(!all.contains("PatinaPlayer"), "nothing else: {all}");
                assert!(w < 30 || all.contains(says), "{all}");
                assert!(w < 30 || all.contains(&name), "{all}");
            }
        }
        // A click has nothing to land on. A key goes to the app.
        app.exit_area = Rect::new(0, 0, 10, 10);
        app.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 5,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.b.is_far());
        press(&mut app, KeyCode::Down);
        assert!(app.crossing.is_none());
        // It ends by itself too.
        app.crossing = Some(Crossing::new(false, name));
        std::thread::sleep(CROSSING);
        app.controlling_tick();
        assert!(app.crossing.is_none());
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
}
