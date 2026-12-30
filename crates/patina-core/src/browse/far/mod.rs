//! Remote control of the whole app. The player being controlled runs the
//! app as always: its library, its queue, its settings, the view that's
//! open. The controller is a front end to it, from across the network.
//!
//! Both front ends (the window and the terminal app) draw a [`Browser`]
//! and call methods on it. A controller gives its own front end a
//! `Browser` that stands for the one on the other device
//! ([`Browser::controlling`]): it holds a copy of what a front end draws,
//! and every method that would do something sends a [`Cmd`] over instead.
//! So the front end is the controller's own, at its own size, and it works
//! the same whether a window or a terminal is on either end. It has the
//! other device's Appearance settings while it lasts, except the layout
//! ([`Browser::keep_look`]).
//!
//! - [`calls`]: what can be asked for.
//! - [`answer`]: the controlled player doing it, and saying what changed.
//! - [`mirror`]: the controller's copy, and sending the calls.
//! - [`controlled`]: letting others in, and who's there.
//! - [`finding`]: the players there are to control.
//! - [`calling`]: connecting to one of them.
//! - [`heard`]: the other player playing on this device.
//! - [`remote_settings`]: the settings for all of this.
//! - [`crate::control`]: getting it across the network, as commands to
//!   the same small HTTP server that takes play, pause and skip.
//!
//! There's one app and one view: what's opened from the controller opens
//! on the controlled player's own screen too.
//!
//! A player that's controlling another one can't be controlled itself
//! ([`Browser::go_over`]), so there are never two that control each other,
//! nor a ring of them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::marks::LyricsView;
use super::mixes::MixRun;
use super::offline::Availability;
use super::output_on::OutputOnState;
use super::sources::PlexSignIn;
use super::{Browser, Item, Note, Section, SideEntry, Source, ViewPrefs};
use crate::amp::AmpSettings;
use crate::cache::{EpisodeState, PinRow};
use crate::cast::Target;
use crate::config::{AppearanceConfig, Station};
use crate::control::wire::WirePath;
use crate::eq::{EqSettings, OutputDevice};
use crate::library::service::ServiceStatus;
use crate::library::{GenreRow, scope::Pick};
use crate::player::Snapshot;
use crate::podcast::PodStatus;
use crate::queue::{EntryId, QueueNews};
use crate::remote::ServerConfig;
use crate::remote::dlna::Found;

/// In a [`Browser`] method that does something: on a controller, have
/// the app on the other device do it instead.
macro_rules! far {
    ($b:ident, $cmd:ident { $($arg:ident $(: $v:expr)?),* }) => {
        if $b.far.is_some() {
            return $b.ask($crate::browse::far::Cmd::$cmd { $($arg $(: $v)?),* });
        }
    };
}

/// The same for one that only asks something. The answer's kept until
/// something changes over there.
macro_rules! far_look {
    ($b:ident, $cmd:ident { $($arg:ident $(: $v:expr)?),* }) => {
        if $b.far.is_some() {
            return $b.look($crate::browse::far::Cmd::$cmd { $($arg $(: $v)?),* });
        }
    };
}

pub(super) mod answer;
mod calling;
mod calls;
mod controlled;
mod finding;
mod heard;
pub(super) mod mirror;
mod remote_settings;

pub use answer::Answering;
pub(super) use calling::Call;
pub use calling::Called;
pub use calls::{Cmd, Need};
pub use heard::Heard;
pub use mirror::Far;

/// A list longer than this doesn't come with the answer to a command, which
/// the controller's window is waiting for. It follows on its own, and
/// the window shows placeholder rows until it's in.
const BIG: usize = 600;

/// What a controller that shows the whole app sends along with a command,
/// or on its own to ask what's new: what it has already.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sync {
    pub seen: Seen,
    /// Rows it still has from views it left, by [`Seen::level`], so going
    /// back to a list of 80,000 songs doesn't fetch them all again.
    #[serde(default)]
    pub have: Vec<u64>,
    /// Which rows the command is about, for one that works on those.
    #[serde(default)]
    pub cursor: Option<Cursor>,
    /// It's showing waveforms: have them made, and send the playing one's.
    #[serde(default)]
    pub waves: bool,
}

/// What the controller's copy is up to date with, so only what's changed
/// since is sent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// Which run of the other player the rest of this is about.
    pub boot: u64,
    pub main: u64,
    pub side: u64,
    pub level: u64,
    pub away: u64,
    /// The queue's version, and its newest entry.
    pub queue: (u64, EntryId),
    pub note: u64,
}

/// The rows picked in the controller's view, and which view that is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cursor {
    pub section: Section,
    pub source: Option<Source>,
    /// The rows it was showing, by [`Seen::level`].
    pub level: u64,
    pub selected: usize,
    /// The selected row, to find it again in rows that have moved.
    pub key: Option<String>,
    pub marked: Runs,
    pub anchor: Option<usize>,
}

/// Rows by their places, as runs of them: picking a whole long list is
/// one run, not a name for every row.
pub type Runs = Vec<(usize, usize)>;

