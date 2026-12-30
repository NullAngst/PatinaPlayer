//! Every remote control command: the player's own (play, skip, volume)
//! and one for each thing a front end calls on its [`Browser`], with what
//! it needs and how it's done over there.
//!
//! The table makes a [`Cmd`] of each, so both ends share one list and
//! the compiler holds them to it: the controller can't send what the
//! other end doesn't do, or leave out something it needs. On the network
//! a command is JSON with its name in snake case: `{"cmd":"next"}`,
//! `{"cmd":"volume","value":0.5}`, `{"cmd":"set_search","q":"nirvana"}`.
//!
//! The first word says what it needs of the open view, for when that has
//! moved on since the controller last heard (see [`super::answer`]):
//!
//! - `any`: nothing.
//! - `view`: the same view open.
//! - `rows`: that, and the rows picked in it, which are sent along.
//! - `exact`: that, with every row where it was.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::covers::CoverTarget;
use super::super::info::InfoTarget;
use super::super::ipod::IpodRow;
use super::super::marks::FavTarget;
use super::super::{Browser, Change, Item, JobRow, Key, ListAction, Section, SideEntry};
use crate::cast::Target;
use crate::control::wire::{WirePath, paths, unpaths};
use crate::cover::Saved;
use crate::dsp::amp::Kind as AmpKind;
use crate::dsp::biquad::Band;
use crate::eq::Mode;
use crate::library::podcasts::EpisodeRow;
use crate::library::{GenreRow, TrackRow, scope::Pick, smart_io};
use crate::listenbrainz::base_of;
use crate::player::Command;
use crate::queue::EntryId;
use crate::remote::dlna::Found;
use crate::remote::{ServerKind, normalize_url};
use crate::sleep::SleepTimer;
use crate::tag_edit::Change as TagChange;

/// A path someone typed on the controller: "~" is the home folder on the
/// device the file is on.
fn typed(p: WirePath) -> PathBuf {
    match p.0.to_str() {
        Some(t) => crate::config::expand_tilde(t),
        None => p.0,
    }
}

/// The same for a file to write, which has to be of a kind this app makes.
/// Whoever has the code runs this app, not the rest of the device: a
/// playlist mustn't land on a file that something else reads.
fn typed_new(b: &mut Browser, p: WirePath, ends: &[&str]) -> Option<PathBuf> {
    let path = typed(p);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if ends.iter().any(|e| name.ends_with(e)) {
        return Some(path);
    }
    b.error(format!("The file's name has to end in {}", ends[0]));
    None
}

/// The same for a backup. It clears what's there first, so there mustn't
/// be anything.
fn typed_backup(b: &mut Browser, p: WirePath) -> Option<PathBuf> {
    let path = typed_new(b, p, &[".db"])?;
    if path.symlink_metadata().is_ok() {
        b.error(format!("There's a file at {} already", path.display()));
        return None;
    }
    Some(path)
}

/// Whether a controller may have a server's saved password used with this
/// address and user. Only the ones it was saved for: whoever has the code
/// could name an address of their own, and be sent the login.
fn may_use_saved(b: &mut Browser, server: &str, url: &str, user: &str, typed: bool) -> bool {
    let Some(s) = b.config.servers.iter().find(|s| s.name == server) else {
        return true;
    };
    // Those without a login to type have no address to type either.
    let has_form = s.kind.logs_in() && s.kind != ServerKind::Plex;
    let same = normalize_url(url) == normalize_url(&s.url) && user.trim() == s.user;
    if typed || same || !has_form {
        return true;
    }
    b.error("Type the password too: the saved one only goes to the address it was saved for");
    false
}

/// The same for the ListenBrainz token, which is sent to a new address at
/// once. A controller may be the only way to set that, so it's done, and
/// the token has to be pasted again.
fn token_stays(b: &mut Browser, key: &Key, change: &Change) {
    let (Key::LbUrl, Change::Set(url)) = (key, change) else {
        return;
    };
    if b.has_listenbrainz_token() && base_of(url) != base_of(&b.config.listenbrainz.url) {
        b.change_setting(&Key::LbToken, Change::Set(String::new()));
        b.note("The saved token doesn't go to another server. Paste it again to use it there.");
    }
}

