//! Between the Slint window and the shared Browser: turns Browser state
//! into the models the window draws, and every click and key into a
//! Browser or player call. Nothing here decides what an action means for
//! the library or queue; that's patina-core's job, shared with the TUI.
//!
//! Each part of the window has a file of its own in this folder (the
//! rows, the sidebar, the EQ panel, choosing a cover, the keyboard...);
//! this one holds the state they share and makes it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use patina_core::browse::covers::{CoverKind, CoverTarget};
use patina_core::browse::info::{InfoTarget, InfoView};
use patina_core::browse::{
    Activated, Browser, Change, Control, ExportKind, Item, Key as SettingKey, ListAction,
    MINI_PLAYER, Note, PlexSignIn, Section, SideEntry, Source, fmt_duration, fmt_length,
};
use patina_core::config::Theme;
use patina_core::library::PlaylistRow;
use patina_core::remote::ServerState;
use patina_core::track::MediaKind;
use patina_core::{Command, Event, PlayState, Repeat, Snapshot, TrackInfo};
use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::art::{ArtCache, HUGE, LARGE, Req, THUMB};
use crate::desktop::Action;
use crate::platform::{self, Picked, Prompt, PromptEvent, PromptField};
use crate::{
    AmpKnob, AmpUnit, AppWindow, ChainRow, CoverPick, EqBand, Hero, Icons, InfoRow, MiniInk, P,
    Place, QueueRow, RoomLine, Rooms, Row, SheetItem, SideItem, SmartRule, SourceRow, TagField,
    Tint, Ui, VolumeState, WallInk,
};
use patina_core::dsp::amp::Kind as AmpKind;
use patina_core::eq::Mode as EqMode;
use patina_core::library::HEARTED;

mod actions;
mod amp_panel;
mod backdrop;
mod chrome;
mod controlling;
mod cover_choice;
mod cover_color;
mod cover_palette;
mod desktop_panels;
mod dialogs;
mod eq_panel;
mod file_pickers;
mod grid;
mod info_panel;
mod install;
mod keys;
mod lyrics;
mod menu_target;
mod mini;
mod mini_colors;
mod mini_queue;
mod notes;
mod now_playing;
mod other_devices;
mod output_on;
mod places;
mod playback;
mod playlist_files;
mod prompts;
mod queue_panel;
mod remote_menu;
mod row_art;
mod row_menu;
mod rows;
mod scrubber;
mod search;
mod selection;
mod settings_page;
mod sheet;
mod sidebar;
mod sleep;
mod smart_edit;
mod source_menu;
mod sources;
mod tag_form;
mod tick;
mod up_next;
mod view;
mod visualizer;
mod volume;
mod wall;
mod wall_colors;

use controlling::Home;
use cover_color::*;
use file_pickers::*;
pub use install::install;
use menu_target::*;
use mini::Mini;
use mini_queue::QueuePart;
use places::*;
use rows::*;
use scrubber::*;
use search::*;
use sidebar::*;
use smart_edit::*;
use source_menu::SourceAt;
use tag_form::TagEdit;
use visualizer::*;

