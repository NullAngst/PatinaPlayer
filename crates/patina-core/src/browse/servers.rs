//! The Browser's side of music servers: adding and removing them, their
//! playlists, and keeping the play queue saved on the server.

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) use crate::remote::service::{Job, Password};

use super::{Browser, Section};
use crate::config;
use crate::library::PlaylistRow;
use crate::remote::dlna::Found;
use crate::remote::{self, RemoteEvent, ServerConfig, ServerKind, ServerState, StreamFormat};
use crate::secrets::Stored;
use crate::{Command, PlayState, TrackInfo};

/// How long the queue has to sit still before it's saved to the server.
const QUEUE_SETTLE: Duration = Duration::from_secs(3);
/// While playing, the position is saved this often.
const QUEUE_EVERY: Duration = Duration::from_secs(30);
/// Songs in one that's only sent when it changes.
const QUEUE_LONG: usize = 1000;

#[derive(Default)]
pub(super) struct QueueSync {
    version: u64,
    dirty_at: Option<Instant>,
    sent_at: Option<Instant>,
    was_playing: bool,
    bookmark_at: Option<Instant>,
}

/// How often a server that wants it (Plex) hears where a song is, while
/// it plays. Plex's docs ask for every 10 seconds on a LAN or WAN.
const TIMELINE_EVERY: Duration = Duration::from_secs(10);
/// And while paused, so its dashboard doesn't drop the session.
const TIMELINE_PAUSED: Duration = Duration::from_secs(30);

/// What the server was last told about the song playing.
#[derive(Default)]
pub(super) struct TimelineSync {
    /// The song (server, id) and its length.
    song: Option<(String, String, Option<Duration>)>,
    state: Option<crate::remote::Timeline>,
    pos: Duration,
    sent_at: Option<Instant>,
}

/// How long "Find DLNA servers" listens for answers.
const DLNA_LISTEN: Duration = Duration::from_secs(3);

/// A "Find DLNA servers" in progress, and what it found.
#[derive(Default)]
pub(super) struct DlnaSearch {
    rx: Option<crossbeam_channel::Receiver<Vec<Found>>>,
    found: Option<Vec<Found>>,
}

/// The ids of the songs of `server` among these.
fn ids_in(uris: &[Vec<u8>], server: &str) -> Vec<String> {
    uris.iter()
        .filter_map(|u| {
            std::str::from_utf8(u)
                .ok()
                .and_then(remote::parse_episode_uri)
        })
        .filter(|r| r.server == server)
        .map(|r| r.id)
        .collect()
}

/// The queue as one server can keep it: (server, song ids, current id).
type ServerQueue = (String, Vec<String>, Option<String>);

impl Browser {
    /// Handle what the server threads reported. True when the index
    /// changed and the views should be rebuilt.
    pub(super) fn poll_servers(&mut self) -> bool {
        let Some(remote) = &self.remote else {
            return false;
        };
        let events: Vec<RemoteEvent> = remote.events().try_iter().collect();
        let mut status = false;
        for ev in events {
            match ev {
                RemoteEvent::Changed => {
                    self.servers_changed.get_or_insert_with(Instant::now);
                }
                RemoteEvent::Status => status = true,
                RemoteEvent::Error(e) => self.error(e),
                RemoteEvent::Done(m) => self.note(m),
                RemoteEvent::AddFailed(e) => self.error(e),
                RemoteEvent::Added {
                    cfg,
                    info,
                    stored,
                    replaces,
                } => self.server_added(cfg, &info.product, stored, replaces),
                RemoteEvent::QueueLoaded { server, queue } => {
                    self.queue_loaded(&server, queue);
                }
            }
        }
        if status {
            let away = self.servers_away();
            self.servers = self
                .remote
                .as_ref()
                .map(|r| r.statuses())
                .unwrap_or_default();
            // A server that went away or came back changes what greys out.
            // One that only got further with its sync doesn't.
            self.avail_dirty |= away != self.servers_away();
            // Stations and status lines show in Radio and Settings.
            self.refresh_or_stale(Section::Radio);
            self.refresh_or_stale(Section::Settings);
            self.rebuild_sidebar_status();
        }
        self.dlna_tick();
        self.queue_tick();
        self.timeline_tick();
        // A big sync reports after every few albums. Redraw at most twice
        // a second, so the views don't rebuild hundreds of times, and less
        // often when reading the open view again is slow (every song of a
        // huge library on a phone), so it never takes more than about a
        // tenth of the time.
        let wait = Duration::from_millis(500).max(self.refresh_cost * 10);
        match self.servers_changed {
            Some(t) if t.elapsed() >= wait => {
                self.servers_changed = None;
                true
            }
            _ => false,
        }
    }

