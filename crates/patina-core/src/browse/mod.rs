//! Browsing and every action you can take from a view, shared by the TUI
//! and the GUI. Frontends turn keys and clicks into calls on [`Browser`]
//! and draw what it holds; neither one decides what a key does to the
//! library, the queue or the config. That's how the two stay identical.

#[macro_use]
pub mod far;

pub mod amp;
pub mod auto;
pub mod by_month;
mod cast;
mod connections;
pub mod covers;
mod downloads;
pub mod eq;
pub mod info;
pub mod ipod;
pub mod lastfm;
mod leveling;
pub mod marks;
mod mixes;
pub mod model;
pub mod offline;
mod scope;
mod select;
mod servers;
pub mod settings;
mod sources;
pub mod undo;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::audio::output::BitPerfect;
use crate::audio::output::exclusive::{self, HwDevice};
use crate::config::{self, Config, Station};
use crate::control::wire;
use crate::library::podcasts::EpisodeRow;
use crate::library::{
    ArtistMode, HEARTED, LibEvent, Library, LibraryService, PlaylistRow, TrackRow,
};
use crate::podcast::{PodEvent, PodcastService};
use crate::remote::{RemoteService, ServerState, ServerStatus};
use crate::track::MediaKind;
use crate::{Command, Event, Player, TrackInfo};

pub use model::*;
pub use select::{ExportFile, ExportKind, NowPlaying, SmartCheck};
pub use settings::{Change, Control, Key, Setting, SettingsInfo};
pub use sources::{PlexChoice, PlexSignIn};

mod current_row;
mod folders;
mod go_to;
mod levels;
mod library_admin;
mod outputs;
mod play_here;
mod play_there;
mod playlists;
mod podcasts;
mod queue;
mod search;
mod setting_changes;
mod settings_view;
mod sidebar;
mod sorting;
mod stations;
pub mod tags;
mod waveform;
mod whole_view;

/// A message for the person, shown however the frontend shows them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Note {
    Info(String),
    Error(String),
}

/// A row in the sidebar.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SideEntry {
    Section(Section),
    /// A library folder root. `present` is false while it's missing (an
    /// unmounted drive), checked every few seconds rather than on every
    /// draw, since a stat on a dead network mount can hang.
    Source {
        #[serde(with = "crate::control::wire::path")]
        path: PathBuf,
        tracks: i64,
        present: bool,
        /// A music server's state; None for a local folder.
        server: Option<ServerState>,
    },
    /// A saved mix. Opening it plays it.
    Mix {
        id: i64,
        name: String,
    },
    /// A starred folder, album or artist. Opening it opens that.
    Favorite {
        id: i64,
        label: String,
        kind: crate::library::marks::FavKind,
    },
    Label(#[serde(deserialize_with = "crate::control::wire::fixed")] crate::control::wire::Fixed),
    Gap,
}

impl SideEntry {
    /// It opens the same thing, whatever else about it has changed.
    fn same_place(&self, other: &SideEntry) -> bool {
        match (self, other) {
            (SideEntry::Source { path: a, .. }, SideEntry::Source { path: b, .. }) => a == b,
            (SideEntry::Mix { id: a, .. }, SideEntry::Mix { id: b, .. })
            | (SideEntry::Favorite { id: a, .. }, SideEntry::Favorite { id: b, .. }) => a == b,
            _ => self == other,
        }
    }
}

/// What [`Browser::activate`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Activated {
    #[default]
    Nothing,
    Opened,
    Played,
}

/// Everything the browser needs at startup.
pub struct Startup {
    pub player: Player,
    pub lib: Option<Library>,
    pub service: Option<LibraryService>,
    pub pod: Option<PodcastService>,
    /// Music servers. None without the library.
    pub remote: Option<RemoteService>,
    /// The song cache and download queue. None without the library.
    pub cache: Option<crate::cache::CacheService>,
    /// Genre, artist and track mixes. None without the library.
    pub mixes: Option<crate::mix::MixService>,
    /// Loudness measuring for leveling. None without the library.
    pub level: Option<crate::level::LevelService>,
    /// Last.fm. None without the library, which holds the scrobble queue.
    pub scrobble: Option<crate::scrobble::ScrobbleService>,
    /// ListenBrainz. None without the library, which holds its queue.
    pub listenbrainz: Option<crate::listenbrainz::ListenBrainz>,
    /// The config as loaded. Settings edits it, and the file, together.
    pub config: Config,
    pub settings_info: SettingsInfo,
}