enum Dlg {
    None,
    /// Picking one of a setting's choices, by their values.
    Choose(SettingKey, Vec<String>),
    /// Typing a setting's value.
    SetValue(SettingKey),
    /// Naming an EQ preset.
    EqSave,
    /// Naming an amp stack preset.
    AmpSave,
    /// Typing the path of an EQ file, when there's no file picker.
    EqImportPath,
    AddFolder,
    NewPlaylist(Vec<PathBuf>),
    RenamePlaylist(i64),
    RenameMix(i64),
    Station(Option<usize>),
    Feed,
    /// Adding a server, or editing the one with this name.
    Server(Option<String>),
    /// Renaming a DLNA server, which has nothing else to edit.
    RenameServer(String),
    /// Picking one of the DLNA servers a search found.
    Dlna(Vec<patina_core::remote::dlna::Found>),
    /// Picking the source to browse.
    Scope(Vec<patina_core::library::scope::Pick>),
    /// The Plex sign-in code, and plex.tv/link with it filled in.
    PlexCode(String),
    /// Servers on the Plex account, by machine id.
    PlexChoose(Vec<String>),
    /// A Plex server by address and token.
    AddPlex,
    /// Where to save a copy of the library.
    Backup,
    AddIcecast,
    /// A new smart playlist: its name and its query.
    SmartNew,
    /// Changing one.
    SmartEdit(i64),
    /// Where to write a playlist file (the selection's or the queue's),
    /// or a smart playlist's rules.
    Export(ExportKind),
    /// The path of a playlist file to read, when there's no file picker.
    ImportPath,
    /// Other words to search for a cover or an artist's picture with.
    CoverTerms(CoverTarget),
    /// The sleep timer's own time.
    Sleep,
    /// The paths, the servers offering "New playlist on…", the playlists.
    Pick(Vec<PathBuf>, Vec<String>, Vec<PlaylistRow>),
    /// Naming a new playlist on a server.
    ServerPlaylist(String, Vec<PathBuf>),
    Confirm(Confirm),
    Help,
    /// Picking a cover found online.
    Covers,
    /// The smart playlist editor's rows (dialog 6).
    SmartRows,
    /// The tags of a song or an album (dialog 8).
    Tags(TagEdit),
    /// Where to play: this device, or one found on the network.
    Cast(Vec<CastRow>),
    /// Typing a snapserver's address.
    CastSnapcast,
    /// Picking a player to control.
    Players(Vec<PlayerRow>),
    /// The code for the player at this address, with its name.
    PlayerCode(String, String),
    /// Typing a player's address and code.
    PlayerAddr,
    /// The remote button's list.
    Remote(Vec<remote_menu::RemoteRow>),
    /// Where this device's own sound goes, while the window shows another
    /// player.
    Own(Vec<remote_menu::OwnRow>),
    /// The code of a device to play on, for this device's own player or
    /// the one on screen.
    PlayCode(patina_core::cast::Target, bool),
    /// Typing the address and code of one.
    PlayAddr,
    /// Output On's panel (dialog 9).
    Rooms,
    /// The code of a device to check there, and typing the address and
    /// code of one.
    RoomCode(patina_core::cast::Target),
    RoomAddr,
}

/// A row of the Play on picker.
#[derive(Clone)]
enum CastRow {
    Here,
    To(patina_core::cast::Target),
    Looking,
    /// A PatinaPlayer, by address.
    Patina,
    Snapcast,
    /// Where this device's own sound goes, while another one is controlled.
    OwnSound,
}

/// A row of the player picker.
#[derive(Clone)]
enum PlayerRow {
    Found(patina_core::control::Found),
    Looking,
    Type,
}

enum Confirm {
    /// A settings change that needs a yes first (bit-perfect).
    Setting(SettingKey, Change),
    RemoveFolder(PathBuf),
    DeletePlaylist(i64),
    Unsubscribe(String),
    RemoveServer(String),
    ClearCache,
    IpodRemove(patina_core::browse::ipod::IpodRow),
}

