//! Pictures over the remote control: the covers and artists' pictures a
//! controller draws, and the ones picked on it to save here.
//!
//! Only of music this player has. A path that a controller sends can be
//! any at all, and the code opens this app, not the rest of the device: a
//! folder of photos isn't there to look into, or to leave a file in. A
//! radio station's isn't a path at all, only a name for its picture.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use crate::artist_art;
use crate::browse::covers::{CoverKind, CoverTarget, album_folder};
use crate::cover::Saved;
use crate::http_server::Request;
use crate::library::Library;
use crate::locks::LockExt;
use crate::player::Player;

/// The sizes a picture goes out at, in pixels.
const SMALLEST: u32 = 32;
const BIGGEST: u32 = 1200;
/// And when none is asked for.
const USUAL: u32 = 600;

pub(super) struct Pictures {
    player: Player,
    /// The library's file.
    file: PathBuf,
    /// That, open, between one question and the next. Scrolling through
    /// artists asks a few a second, and opening it costs more than asking.
    library: Mutex<Option<Library>>,
}

impl Pictures {
    pub fn new(player: Player, file: PathBuf) -> Self {
        Self {
            player,
            file,
            library: Mutex::default(),
        }
    }

    /// The picture asked for: a song's cover, a folder's, or an artist's.
    /// Its bytes, and what kind they are.
    pub fn get(&self, req: &Request) -> Option<(Vec<u8>, &'static str)> {
        let size = req
            .param("size")
            .and_then(|s| String::from_utf8(s).ok()?.parse().ok())
            .unwrap_or(USUAL)
            .clamp(SMALLEST, BIGGEST);
        let name = req.param("path").filter(|n| !n.is_empty())?;
        let path = |n| PathBuf::from(OsString::from_vec(n));
        let f = match req.param("kind")?.as_slice() {
            b"track" => {
                let song = path(name);
                self.has_song(&song)
                    .then(|| crate::art::cached_file(&song, size))??
            }
            b"dir" => {
                let dir = path(name);
                if !self.has_folder(&dir) {
                    return None;
                }
                crate::art::cached_dir_file(&dir, size).or_else(|| {
                    self.with_library(|l| crate::stand_in::folder_file(l, &dir, size))?
                })?
            }
            b"artist" => {
                let name = String::from_utf8(name).ok()?;
                self.with_library(|l| artist_art::cached_file(l, &name, size))??
            }
            _ => return None,
        };
        let kind = match f.extension().and_then(|e| e.to_str()) {
            Some("png") => "image/png",
            _ => "image/jpeg",
        };
        Some((std::fs::read(f).ok()?, kind))
    }

    /// Save a picture that was picked on the controller.
    pub fn save(&self, t: &CoverTarget, bytes: &[u8]) -> Result<Saved, String> {
        match t.kind {
            CoverKind::Album if t.is_station() => t.save(bytes),
            CoverKind::Album if self.has_folder(&t.dir) => t.save(bytes),
            CoverKind::Album => Err("That album isn't in this player's library".into()),
            // The library knows where an artist's own folder is, whatever
            // the controller takes it for.
            CoverKind::Artist => {
                let dir = self.with_library(|l| artist_art::artist_dir(l, &t.artist));
                artist_art::save(&t.artist, dir.flatten().as_deref(), bytes)
            }
        }
    }

    // ----- What this player has -----

    /// A song on a server, in the library's folders, or in the queue: one
    /// opened with the app can be from anywhere. Or a radio station.
    fn has_song(&self, song: &Path) -> bool {
        crate::remote::is_remote(song)
            || crate::station_art::is_station(song)
            || self.is_in_library(song)
            || self.is_queued(|queued| queued == song)
    }

    /// The same for the folder of some.
    fn has_folder(&self, dir: &Path) -> bool {
        crate::remote::is_remote(dir)
            || self.is_in_library(dir)
            || self.is_queued(|queued| queued.parent() == Some(dir) || album_folder(queued) == dir)
    }

    fn is_in_library(&self, path: &Path) -> bool {
        // One with ".." in it can start in the library and end elsewhere.
        if path.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        self.with_library(|l| l.roots().unwrap_or_default())
            .is_some_and(|all| all.iter().any(|root| path.starts_with(root)))
    }

    fn is_queued(&self, song: impl Fn(&Path) -> bool) -> bool {
        let q = self.player.queue();
        let mut all = q.play_order().iter().filter_map(|id| q.get(*id));
        all.any(|e| song(&e.info.path))
    }

    /// Ask the library something. Not under the lock: an artist's picture
    /// may come from a server first, and others don't wait for that. They
    /// open the library for themselves then.
    fn with_library<T>(&self, ask: impl FnOnce(&Library) -> T) -> Option<T> {
        let open = self.library.locked().take();
        // Only one that's there: opening it would make it.
        let library = open.or_else(|| {
            let there = self.file.is_file();
            there.then(|| Library::open(&self.file).ok())?
        })?;
        let answer = ask(&library);
        *self.library.locked() = Some(library);
        Some(answer)
    }
}