pub struct Browser {
    pub player: Player,
    pub lib: Option<Library>,
    pub service: Option<LibraryService>,
    pub pod: Option<PodcastService>,
    pub remote: Option<RemoteService>,
    pub cache: Option<crate::cache::CacheService>,
    pub mixes: Option<crate::mix::MixService>,
    pub level: Option<crate::level::LevelService>,
    pub scrobble: Option<crate::scrobble::ScrobbleService>,
    /// Whether the song playing is loved. None for no song, or radio.
    pub loved_now: Option<bool>,
    /// Love was clicked on this song, so Last.fm's earlier answer is stale.
    love_by_hand: bool,
    radio_song: Option<lastfm::RadioSong>,
    /// The EQ: what plays, presets, device links.
    pub eq: eq::EqState,
    pub amp: amp::AmpState,
    /// The songs last handed to the measuring thread.
    sent_ahead: (Vec<Vec<u8>>, bool),
    /// The playing song's waveform, while a front end shows one.
    waves: waveform::Waves,
    /// The mix playing, if one is.
    pub mix: Option<mixes::MixRun>,
    mix_runs: u64,
    /// Genres marked for a genre mix.
    pub genre_marks: Vec<crate::library::GenreRow>,
    /// The cache as of the last poll, for Downloads.
    pub cache_status: crate::cache::Status,
    /// The songs last handed to prefetch, so the same list isn't sent
    /// again on every queue event.
    sent_upcoming: Vec<crate::cache::SongKey>,
    /// What can play while a server is unreachable.
    pub avail: offline::Availability,
    /// Something changed that may change what greys out.
    avail_dirty: bool,
    /// The servers' status as of the last poll.
    pub servers: Vec<ServerStatus>,
    /// Server changes waiting to be redrawn, at most a couple a second
    /// while a big sync runs.
    servers_changed: Option<Instant>,
    queue_sync: servers::QueueSync,
    timeline: servers::TimelineSync,
    plex: sources::PlexState,
    backup_job: Option<Receiver<Result<String, String>>>,
    /// Tags being changed.
    tag_job: Option<Receiver<tags::Saved>>,
    /// Settings groups opened this session.
    settings_open: std::collections::HashSet<String>,
    /// Words Settings is narrowed to; empty for all of it.
    settings_filter: String,
    /// The last thing done that can be undone, and until when.
    undo: Option<(undo::Undo, std::time::Instant)>,
    /// What the note said it was.
    undo_label: String,
    snap: sources::SnapState,
    /// Where "Find DLNA servers" asks. The local network when unset.
    pub dlna_probe: Option<std::net::SocketAddr>,
    dlna: servers::DlnaSearch,
    pub section: Section,
    /// Drill-down stack per section, so switching away and back returns
    /// you to where you were.
    pub stacks: HashMap<Section, Vec<Level>>,
    /// Levels backed out of, per section, for a Forward button.
    forward: HashMap<Section, Vec<Source>>,
    pub prefs: ViewPrefs,
    pub config: Config,
    pub settings_info: SettingsInfo,
    /// Sound cards for the bit-perfect picker, looked up when Settings opens.
    devices: Vec<HwDevice>,
    /// Devices the shared output can play to, as last looked up.
    outputs: Vec<crate::audio::output::OutDevice>,
    pub sidebar: Vec<SideEntry>,
    pub sidebar_sel: usize,
    pub view_error: Option<String>,
    pub config_path: PathBuf,
    pub stations: Vec<Station>,
    pub feeds: Vec<String>,
    /// Podcast speed and trimming as last set. The player's snapshot lags a
    /// tick behind, so repeated changes build on these.
    pub podcast_tempo: f64,
    pub podcast_trim: bool,
    /// Station test results by URL.
    pub checks: HashMap<String, String>,
    check_tx: Sender<(String, String)>,
    check_rx: Receiver<(String, String)>,
    notes: Vec<Note>,
    /// Bumped whenever anything a view draws changes, so a frontend that
    /// keeps its own models (the GUI) knows when to rebuild them.
    generation: u64,
    /// Bumped when only the sidebar's status changes (a scan's or a
    /// sync's progress), which needs no view rebuilt.
    side_generation: u64,
    /// Sections whose levels are out of date, refreshed when next opened.
    /// Background changes (a sync, a scan) refresh only what's on screen.
    stale: HashSet<Section>,
    /// Devices found to play on, and the search for them.
    cast_found: Vec<crate::cast::Target>,
    cast_job: Option<Receiver<Vec<crate::cast::Target>>>,
    /// A snapserver just picked, being checked and set up.
    cast_check: Option<Receiver<Result<String, String>>>,
    /// Who's controlling this player, to play on, and the one that has the
    /// sound.
    controllers: Vec<crate::cast::Target>,
    lent: Option<cast::Lent>,
    /// It came back from one that may be there again soon.
    lapsed: Option<cast::Lapsed>,
    /// Another PatinaPlayer called on to play there, and the one this
    /// plays on.
    there_call: Option<play_there::Calling>,
    there: Option<play_there::There>,
    /// Plays what others send here, while they may, and who does.
    receiver: Option<Arc<crate::control::Receiver>>,
    guest: Option<play_here::Guest>,
    /// The output was set to another one: whatever plays here besides this
    /// player goes there too.
    output_moved: bool,
    moved_to: Option<crate::audio::output::OutputConfig>,
    /// Bumped when either list changes or a search starts or ends.
    pub cast_generation: u64,
    /// Other players controlling this one: the server, what it asks the
    /// browser to do, and the heart it reports.
    remote_server: Option<crate::control::Server>,
    remote_asks: (
        crossbeam_channel::Sender<crate::control::Ask>,
        Receiver<crate::control::Ask>,
    ),
    remote_waker: crate::control::Waker,
    /// This player is controlling another one ([`Self::go_over`]).
    away: Arc<AtomicBool>,
    /// What it was playing itself waits for that to be over.
    hushed: bool,
    /// Players found to control.
    control_found: Vec<crate::control::Found>,
    control_job: Option<Receiver<Vec<crate::control::Found>>>,
    call: Option<far::Call>,
    pub control_generation: u64,
    /// A section opened from the sidebar whose first build waits a moment,
    /// so the window can draw placeholder rows while it's read.
    pending: Option<Section>,
    /// Set by a front end that calls `finish_pending` on its next frame.
    /// Off, `switch_soon` builds right away like `switch`.
    pub defer_builds: bool,
    /// How long refreshing the open views took last time, so a long sync
    /// doesn't keep the window busy re-reading a huge list.
    pub(crate) refresh_cost: Duration,
    /// Devices being looked up for Settings, off the window's thread.
    devices_job: Option<Receiver<(Vec<HwDevice>, Vec<crate::audio::output::OutDevice>)>>,
    /// When the library roots were last checked for being there.
    roots_checked: Instant,
    /// The playing song's rating as last read, by its path.
    playing_rating: Option<(PathBuf, Option<u8>)>,
    lyrics: Option<marks::LyricsView>,
    lyrics_job: Option<marks::LyricsJob>,
    /// Queue entries picked for a multiple selection.
    pub queue_marks: HashSet<crate::queue::EntryId>,
    /// Where a range selection in the queue starts.
    queue_anchor: Option<usize>,
    /// ListenBrainz. None without the library or a token.
    pub listenbrainz: Option<crate::listenbrainz::ListenBrainz>,
    /// A connected iPod, as last looked for.
    pub ipod: crate::ipod::IpodState,
    /// Servers away, as the source scope last heard.
    scope_away: Vec<String>,
    /// Set when this stands for the app of a player on another device:
    /// what's here is a copy of what's there, and what's done goes there.
    far: Option<far::Far>,
    /// Albums and artists given a new picture, for the front end to load
    /// again.
    new_covers: Vec<covers::CoverTarget>,
    /// The system's colors on the device this is on, for the System theme,
    /// as its window has them. Kept for a controller, whose own are others.
    pub system_colors: Option<Vec<i32>>,
    /// The other way around: other players controlling this app.
    answering: far::Answering,
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// "Added 12 songs to \"Mix\"", with any left out because they were
/// already there.
pub fn added_note(added: usize, asked: usize, name: &str) -> String {
    let skipped = asked.saturating_sub(added);
    match (added, skipped) {
        (0, 1) => format!("That track is already in \"{name}\""),
        (0, _) => format!("All {} are already in \"{name}\"", count(asked)),
        (_, 0) => format!("Added {} to \"{name}\"", count(added)),
        _ => format!(
            "Added {} to \"{name}\", left out {skipped} already in it",
            count(added)
        ),
    }
}

/// Said when you try to play something whose server is away and that
/// isn't kept here.
const UNREACHABLE: &str = "Its server can't be reached right now, and it isn't kept here. Keep offline saves it for times like this.";

/// A list longer than this gets play counts changed in place rather than
/// read again after every song.
const BIG_LIST: usize = 2000;

pub fn count(n: usize) -> String {
    format!("{n} track{}", plural(n))
}

impl Browser {
    pub fn new(s: Startup) -> Self {
        let (check_tx, check_rx) = unbounded();
        let mut b = Self {
            player: s.player,
            lib: s.lib,
            service: s.service,
            pod: s.pod,
            remote: s.remote,
            cache_status: s.cache.as_ref().map(|c| c.status()).unwrap_or_default(),
            cache: s.cache,
            mixes: s.mixes,
            level: s.level,
            scrobble: s.scrobble,
            loved_now: None,
            love_by_hand: false,
            radio_song: None,
            eq: eq::EqState::new(
                s.config.eq.clone(),
                crate::eq::presets::Presets::new(
                    s.settings_info
                        .config_path
                        .parent()
                        .map(|d| d.join("presets").join("eq"))
                        .unwrap_or_else(crate::eq::presets::dir),
                ),
            ),
            amp: amp::AmpState::new(
                s.config.amp.clone(),
                crate::amp::Presets::new(
                    s.settings_info
                        .config_path
                        .parent()
                        .map(|d| d.join("presets").join("amp"))
                        .unwrap_or_else(crate::amp::dir),
                ),
            ),
            sent_ahead: Default::default(),
            waves: Default::default(),
            mix: None,
            mix_runs: 0,
            genre_marks: Vec::new(),
            sent_upcoming: Vec::new(),
            avail: offline::Availability::default(),
            avail_dirty: false,
            servers: Vec::new(),
            servers_changed: None,
            queue_sync: servers::QueueSync::default(),
            timeline: servers::TimelineSync::default(),
            plex: sources::PlexState::default(),
            settings_open: std::collections::HashSet::new(),
            settings_filter: String::new(),
            undo: None,
            undo_label: String::new(),
            backup_job: None,
            tag_job: None,
            snap: sources::SnapState::default(),
            dlna_probe: None,
            dlna: servers::DlnaSearch::default(),
            section: Section::Folders,
            stacks: HashMap::new(),
            forward: HashMap::new(),
            prefs: ViewPrefs::default(),
            sidebar: Vec::new(),
            sidebar_sel: 0,
            view_error: None,
            config_path: s.settings_info.config_path.clone(),
            stations: s.config.stations.clone(),
            feeds: s.config.podcasts.feeds.clone(),
            podcast_tempo: s.config.podcasts.speed,
            podcast_trim: s.config.podcasts.trim_silence,
            config: s.config,
            settings_info: s.settings_info,
            devices: Vec::new(),
            outputs: Vec::new(),
            checks: HashMap::new(),
            check_tx,
            check_rx,
            notes: Vec::new(),
            generation: 0,
            side_generation: 0,
            stale: HashSet::new(),
            pending: None,
            defer_builds: false,
            cast_found: Vec::new(),
            cast_job: None,
            cast_check: None,
            controllers: Vec::new(),
            lent: None,
            lapsed: None,
            there_call: None,
            there: None,
            receiver: None,
            guest: None,
            output_moved: false,
            moved_to: None,
            cast_generation: 0,
            remote_server: None,
            remote_asks: unbounded(),
            remote_waker: Default::default(),
            away: Arc::default(),
            hushed: false,
            control_found: Vec::new(),
            control_job: None,
            call: None,
            control_generation: 0,
            refresh_cost: Duration::ZERO,
            devices_job: None,
            roots_checked: Instant::now(),
            playing_rating: None,
            lyrics: None,
            lyrics_job: None,
            queue_marks: HashSet::new(),
            queue_anchor: None,
            listenbrainz: s.listenbrainz,
            ipod: crate::ipod::IpodState::default(),
            scope_away: Vec::new(),
            far: None,
            new_covers: Vec::new(),
            system_colors: None,
            answering: far::Answering::default(),
        };
        b.apply_scope();
        b.rebuild_sidebar();
        b.apply_remote_control();
        b
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn touch(&mut self) {
        self.generation += 1;
        self.side_generation += 1;
    }

    /// Bumped when the sidebar changes. Every [`Self::generation`] bump
    /// counts as one too; this one also moves on its own when only the
    /// sidebar's status lines changed.
    pub fn side_generation(&self) -> u64 {
        self.side_generation
    }

    fn touch_side(&mut self) {
        self.side_generation += 1;
    }

    /// Start the sleep timer, or with `None`, turn it off, and say so.
    pub fn set_sleep(&mut self, t: Option<crate::sleep::SleepTimer>) {
        far!(self, SetSleep { t });
        self.player.send(crate::player::Command::SetSleep(t));
        match t {
            Some(t) => self.note(t.describe()),
            None => self.note("Sleep timer off"),
        }
    }

    /// Read what was typed for the sleep timer and start it. Empty turns
    /// it off.
    pub fn set_sleep_text(&mut self, text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            self.set_sleep(None);
            return Ok(());
        }
        let t = crate::sleep::parse(text)?;
        self.set_sleep(Some(t));
        Ok(())
    }