    // ----- DLNA -----

    /// Look for DLNA servers on the network, in the background. What
    /// answers comes back through [`take_dlna_found`](Self::take_dlna_found).
    pub fn find_dlna(&mut self) {
        far!(self, FindDlna {});
        if self.dlna.rx.is_some() {
            return;
        }
        if self.remote.is_none() {
            return self.error("Servers need the library");
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let probe = self.dlna_probe;
        std::thread::spawn(move || {
            let found = match probe {
                Some(addr) => remote::dlna::discover_at(addr, DLNA_LISTEN),
                None => remote::dlna::discover(DLNA_LISTEN),
            };
            let _ = tx.send(found);
        });
        self.dlna.rx = Some(rx);
        self.note("Looking for DLNA servers on your network…");
    }

    /// Whether a search is still listening.
    pub fn finding_dlna(&self) -> bool {
        self.dlna.rx.is_some()
    }

    fn dlna_tick(&mut self) {
        let Some(rx) = &self.dlna.rx else { return };
        let Ok(found) = rx.try_recv() else { return };
        self.dlna.rx = None;
        let known: Vec<&str> = self
            .config
            .servers
            .iter()
            .filter(|s| s.kind == ServerKind::Dlna)
            .map(|s| s.udn.as_str())
            .collect();
        let total = found.len();
        let new: Vec<Found> = found
            .into_iter()
            .filter(|f| !known.contains(&f.udn.as_str()))
            .collect();
        if new.is_empty() {
            self.note(if total == 0 {
                "No DLNA servers answered. Check the server is on and on the same network."
                    .to_string()
            } else {
                format!(
                    "Found {total} DLNA server{}, already added",
                    if total == 1 { "" } else { "s" }
                )
            });
        } else {
            self.dlna.found = Some(new);
        }
        self.touch();
    }

    /// The servers the last search found that aren't added yet, once. The
    /// apps show these as a list to pick from.
    pub fn take_dlna_found(&mut self) -> Option<Vec<Found>> {
        if self.far.is_some() {
            return self.far_dlna();
        }
        let found = self.dlna.found.take()?;
        self.dlna_for_here(found)
    }

    /// Add a DLNA server that a search found, named after itself.
    pub fn add_dlna_server(&mut self, f: &Found) {
        far!(self, AddDlnaServer { f: f.clone() });
        if !f.udn.is_empty()
            && self
                .config
                .servers
                .iter()
                .any(|s| s.kind == ServerKind::Dlna && s.udn == f.udn)
        {
            return self.note(format!("{} is already added", f.name));
        }
        let Some(remote) = &self.remote else {
            return self.error("Servers need the library");
        };
        let base: String = f
            .name
            .chars()
            .map(|c| if c == '/' || c == '#' { '-' } else { c })
            .collect::<String>()
            .trim()
            .to_string();
        let base = if base.is_empty() {
            "DLNA".to_string()
        } else {
            base
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.config.servers.iter().any(|s| s.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        remote.add(
            ServerConfig {
                name,
                url: f.location.clone(),
                kind: ServerKind::Dlna,
                bitrate: 192,
                udn: f.udn.clone(),
                ..Default::default()
            },
            Password::Typed(String::new()),
            None,
        );
        self.note(format!("Connecting to {}…", f.name));
    }

    // ----- Adding, editing and removing servers -----

    /// Check a name for a new server (or a renamed one).
    pub(super) fn check_server_name(&self, name: &str, except: Option<&str>) -> Result<(), String> {
        if name.is_empty() {
            return Err("A server needs a name".into());
        }
        if name.contains('/') || name.contains('#') {
            return Err("A server name can't have / or # in it".into());
        }
        if self
            .config
            .servers
            .iter()
            .any(|s| s.name == name && Some(s.name.as_str()) != except)
        {
            return Err(format!("There's already a server called \"{name}\""));
        }
        Ok(())
    }

    /// Log in to a new server. It's saved once the login works; the
    /// answer comes back through [`poll`](Self::poll). An empty user means
    /// `secret` is an API key.
    pub fn add_server(&mut self, name: &str, url: &str, user: &str, secret: &str) {
        far!(
            self,
            AddServer {
                name: name.to_string(),
                url: url.to_string(),
                user: user.to_string(),
                secret: secret.to_string()
            }
        );
        let name = name.trim();
        if let Err(e) = self.check_server_name(name, None) {
            return self.error(e);
        }
        if url.trim().is_empty() || secret.is_empty() {
            return self.error("A server needs its address and a password (or an API key)");
        }
        let Some(remote) = &self.remote else {
            return self.error("Servers need the library");
        };
        remote.add(
            ServerConfig {
                name: name.into(),
                url: url.trim().into(),
                user: user.trim().into(),
                kind: Default::default(),
                stream: StreamFormat::Raw,
                bitrate: 192,
                udn: String::new(),
                extras: false,
            },
            Password::Typed(secret.to_string()),
            None,
        );
        self.note(format!("Logging in to {}…", url.trim()));
    }

    /// Change a server's name, address, user or password. With no
    /// password given, the saved one is used.
    pub fn edit_server(
        &mut self,
        old: &str,
        name: &str,
        url: &str,
        user: &str,
        secret: Option<&str>,
    ) {
        far!(
            self,
            EditServer {
                old: old.to_string(),
                name: name.to_string(),
                url: url.to_string(),
                user: user.to_string(),
                secret: secret.map(str::to_string)
            }
        );
        let name = name.trim();
        if let Err(e) = self.check_server_name(name, Some(old)) {
            return self.error(e);
        }
        let Some(cur) = self.config.servers.iter().find(|s| s.name == old).cloned() else {
            return;
        };
        let Some(remote) = &self.remote else { return };
        if !cur.kind.logs_in() {
            // Nothing to change but the name; the address comes from the
            // network.
            remote.add(
                ServerConfig {
                    name: name.into(),
                    ..cur.clone()
                },
                Password::Typed(String::new()),
                Some(old.to_string()),
            );
            return self.note(format!("Renaming {old}…"));
        }
        // A Plex server's address comes from plex.tv (or was set when it
        // was added by hand) and its sign-in from the keyring: only the
        // name changes here.
        let (url, user) = if cur.kind == ServerKind::Plex {
            (cur.url.clone(), cur.user.clone())
        } else {
            (url.trim().to_string(), user.trim().to_string())
        };
        let (url, user) = (url.as_str(), user.as_str());
        let password = match secret.filter(|s| !s.is_empty()) {
            Some(s) => Password::Typed(s.to_string()),
            None => Password::Saved {
                key: cur.secret_key(),
                user: cur.user.clone(),
            },
        };
        remote.add(
            ServerConfig {
                name: name.into(),
                url: url.trim().into(),
                user: user.trim().into(),
                ..cur
            },
            password,
            Some(old.to_string()),
        );
        self.note(format!("Logging in to {}…", url.trim()));
    }

    fn server_added(
        &mut self,
        mut cfg: ServerConfig,
        product: &str,
        stored: Stored,
        mut replaces: Option<String>,
    ) {
        let mut list = self.config.servers.clone();
        let mut old = replaces
            .as_ref()
            .and_then(|o| list.iter().position(|s| &s.name == o));
        // The login took a while, and names were checked before it. A
        // config with one name twice can't tell the two servers apart.
        if old.is_none() {
            replaces = None;
            // By the name that was asked for, or that with the number it got.
            let named = |s: &ServerConfig| {
                s.name.strip_prefix(&cfg.name).is_some_and(|n| {
                    n.is_empty()
                        || n.strip_prefix(' ')
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                })
            };
            let same = |s: &ServerConfig| {
                s.kind == cfg.kind
                    && if cfg.udn.is_empty() {
                        (&s.url, &s.user) == (&cfg.url, &cfg.user) && named(s)
                    } else {
                        s.udn == cfg.udn
                    }
            };
            match list.iter().position(same) {
                // Signed in to again, by a new sign-in or token.
                Some(i) if cfg.kind == ServerKind::Plex => {
                    cfg = ServerConfig {
                        url: cfg.url,
                        user: cfg.user,
                        ..list[i].clone()
                    };
                    replaces = Some(cfg.name.clone());
                    old = Some(i);
                }
                Some(i) => {
                    let name = list[i].name.clone();
                    return self.note(format!("{name} is already added"));
                }
                None => cfg.name = self.unique_server_name(&cfg.name),
            }
        } else if let Err(e) = self.check_server_name(&cfg.name, replaces.as_deref()) {
            return self.error(e);
        }
        // Logged in to again, with what may be a new password.
        let mut restart = false;
        match old {
            Some(i) => {
                let prev = std::mem::replace(&mut list[i], cfg.clone());
                restart = prev == cfg && cfg.kind.logs_in();
                // A password for an address and user nothing uses any more.
                self.forget_password_of(&prev, &list);
            }
            None => list.push(cfg.clone()),
        }
        if let Err(e) = config::set_servers(&self.config_path, &list) {
            return self.error(format!("couldn't save the server: {e}"));
        }
        self.config.servers = list;
        // Who scrobbles its songs follows a renamed server too.
        if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name)
            && let Some(m) = self.config.lastfm.servers.remove(old)
        {
            let _ = config::set_scrobble_mode(&self.config_path, &cfg.name, m);
            self.config.lastfm.servers.insert(cfg.name.clone(), m);
        }
        if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name)
            && let Some(m) = self.config.listenbrainz.servers.remove(old)
        {
            let _ = config::set_listenbrainz_mode(&self.config_path, &cfg.name, m);
            self.config.listenbrainz.servers.insert(cfg.name.clone(), m);
        }
        // So does the source being browsed.
        if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name)
            && self.config.library.scope == crate::library::scope::Pick::Server(old.clone())
        {
            self.set_scope(crate::library::scope::Pick::Server(cfg.name.clone()));
        }
        // Its songs too, before anybody looks for them under the new name.
        if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name)
            && let Some(lib) = &mut self.lib
            && let Err(e) = remote::rename_source(lib, old, &cfg.name)
        {
            log::warn!("{} is read again from the start: {e}", cfg.name);
        }
        if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name) {
            self.player.queue().rename_server(old, &cfg.name);
        }
        if let Some(c) = &self.cache {
            // Kept songs and pins follow a renamed server, before the old
            // name is forgotten.
            if let Some(old) = replaces.as_ref().filter(|o| **o != cfg.name) {
                c.rename_server(old, &cfg.name);
            }
            c.set_servers(self.config.servers.iter().map(|s| s.name.clone()).collect());
        }
        if let Some(r) = &self.remote {
            r.set_servers(self.config.servers.clone());
            if restart {
                r.restart(&cfg.name);
            }
        }
        let product = if product.is_empty() {
            "the server"
        } else {
            product
        };
        self.note(if cfg.kind.has_songs() {
            format!(
                "Connected to {} ({product}). Syncing its library now.",
                cfg.name
            )
        } else {
            format!(
                "Connected to {} ({product}). Its streams are on the Icecast page and in Radio.",
                cfg.name
            )
        });
        if let Stored::File(p) = stored {
            self.note(format!(
                "No keyring answered, so the password is in {} (only you can read it)",
                p.display()
            ));
        }
        self.rebuild_sidebar();
        self.refresh_section(Section::Settings);
    }

    /// A server left the list, or changed: forget its password, unless
    /// another one in the list has the same login.
    fn forget_password_of(&self, gone: &ServerConfig, list: &[ServerConfig]) {
        let login = (gone.secret_key(), gone.user.clone());
        let shared = list
            .iter()
            .any(|s| s.kind.logs_in() && (s.secret_key(), &s.user) == (login.0.clone(), &login.1));
        if gone.kind.logs_in()
            && !shared
            && let Some(r) = &self.remote
        {
            r.forget_password(login.0, login.1);
        }
    }

    /// Forget a server: its songs leave the index, its password the keyring.
    pub fn remove_server(&mut self, name: &str) {
        far!(
            self,
            RemoveServer {
                name: name.to_string()
            }
        );
        let Some(cur) = self.config.servers.iter().find(|s| s.name == name).cloned() else {
            return;
        };
        let list: Vec<ServerConfig> = self
            .config
            .servers
            .iter()
            .filter(|s| s.name != name)
            .cloned()
            .collect();
        if let Err(e) = config::set_servers(&self.config_path, &list) {
            return self.error(format!("couldn't save: {e}"));
        }
        self.config.servers = list;
        if let Some(c) = &self.cache {
            // Its kept songs go with it.
            c.set_servers(self.config.servers.iter().map(|s| s.name.clone()).collect());
        }
        if let Some(r) = &self.remote {
            r.set_servers(self.config.servers.clone());
        }
        self.forget_password_of(&cur, &self.config.servers);
        self.servers.retain(|s| s.name != name);
        if self.config.library.scope == crate::library::scope::Pick::Server(name.to_string()) {
            self.set_scope(crate::library::scope::Pick::All);
        }
        self.note(format!("Removed {name}"));
        self.rebuild_sidebar();
        self.refresh_section(Section::Settings);
    }

    /// Read a server's library again now (or every server's).
    pub fn sync_server(&mut self, name: Option<&str>) {
        far!(
            self,
            SyncServer {
                name: name.map(str::to_string)
            }
        );
        if let Some(r) = &self.remote {
            r.sync(name);
            self.note(match name {
                Some(n) => format!("Syncing {n}"),
                None => "Syncing every server".into(),
            });
        }
    }

    /// The server config by name.
    pub fn server(&self, name: &str) -> Option<&ServerConfig> {
        self.config.servers.iter().find(|s| s.name == name)
    }

    /// Servers that are connected now.
    pub fn connected_servers(&self) -> Vec<String> {
        far_look!(self, ConnectedServers {});
        self.servers
            .iter()
            .filter(|s| matches!(s.state, ServerState::Ready | ServerState::Syncing { .. }))
            .map(|s| s.name.clone())
            .collect()
    }

    // ----- Server playlists -----

    pub(super) fn playlist_row(&self, id: i64) -> Option<PlaylistRow> {
        self.lib.as_ref()?.playlist(id).ok().flatten()
    }

    /// Song ids on `server` for these paths, and how many weren't from it.
    fn server_ids(&self, server: &str, paths: &[PathBuf]) -> (Vec<String>, usize) {
        let Some(lib) = &self.lib else {
            return (Vec::new(), paths.len());
        };
        let mut ids = Vec::new();
        let mut other = 0;
        for p in paths {
            match lib
                .track_by_path(p)
                .ok()
                .flatten()
                .and_then(|t| t.remote())
                .filter(|r| r.server == server)
            {
                Some(r) => ids.push(r.id),
                None => other += 1,
            }
        }
        (ids, other)
    }

    /// For a server playlist: refuse if it isn't ours to change, else
    /// send the job. True when the local change should go ahead.
    pub(super) fn server_playlist_job(&mut self, id: i64, job: impl FnOnce(String) -> Job) -> bool {
        let Some(p) = self.playlist_row(id) else {
            return true;
        };
        let (Some(server), Some(rid)) = (p.server.clone(), p.remote_id.clone()) else {
            return true;
        };
        if p.readonly {
            self.error(format!(
                "\"{}\" belongs to someone else on {server}",
                p.name
            ));
            return false;
        }
        if let Some(r) = &self.remote {
            r.job(&server, job(rid));
        }
        true
    }

    /// After a local edit of a server playlist, send its new song list,
    /// and what it was before.
    pub(super) fn push_server_playlist(&mut self, id: i64, uris: &[Vec<u8>], was: &[Vec<u8>]) {
        let Some(p) = self.playlist_row(id) else {
            return;
        };
        let (Some(server), Some(rid)) = (p.server, p.remote_id) else {
            return;
        };
        let (songs, was) = (ids_in(uris, &server), ids_in(was, &server));
        if let Some(r) = &self.remote {
            r.job(
                &server,
                Job::ReplacePlaylist {
                    id: rid,
                    songs,
                    was,
                },
            );
        }
    }

    /// Put songs at the end of a server playlist, there.
    fn add_on_server(&mut self, id: i64, uris: &[Vec<u8>]) {
        let Some(p) = self.playlist_row(id) else {
            return;
        };
        let (Some(server), Some(rid)) = (p.server, p.remote_id) else {
            return;
        };
        let songs = ids_in(uris, &server);
        if let Some(r) = &self.remote
            && !songs.is_empty()
        {
            r.job(&server, Job::AddToPlaylist { id: rid, songs });
        }
    }

    pub(super) fn add_to_server_playlist(&mut self, p: &PlaylistRow, paths: &[PathBuf]) {
        let Some(server) = p.server.clone() else {
            return;
        };
        if p.readonly {
            return self.error(format!(
                "\"{}\" belongs to someone else on {server}",
                p.name
            ));
        }
        let (ids, other) = self.server_ids(&server, paths);
        if ids.is_empty() {
            return self.note(format!("Only songs from {server} can go in \"{}\"", p.name));
        }
        let uris: Vec<Vec<u8>> = ids
            .iter()
            .map(|i| crate::library::song_uri(&server, i))
            .collect();
        self.drop_undo_of(p.id);
        let Some(lib) = self.lib.as_mut() else { return };
        let added = match lib.append_uris(p.id, &uris) {
            Ok(n) => n,
            Err(e) => return self.error(e.to_string()),
        };
        let all: Vec<Vec<u8>> = lib
            .playlist_items(p.id)
            .map(|v| v.into_iter().map(|(u, _)| u).collect())
            .unwrap_or_default();
        let mut msg = super::added_note(added, ids.len(), &p.name);
        if other > 0 {
            msg.push_str(&format!(", and {other} not from {server} stayed out"));
        }
        self.note(msg);
        // Only the new ones: whatever somebody else added there meanwhile
        // stays, and so does the list if the network drops halfway.
        let new = &all[all.len().saturating_sub(added)..];
        self.add_on_server(p.id, new);
        self.refresh_section(Section::Playlists);
    }

    /// A new playlist on a server, from these songs. Songs from elsewhere
    /// are left out.
    pub fn create_server_playlist(&mut self, server: &str, name: &str, paths: &[PathBuf]) {
        far!(
            self,
            CreateServerPlaylist {
                server: server.to_string(),
                name: name.to_string(),
                songs: crate::control::wire::paths(paths)
            }
        );
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let (songs, other) = self.server_ids(server, paths);
        let Some(r) = &self.remote else { return };
        r.job(
            server,
            Job::CreatePlaylist {
                name: name.into(),
                songs,
            },
        );
        if other > 0 {
            self.note(format!(
                "{other} not from {server} stayed out of \"{name}\""
            ));
        }
    }

    // ----- The play queue on the server -----

    /// Servers that keep a play queue, connected now.
    pub fn queue_servers(&self) -> Vec<String> {
        far_look!(self, QueueServers {});
        self.servers
            .iter()
            .filter(|s| {
                matches!(s.state, ServerState::Ready | ServerState::Syncing { .. })
                    && s.info.as_ref().is_some_and(|i| i.play_queue)
            })
            .map(|s| s.name.clone())
            .collect()
    }

    /// Replace the queue with the one saved on `server`.
    pub fn load_server_queue(&mut self, server: &str) {
        far!(
            self,
            LoadServerQueue {
                server: server.to_string()
            }
        );
        if let Some(r) = &self.remote {
            r.job(server, Job::LoadQueue);
            self.note(format!("Asking {server} for its queue"));
        }
    }

    fn queue_loaded(&mut self, server: &str, q: crate::remote::SavedQueue) {
        let Some(lib) = &self.lib else { return };
        let rows = lib.tracks_by_remote(server, &q.ids).unwrap_or_default();
        let mut tracks: Vec<TrackInfo> = Vec::new();
        let mut start = 0;
        let mut missing = 0;
        for (id, row) in q.ids.iter().zip(rows) {
            match row {
                Some(t) => {
                    if q.current.as_deref() == Some(id.as_str()) {
                        start = tracks.len();
                    }
                    tracks.push(t.to_info());
                }
                None => missing += 1,
            }
        }
        if tracks.is_empty() {
            return self.note(format!("None of {server}'s queue is synced here yet"));
        }
        let n = tracks.len();
        self.end_mix();
        self.player.send(Command::SetQueueTracks {
            tracks,
            start,
            pos: q.position,
        });
        let by = q
            .changed_by
            .filter(|c| !c.is_empty())
            .map(|c| format!(", last saved by {c}"))
            .unwrap_or_default();
        let mut msg = format!("Loaded {} from {server}{by}", super::count(n));
        if missing > 0 {
            msg.push_str(&format!(" ({missing} not synced yet)"));
        }
        self.note(msg);
    }

    /// The queue as one server can keep it, if every entry is a song from
    /// that server and it keeps queues.
    fn server_queue(&self) -> Option<ServerQueue> {
        let q = self.player.queue();
        let mut server: Option<String> = None;
        let mut ids = Vec::new();
        for id in q.play_order() {
            let r = q.get(*id)?.info.remote.clone()?;
            if r.episode || server.as_ref().is_some_and(|s| *s != r.server) {
                return None;
            }
            server = Some(r.server);
            ids.push(r.id);
        }
        let server = server?;
        if !self.queue_servers().contains(&server) {
            return None;
        }
        let snap = self.player.snapshot();
        let current = snap
            .current
            .and_then(|c| q.get(c))
            .and_then(|e| e.info.remote.as_ref())
            .map(|r| r.id.clone());
        Some((server, ids, current))
    }

    /// Save the queue to its server when it changes, a few seconds after
    /// it settles, and every half minute while playing so the position is
    /// close. Server podcast positions go as bookmarks the same way.
    fn queue_tick(&mut self) {
        if self.remote.is_none() {
            return;
        }
        let version = self.player.queue().version;
        let snap = self.player.snapshot();
        let playing = snap.state == PlayState::Playing;
        let qs = &mut self.queue_sync;
        if version != qs.version {
            qs.version = version;
            qs.dirty_at.get_or_insert_with(Instant::now);
        }
        if playing != qs.was_playing {
            qs.was_playing = playing;
            qs.dirty_at.get_or_insert_with(Instant::now);
        }
        // A long one goes up only when it changes: it's all of its ids each
        // time, which is a lot of a phone's data for one position.
        let short = self.player.queue().len() <= QUEUE_LONG;
        if playing && short && qs.sent_at.is_none_or(|t| t.elapsed() >= QUEUE_EVERY) {
            qs.dirty_at.get_or_insert_with(Instant::now);
        }
        // Server podcast episodes: their spot goes up as a bookmark.
        if let Some(r) = snap.track.as_ref().and_then(|t| t.remote.as_ref())
            && r.episode
            && playing
            && qs.bookmark_at.is_none_or(|t| t.elapsed() >= QUEUE_EVERY)
        {
            qs.bookmark_at = Some(Instant::now());
            if let Some(remote) = &self.remote {
                remote.job(
                    &r.server,
                    Job::Bookmark {
                        id: r.id.clone(),
                        pos: snap.position,
                    },
                );
            }
        }
        let due = self
            .queue_sync
            .dirty_at
            .is_some_and(|t| t.elapsed() >= QUEUE_SETTLE);
        if !due {
            return;
        }
        self.queue_sync.dirty_at = None;
        self.queue_sync.sent_at = Some(Instant::now());
        if let Some((server, ids, current)) = self.server_queue()
            && let Some(remote) = &self.remote
        {
            remote.job(
                &server,
                Job::SaveQueue {
                    ids,
                    current,
                    pos: snap.position,
                },
            );
        }
    }

    /// Tell the server that a song is playing, paused or done, and where it
    /// is, the way Plex's own players do. That puts PatinaPlayer on Plex's
    /// dashboard and counts the play once it gets past the end.
    fn timeline_tick(&mut self) {
        use crate::remote::Timeline;
        let snap = self.player.snapshot();
        let now = snap
            .track
            .as_ref()
            .and_then(|t| {
                let r = t.remote.as_ref().filter(|r| !r.episode)?;
                Some((r.server.clone(), r.id.clone(), t.duration))
            })
            .filter(|(server, _, _)| {
                self.server(server)
                    .is_some_and(|c| c.kind.reports_timeline())
            });
        let state = match snap.state {
            PlayState::Playing => Timeline::Playing,
            PlayState::Paused => Timeline::Paused,
            PlayState::Stopped => Timeline::Stopped,
        };
        let send = |song: &(String, String, Option<Duration>),
                    state: Timeline,
                    pos: Duration,
                    continuing: bool| {
            let (server, id, dur) = song.clone();
            std::thread::spawn(move || {
                let res = crate::remote::registry()
                    .client(&server)
                    .and_then(|c| c.timeline(&id, state, pos, dur, continuing));
                if let Err(e) = res {
                    log::debug!("{server} timeline: {e}");
                }
            });
        };
        let ts = &mut self.timeline;
        let same = match (&ts.song, &now) {
            (Some(a), Some(b)) => a.0 == b.0 && a.1 == b.1,
            (None, None) => true,
            _ => false,
        };
        if !same {
            // The last song ends where it was last seen.
            if let Some(prev) = ts.song.take()
                && ts.state != Some(Timeline::Stopped)
            {
                let end = prev.2.filter(|d| ts.pos + Duration::from_secs(2) >= *d);
                send(
                    &prev,
                    Timeline::Stopped,
                    end.unwrap_or(ts.pos),
                    now.is_some(),
                );
            }
            ts.song = now.clone();
            ts.state = None;
            ts.sent_at = None;
        }
        let Some(song) = now else { return };
        ts.pos = snap.position;
        let every = if state == Timeline::Playing {
            TIMELINE_EVERY
        } else {
            TIMELINE_PAUSED
        };
        let due = ts.state != Some(state)
            || (state != Timeline::Stopped && ts.sent_at.is_none_or(|t| t.elapsed() >= every));
        if due {
            ts.state = Some(state);
            ts.sent_at = Some(Instant::now());
            send(&song, state, snap.position, false);
        }
    }

    /// Save the queue to its server now, waiting for the answer. Both
    /// frontends call this on the way out.
    pub fn before_quit(&mut self) {
        if let Some((server, ids, current)) = self.server_queue()
            && let Ok(c) = remote::registry().client(&server)
        {
            let pos = self.player.snapshot().position;
            if let Err(e) = c.save_queue(&ids, current.as_deref(), pos) {
                log::warn!("couldn't save the queue to {server}: {e}");
            }
        }
    }
}
