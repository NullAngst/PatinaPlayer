//! Edit tags: the form for a song or an album in the library, and saving
//! it. The files are changed on a thread of their own, since they can be on
//! a slow disk; [`crate::tag_edit`] does the changing.

use std::path::{Path, PathBuf};

use super::*;
use crate::browse::info::InfoTarget;
use crate::library::{Library, scan};
use crate::tag_edit::{self, Change as TagChange, Field, FormField};
use crate::track::TrackInfo;

/// The form, filled in with what the files say now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TagForm {
    pub target: InfoTarget,
    /// "Bleach, 13 songs", or the song's title.
    pub title: String,
    pub fields: Vec<FormField>,
}

impl TagForm {
    /// What to save, once `values` are what the fields say: the ones that
    /// changed. What's wrong with one, if something is.
    pub fn changes(&self, values: &[String]) -> Result<Vec<TagChange>, String> {
        let changed = self.fields.iter().zip(values).filter(|(f, v)| {
            // Songs with different ones, left as they are.
            f.value.trim() != v.trim()
        });
        changed
            .map(|(f, v)| {
                let c = TagChange {
                    field: f.field,
                    value: v.trim().to_string(),
                };
                tag_edit::check(&c).map(|()| c)
            })
            .collect()
    }
}

/// How changing the files went.
pub(super) struct Saved {
    /// The album they were on, and one of the songs, to find it again if
    /// it's called something else now.
    album: Option<(String, PathBuf)>,
    songs: Vec<TrackInfo>,
    /// The first file that wouldn't change, and how many didn't.
    failed: Option<(String, usize)>,
}

impl Browser {
    /// Whether a row has tags that can be changed: music in a folder. A
    /// server's songs have theirs on the server, and Android doesn't let
    /// apps change files that aren't their own.
    pub fn can_edit_tags(&self, item: &Item) -> bool {
        if cfg!(target_os = "android") && self.far.is_none() {
            return false;
        }
        match item {
            Item::Track(t) => !crate::remote::is_remote(&t.path),
            Item::Album(a) => a.server().is_none(),
            _ => false,
        }
    }

    /// The form for a song or an album. None, with a note why, when there
    /// is none to fill in.
    pub fn tag_form(&mut self, target: &InfoTarget) -> Option<TagForm> {
        far!(
            self,
            TagForm {
                target: target.clone()
            }
        );
        let songs = self.songs_to_tag(target);
        let fields = match target {
            InfoTarget::Song(_) => &Field::SONG[..],
            InfoTarget::Album(_) => &Field::ALBUM[..],
        };
        let Some(first) = songs.first() else {
            self.error("Only music in your folders can have its tags changed here");
            return None;
        };
        let paths: Vec<PathBuf> = songs.iter().map(|t| t.path.clone()).collect();
        let title = match target {
            InfoTarget::Song(_) => first.title.clone(),
            InfoTarget::Album(_) => format!(
                "{}, {}",
                first.album.as_deref().unwrap_or("Unknown album"),
                super::count(songs.len())
            ),
        };
        match tag_edit::read(&paths, fields) {
            Ok(fields) => Some(TagForm {
                target: target.clone(),
                title,
                fields,
            }),
            Err(e) => {
                self.error(e);
                None
            }
        }
    }

    /// The library's songs a form is about. Asked again when it's saved
    /// rather than taken from the form: a controller can say anything.
    fn songs_to_tag(&self, target: &InfoTarget) -> Vec<TrackRow> {
        let Some(lib) = &self.lib else {
            return Vec::new();
        };
        let mut songs = match target {
            InfoTarget::Song(p) => lib.track_by_path(p).ok().flatten().into_iter().collect(),
            InfoTarget::Album(k) => lib.album_tracks(k).unwrap_or_default(),
        };
        songs.retain(|t| !crate::remote::is_remote(&t.path));
        songs
    }

    /// Put the changes in the files. How it went comes as a note.
    pub fn save_tags(&mut self, target: &InfoTarget, changes: Vec<TagChange>) {
        far!(
            self,
            SaveTags {
                target: target.clone(),
                changes
            }
        );
        if changes.is_empty() {
            return self.note("Nothing to change");
        }
        // The form checked these, but a controller can say anything.
        if let Some(why) = changes.iter().find_map(|c| tag_edit::check(c).err()) {
            return self.error(why);
        }
        if self.tag_job.is_some() {
            return self.error("Still saving the last changes. Try again in a moment");
        }
        let songs = self.songs_to_tag(target);
        let Some(db) = self.library_db().filter(|_| !songs.is_empty()) else {
            return self.error("That isn't in the library any more");
        };
        let n = songs.len();
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(change_files(&db, &songs, &changes));
        });
        self.tag_job = Some(rx);
        if n > 1 {
            self.note(format!("Changing the tags of {}…", super::count(n)));
        }
    }

    pub(super) fn poll_tags(&mut self) {
        use crossbeam_channel::TryRecvError;
        let done = match self.tag_job.as_ref().map(|rx| rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Err(TryRecvError::Disconnected)) => {
                self.tag_job = None;
                return self.error("Something went wrong changing the tags");
            }
            Some(Ok(done)) => done,
        };
        self.tag_job = None;
        let n = done.songs.len();
        match &done.failed {
            Some((why, 1)) if n == 0 => self.error(why.clone()),
            Some((why, all)) if n == 0 => self.error(format!("None of the {all} changed. {why}")),
            Some((why, some)) => self.error(format!(
                "Changed {}, but {some} didn't. {why}",
                super::count(n)
            )),
            None => self.note(format!("Changed the tags of {}", super::count(n))),
        }
        if n == 0 {
            return;
        }
        self.player.send(crate::Command::NewTags(done.songs));
        if let Some((old, song)) = done.album {
            self.follow_album(&old, &song);
        }
        self.avail_dirty = true;
        self.refresh_visible();
        self.rebuild_sidebar();
    }

    /// An album that's called something else is another one to the library.
    /// Where the old one is open, the new one is now.
    fn follow_album(&mut self, old: &str, song: &Path) {
        let Some(lib) = &self.lib else { return };
        let gone = matches!(lib.album(old), Ok(None));
        let new = lib.track_by_path(song).ok().flatten().map(|t| t.album_key);
        let Some(new) = new.filter(|_| gone) else {
            return;
        };
        for level in self.stacks.values_mut().flatten() {
            if let Source::Album { key } = &mut level.source
                && key == old
            {
                key.clone_from(&new);
            }
        }
    }
}

/// Change the files one by one, and read them into the library again.
fn change_files(db: &Path, songs: &[TrackRow], changes: &[TagChange]) -> Saved {
    let mut failed: Vec<String> = Vec::new();
    let mut done: Vec<&TrackRow> = Vec::new();
    for t in songs {
        match tag_edit::write(&t.path, changes) {
            Ok(()) => done.push(t),
            Err(e) => {
                log::warn!("tags: {}: {e}", t.path.display());
                failed.push(format!("{}: {e}", tag_edit::name(&t.path)));
            }
        }
    }
    let read_again = Library::open(db).and_then(|mut lib| {
        let paths: Vec<PathBuf> = done.iter().map(|t| t.path.clone()).collect();
        scan::read_again(&mut lib, &paths)
    });
    if let Err(e) = read_again {
        failed.push(format!("The library didn't take the changes: {e}"));
    }
    Saved {
        album: done.first().map(|t| (t.album_key.clone(), t.path.clone())),
        songs: done
            .iter()
            .filter_map(|t| TrackInfo::probe(&t.path).ok())
            .collect(),
        failed: failed.first().map(|why| (why.clone(), failed.len())),
    }
}
