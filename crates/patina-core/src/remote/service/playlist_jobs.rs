//! Changing a server's playlists, and what happens when that doesn't work.
//!
//! The copy here changes at once, so a change the server didn't get is
//! either sent again later or undone here by reading the list back. It's
//! never left showing something the server doesn't have.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::{Job, RemoteEvent, SEND_AGAIN, Worker};
use crate::locks::LockExt;
use crate::remote::{Client, RemoteError, sync};

/// Playlist changes on their way to each server. While there are any, a
/// list read from the server is older than the one here.
#[derive(Default)]
pub(super) struct OnTheWay(Mutex<HashMap<String, Arc<()>>>);

/// One of them. It counts until it's dropped.
pub(super) type Ticket = Arc<()>;

impl OnTheWay {
    pub(super) fn ticket(&self, server: &str) -> Ticket {
        self.0.locked().entry(server.into()).or_default().clone()
    }

    pub(super) fn any(&self, server: &str) -> bool {
        // The one in the map isn't a change.
        let all = self.0.locked();
        all.get(server).is_some_and(|t| Arc::strong_count(t) > 1)
    }
}

/// How often to try a playlist again before giving up on it. Some lists a
/// server will never take, and the others wait for this one.
const TRIES: u32 = 20;

/// A change that hasn't reached the server yet.
pub(super) enum Unsent {
    /// These at the end. Never asked for so far, so it can't be there twice.
    Add(Vec<String>),
    Songs {
        songs: Vec<String>,
        /// What the server had when this was changed. None once it was
        /// asked: some servers empty a list and fill it again, so it can
        /// hold half by now.
        was: Option<Vec<String>>,
        tries: u32,
    },
}

/// Worth asking again: nobody answered, or not in a way that says no.
fn may_work_later(e: &RemoteError) -> bool {
    match e {
        RemoteError::Http(_) | RemoteError::Parse(_) | RemoteError::NotConnected(_) => true,
        RemoteError::Server { code, .. } => (500..600).contains(code),
        _ => false,
    }
}

/// What became of a playlist sent to the server.
enum Sent {
    Done,
    /// Somebody else changed it there since it was read.
    ChangedThere,
}

fn send(
    c: &dyn Client,
    id: &str,
    songs: &[String],
    was: &mut Option<Vec<String>>,
) -> Result<Sent, RemoteError> {
    if let Some(before) = was {
        let there = c.playlist_songs(id)?;
        if !there.iter().map(|s| &s.id).eq(before.iter()) {
            return Ok(Sent::ChangedThere);
        }
    }
    *was = None;
    c.replace_playlist(id, songs).map(|()| Sent::Done)
}

impl Worker {
    pub(super) fn playlist_job(&mut self, job: Job) {
        let name = self.cfg.name.clone();
        let c = self.client.clone();
        let here = || c.as_deref().ok_or(RemoteError::NotConnected(name.clone()));
        // The list it's about, to read back if this doesn't work.
        let mut about = None;
        let res = match job {
            Job::CreatePlaylist { name: list, songs } => here()
                .and_then(|c| c.create_playlist(&list, &songs))
                .map(|_| {
                    self.say(RemoteEvent::Done(format!("Made \"{list}\" on {name}")));
                }),
            Job::ReplacePlaylist { id, songs, was } => {
                let was = match self.unsent.remove(&id) {
                    Some(Unsent::Songs { was, .. }) => was,
                    Some(Unsent::Add(new)) => Some(without_end(was, &new)),
                    None => Some(was),
                };
                self.replace(c.as_deref(), id, songs, was, 0);
                Ok(())
            }
            Job::AddToPlaylist { id, songs } => match (self.unsent.remove(&id), &c) {
                (
                    Some(Unsent::Songs {
                        songs: mut all,
                        was,
                        tries,
                    }),
                    _,
                ) => {
                    all.extend(songs);
                    self.replace(c.as_deref(), id, all, was, tries);
                    Ok(())
                }
                (Some(Unsent::Add(mut all)), _) => {
                    all.extend(songs);
                    self.unsent.insert(id, Unsent::Add(all));
                    self.next_sync = Instant::now();
                    Ok(())
                }
                (None, None) => {
                    self.unsent.insert(id, Unsent::Add(songs));
                    self.kept_for_later();
                    Ok(())
                }
                (None, Some(c)) => {
                    let r = c.add_to_playlist(&id, &songs);
                    about = Some(id);
                    r
                }
            },
            Job::RenamePlaylist { id, name: n } => {
                let r = here().and_then(|c| c.rename_playlist(&id, &n));
                about = Some(id);
                r
            }
            Job::DeletePlaylist { id } => {
                self.unsent.remove(&id);
                let r = here().and_then(|c| c.delete_playlist(&id));
                about = Some(id);
                r
            }
            _ => return,
        };
        if let Err(e) = res {
            if let Some(id) = about {
                self.read_back(&id);
            }
            self.say(RemoteEvent::Error(format!("{name}: {e}")));
        }
        if let Some(c) = c
            && self.unsent.is_empty()
        {
            // Read them back, so the copy here matches the server.
            match self.read_playlists(c.as_ref()) {
                Ok(_) => self.say(RemoteEvent::Changed),
                Err(e) => log::warn!("{name} playlists: {e}"),
            }
        }
    }