const PLAYLIST: [&str; 2] = [".m3u8", ".m3u"];

/// What a [`Cmd`] needs of the open view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Nothing,
    View,
    Rows,
    Exact,
}

macro_rules! need {
    (any) => {
        Need::Nothing
    };
    (view) => {
        Need::View
    };
    (rows) => {
        Need::Rows
    };
    (exact) => {
        Need::Exact
    };
}

macro_rules! cmds {
    (
        player { $($p:ident($($pa:ident: $pt:ty),*) => $command:expr;)* }
        app { $($need:ident $name:ident($($arg:ident: $ty:ty),*) => |$b:ident| $body:expr;)* }
    ) => {
        /// What a controller can ask for. Past the player's own, each is
        /// named after the [`Browser`] method that does it.
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "cmd", rename_all = "snake_case")]
        pub enum Cmd {
            $($p { $($pa: $pt),* },)*
            $($name { $($arg: $ty),* },)*
        }

        impl Cmd {
            /// The player's own go to it straight away, without waiting
            /// for the app to get to them. None for the rest.
            pub fn direct(&self) -> Option<Command> {
                match self {
                    $(Cmd::$p { $($pa),* } => {
                        $(let $pa = *$pa;)*
                        Some($command)
                    })*
                    _ => None,
                }
            }

            pub fn need(&self) -> Need {
                match self {
                    $(Cmd::$name { .. } => need!($need),)*
                    _ => Need::Nothing,
                }
            }

            /// Do it, on the player being controlled. What it gave back,
            /// for the controller.
            pub(super) fn run(self, browser: &mut Browser) -> Value {
                match self {
                    $(Cmd::$name { $($arg),* } => {
                        let $b = browser;
                        serde_json::to_value($body).unwrap_or_default()
                    })*
                    other => {
                        if let Some(c) = other.direct() {
                            browser.player.send(c);
                        }
                        Value::Null
                    }
                }
            }
        }
    };
}