pub struct State {
    /// The app the window shows: this device's own, or the one of the
    /// player being controlled.
    b: Browser,
    /// This device's own, while `b` is another one's.
    home: Option<Home>,
    art: ArtCache,
    snap: Snapshot,
    rows: Rc<VecModel<Row>>,
    /// The EQ panel's band handles. Kept and updated in place, so a handle
    /// being dragged isn't torn down under the pointer.
    eq_bands: Rc<VecModel<EqBand>>,
    /// What's in Favorites, read once per rebuild of the rows.
    fav_keys: std::collections::HashSet<(patina_core::library::marks::FavKind, Vec<u8>)>,
    /// The lyrics as last shown, so the list is only replaced on change.
    lyrics_shown: (Vec<String>, i32),
    /// The Info page: what it's about, and whether it follows the song
    /// playing (opened from Now Playing).
    info: Option<(InfoTarget, bool)>,
    /// What the touch menu is open on.
    menu_on: Option<MenuOn>,
    /// What each sidebar row stands for, folded groups left out.
    side_map: Vec<SideTarget>,
    /// The rack: a row per unit, and each unit's knobs in a model of its
    /// own, updated in place so a knob being dragged keeps its grip.
    amp_units: Rc<VecModel<AmpUnit>>,
    amp_knobs: Vec<Rc<VecModel<AmpKnob>>>,
    amp_kinds: Vec<AmpKind>,
    side: Rc<VecModel<SideItem>>,
    /// The same, sorted for the layouts without a sidebar.
    words: Rc<VecModel<Place>>,
    places: Rc<VecModel<Place>>,
    /// The library section last open, for the Library tab.
    library_section: Section,
    /// The page Up next was opened from, in the library or not.
    page_before: Section,
    /// A seek the player may not have done yet: the song, where to, and when.
    seeking: Option<(Option<patina_core::queue::EntryId>, Duration, Instant)>,
    /// The source menu, and what each row is.
    source_rows: Rc<VecModel<SourceRow>>,
    source_at: Vec<SourceAt>,
    queue: Rc<VecModel<QueueRow>>,
    /// The parts of it either side of the song playing.
    queue_before: Rc<QueuePart>,
    queue_after: Rc<QueuePart>,
    queue_up_next: Rc<QueuePart>,
    mini: Mini,
    crumbs: Rc<VecModel<SharedString>>,
    columns: Rc<VecModel<SharedString>>,
    actions: Rc<VecModel<SharedString>>,
    action_labels: Rc<VecModel<SharedString>>,
    /// On a phone: the view's first two actions stay as buttons, the rest
    /// go in a "…" menu. These are the rest.
    more_actions: Rc<VecModel<SharedString>>,
    more_labels: Rc<VecModel<SharedString>>,
    /// The letter scrubber: its letters, and the row each starts at.
    scrub_letters: Rc<VecModel<SharedString>>,
    scrub_rows: Rc<VecModel<i32>>,
    dlg_items: Rc<VecModel<SharedString>>,
    queue_servers: Rc<VecModel<SharedString>>,
    last_gen: u64,
    last_queue_ver: u64,
    /// Whether the sidebar was last drawn with Now Playing open, so it's
    /// redrawn when the page opens or closes from the bottom bar or Esc.
    np_shown: bool,
    /// Whether the sidebar's rows are those for icons only.
    side_icons: bool,
    /// Identity of the open level, to scroll back to the top on change.
    level_key: String,
    queue_sel: usize,
    follow: bool,
    dlg: Dlg,
    /// The Plex sign-in as last shown.
    plex_shown: u64,
    /// Android's system bars as last set, in pixels.
    /// The system bars as last sent to the window, and the scale they were
    /// worked out at.
    insets: [i32; 4],
    insets_scale: f32,
    /// A backup or an export on its way through the save dialog: a note,
    /// or an error.
    backup: Option<crossbeam_channel::Receiver<Result<Option<String>, String>>>,
    /// The Back being handled came from a swipe in from the left.
    back_from_left: Rc<std::cell::Cell<bool>>,
    toast_until: Option<Instant>,
    /// The screen an Undo note was shown on: leaving it takes the note
    /// down (Ctrl+Z still works while the offer stands).
    toast_screen: Option<(Section, usize)>,
    /// Recent searches, newest first, kept in recent-searches.txt in the
    /// data folder. Offered under the search box while it's empty.
    recent: Vec<String>,
    recent_model: Rc<VecModel<SharedString>>,
    /// The search open in the view, while one is: kept as a recent search
    /// when the view moves on from it.
    search_q: Option<String>,
    /// Where each view was scrolled to (the list, the grid, the page), by
    /// level key, so going back lands where you were.
    scroll_mem: std::collections::HashMap<String, [f32; 3]>,
    /// The next view opened came from the sidebar: it starts at the top.
    fresh_view: bool,
    /// Art each row and queue entry would show. Only the rows on screen,
    /// plus a margin, actually get theirs, so a 5000-track queue or a
    /// 2000-album grid doesn't load (and keep reloading) every cover.
    row_art: Vec<Option<Req>>,
    /// The wall's covers, while an album is open over it.
    wall_art: Vec<Option<Req>>,
    queue_art: Vec<Option<Req>>,
    /// Row ranges that have art set right now.
    row_shown: Vec<Range<usize>>,
    /// The size those covers are.
    row_size: u32,
    /// The song whose cover the album page is waiting for.
    hero_wait: Option<PathBuf>,
    queue_shown: Vec<Range<usize>>,
    /// A native folder picker running on its own thread, and when it was
    /// opened.
    folder_pick: Option<(crossbeam_channel::Receiver<Picked>, Instant)>,
    /// An EQ file being picked to import.
    eq_pick: Option<(crossbeam_channel::Receiver<Picked>, Instant)>,
    /// The system's text dialog standing in for the window's (Android),
    /// by its id, and the next id to hand out.
    prompt_open: Option<u64>,
    prompt_seq: u64,
    /// The last one was answered but its text didn't take (a bad path, a
    /// station with no URL): the next one says why.
    prompt_retry: bool,
    /// The system's search box, while it's up.
    search_prompt: Option<u64>,
    /// When a row was last opened or played. A click this soon after is
    /// the second half of a double-click, from the habit of double-clicking:
    /// it would otherwise open whatever row the new list put under it.
    last_activate: Option<Instant>,
    /// The theme on screen, so a change in Settings redraws.
    theme: Option<Theme>,
    /// The System theme: when the system's colors were last asked for,
    /// and what was put on screen from them.
    system_checked: Option<Instant>,
    /// Car mode, as last asked, and when.
    driving: (bool, Option<Instant>),
    system_shown: Option<Option<crate::system_theme::SystemColors>>,
    /// The colors last sent to the home screen widget.
    widget_sent: Option<platform::WidgetColors>,
    /// MPRIS and the tray icon.
    desktop: crate::desktop::Desktop,
    /// What Back does with nowhere left to go back to (Android: send the
    /// app to the background, still playing). None leaves it unhandled.
    back_out: Option<Box<dyn Fn()>>,
    /// Closing the window hides it (there's a tray icon to come back
    /// from, and the setting says so). Read by the close handler.
    hide_on_close: Rc<std::cell::Cell<bool>>,
    /// Taps pick rows instead of opening them: a phone, after Select.
    marking: bool,
    queue_marking: bool,
    /// A playlist row, or a queue entry, lifted to move by a tap on its
    /// handle (a phone), waiting for a tap on where it goes.
    lifted: Option<usize>,
    queue_lifted: Option<usize>,
    /// The Now Playing page's sound chain.
    np_chain: Rc<VecModel<ChainRow>>,
    /// A playlist file being picked to import.
    import_pick: Option<(crossbeam_channel::Receiver<Picked>, Instant)>,
    /// Rows were picked or let go of: their marks need redrawing.
    marks_dirty: bool,
    /// The album grid's tiles near the screen, a slice of `rows` from
    /// `grid_base` on. The grid builds only these.
    grid_rows: Rc<VecModel<Row>>,
    grid_base: usize,
    /// The sidebar as last drawn, by the browser's sidebar generation.
    last_side_gen: u64,
    /// What the rows were last built from: the level, its items' revision
    /// and everything else a row shows. While it's the same, a new song
    /// only moves the playing mark instead of every row being built again.
    rows_sig: Option<(String, u64, u64)>,
    /// The song the rows last marked as playing.
    rows_playing: Option<PathBuf>,
    /// The last two big lists' rows, to show again without building them.
    rows_cache: Vec<RowsCache>,
    /// Each queue entry's row as last drawn, by id and revision, to reuse
    /// while the entry hasn't changed, and what greyed out then.
    queue_rows: HashMap<patina_core::queue::EntryId, (u64, QueueRow)>,
    queue_decor: u64,
    /// The rows there now, to leave alone while the queue is the same.
    queue_built: Option<queue_panel::QueueBuilt>,
    /// Drives the visualizer; only runs while there's one to draw.
    vis_timer: Rc<Timer>,
    /// The cover picker: what it's for and what's been found.
    covers: CoverPicker,
    covers_model: Rc<VecModel<CoverPick>>,
    /// An image being picked for a cover, and the album it's for.
    cover_file_pick: Option<(crossbeam_channel::Receiver<Picked>, CoverTarget)>,
    /// The blurred cover behind Now Playing, by the song (or none) and
    /// whether its cover had arrived. None: to be made again, whatever is
    /// playing.
    blur_key: Option<(Option<PathBuf>, bool)>,
    /// The playing song's cover, to take its colors from.
    np_cover: Option<slint::Image>,
    /// The album open on the Record Wall, and whether its cover is in.
    poster: Option<(String, bool)>,
    /// What the backdrop and the cover accent were made for: whether each
    /// is on, the theme's ground color, and whether the Minimal Mini
    /// Player was up.
    look_flags: (bool, bool, u32, u8, i32, bool),
    /// Placeholder rows went up for a section still to be read.
    loading_shown: bool,
    /// The cast and player pickers, as last filled: redrawn when a search
    /// finishes while they're open.
    cast_shown: u64,
    players_shown: u64,
    /// Output On: its rows, and what they were filled from.
    rooms: Rc<VecModel<RoomLine>>,
    rooms_at: Vec<Option<String>>,
    rooms_shown: u64,
    /// Remote control starts with the app, once the other player answers.
    starting: bool,
    /// The smart playlist editor, while it's open as rows.
    smart_edit: Option<SmartEdit>,
    /// Now Playing's visualizer: the analyzer and its bars' model.
    vis: patina_core::visual::Analyzer,
    vis_bars: Rc<VecModel<f32>>,
    /// The frame that's drawn, and whether the one after was the same.
    vis_last: patina_core::visual::Frame,
    vis_still: bool,
}