    pub fn note(&mut self, msg: impl Into<String>) {
        self.notes.push(Note::Info(msg.into()));
    }

    pub fn error(&mut self, msg: impl Into<String>) {
        self.notes.push(Note::Error(msg.into()));
    }

    /// Messages since the last call.
    pub fn take_notes(&mut self) -> Vec<Note> {
        self.log_notes();
        self.notes_taken();
        std::mem::take(&mut self.notes)
    }

    /// Handle everything the background threads reported. Returns the
    /// player's events, which frontends may want too (track changes).
    pub fn poll(&mut self) -> Vec<Event> {
        if self.far.is_some() {
            return self.poll_far();
        }
        self.build_for_controller();
        let events: Vec<Event> = self.player.events().try_iter().collect();
        let mut queue_moved = false;
        for ev in &events {
            if let Event::Error(e) = ev {
                self.error(e.clone());
            }
            if matches!(ev, Event::QueueChanged | Event::TrackChanged(_)) {
                self.touch();
                queue_moved = true;
            }
        }
        self.lastfm_events(&events);
        self.poll_lastfm();
        self.poll_mixes();
        if queue_moved {
            self.prune_queue_marks();
            self.feed_prefetch();
            self.feed_level();
            self.mix_tick();
        }
        self.poll_cache();
        self.poll_level();
        self.eq_tick();
        self.amp_tick();
        self.follow_lyrics();
        self.poll_lyrics();
        self.poll_ipod();
        self.poll_cast();
        self.poll_play_there();
        self.poll_play_here();
        self.move_others();
        self.poll_players();
        self.answer_controllers();
        self.poll_sources();
        self.poll_backup();
        self.poll_tags();
        for ev in &events {
            if let Event::Played(path) = ev {
                self.after_played(path);
            }
        }
        let mut changed = false;
        if let Some(svc) = &self.service {
            let evs: Vec<LibEvent> = svc.events().try_iter().collect();
            for ev in evs {
                match ev {
                    LibEvent::Changed(_) => changed = true,
                    LibEvent::Error(e) => self.notes.push(Note::Error(e)),
                    // Progress only moves the sidebar's count; rebuilding the
                    // open view for it made a big library crawl while it
                    // scanned.
                    LibEvent::Progress(_) => self.touch_side(),
                    LibEvent::Ready => self.touch(),
                }
            }
        }
        let mut pods_changed = false;
        if let Some(pod) = &self.pod {
            let evs: Vec<PodEvent> = pod.events().try_iter().collect();
            for ev in evs {
                match ev {
                    PodEvent::Updated => pods_changed = true,
                    PodEvent::Error(e) => self.notes.push(Note::Error(e)),
                }
            }
        }
        while let Ok((url, summary)) = self.check_rx.try_recv() {
            self.checks.insert(url, summary.clone());
            self.note(summary);
            self.refresh_or_stale(Section::Radio);
        }
        self.poll_devices();
        if self.roots_checked.elapsed() >= Duration::from_secs(5) {
            self.roots_checked = Instant::now();
            let mut flipped = false;
            for e in &mut self.sidebar {
                if let SideEntry::Source {
                    path,
                    present,
                    server: None,
                    ..
                } = e
                {
                    let now = path.is_dir();
                    flipped |= now != *present;
                    *present = now;
                }
            }
            if flipped {
                self.touch();
            }
        }
        let synced = self.poll_servers();
        if synced && let Some(c) = &self.cache {
            // Pins may stand for more songs now.
            c.resync();
        }
        changed |= synced;
        if changed {
            self.avail_dirty = true;
            self.refresh_visible();
            self.rebuild_sidebar();
        } else if pods_changed {
            self.refresh_or_stale(Section::Podcasts);
            self.refresh_or_stale(Section::Downloads);
        }
        if self.avail_dirty {
            self.avail_dirty = false;
            self.update_availability();
        }
        events
    }