cmds! {
    player {
        Toggle() => Command::TogglePause;
        Play() => Command::Play;
        Pause() => Command::Pause;
        Stop() => Command::Stop;
        Next() => Command::Next;
        Prev() => Command::Back;
        // The song it's meant for isn't said by versions before 5.3.
        Seek(ms: u64, entry: Option<EntryId>) => seek(entry, Duration::from_millis(ms));
        SeekBy(secs: f64) => Command::SeekBy(secs);
        Volume(value: f64) => Command::SetVolume(value.clamp(0.0, 1.0));
        Mute() => Command::ToggleMute;
        Shuffle() => Command::ToggleShuffle;
        Repeat() => Command::CycleRepeat;
        PlayEntry(id: EntryId) => Command::PlayEntry(id);
        MoveEntry(id: EntryId, to: usize) => Command::MoveEntry { id, to };
    }
    app {
        // ----- Getting around -----
        // Its rows can follow later, so the controller isn't kept waiting.
        any Switch(s: Section) => |b| b.switch_soon(s);
        // By the entry, not its place: the sidebar can have changed since.
        any ActivateSidebar(entry: SideEntry) => |b| {
            if let Some(i) = b.sidebar.iter().position(|e| e.same_place(&entry)) {
                b.activate_sidebar(i);
            }
        };
        any Pop() => |b| b.pop();
        any PopTo(depth: usize) => |b| b.pop_to(depth);
        any GoForward() => |b| b.go_forward();
        any StartSearch() => |b| b.start_search();
        any SetSearch(q: String) => |b| b.set_search(&q);
        rows GoToSelected(artist: bool) => |b| b.go_to_selected(artist);
        any GoToQueueEntry(id: EntryId, artist: bool) => |b| {
            let at = b.player.queue().position(id);
            if let Some(at) = at {
                b.go_to_queue_position(at, artist);
            }
        };
        any GoToTrack(t: TrackRow, artist: bool) => |b| b.go_to_track(&t, artist);
        any CycleSort() => |b| b.cycle_sort();
        any ReverseSongs() => |b| b.reverse_songs();
        any ToggleMode() => |b| b.toggle_mode();
        any CycleScope() => |b| b.cycle_scope();
        any SetScope(pick: Pick) => |b| b.set_scope(pick);

        // ----- Playing -----
        rows Activate() => |b| b.activate();
        rows PlaySelection() => |b| b.play_selection();
        rows AddSelectedToQueue(next: bool) => |b| b.add_selected_to_queue(next);
        view PlayView(shuffle: bool) => |b| b.play_view(shuffle);
        view QueueView() => |b| b.queue_view();
        any ClearQueue() => |b| b.clear_queue();
        any RemoveFromQueue(id: EntryId, marks: Vec<EntryId>) => |b| {
            let at = b.player.queue().position(id).unwrap_or(usize::MAX);
            // The rows picked over here stay picked.
            let own = std::mem::replace(&mut b.queue_marks, marks.into_iter().collect());
            b.remove_queue_selection(at);
            b.queue_marks = own;
        };
        any LoadServerQueue(server: String) => |b| b.load_server_queue(&server);
        any SetSleep(t: Option<SleepTimer>) => |b| b.set_sleep(t);
        any SetPodcastPlayback(tempo: f64, trim: bool) => |b| b.set_podcast_playback(tempo, trim);
        any NudgeTempo(d: f64) => |b| b.nudge_tempo(d);
        any ToggleTrim() => |b| b.toggle_trim();
        any LookForCastTargets() => |b| b.look_for_cast_targets();
        any CastTo(t: Option<Target>) => |b| b.cast_to(t);
        any PlayOnDevice(addr: String, code: String, name: String) => |b| {
            b.play_on_device(&addr, &code, &name)
        };
        any SetOutputOn(on: bool) => |b| b.set_output_on(on);
        any CheckRoom(t: Option<Target>, on: bool) => |b| b.check_room(t, on);
        any CheckRoomWithCode(addr: String, code: String, name: String) => |b| {
            b.check_room_with_code(&addr, &code, &name)
        };
        any TuneRoom(t: Option<Target>, volume: u8, delay_ms: i32) => |b| {
            b.tune_room(t, volume, delay_ms)
        };
        any SetTestClicks(on: bool) => |b| b.set_test_clicks(on);
        any ForgetPlayDevice(addr: String) => |b| b.forget_play_device(&addr);
        any EndGuest() => |b| b.end_guest();
        any Undo() => |b| b.undo();

        // ----- Mixes -----
        any MixItem(item: Item) => |b| b.mix_item(&item);
        rows MixSelected() => |b| b.mix_selected();
        rows PlayGenreMix() => |b| b.play_genre_mix();
        any ToggleGenreMark(g: GenreRow) => |b| b.toggle_genre_mark(&g);
        any ClearGenreMarks() => |b| b.clear_genre_marks();
        any SaveMix() => |b| b.save_mix();
        any RenameMix(id: i64, name: String) => |b| b.rename_mix(id, &name);
        any DeleteMix(id: i64) => |b| b.delete_mix(id);

        // ----- Favorites, ratings, lyrics -----
        any Love() => |b| b.toggle_love();
        rows ToggleFavoriteSelected() => |b| b.toggle_favorite_selected();
        view ToggleFavoriteLevel() => |b| b.toggle_favorite_level();
        any FavoriteMove(id: i64, by: i64) => |b| b.favorite_move(id, by);
        any Unfavorite(id: i64) => |b| b.unfavorite(id);
        any Favorites() => |b| b.favorites();
        any LevelFavTarget() => |b| b.level_fav_target();
        any IsFavorite(t: FavTarget) => |b| b.is_favorite(&t);
        any RateItem(item: Item, stars: u8) => |b| b.rate_item(&item, stars);
        rows RateSelected(stars: u8) => |b| b.rate_selected(stars);
        view RateLevel(stars: u8) => |b| b.rate_level(stars);
        any RatePlaying(stars: u8) => |b| b.rate_playing(stars);
        any LevelRating() => |b| b.level_rating();
        any PlayingRating() => |b| b.playing_rating();
        any LyricsShow() => |b| b.lyrics_show();
        any LyricsHide() => |b| b.lyrics_hide();

        // ----- Playlists -----
        any Playlists() => |b| b.playlists();
        rows PlaylistPathsForSelection() => |b| paths(&b.playlist_paths_for_selection());
        any ViewPlaylistPaths() => |b| paths(&b.view_playlist_paths());
        any AddToPlaylist(id: i64, name: String, songs: Vec<WirePath>) => |b| {
            b.add_to_playlist(id, &name, &unpaths(songs))
        };
        any CreatePlaylist(name: String, songs: Vec<WirePath>) => |b| {
            b.create_playlist(&name, &unpaths(songs))
        };
        any CreateServerPlaylist(server: String, name: String, songs: Vec<WirePath>) => |b| {
            b.create_server_playlist(&server, &name, &unpaths(songs))
        };
        any RenamePlaylist(id: i64, name: String) => |b| b.rename_playlist(id, &name);
        any DeletePlaylist(id: i64) => |b| b.delete_playlist(id);
        any PlaylistUndoable(id: i64) => |b| b.playlist_undoable(id);
        rows EditPlaylist(remove: bool, delta: isize) => |b| b.edit_playlist(remove, delta);
        exact MovePlaylistItem(from: usize, to: usize) => |b| b.move_playlist_item(from, to);
        any CheckSmart(query: String, exclude: String) => |b| b.check_smart(&query, &exclude);
        any CreateSmart(name: String, query: String, exclude: String) => |b| {
            b.create_smart(&name, &query, &exclude)
        };
        any UpdateSmart(id: i64, name: String, query: String, exclude: String) => |b| {
            b.update_smart(id, &name, &query, &exclude)
        };
        any DeleteSmart(id: i64) => |b| b.delete_smart(id);
        // The open one. One that's picked in a list is in its row.
        any SmartTarget() => |b| b.smart_target();
        // Its name is enough: the songs would be a lot to send for a title.
        rows ExportName() => |b| b.export_name();
        any DefaultExportPath(name: String) => |b| WirePath(b.default_export_path(&name));
        any DefaultSmartExportPath(name: String) => |b| {
            WirePath(b.default_smart_export_path(&name))
        };
        rows ExportTo(path: WirePath) => |b| {
            if let Some(p) = typed_new(b, path, &PLAYLIST) {
                b.export_to(&p);
            }
        };
        any ExportQueueTo(path: WirePath) => |b| {
            if let Some(p) = typed_new(b, path, &PLAYLIST) {
                b.export_queue_to(&p);
            }
        };
        rows ExportSmartTo(path: WirePath) => |b| {
            if let Some(p) = typed_new(b, path, &[smart_io::EXT]) {
                b.export_smart_to(&p);
            }
        };
        any ImportPlaylistFile(path: WirePath) => |b| b.import_playlist_file(&typed(path));
        any ClearHistory() => |b| b.clear_history();

        // ----- Podcasts and radio -----
        any Subscribe(url: String) => |b| b.subscribe(&url);
        any Unsubscribe(url: String) => |b| b.unsubscribe(&url);
        any ToggleDownload(e: EpisodeRow) => |b| b.toggle_download(&e);
        any DeleteDownload(id: i64) => |b| b.delete_download(id);
        any TogglePlayed(e: EpisodeRow) => |b| b.toggle_played(&e);
        // Stations go by their place in the list, so what's there is checked:
        // it can have changed while a dialog was up on the controller.
        any SaveStation(
            edit: Option<usize>,
            was: Option<String>,
            name: String,
            url: String
        ) => |b| {
            if edit.is_none() || b.still_station(edit, was.as_deref()) {
                b.save_station(edit, &name, &url);
            }
        };
        any DeleteStation(i: usize, was: Option<String>) => |b| {
            if b.still_station(Some(i), was.as_deref()) {
                b.delete_station(i);
            }
        };
        any MoveStation(i: usize, delta: isize, was: Option<String>) => |b| {
            if b.still_station(Some(i), was.as_deref()) {
                b.move_station(i, delta)
            } else {
                i
            }
        };
        any TestStation(url: String) => |b| b.test_station(url);

        // ----- Downloads and offline -----
        any ListAction(a: ListAction) => |b| b.list_action(a);
        any ToggleJobPause(j: JobRow) => |b| b.toggle_job_pause(&j);
        any CancelJob(j: JobRow) => |b| b.cancel_job(&j);
        any Unpin(id: i64) => |b| b.unpin(id);
        rows TogglePinSelected() => |b| b.toggle_pin_selected();
        view TogglePinView() => |b| b.toggle_pin_view();
        any ViewItem() => |b| b.view_item();
        any ViewPinState() => |b| b.view_pin_state();

        // ----- The iPod -----
        any IpodName() => |b| b.ipod_name();
        rows SendSelectionToIpod() => |b| b.send_selection_to_ipod();
        view SendViewToIpod() => |b| b.send_view_to_ipod();
        any RemoveFromIpod(row: IpodRow) => |b| b.remove_from_ipod(&row);

        // ----- Info and covers -----
        any Info(target: InfoTarget) => |b| b.info(&target);
        any TagForm(target: InfoTarget) => |b| b.tag_form(&target);
        any SaveTags(target: InfoTarget, changes: Vec<TagChange>) => |b| {
            b.save_tags(&target, changes)
        };
        any Album(key: String) => |b| b.album(&key);
        any SongAt(path: WirePath) => |b| b.song_at(&path.0);
        rows SelectedCoverTarget() => |b| b.selected_cover_target();
        any LevelCoverTarget() => |b| b.level_cover_target();
        any PlayingCoverTarget() => |b| b.playing_cover_target();
        any ClearStationPicture(target: CoverTarget) => |b| b.clear_station_picture(&target);
        any CoverSaved(target: CoverTarget, saved: Saved) => |b| b.cover_saved(&target, &saved);

        // ----- The EQ and the amp -----
        any EqToggle() => |b| b.eq_toggle();
        any EqSetMode(m: Mode) => |b| b.eq_set_mode(m);
        any EqSetGain(band: usize, db: f64) => |b| b.eq_set_gain(band, db);
        any EqNudgeGain(band: usize, by: f64) => |b| b.eq_nudge_gain(band, by);
        any EqSetBand(i: usize, band: Band) => |b| b.eq_set_band(i, band);
        any EqNudgeFreq(i: usize, steps: f64) => |b| b.eq_nudge_freq(i, steps);
        any EqAddBand() => |b| b.eq_add_band();
        any EqRemoveBand(i: usize) => |b| b.eq_remove_band(i);
        any EqFlat() => |b| b.eq_flat();
        any EqLoadPreset(name: String) => |b| b.eq_load_preset(&name);
        any EqSavePreset(name: String) => |b| b.eq_save_preset(&name);
        any EqDeletePreset(name: String) => |b| b.eq_delete_preset(&name);
        any EqImport(path: WirePath) => |b| b.eq_import(&typed(path));
        any AmpToggle() => |b| b.amp_toggle();
        any AmpSetParam(k: AmpKind, i: usize, v: f64) => |b| b.amp_set_param(k, i, v);
        any AmpSetUnitOn(k: AmpKind, on: bool) => |b| b.amp_set_unit_on(k, on);
        any AmpAdd(k: AmpKind) => |b| b.amp_add(k);
        any AmpRemove(k: AmpKind) => |b| b.amp_remove(k);
        any AmpMove(k: AmpKind, by: isize) => |b| b.amp_move(k, by);
        any AmpSavePreset(name: String) => |b| b.amp_save_preset(&name);

        // ----- Servers -----
        any ConnectedServers() => |b| b.connected_servers();
        any QueueServers() => |b| b.queue_servers();
        any AddServer(name: String, url: String, user: String, secret: String) => |b| {
            b.add_server(&name, &url, &user, &secret)
        };
        any EditServer(
            old: String,
            name: String,
            url: String,
            user: String,
            secret: Option<String>
        ) => |b| {
            let typed = secret.as_ref().is_some_and(|s| !s.is_empty());
            if may_use_saved(b, &old, &url, &user, typed) {
                b.edit_server(&old, &name, &url, &user, secret.as_deref())
            }
        };
        any RemoveServer(name: String) => |b| b.remove_server(&name);
        any SyncServer(name: Option<String>) => |b| b.sync_server(name.as_deref());
        any FindDlna() => |b| b.find_dlna();
        any AddDlnaServer(f: Found) => |b| b.add_dlna_server(&f);
        any AddPlexByToken(name: String, url: String, token: String) => |b| {
            b.add_plex_by_token(&name, &url, &token)
        };
        any AddPlexChoice(id: String) => |b| b.add_plex_choice(&id);
        any CancelPlexSignIn() => |b| b.cancel_plex_sign_in();
        any AddIcecast(name: String, url: String) => |b| b.add_icecast(&name, &url);

        // ----- Settings and the library -----
        any ChangeSetting(key: Key, change: Change) => |b| {
            token_stays(b, &key, &change);
            b.change_setting(&key, change)
        };
        any SettingWarning(key: Key, change: Change) => |b| b.setting_warning(&key, &change);
        any DeviceSetting() => |b| b.device_setting();
        any SetSettingsFilter(q: String) => |b| b.set_settings_filter(&q);
        any SetSettingsGroups(open: bool) => |b| b.set_settings_groups(open);
        any SetSidebar(landscape: bool, fold: bool) => |b| b.set_sidebar(landscape, fold);
        any SetSidebarFolded(folded: Vec<String>) => |b| b.set_sidebar_folded(folded);
        any NextVisualizer() => |b| b.next_visualizer();
        any NewRemoteCode() => |b| b.new_remote_code();
        any LastfmLink() => |b| b.lastfm_link();
        any AddFolder(text: String) => |b| b.add_folder(&text);
        any RemoveFolder(dir: WirePath) => |b| b.remove_folder(&dir.0);
        any LeaveOut(dir: WirePath) => |b| b.leave_out(&dir.0);
        any Rescan() => |b| b.rescan();
        any LookAgain() => |b| b.look_again();
        any ToggleMeasureLibrary() => |b| b.toggle_measure_library();
        any BackupLibrary(dest: Option<WirePath>) => |b| match dest {
            Some(p) => {
                if let Some(p) = typed_backup(b, p) {
                    b.backup_library(Some(p));
                }
            }
            None => b.backup_library(None),
        };
    }
}

