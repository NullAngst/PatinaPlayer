//! Which album a "Find cover art" or "Use an image" is for: a row, the
//! open album, or the song playing. Or which artist, for their picture.
//! The finding and saving is in [`crate::cover`] and
//! [`crate::artist_art`]; frontends run it off their own thread, since it
//! waits on the network.

use std::path::{Path, PathBuf};

use super::{Browser, Item, Source};
use crate::library::tags::album_dir;

/// What a picture is being chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum CoverKind {
    /// An album's cover.
    #[default]
    Album,
    /// An artist's picture.
    Artist,
}

/// The album a cover is being chosen for, or the artist a picture is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CoverTarget {
    pub kind: CoverKind,
    /// Its folder: where `album_art.jpg` goes, and what the app's own copy
    /// is filed under. For a radio station, what its picture goes by
    /// ([`crate::station_art::path`]). For an artist, their own folder (where
    /// `artist.jpg` goes), or empty when they have none.
    #[serde(with = "crate::control::wire::path")]
    pub dir: PathBuf,
    /// What to look for online. An artist's picture uses only `artist`.
    pub artist: String,
    pub album: String,
    /// The year it came out, where known: a better match online.
    pub year: Option<i32>,
    /// What to call it on screen.
    pub label: String,
}

impl CoverTarget {
    /// The picture of the radio station called `name`, at `url`.
    fn station(name: &str, url: &str) -> Self {
        Self {
            kind: CoverKind::Album,
            dir: crate::station_art::path(url),
            artist: String::new(),
            album: name.into(),
            year: None,
            label: name.into(),
        }
    }

    /// It's a radio station's picture. There's nowhere to look for those.
    pub fn is_station(&self) -> bool {
        crate::station_art::is_station(&self.dir)
    }

    /// Look online. Waits on the network, so call it off the UI thread.
    pub fn search(&self) -> Vec<crate::cover::Found> {
        match self.kind {
            CoverKind::Album => crate::cover::search_year(&self.artist, &self.album, self.year),
            CoverKind::Artist => crate::artist_art::search(&self.artist),
        }
    }

    /// Save a picture for it: here, or through `link`, on the device of
    /// the player being controlled. Can take a moment.
    pub fn save_on(
        &self,
        link: Option<&crate::control::link::Link>,
        bytes: &[u8],
    ) -> Result<crate::cover::Saved, String> {
        match link {
            Some(l) => l.save_cover(self, bytes),
            None => self.save(bytes),
        }
    }

    /// Save a picture's bytes for it.
    pub fn save(&self, bytes: &[u8]) -> Result<crate::cover::Saved, String> {
        match self.kind {
            CoverKind::Album => crate::cover::save(&self.dir, bytes),
            CoverKind::Artist => crate::artist_art::save(&self.artist, self.folder(), bytes),
        }
    }

    /// Save an image file for it.
    pub fn save_file(&self, file: &Path) -> Result<crate::cover::Saved, String> {
        match self.kind {
            CoverKind::Album => crate::cover::save_file(&self.dir, file),
            CoverKind::Artist => crate::artist_art::save_file(&self.artist, self.folder(), file),
        }
    }

    fn folder(&self) -> Option<&Path> {
        (!self.dir.as_os_str().is_empty()).then_some(self.dir.as_path())
    }

    /// "\"Bleach\" by Nirvana", or "Nirvana" for an artist.
    pub fn what(&self) -> String {
        match (self.kind, self.album.is_empty(), self.artist.is_empty()) {
            (CoverKind::Artist, _, _) => self.artist.clone(),
            (_, false, false) => format!("\"{}\" by {}", self.album, self.artist),
            (_, false, true) => format!("\"{}\"", self.album),
            _ => self.label.clone(),
        }
    }
}

/// The folder of the album that the song at `p` is on.
pub(crate) fn album_folder(p: &Path) -> &Path {
    p.parent().map(album_dir).unwrap_or(p)
}

fn of_track_path(p: &Path) -> PathBuf {
    album_folder(p).to_path_buf()
}