/// The cover picker's search, running off the window's thread.
#[derive(Default)]
struct CoverPicker {
    target: Option<CoverTarget>,
    found: Vec<patina_core::cover::Found>,
    /// One for as long as the app runs: a cover picked earlier can still be
    /// downloading when the next search starts.
    line: Option<(
        crossbeam_channel::Sender<CoverMsg>,
        crossbeam_channel::Receiver<CoverMsg>,
    )>,
    /// Bumped per search, so answers from an earlier one are dropped.
    seq: u64,
}

enum CoverMsg {
    /// What was found, without pictures yet.
    Found(u64, Vec<patina_core::cover::Found>),
    /// One thumbnail, by its place in the list; None if it wouldn't load.
    Thumb(u64, usize, Option<image::RgbaImage>),
    /// Every thumbnail is in.
    Done(u64),
    /// The picked picture is saved, or why not.
    Saved(Result<(patina_core::cover::Saved, CoverTarget), String>),
}

/// What a row's columns show, which depends on the list it's in.
#[derive(Clone, Copy, PartialEq)]
enum RowCtx {
    Plain,
    /// Inside an album: track numbers, and plays instead of the album.
    Album,
    /// A listening-stats list: plays on the right.
    Ranked,
}

/// The kawaii themes' Japanese names for the sidebar, in kana so they stay
/// in the bundled rounded font.
fn jp_section(s: Section) -> &'static str {
    match s {
        Section::Folders => "フォルダ",
        Section::Artists => "アーティスト",
        Section::Albums => "アルバム",
        Section::Songs => "きょく",
        Section::Genres => "ジャンル",
        Section::Playlists => "プレイリスト",
        Section::Radio => "ラジオ",
        Section::Podcasts => "ポッドキャスト",
        Section::Queue => "キュー",
        Section::Downloads => "ダウンロード",
        Section::Settings => "せってい",
        Section::Eq => "イコライザー",
        Section::Amp => "アンプ",
        Section::MostListened => "いちばん",
        Section::TopAlbums => "ベスト",
        Section::TopArtists => "スター",
        Section::ByMonth => "つきごと",
        Section::History => "さいきん",
        Section::Ipod => "アイポッド",
        Section::Plex => "プレックス",
        Section::MusicServers => "サーバー",
        Section::Dlna => "ディーエルエヌエー",
        Section::Icecast => "アイスキャスト",
        Section::Snapcast => "スナップキャスト",
    }
}

