//! Keys, mouse and the terminal's own state (focus, prompts, scroll). What
//! each key does to the library, queue or config is the shared Browser's
//! job; this file only maps input to it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossbeam_channel::Receiver;
use patina_core::browse::{
    Browser, Change, Control, Item, Key as SettingKey, ListAction, Note, PlexSignIn, Section,
    SideEntry, Source,
};
use patina_core::library::PlaylistRow;
use patina_core::remote::dlna::Found;
use patina_core::{Command, Event, Snapshot};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton,
    MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;

use crate::art::ArtView;
use crate::theme::Theme;

mod cast;
mod content_keys;
mod controlling;
mod input;
mod keys;
mod marks;
mod media_keys;
mod mouse;
mod output_on;
mod pick;
mod rating;
mod settings_keys;
mod tag_form;

pub use controlling::{Crossing, PlayerRow};
pub use output_on::RoomsRow;
pub use tag_form::TagEdit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Content,
}

/// Adding or editing a server takes four answers, one box at a time.
#[derive(Debug, Clone, Default)]
pub struct ServerForm {
    /// The server being edited, by its old name.
    pub old: Option<String>,
    pub name: String,
    pub url: String,
    pub user: String,
}

#[derive(Debug, Clone)]
pub enum InputPurpose {
    Search,
    ServerName(ServerForm),
    ServerUrl(ServerForm),
    ServerUser(ServerForm),
    /// The password or API key. Drawn as dots, and not trimmed.
    ServerSecret(ServerForm),
    /// A new name for a DLNA, Icecast or Plex server, the one thing it
    /// has to edit here.
    RenameServer(String),
    /// A Plex server's address and token, space between.
    PlexByHand,
    /// An Icecast server's address.
    IcecastUrl,
    /// A new playlist on a server.
    ServerPlaylist {
        server: String,
        add: Vec<PathBuf>,
    },
    NewPlaylist {
        add: Vec<PathBuf>,
    },
    RenameMix {
        id: i64,
    },
    RenamePlaylist {
        id: i64,
    },
    /// Station name, then its URL. `edit` is the station being changed.
    StationName {
        edit: Option<usize>,
    },
    StationUrl {
        name: String,
        edit: Option<usize>,
    },
    FeedUrl,
    AddFolder,
    /// A name to save the EQ under.
    EqPresetName,
    AmpPresetName,
    /// An AutoEq or APO file to import.
    EqImport,
    /// A typed value for a setting.
    SetValue {
        key: SettingKey,
        label: String,
    },
    /// A smart playlist's name, then its query. `edit` is the one being
    /// changed, `query` what it had.
    SmartName {
        edit: Option<i64>,
        query: String,
        exclude: String,
    },
    /// The songs to take. Enter goes on to the songs to leave out.
    SmartQuery {
        name: String,
        edit: Option<i64>,
        exclude: String,
    },
    /// The songs to leave out, empty for none. Enter saves.
    SmartExclude {
        name: String,
        edit: Option<i64>,
        query: String,
    },
    /// Where to write a playlist file: the selection's, or the queue's.
    Export {
        queue: bool,
    },
    /// Where to write a smart playlist's rules, to import elsewhere.
    ExportRules,
    /// Words to narrow Settings to.
    FindSetting,
    /// An .m3u, .m3u8 or .pls file, or a smart playlist file, to read in.
    Import,
    /// A Snapcast server to play on, by address.
    CastSnapcast,
    /// Another player's address, to control it, then its code.
    PlayerAddr,
    PlayerCode {
        addr: String,
        name: String,
    },
    /// The address of a device to play on, then its code.
    PlayAddr,
    PlayCode {
        addr: String,
        name: String,
    },
    /// The same for one of Output On's devices.
    RoomAddr,
    RoomCode {
        addr: String,
        name: String,
    },
    /// The sleep timer: a length, a time, or "end".
    Sleep,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeletePlaylist(i64),
    RemoveFeed(String),
    Setting(SettingKey, Change),
    RemoveFolder(PathBuf),
    RemoveServer(String),
    ClearCache,
    IpodRemove(patina_core::browse::ipod::IpodRow),
}