    /// A song played to the end: its play count went up. Small lists are
    /// read again; a big one (every song, a huge folder) gets the count
    /// changed in place, since reading 85,000 songs again after every song
    /// stalls a phone for a second.
    fn after_played(&mut self, path: &std::path::Path) {
        for s in Section::STATS {
            self.refresh_or_stale(s);
        }
        if !Section::LISTS.contains(&self.section) {
            return;
        }
        let big = self.level().is_some_and(|l| l.items.len() > BIG_LIST);
        if !big {
            return self.refresh_current();
        }
        let album = self
            .level()
            .and_then(|l| {
                l.items.iter().find_map(|i| match i {
                    Item::Track(t) if t.path == path => Some(t.album_key.clone()),
                    _ => None,
                })
            })
            .or_else(|| {
                self.lib
                    .as_ref()
                    .and_then(|l| l.track_by_path(path).ok().flatten())
                    .map(|t| t.album_key)
            });
        self.change_rows(|it| {
            match it {
                Item::Track(t) if t.path == path => t.play_count += 1,
                Item::Album(a) if Some(&a.key) == album.as_ref() => a.play_count += 1,
                _ => return false,
            }
            true
        });
    }

    /// Change rows of the open list where they are. `change` says whether
    /// it changed the one it was given.
    fn change_rows(&mut self, change: impl Fn(&mut Item) -> bool) {
        let stack = self.stacks.get_mut(&self.section);
        let Some(l) = stack.and_then(|s| s.last_mut()) else {
            return;
        };
        let mut hit = Vec::new();
        for (i, it) in l.items.iter_mut().enumerate() {
            if change(it) {
                hit.push(i);
            }
        }
        if !hit.is_empty() {
            l.touch(hit);
            self.touch();
        }
    }
}