    /// Unless there's a change on its way: they're read after that.
    pub(super) fn read_playlists(&mut self, c: &dyn Client) -> sync::Result<bool> {
        let (name, kind) = (&self.cfg.name, self.cfg.kind);
        let changing = || self.ctx.on_the_way.any(name);
        sync::sync_playlists_unless(&mut self.lib, name, kind, c, &changing)
    }

    /// Playlists the server doesn't have yet. Until they're through, what
    /// it has of them isn't read back: it could be half.
    pub(super) fn send_again(&mut self, c: &dyn Client) {
        for (id, u) in std::mem::take(&mut self.unsent) {
            match u {
                Unsent::Songs { songs, was, tries } => self.replace(Some(c), id, songs, was, tries),
                Unsent::Add(songs) => {
                    if let Err(e) = c.add_to_playlist(&id, &songs) {
                        self.read_back(&id);
                        self.say(RemoteEvent::Error(format!("{}: {e}", self.name())));
                    }
                }
            }
        }
    }

    /// Set a playlist's songs. When that doesn't work it's kept to do over.
    fn replace(
        &mut self,
        c: Option<&dyn Client>,
        id: String,
        songs: Vec<String>,
        mut was: Option<Vec<String>>,
        tries: u32,
    ) {
        let Some(c) = c else {
            self.unsent.insert(id, Unsent::Songs { songs, was, tries });
            return self.kept_for_later();
        };
        let name = self.name().to_string();
        match send(c, &id, &songs, &mut was) {
            Ok(Sent::Done) => {}
            Ok(Sent::ChangedThere) => {
                self.read_back(&id);
                self.say(RemoteEvent::Error(format!(
                    "That playlist changed on {name} in the meantime. Here it is as it is there \
                     now; make your change again"
                )));
            }
            Err(e) if may_work_later(&e) && tries < TRIES => {
                log::info!("{name}: playlist {id} can't be sent yet: {e}");
                if tries == 0 {
                    self.say(RemoteEvent::Error(format!(
                        "{name}: {e}. The playlist will be sent again"
                    )));
                }
                let tries = tries + 1;
                self.unsent.insert(id, Unsent::Songs { songs, was, tries });
                self.next_sync = Instant::now() + SEND_AGAIN;
            }
            Err(e) => {
                self.read_back(&id);
                self.say(RemoteEvent::Error(format!("{name}: {e}")));
            }
        }
    }

    fn kept_for_later(&self) {
        self.say(RemoteEvent::Done(format!(
            "{} isn't connected right now. The playlist changes there once it is",
            self.name()
        )));
    }

    /// Read this one from the server at the next sync, whatever it says
    /// about having changed.
    fn read_back(&self, id: &str) {
        if let Err(e) = sync::playlist_unsure(&self.lib, self.name(), id) {
            log::warn!("{}: playlist {id}: {e}", self.name());
        }
    }
}

/// `list` without what was added at its end.
fn without_end(mut list: Vec<String>, added: &[String]) -> Vec<String> {
    if list.ends_with(added) {
        list.truncate(list.len() - added.len());
    }
    list
}