/// The answer to a [`Sync`]: what the command gave, and what's new.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Reply {
    pub boot: u64,
    /// Goes up with each, so one that was overtaken can be left out.
    pub seq: u64,
    pub ret: Value,
    /// Why the command wasn't done.
    pub refused: Option<String>,
    pub snap: Snapshot,
    pub queue: Option<QueueNews>,
    pub main: Option<(u64, Box<Main>)>,
    pub side: Option<(u64, Side)>,
    pub level: Option<LevelNews>,
    pub away: Option<Availability>,
    pub notes: Vec<(u64, Note)>,
    /// The number of the newest note there is.
    pub noted: u64,
    /// Where the command left the selection.
    pub pick: Option<Picked>,
    /// Something is too long to have waited for: ask again for it.
    pub more: bool,
    /// DLNA servers a search this controller asked for has found.
    pub dlna: Option<Vec<Found>>,
    /// A page to open where the person is: a sign-in this controller
    /// asked for.
    pub page: Option<String>,
    /// The new code, when this command made one.
    pub code: Option<String>,
    /// This command turned remote control off: it's the last answer.
    pub off: bool,
}

impl Reply {
    /// Something changed, apart from where the song is.
    pub fn is_news(&self) -> bool {
        self.queue.is_some()
            || self.main.is_some()
            || self.side.is_some()
            || self.level.is_some()
            || self.away.is_some()
            || !self.notes.is_empty()
    }
}

/// The open view's rows.
#[derive(Debug, Serialize, Deserialize)]
pub struct LevelNews {
    pub rev: u64,
    /// None when the controller said it still has them.
    pub items: Option<Vec<Item>>,
    /// Or only these changed in the ones it shows, by their places: after
    /// each song, one play count in a list of 80,000.
    pub changed: Vec<(usize, Item)>,
    pub pick: Picked,
}

/// The selection in the open view.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Picked {
    pub selected: usize,
    pub marked: Runs,
    pub anchor: Option<usize>,
}

/// The sidebar, and what's going on in the background: apart from the
/// rest, since a scan moves it several times a second.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Side {
    pub entries: Vec<SideEntry>,
    pub sel: usize,
    pub library: Option<ServiceStatus>,
    pub podcasts: Option<PodStatus>,
}

/// Which parts of the app the other player is running with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Has {
    pub library: bool,
    pub cache: bool,
    pub mixes: bool,
    pub servers: bool,
    pub ipod: bool,
}

/// Everything else a front end draws, apart from the rows. Small enough
/// to send whole whenever any of it changes. No password, token or key is
/// in here: a front end never shows one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Main {
    /// The app's own count of its changes, so answers kept from before
    /// one aren't used after it.
    pub generation: u64,
    pub has: Has,
    // Where it is.
    pub section: Section,
    /// The levels open, from the top: title, and where its rows are from.
    pub open: Vec<(String, Source)>,
    pub forward: bool,
    pub loading: bool,
    pub view_error: Option<String>,
    pub prefs: ViewPrefs,
    pub settings_filter: String,
    pub undo: Option<String>,
    // What's marked and playing.
    pub genre_marks: Vec<GenreRow>,
    pub mix: Option<MixRun>,
    pub loved: Option<bool>,
    pub podcast_tempo: f64,
    pub podcast_trim: bool,
    pub lyrics: Option<LyricsView>,
    /// The playing song's waveform, while a controller shows it.
    #[serde(default)]
    pub wave: Option<Vec<u8>>,
    pub eq: SoundState<EqSettings>,
    pub amp: SoundState<AmpSettings>,
    // Downloads.
    pub pins: Vec<PinRow>,
    pub paused: bool,
    pub episodes: BTreeMap<i64, EpisodeState>,
    // The parts of its config a front end looks at.
    pub scope: Pick,
    pub folders: Vec<WirePath>,
    pub servers: Vec<ServerConfig>,
    pub stations: Vec<Station>,
    pub lyrics_center: bool,
    pub channel_on: bool,
    pub limiter: (bool, f64),
    pub snapcast: Option<String>,
    pub appearance: AppearanceConfig,
    /// What the System theme looks like there.
    pub system_colors: Option<Vec<i32>>,
    /// What it's called.
    pub name: String,
    pub stream_to_controller: bool,
    // Pickers.
    pub cast: CastState,
    pub plex: (u64, Option<PlexSignIn>),
    /// Answers the front end is about to ask for, to save it the trips.
    pub facts: Vec<(Cmd, Value)>,
}

/// Devices to play on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CastState {
    pub generation: u64,
    pub controllers: Vec<Target>,
    pub found: Vec<Target>,
    pub looking: bool,
    /// Those of them that take a code nobody has given yet.
    pub locked: Vec<String>,
    /// The PatinaPlayers among them, with where they are now.
    pub players: Vec<Target>,
    /// Who plays on the controlled device from another one.
    pub guest: Option<String>,
    /// All it has played on before, by address. One from before 5.4
    /// doesn't say.
    #[serde(default)]
    pub known: Vec<String>,
    /// Its rooms.
    #[serde(default)]
    pub output_on: OutputOnState,
}

/// The EQ or the amp: what plays, the preset it's from, whose it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoundState<T> {
    pub active: T,
    pub loaded: Option<T>,
    pub device: Option<OutputDevice>,
    pub linked: Option<String>,
}