impl Browser {
    /// The album a row stands for. Songs give their album, folders
    /// themselves.
    pub fn cover_target(&self, item: &Item) -> Option<CoverTarget> {
        match item {
            Item::Album(a) => Some(CoverTarget {
                kind: CoverKind::Album,
                year: a.year,
                dir: a
                    .cover_track
                    .as_deref()
                    .map(of_track_path)
                    .unwrap_or_else(|| a.dir.clone()),
                artist: a.artist.clone(),
                album: a.name.clone(),
                label: a.name.clone(),
            }),
            Item::Track(t) => Some(CoverTarget {
                kind: CoverKind::Album,
                year: t.year,
                dir: of_track_path(&t.path),
                artist: t
                    .album_artist
                    .clone()
                    .or_else(|| t.artist.clone())
                    .unwrap_or_default(),
                album: t.album.clone().unwrap_or_default(),
                label: t.album.clone().unwrap_or_else(|| t.title.clone()),
            }),
            Item::Dir { path, name } => {
                // Its songs' tags say what to look for; the folder's name
                // when it has none of its own (an artist's folder).
                let first = self
                    .lib
                    .as_ref()
                    .and_then(|l| l.tracks_under(path).ok())
                    .and_then(|v| v.into_iter().next());
                let (artist, album) = match &first {
                    Some(t) => (
                        t.album_artist
                            .clone()
                            .or_else(|| t.artist.clone())
                            .unwrap_or_default(),
                        t.album.clone().unwrap_or_else(|| name.clone()),
                    ),
                    None => (String::new(), name.clone()),
                };
                Some(CoverTarget {
                    kind: CoverKind::Album,
                    year: first.as_ref().and_then(|t| t.year),
                    dir: path.clone(),
                    artist,
                    album,
                    label: name.clone(),
                })
            }
            Item::Artist(a) => Some(self.artist_target(&a.name)),
            Item::Station { station: s, .. } => Some(CoverTarget::station(&s.name, &s.url)),
            _ => None,
        }
    }

    /// An artist's picture.
    fn artist_target(&self, name: &str) -> CoverTarget {
        CoverTarget {
            kind: CoverKind::Artist,
            dir: self
                .lib
                .as_ref()
                .and_then(|l| crate::artist_art::artist_dir(l, name))
                .unwrap_or_default(),
            artist: name.to_string(),
            album: String::new(),
            year: None,
            label: name.to_string(),
        }
    }

    /// The selected row's album.
    pub fn selected_cover_target(&self) -> Option<CoverTarget> {
        far_look!(self, SelectedCoverTarget {});
        self.cover_target(&self.selected_item()?)
    }

    /// The open album's, for its header; the open artist's picture.
    pub fn level_cover_target(&self) -> Option<CoverTarget> {
        far_look!(self, LevelCoverTarget {});
        match self.level().map(|l| &l.source)? {
            Source::Album { key } => {
                let a = self.lib.as_ref()?.album(key).ok().flatten()?;
                self.cover_target(&Item::Album(a))
            }
            Source::ArtistAlbums(name) => Some(self.artist_target(name)),
            _ => None,
        }
    }

    /// The album of the song playing, or the station.
    pub fn playing_cover_target(&self) -> Option<CoverTarget> {
        far_look!(self, PlayingCoverTarget {});
        let t = self.player.snapshot().track?;
        if let (true, Some(url)) = (t.is_live(), &t.url) {
            return Some(CoverTarget::station(&t.display_title(), url));
        }
        if t.kind != crate::track::MediaKind::File || t.path.as_os_str().is_empty() {
            return None;
        }
        if let Some(row) = self
            .lib
            .as_ref()
            .and_then(|l| l.track_by_path(&t.path).ok().flatten())
        {
            return self.cover_target(&Item::Track(row));
        }
        Some(CoverTarget {
            kind: CoverKind::Album,
            year: None,
            dir: of_track_path(&t.path),
            artist: t.artist.clone().unwrap_or_default(),
            album: t.album.clone().unwrap_or_default(),
            label: t.album.clone().unwrap_or_else(|| t.display_title()),
        })
    }

    /// A picture was saved for `t`: say where, and show it.
    pub fn cover_saved(&mut self, t: &CoverTarget, saved: &crate::cover::Saved) {
        self.new_covers.push(t.clone());
        far!(
            self,
            CoverSaved {
                target: t.clone(),
                saved: saved.clone()
            }
        );
        self.note(match t.is_station() {
            true => format!("Saved the picture for {}", t.label),
            false => saved.describe(),
        });
        // Rows show covers from their folders; nothing in them changed,
        // but they draw again with the new one.
        self.touch();
    }

    /// Take the picture of a radio station away.
    pub fn clear_station_picture(&mut self, t: &CoverTarget) {
        self.new_covers.push(t.clone());
        far!(self, ClearStationPicture { target: t.clone() });
        self.note(match crate::station_art::forget(&t.dir) {
            true => format!("Took the picture off {}", t.label),
            false => format!("{} has no picture", t.label),
        });
        self.touch();
    }

    /// What has a new picture since the last call, for a front end to
    /// forget the old one it loaded.
    pub fn take_new_covers(&mut self) -> Vec<CoverTarget> {
        std::mem::take(&mut self.new_covers)
    }
}