fn seek(entry: Option<EntryId>, to: Duration) -> Command {
    match entry {
        Some(id) => Command::SeekIn(id, to),
        None => Command::Seek(to),
    }
}

impl Cmd {
    /// What a front end sent its player, as a remote control command.
    /// The rest of the player's commands are the app's own doing (a new
    /// EQ, the next song of a mix), and that runs on the other device.
    pub fn of(c: &Command) -> Option<Cmd> {
        Some(match c {
            Command::TogglePause => Cmd::Toggle {},
            Command::Play => Cmd::Play {},
            Command::Pause => Cmd::Pause {},
            Command::Stop => Cmd::Stop {},
            Command::Next => Cmd::Next {},
            Command::Back => Cmd::Prev {},
            Command::Seek(p) => Cmd::Seek {
                ms: p.as_millis() as u64,
                entry: None,
            },
            Command::SeekIn(id, p) => Cmd::Seek {
                ms: p.as_millis() as u64,
                entry: Some(*id),
            },
            Command::SeekBy(secs) => Cmd::SeekBy { secs: *secs },
            Command::SetVolume(value) => Cmd::Volume { value: *value },
            Command::ToggleMute => Cmd::Mute {},
            Command::ToggleShuffle => Cmd::Shuffle {},
            Command::CycleRepeat => Cmd::Repeat {},
            Command::PlayEntry(id) => Cmd::PlayEntry { id: *id },
            Command::MoveEntry { id, to } => Cmd::MoveEntry { id: *id, to: *to },
            _ => return None,
        })
    }

    /// Doing it twice, or a few seconds late, is the same as doing it once.
    pub fn can_repeat(&self) -> bool {
        matches!(
            self,
            Cmd::Play {}
                | Cmd::Pause {}
                | Cmd::Stop {}
                | Cmd::Seek { .. }
                | Cmd::Volume { .. }
                | Cmd::PlayEntry { .. }
        )
    }

    /// Add one to those waiting to go. Dragging a slider makes dozens of
    /// the same: only where it is now matters.
    pub fn queue(self, waiting: &mut Vec<Cmd>) {
        match (waiting.last_mut(), &self) {
            (Some(l @ Cmd::Volume { .. }), Cmd::Volume { .. })
            | (Some(l @ Cmd::Seek { .. }), Cmd::Seek { .. }) => *l = self,
            _ => waiting.push(self),
        }
    }
}