pub enum Modal {
    None,
    Help,
    Input {
        purpose: InputPurpose,
        buf: String,
    },
    /// "New playlist…", then "New playlist on <server>" for each
    /// connected server, then the playlists you can add to.
    PickPlaylist {
        title: String,
        add: Vec<PathBuf>,
        servers: Vec<String>,
        rows: Vec<PlaylistRow>,
        selected: usize,
    },
    Confirm {
        msg: String,
        action: ConfirmAction,
    },
    /// DLNA servers a search found, to add one.
    PickDlna {
        found: Vec<Found>,
        selected: usize,
    },
    /// A rating, 0 to 5 stars, for a row or the song playing.
    PickRate {
        title: String,
        /// None: the song playing.
        item: Option<Box<Item>>,
        selected: usize,
    },
    /// A song's or an album's tags, being changed.
    Tags(TagEdit),
    /// One of a setting's choices, picked from a list: the output device
    /// from anywhere with Ctrl+O.
    PickChoice {
        title: String,
        key: SettingKey,
        /// Their values and what they're called.
        options: Vec<(String, String)>,
        selected: usize,
    },
    /// The Now Playing page: the cover large, the format, the sound chain.
    NowPlaying,
    /// The command palette: what's typed, and the match picked.
    Palette {
        query: String,
        selected: usize,
    },
    /// Where to play: here, or a device found on the network. `shown` is
    /// the search's generation the rows were made from.
    PickCast {
        rows: Vec<CastRow>,
        selected: usize,
        shown: u64,
    },
    /// The devices that play together.
    Rooms {
        rows: Vec<RoomsRow>,
        selected: usize,
        shown: u64,
    },
    /// This device's own output, while another player is controlled.
    PickOwnDevice {
        options: Vec<(String, String)>,
        selected: usize,
    },
    /// Another player to control. `shown` as above.
    PickPlayer {
        rows: Vec<PlayerRow>,
        selected: usize,
        shown: u64,
    },
}

/// A row of the cast picker.
#[derive(Debug, Clone)]
pub enum CastRow {
    Here,
    To(patina_core::cast::Target),
    /// Still looking: not a choice.
    Looking,
    /// Type the address of a PatinaPlayer that lets others play on it.
    Patina,
    /// Type a snapserver's address.
    Snapcast,
    /// Where this device's own sound goes, while another one is controlled.
    OwnSound,
}

pub struct App {
    /// The app on screen: this device's own, or another player's while
    /// it's being controlled.
    pub b: Browser,
    /// This device's own, while another one is on screen.
    home: Option<controlling::Home>,
    /// The app on screen just changed: remote control started, or ended.
    pub crossing: Option<Crossing>,
    /// The sidebar's selection is on "Exit remote control".
    pub on_exit: bool,
    pub theme: Theme,
    pub snap: Snapshot,
    pub focus: Focus,
    pub modal: Modal,
    /// Message, when it arrived, and whether it's an error.
    pub toast: Option<(String, Instant, bool)>,
    /// Keep the queue selection on the playing track until the user moves it.
    pub follow: bool,
    pub queue_panel: bool,
    pub queue_sel: usize,
    pub queue_offset: usize,
    pub art: ArtView,
    // Hit areas from the last draw, for the mouse.
    pub sidebar_area: Rect,
    /// How many of the sidebar's rows are scrolled off its top.
    pub sidebar_offset: usize,
    pub exit_area: Rect,
    /// The first line of the key help showing.
    pub help_top: usize,
    pub list_area: Rect,
    pub seek_area: Rect,
    pub volume_area: Rect,
    last_click: Option<(Instant, u16, u16)>,
    quit: bool,
    /// MPRIS2, for media keys and the desktop's media widget, when there's
    /// a session bus to offer it on.
    mpris: Option<(
        patina_core::mpris::Mpris,
        Receiver<patina_core::mpris::Request>,
    )>,
}