fn jp_label(l: &str) -> &'static str {
    match l {
        "Listening" => "きいた",
        "Sources" => "ソース",
        "Play on" => "ながす",
        _ => "",
    }
}

fn plays(n: i64) -> String {
    format!("{n} play{}", s_(n))
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn s_(n: i64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Civil date (UTC) from Unix seconds, for episode rows.
fn date(ts: i64) -> String {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

impl State {
    fn new(b: Browser, hide_on_close: Rc<std::cell::Cell<bool>>) -> Self {
        let desktop = crate::desktop::Desktop::start(b.heard(), b.config.desktop.tray);
        if b.config.desktop.menu_entry
            && let Err(e) = patina_core::menu_entry::add()
        {
            log::warn!("the app menu's entry: {e}");
        }
        let queue: Rc<VecModel<QueueRow>> = Rc::default();
        Self {
            b,
            home: None,
            art: ArtCache::new(None),
            snap: Snapshot::default(),
            rows: Rc::new(VecModel::default()),
            eq_bands: Rc::new(VecModel::default()),
            fav_keys: Default::default(),
            lyrics_shown: (Vec::new(), -1),
            info: None,
            menu_on: None,
            side_map: Vec::new(),
            amp_units: Rc::new(VecModel::default()),
            amp_knobs: Vec::new(),
            amp_kinds: Vec::new(),
            side: Rc::new(VecModel::default()),
            words: Rc::default(),
            places: Rc::default(),
            library_section: Section::Albums,
            page_before: Section::Albums,
            seeking: None,
            source_rows: Rc::default(),
            source_at: Vec::new(),
            queue_before: QueuePart::new(queue.clone(), true),
            queue_after: QueuePart::new(queue.clone(), false),
            queue_up_next: QueuePart::new(queue.clone(), false),
            queue,
            mini: Mini::default(),
            crumbs: Rc::new(VecModel::default()),
            columns: Rc::new(VecModel::default()),
            actions: Rc::new(VecModel::default()),
            action_labels: Rc::new(VecModel::default()),
            more_actions: Rc::new(VecModel::default()),
            more_labels: Rc::new(VecModel::default()),
            scrub_letters: Rc::new(VecModel::default()),
            scrub_rows: Rc::new(VecModel::default()),
            dlg_items: Rc::new(VecModel::default()),
            queue_servers: Rc::new(VecModel::default()),
            last_gen: u64::MAX,
            last_queue_ver: u64::MAX,
            np_shown: false,
            side_icons: false,
            level_key: String::new(),
            queue_sel: 0,
            follow: true,
            dlg: Dlg::None,
            plex_shown: 0,
            insets: [0; 4],
            insets_scale: 0.0,
            backup: None,
            back_from_left: Rc::default(),
            toast_until: None,
            toast_screen: None,
            recent: load_recent(),
            recent_model: Rc::new(VecModel::default()),
            search_q: None,
            scroll_mem: std::collections::HashMap::new(),
            fresh_view: false,
            row_art: Vec::new(),
            wall_art: Vec::new(),
            queue_art: Vec::new(),
            row_shown: Vec::new(),
            row_size: THUMB,
            hero_wait: None,
            queue_shown: Vec::new(),
            folder_pick: None,
            eq_pick: None,
            prompt_open: None,
            prompt_seq: 0,
            prompt_retry: false,
            search_prompt: None,
            last_activate: None,
            theme: None,
            system_checked: None,
            driving: (false, None),
            system_shown: None,
            widget_sent: None,
            desktop,
            back_out: None,
            hide_on_close,
            marking: false,
            queue_marking: false,
            lifted: None,
            queue_lifted: None,
            np_chain: Rc::new(VecModel::default()),
            import_pick: None,
            marks_dirty: false,
            grid_rows: Rc::new(VecModel::default()),
            grid_base: 0,
            last_side_gen: u64::MAX,
            rows_sig: None,
            rows_playing: None,
            rows_cache: Vec::new(),
            queue_rows: HashMap::new(),
            queue_decor: 0,
            queue_built: None,
            vis_timer: Rc::new(Timer::default()),
            covers: CoverPicker::default(),
            covers_model: Rc::new(VecModel::default()),
            cover_file_pick: None,
            np_cover: None,
            blur_key: None,
            poster: None,
            look_flags: (false, false, 0, 0, 0, false),
            loading_shown: false,
            cast_shown: u64::MAX,
            players_shown: u64::MAX,
            rooms: Rc::new(VecModel::default()),
            rooms_at: Vec::new(),
            rooms_shown: u64::MAX,
            starting: false,
            smart_edit: None,
            vis: patina_core::visual::Analyzer::new(VIS_BARS),
            vis_bars: Rc::new(VecModel::default()),
            vis_last: Default::default(),
            vis_still: false,
        }
    }

    fn art_req(item: &Item) -> Option<Req> {
        match item {
            Item::Track(t) => Some(Req::Track(t.path.clone())),
            Item::Album(a) => a.cover_track.clone().map(Req::Track),
            Item::Dir { path, .. } | Item::Root { path, .. } => Some(Req::Dir(path.clone())),
            Item::Artist(a) => Some(Req::Artist(a.name.clone())),
            Item::Station { station, .. } => {
                Some(Req::Track(patina_core::station_art::path(&station.url)))
            }
            _ => None,
        }
    }

    fn playing_path(&self) -> Option<PathBuf> {
        self.snap.track.as_ref().and_then(|t| t.art_path())
    }
}

fn is_touch(ui: &AppWindow) -> bool {
    ui.global::<Ui>().get_touch()
}

fn open_text(
    ui: &AppWindow,
    title: &str,
    label1: &str,
    text1: &str,
    second: Option<(&str, &str)>,
    ok: &str,
) {
    ui.set_dlg_title(ss(title));
    ui.set_dlg_label1(ss(label1));
    ui.set_dlg_text1(ss(text1));
    ui.set_dlg_two_fields(second.is_some());
    ui.set_dlg_four_fields(false);
    ui.set_dlg_three_fields(false);
    let (l2, t2) = second.unwrap_or(("", ""));
    ui.set_dlg_label2(ss(l2));
    ui.set_dlg_text2(ss(t2));
    ui.set_dlg_ok(ss(ok));
    ui.set_dlg_note(SharedString::new());
    ui.set_dlg_note_warn(false);
    ui.set_dlg_alt(SharedString::new());
    ui.set_dialog(1);
}

/// Keeps the timer (and so the bridge) alive for the window's lifetime.
pub struct Bridge {
    _timer: Timer,
    _state: Rc<RefCell<State>>,
}

impl Bridge {
    /// What Back does once there's no level left to go back to.
    pub fn on_back_out(&self, f: impl Fn() + 'static) {
        self._state.borrow_mut().back_out = Some(Box::new(f));
    }

    /// The player heard on this device, for the platform glue around the
    /// window (Android's media session).
    pub fn heard(&self) -> patina_core::browse::far::Heard {
        self._state.borrow().heard().heard()
    }

    /// What another device plays on this one now, for the same.
    pub fn guest(&self) -> Option<patina_core::control::play_here::Playing> {
        self._state.borrow().home().plays_from()
    }

    /// Its cover, as a file, once it's here.
    pub fn guest_cover(&self, key: &str) -> Option<std::path::PathBuf> {
        self._state.borrow().home().guest_cover(key)
    }

    /// A button pressed on this device, for whoever plays on it.
    pub fn press_for_guest(&self, p: patina_core::control::play_here::Press) {
        self._state.borrow().home().press_for_guest(p);
    }

    /// Look through the library folders and feeds again, as the Rescan
    /// action does (Android, once the app may read music).
    pub fn rescan(&self) {
        self._state.borrow_mut().home_mut().rescan();
    }

    /// Save the queue to its server if it's a server's, then stop the
    /// player with a fade.
    pub fn shutdown(&self, fade_ms: u32) {
        let mut s = self._state.borrow_mut();
        s.b.let_go();
        patina_core::session::shutdown(s.home_mut(), fade_ms);
    }
}

/// Bring the window back from the tray, or forward from behind others.
fn show_window(ui: &AppWindow) {
    let _ = ui.window().show();
    ui.window().set_minimized(false);
    ui.invoke_focus_root();
}