const ERROR_TIME: Duration = Duration::from_secs(8);
const NOTE_TIME: Duration = Duration::from_secs(3);
/// How long to wait for a key before drawing again anyway.
const TICK: Duration = Duration::from_millis(100);

/// Keys and the mouse, as they come in.
type Input = Receiver<std::io::Result<TermEvent>>;

/// Read those on a thread of their own, so the app can wait for them and
/// for a player controlling it at once.
fn read_input() -> std::io::Result<Input> {
    let (tx, rx) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("patina-input".into())
        .spawn(move || {
            loop {
                let e = event::read();
                // Without a terminal there's nothing more to read.
                let over = e.is_err();
                if tx.send(e).is_err() || over {
                    return;
                }
            }
        })?;
    Ok(rx)
}

impl App {
    pub fn new(b: Browser, art: ArtView) -> Self {
        // No window to raise: the desktop is told so, and won't offer it.
        // Not from a test, which would show up on the desktop.
        let mpris = (!cfg!(test))
            .then(|| {
                patina_core::mpris::Mpris::start(
                    b.heard(),
                    patina_core::mpris::Abilities { raise: false },
                )
                .map_err(|e| log::info!("no MPRIS: {e}"))
                .ok()
            })
            .flatten();
        Self {
            mpris,
            theme: Theme::new(b.config.appearance.theme),
            b,
            home: None,
            crossing: None,
            on_exit: false,
            snap: Snapshot::default(),
            focus: Focus::Content,
            modal: Modal::None,
            toast: None,
            follow: true,
            queue_panel: false,
            queue_sel: 0,
            queue_offset: 0,
            art,
            sidebar_area: Rect::default(),
            sidebar_offset: 0,
            exit_area: Rect::default(),
            help_top: 0,
            list_area: Rect::default(),
            seek_area: Rect::default(),
            volume_area: Rect::default(),
            last_click: None,
            quit: false,
        }
    }

    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        let input = read_input()?;
        let (tx, asked) = crossbeam_channel::bounded(1);
        self.b.set_waker(move || {
            let _ = tx.try_send(());
        });
        while !self.quit {
            // A terminal that never answers the art capability query leaves
            // the query thread waiting, and it turns raw mode off when it
            // finally gives up. Keep input working regardless.
            if !ratatui::crossterm::terminal::is_raw_mode_enabled().unwrap_or(true) {
                let _ = ratatui::crossterm::terminal::enable_raw_mode();
            }
            for ev in self.b.poll() {
                if let Event::TrackChanged(Some(id)) = ev
                    && self.follow
                    && let Some(p) = self.b.player.queue().position(id)
                {
                    self.queue_sel = p;
                }
            }
            self.controlling_tick();
            if self.crossing.as_mut().is_some_and(Crossing::starts) {
                // Every cell again, so nothing of the other app is left
                // behind: a cover drawn by the terminal itself, say. (Not
                // clear(): it asks the terminal where the cursor is, and
                // the input thread would take the answer.)
                let size = terminal.size()?;
                terminal.resize(Rect::new(0, 0, size.width, size.height))?;
            }
            self.take_notes();
            self.plex_tick();
            self.cast_tick();
            self.rooms_tick();
            if matches!(self.modal, Modal::None)
                && let Some(found) = self.b.take_dlna_found()
            {
                self.modal = Modal::PickDlna { found, selected: 0 };
            }
            self.snap = self.b.player.snapshot();
            // The media keys go with what's heard on this device.
            let heard = self.heard();
            if let Some((m, rx)) = &mut self.mpris {
                m.update(&heard);
                if rx
                    .try_iter()
                    .any(|r| r == patina_core::mpris::Request::Quit)
                {
                    self.quit = true;
                }
            }
            // It goes with the app on screen.
            let theme = self.b.config.appearance.theme;
            if self.theme.kind != theme {
                self.theme = Theme::new(theme);
            }
            self.art.update(self.snap.track.as_ref());
            if let Some((msg, t, err)) = &self.toast
                && t.elapsed()
                    > if *err {
                        ERROR_TIME
                    } else if msg.ends_with("Ctrl+Z puts it back") {
                        patina_core::browse::undo::UNDO_FOR
                    } else {
                        NOTE_TIME
                    }
            {
                self.toast = None;
            }
            terminal.draw(|f| crate::ui::draw(f, self))?;
            if let Some(e) = self.wait(&input, &asked)? {
                match e {
                    TermEvent::Key(k) if k.kind != KeyEventKind::Release => self.key(k),
                    TermEvent::Mouse(m) => self.mouse(m),
                    _ => {}
                }
                self.take_notes();
            }
        }
        Ok(())
    }

    /// Wait for a key or the mouse, a tick at the most. A player
    /// controlling this one is answered in the meantime.
    fn wait(&mut self, input: &Input, asked: &Receiver<()>) -> Result<Option<TermEvent>> {
        let tick = crossbeam_channel::after(TICK);
        loop {
            crossbeam_channel::select! {
                recv(input) -> e => return Ok(Some(e??)),
                recv(asked) -> _ => self.home_mut().answer_controllers(),
                recv(tick) -> _ => return Ok(None),
            }
        }
    }

    /// Signing in to Plex: the code stays in the message line until it's
    /// entered, then the account's server is added (your own first; run
    /// it again for another).
    fn plex_tick(&mut self) {
        match self.b.plex_sign_in_state().cloned() {
            Some(PlexSignIn::Waiting { code, .. }) => {
                self.toast = Some((
                    format!("Plex: enter {code} at plex.tv/link"),
                    Instant::now(),
                    false,
                ));
            }
            Some(PlexSignIn::Choose { servers, .. }) => {
                let pick = servers
                    .iter()
                    .filter(|c| !c.added)
                    .min_by_key(|c| !c.owned)
                    .map(|c| c.id.clone());
                let others = servers
                    .iter()
                    .filter(|c| !c.added)
                    .count()
                    .saturating_sub(1);
                match pick {
                    Some(id) => self.b.add_plex_choice(&id),
                    None => self
                        .b
                        .note("Every server on that Plex account is added already"),
                }
                if others > 0 {
                    self.b.note(format!(
                        "{others} more on that account: sign in again to add the next"
                    ));
                }
                self.b.cancel_plex_sign_in();
            }
            _ => {}
        }
    }

    fn take_notes(&mut self) {
        // This device's own app has things to say too while the screen
        // shows another player's: a device it plays on going away, say.
        let mut notes = self.b.take_notes();
        if let Some(h) = &mut self.home {
            notes.extend(h.b.take_notes());
        }
        for n in notes {
            self.toast = Some(match n {
                // Something just done that can be put back: say how.
                Note::Info(m) if self.b.undo_offer() == Some(m.as_str()) => {
                    (format!("{m}. Ctrl+Z puts it back"), Instant::now(), false)
                }
                Note::Info(m) => (m, Instant::now(), false),
                Note::Error(m) => (m, Instant::now(), true),
            });
        }
    }

    fn move_sel(&mut self, delta: isize) {
        if self.b.section == Section::Queue {
            let n = self.b.player.queue().len();
            if n == 0 {
                return;
            }
            self.queue_sel = (self.queue_sel as isize + delta).clamp(0, n as isize - 1) as usize;
            self.follow = false;
            return;
        }
        self.b.move_selection(delta);
    }

    fn page(&self) -> isize {
        self.list_area.height.saturating_sub(3).max(1) as isize
    }

    fn activate(&mut self) {
        if self.b.section == Section::Queue {
            self.b.play_queue_position(self.queue_sel);
            self.follow = true;
            return;
        }
        if self.b.activate() == patina_core::browse::Activated::Played {
            self.follow = true;
        }
    }

    /// Play everything in the open view, in order or shuffled.
    fn play_view(&mut self, shuffle: bool) {
        self.b.play_view(shuffle);
        self.follow = true;
    }

    fn nudge_volume(&self, d: f64) {
        self.b
            .player
            .send(Command::SetVolume((self.snap.volume + d).clamp(0.0, 1.0)));
    }
}
