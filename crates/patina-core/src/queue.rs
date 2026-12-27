//! The play queue: what's in it, what order it plays in, and what comes
//! next. Shared between the core thread and the decoder thread behind a
//! mutex. Neither of those is the real-time thread, so a lock is fine.
//!
//! Everything outside this file refers to entries by [`EntryId`], never by
//! position. Positions shift when you reorder or remove; ids don't, so the
//! decoder can be halfway through the next track while you drag things
//! around and nothing gets confused.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::track::{MediaKind, TrackInfo};

pub type EntryId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub id: EntryId,
    pub info: TrackInfo,
    /// Tags are known (from the library, or read from the file).
    pub probed: bool,
    /// Last attempt to open this file failed.
    pub failed: bool,
    /// Changes whenever `info` or `failed` does, so a frontend can keep
    /// what it drew for an entry until then.
    pub rev: u64,
}

/// What a copy of the queue on another device needs to catch up: the
/// order, and only the entries it hasn't got as they are now.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct QueueNews {
    pub version: u64,
    /// Every entry, in play order.
    pub order: Vec<EntryId>,
    pub current: Option<EntryId>,
    pub shuffle: bool,
    pub changed: Vec<Entry>,
}

#[derive(Debug, Default)]
pub struct Queue {
    /// Entries in the order they were queued. This is the play order
    /// whenever shuffle is off.
    entries: Vec<Entry>,
    /// id -> index into `entries`.
    index: HashMap<EntryId, usize>,
    /// Play order as ids.
    order: Vec<EntryId>,
    current: Option<EntryId>,
    pub repeat: Repeat,
    shuffle: bool,
    next_id: EntryId,
    /// Bumped on every change, so frontends know when to redraw.
    pub version: u64,
    rng: u64,
    /// The queue was cleared while this entry played. It's all that's
    /// left, nothing follows it (Repeat All doesn't bring it round again),
    /// and it goes too once it has played out. Anything queued after the
    /// clear lifts this.
    ending: Option<EntryId>,
}

impl Queue {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            rng: seed | 1,
            next_id: 1,
            ..Default::default()
        }
    }

    /// The news for a copy that has the queue as of `version`, when its
    /// newest entry was `top`. Ids only go up, so a higher one is new.
    pub fn news(&self, version: u64, top: EntryId) -> QueueNews {
        QueueNews {
            version: self.version,
            order: self.order.clone(),
            current: self.current,
            shuffle: self.shuffle,
            changed: self
                .entries
                .iter()
                .filter(|e| e.id > top || e.rev > version)
                .cloned()
                .collect(),
        }
    }

    /// How many entries that is.
    pub fn changed_since(&self, version: u64, top: EntryId) -> usize {
        self.entries
            .iter()
            .filter(|e| e.id > top || e.rev > version)
            .count()
    }

    /// The newest entry's id, for [`Self::news`].
    pub fn top(&self) -> EntryId {
        self.entries.iter().map(|e| e.id).max().unwrap_or(0)
    }

    /// Bring this copy up to date. It keeps the entries in play order,
    /// whatever the shuffle: the order they were queued in only matters
    /// to the queue itself, on the other device.
    pub fn catch_up(&mut self, news: QueueNews) {
        let mut have: HashMap<EntryId, Entry> = std::mem::take(&mut self.entries)
            .into_iter()
            .chain(news.changed)
            .map(|e| (e.id, e))
            .collect();
        self.entries = news.order.iter().filter_map(|id| have.remove(id)).collect();
        self.order = self.entries.iter().map(|e| e.id).collect();
        self.reindex();
        self.current = news.current;
        self.shuffle = news.shuffle;
        self.version = news.version;
    }

    fn reindex(&mut self) {
        self.index = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id, i))
            .collect();
    }

    fn touch(&mut self) {
        self.version += 1;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn current(&self) -> Option<EntryId> {
        self.current
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn get(&self, id: EntryId) -> Option<&Entry> {
        self.index.get(&id).map(|&i| &self.entries[i])
    }

    pub fn contains(&self, id: EntryId) -> bool {
        self.index.contains_key(&id)
    }

    pub fn path(&self, id: EntryId) -> Option<PathBuf> {
        self.get(id).map(|e| e.info.path.clone())
    }

    /// Entries in play order, for drawing.
    pub fn play_order(&self) -> &[EntryId] {
        &self.order
    }

    /// Position of an entry in play order.
    pub fn position(&self, id: EntryId) -> Option<usize> {
        self.order.iter().position(|&i| i == id)
    }

    /// Entry at a play-order position.
    pub fn at(&self, pos: usize) -> Option<&Entry> {
        self.order.get(pos).and_then(|&id| self.get(id))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.order.clear();
        self.current = None;
        self.ending = None;
        self.touch();
    }

    /// Take everything out but `keep`, which stays current and is the last
    /// to play. Clearing the queue while a song plays: what was coming up
    /// goes, the song doesn't.
    pub fn clear_except(&mut self, keep: EntryId) {
        let Some(&i) = self.index.get(&keep) else {
            self.clear();
            return;
        };
        let e = self.entries.swap_remove(i);
        self.entries.clear();
        self.entries.push(e);
        self.order = vec![keep];
        self.current = Some(keep);
        self.ending = Some(keep);
        self.reindex();
        self.touch();
    }

    /// The entry left playing after a clear, if it's still the only one.
    pub fn ending(&self) -> Option<EntryId> {
        self.ending
    }

    fn push_entry(&mut self, info: TrackInfo, probed: bool) -> EntryId {
        let id = self.next_id;
        self.next_id += 1;
        self.index.insert(id, self.entries.len());
        self.entries.push(Entry {
            id,
            info,
            probed,
            failed: false,
            rev: 0,
        });
        id
    }

    /// Append files that haven't been probed. Returns (id, path) pairs for
    /// the tag prober.
    pub fn append(&mut self, paths: Vec<PathBuf>) -> Vec<(EntryId, PathBuf)> {
        self.ending = None;
        let mut added = Vec::with_capacity(paths.len());
        for p in paths {
            let id = self.push_entry(TrackInfo::unprobed(&p), false);
            added.push((id, p));
        }
        self.place(added.iter().map(|(id, _)| *id).collect());
        self.touch();
        added
    }

    /// Append tracks whose tags are already known (from the library).
    pub fn append_tracks(&mut self, tracks: Vec<TrackInfo>) -> Vec<EntryId> {
        self.ending = None;
        let ids: Vec<EntryId> = tracks
            .into_iter()
            .map(|t| self.push_entry(t, true))
            .collect();
        self.place(ids.clone());
        self.touch();
        ids
    }

    /// Put new entries in play order: at the end, or with shuffle on,
    /// anywhere after the current track, so they're still coming up. All
    /// at once, since putting a whole library in one by one moves
    /// everything behind each of them.
    fn place(&mut self, mut new: Vec<EntryId>) {
        if !self.shuffle {
            self.order.append(&mut new);
            return;
        }
        self.mix_up(&mut new);
        let from = self
            .current
            .and_then(|c| self.position(c))
            .map_or(0, |p| p + 1);
        let mut old = self.order.split_off(from).into_iter().peekable();
        let mut new = new.into_iter().peekable();
        while new.peek().is_some() || old.peek().is_some() {
            // Each place is as likely as any other for each of them.
            let left = (new.len() + old.len()) as u64;
            let take_new = self.rand() % left < new.len() as u64;
            let next = if take_new { new.next() } else { old.next() };
            self.order.extend(next);
        }
    }

    /// Playing starts at `id`, in a queue that's all new: with shuffle on,
    /// what's mixed in before it would never play.
    pub fn begin_at(&mut self, id: EntryId) {
        if self.shuffle {
            self.move_to(id, 0);
        }
    }

    /// How many entries are still to come, whatever Repeat does then.
    pub fn left(&self) -> usize {
        let at = self.current.and_then(|c| self.position(c));
        self.order.len() - at.map_or(0, |p| p + 1)
    }

    /// Fisher-Yates.
    fn mix_up(&mut self, ids: &mut [EntryId]) {
        for i in (1..ids.len()).rev() {
            let j = (self.rand() % (i as u64 + 1)) as usize;
            ids.swap(i, j);
        }
    }

    /// Insert tracks right after the current one, in order. "Play next".
    pub fn insert_next(&mut self, tracks: Vec<TrackInfo>) -> Vec<EntryId> {
        self.ending = None;
        let cur_base = self.current.and_then(|c| self.index.get(&c).copied());
        let cur_play = self.current.and_then(|c| self.position(c));
        let first = self.next_id;
        let new: Vec<Entry> = (first..)
            .zip(tracks)
            .map(|(id, info)| Entry {
                id,
                info,
                probed: true,
                failed: false,
                rev: 0,
            })
            .collect();
        let ids: Vec<EntryId> = new.iter().map(|e| e.id).collect();
        self.next_id += ids.len() as u64;
        let at = cur_base.map_or(0, |i| i + 1);
        self.entries.splice(at..at, new);
        let at = cur_play.map_or(0, |i| i + 1);
        self.order.splice(at..at, ids.iter().copied());
        self.reindex();
        self.touch();
        ids
    }

    pub fn set_info(&mut self, id: EntryId, info: TrackInfo) {
        if let Some(&i) = self.index.get(&id) {
            let e = &mut self.entries[i];
            if e.info != info || !e.probed {
                e.info = info;
                e.probed = true;
                e.failed = false;
                self.touch();
                self.entries[i].rev = self.version;
            }
        }
    }

    /// It opened, and this is what it is. One that failed before doesn't
    /// any more.
    pub fn opened(&mut self, id: EntryId, info: TrackInfo) {
        if let Some(&i) = self.index.get(&id)
            && self.entries[i].failed
        {
            // As new, so it's told of whether or not the rest changed.
            self.entries[i].probed = false;
        }
        self.set_info(id, info);
    }

    /// Songs whose tags were changed, wherever they are in the queue.
    pub fn new_tags(&mut self, songs: &[TrackInfo]) {
        let by_path: HashMap<&std::path::Path, &TrackInfo> =
            songs.iter().map(|t| (t.path.as_path(), t)).collect();
        let hit: Vec<(EntryId, TrackInfo)> = self
            .entries
            .iter()
            .filter_map(|e| Some((e.id, (*by_path.get(e.info.path.as_path())?).clone())))
            .collect();
        for (id, info) in hit {
            self.set_info(id, info);
        }
    }

    /// Songs of a server that has another name now. Without this they'd be
    /// asked of one that isn't there.
    pub fn rename_server(&mut self, old: &str, new: &str) {
        let hit: Vec<(EntryId, TrackInfo)> = self
            .entries
            .iter()
            .filter(|e| e.info.remote.as_ref().is_some_and(|r| r.server == old))
            .map(|e| (e.id, crate::remote::renamed(&e.info, new)))
            .collect();
        for (id, info) in hit {
            self.set_info(id, info);
        }
    }

    pub fn mark_failed(&mut self, id: EntryId) {
        if let Some(&i) = self.index.get(&id) {
            self.entries[i].failed = true;
            self.entries[i].probed = true;
            self.touch();
            self.entries[i].rev = self.version;
        }
    }

    pub fn set_current(&mut self, id: Option<EntryId>) {
        if self.current != id {
            self.current = id;
            self.touch();
        }
    }

    /// The entry that plays after `id` on its own (end of track).
    /// Repeat One plays the same track again; Repeat All wraps.
    pub fn upcoming(&self, id: EntryId) -> Option<EntryId> {
        if self.repeat == Repeat::One && self.contains(id) {
            return Some(id);
        }
        if self.ending == Some(id) {
            return None;
        }
        self.step(id, 1)
    }

    /// The entry `delta` steps away in play order, for next and back.
    /// Ignores Repeat One, since pressing next should move on. Wraps only
    /// with Repeat All.
    pub fn step(&self, id: EntryId, delta: isize) -> Option<EntryId> {
        let n = self.order.len() as isize;
        if n == 0 {
            return None;
        }
        let pos = self.position(id)? as isize + delta;
        if (0..n).contains(&pos) {
            Some(self.order[pos as usize])
        } else if self.repeat == Repeat::All {
            Some(self.order[pos.rem_euclid(n) as usize])
        } else {
            None
        }
    }

    /// Up to `n` entries after the current one, in the order they'll
    /// play: wrapping around with Repeat All, the current one over and
    /// over with Repeat One. From the top when nothing is current.
    pub fn ahead(&self, n: usize) -> Vec<EntryId> {
        let len = self.order.len();
        if len == 0 || n == 0 {
            return Vec::new();
        }
        let start = match self.current.and_then(|c| self.position(c)) {
            Some(p) if self.repeat == Repeat::One => return vec![self.order[p]],
            Some(p) => p + 1,
            None => 0,
        };
        let take = if self.repeat == Repeat::All {
            // Everything but the current one, once round.
            len.saturating_sub(usize::from(start > 0))
        } else {
            len.saturating_sub(start)
        };
        (0..take.min(n))
            .map(|i| self.order[(start + i) % len])
            .collect()
    }

    pub fn first(&self) -> Option<EntryId> {
        self.order.first().copied()
    }

    /// Move an entry to a new play-order position. With shuffle off this is
    /// also its queued position, so the move survives toggling shuffle.
    pub fn move_to(&mut self, id: EntryId, to: usize) -> bool {
        let Some(from) = self.position(id) else {
            return false;
        };
        let to = to.min(self.order.len() - 1);
        if from == to {
            return false;
        }
        let v = self.order.remove(from);
        self.order.insert(to, v);
        if !self.shuffle {
            let i = self.index[&id];
            let e = self.entries.remove(i);
            self.entries.insert(to, e);
            self.reindex();
        }
        self.touch();
        true
    }

    pub fn remove(&mut self, id: EntryId) -> bool {
        self.remove_all(&HashSet::from([id]))
    }

    /// Take these out, in one go. False if none of them was there.
    pub fn remove_all(&mut self, ids: &HashSet<EntryId>) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| !ids.contains(&e.id));
        if self.entries.len() == before {
            return false;
        }
        self.order.retain(|id| !ids.contains(id));
        self.current = self.current.filter(|id| !ids.contains(id));
        self.ending = self.ending.filter(|id| !ids.contains(id));
        self.reindex();
        self.touch();
        true
    }

    /// The first entry after `id` that passes, in play order, once round
    /// with Repeat All. Never `id` itself.
    pub fn next_where(&self, id: EntryId, ok: impl Fn(&Entry) -> bool) -> Option<EntryId> {
        let at = self.position(id)?;
        let round = if self.repeat == Repeat::All { at } else { 0 };
        self.order[at + 1..]
            .iter()
            .chain(&self.order[..round])
            .copied()
            .find(|&n| self.get(n).is_some_and(&ok))
    }

    /// Turn shuffle on or off. The current track stays put and becomes the
    /// first in the new order, so what's playing never jumps.
    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        let mut order: Vec<EntryId> = self.entries.iter().map(|e| e.id).collect();
        if on {
            self.mix_up(&mut order);
            if let Some(cur) = self.current
                && let Some(p) = order.iter().position(|&i| i == cur)
            {
                order.remove(p);
                order.insert(0, cur);
            }
        }
        self.order = order;
        self.touch();
    }

    /// Every entry's path, in play order. For "save queue as playlist".
    pub fn paths_in_order(&self) -> Vec<PathBuf> {
        self.order.iter().filter_map(|&id| self.path(id)).collect()
    }

    /// Local music files in play order, for adding the queue to a
    /// playlist. Stations and podcast episodes are left out.
    pub fn music_paths_in_order(&self) -> Vec<PathBuf> {
        self.order
            .iter()
            .filter_map(|&id| self.get(id))
            .filter(|e| e.info.kind == MediaKind::File && !e.info.path.as_os_str().is_empty())
            .map(|e| e.info.path.clone())
            .collect()
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*. Good enough for shuffling a queue.
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(q: &mut Queue, n: usize) -> Vec<EntryId> {
        let paths = (0..n).map(|i| format!("/{i}").into()).collect();
        q.append(paths).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn songs_follow_a_server_to_its_new_name() {
        let song = |server: &str| TrackInfo {
            path: format!("server://{server}/A/B/1.flac").into(),
            remote: Some(crate::remote::RemoteRef {
                server: server.into(),
                id: "1".into(),
                episode: false,
            }),
            ..Default::default()
        };
        let mut q = Queue::new();
        let ids = q.append_tracks(vec![song("Home"), song("Home 2")]);
        q.rename_server("Home", "Haus");
        assert_eq!(q.get(ids[0]).unwrap().info, song("Haus"));
        assert_eq!(q.get(ids[1]).unwrap().info, song("Home 2"));
    }

    #[test]
    fn a_song_that_opens_after_all_hasnt_failed() {
        let mut q = Queue::new();
        let id = files(&mut q, 1)[0];
        let info = q.get(id).unwrap().info.clone();
        q.mark_failed(id);
        // Its tags being read says nothing of that.
        q.set_info(id, info.clone());
        assert!(q.get(id).unwrap().failed);
        let before = q.version;
        q.opened(id, info);
        assert!(!q.get(id).unwrap().failed);
        assert!(q.version > before, "and whoever shows it hears of it");
    }

    #[test]
    fn a_shuffled_list_starts_with_the_song_picked() {
        let mut q = Queue::new();
        q.set_shuffle(true);
        let ids = files(&mut q, 40);
        q.begin_at(ids[30]);
        assert_eq!(q.position(ids[30]), Some(0));
        assert_eq!(q.len(), 40);
        // In order, nothing moves.
        let mut q = Queue::new();
        let ids = files(&mut q, 5);
        q.begin_at(ids[3]);
        assert_eq!(q.play_order(), ids);
    }

    #[test]
    fn whats_left_doesnt_count_what_repeats() {
        let mut q = Queue::new();
        let ids = files(&mut q, 20);
        assert_eq!(q.left(), 20);
        q.set_current(Some(ids[4]));
        for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
            q.repeat = repeat;
            assert_eq!(q.left(), 15);
        }
    }

    #[test]
    fn a_copy_catches_up_with_only_what_changed() {
        let mut q = Queue::new();
        let ids: Vec<_> = q
            .append(vec!["/a".into(), "/b".into(), "/c".into()])
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        q.set_current(Some(ids[0]));
        let mut copy = Queue::new();
        let first = q.news(0, 0);
        assert_eq!(first.changed.len(), 3);
        copy.catch_up(first);
        assert_eq!(copy.play_order(), q.play_order());

        q.move_to(ids[2], 0);
        q.remove(ids[1]);
        q.mark_failed(ids[0]);
        let new = q.append(vec!["/d".into()])[0].0;
        let news = q.news(copy.version, copy.top());
        let changed: Vec<_> = news.changed.iter().map(|e| e.id).collect();
        assert_eq!(
            changed,
            [ids[0], new],
            "the one that failed, and the new one"
        );
        copy.catch_up(news);
        assert_eq!(copy.play_order(), q.play_order());
        assert_eq!(copy.current(), Some(ids[0]));
        assert!(copy.get(ids[0]).unwrap().failed);
        assert_eq!(copy.version, q.version);
        assert_eq!(copy.position(new), q.position(new));
    }

    fn q(n: usize) -> (Queue, Vec<EntryId>) {
        let mut q = Queue::new();
        let ids = q
            .append((0..n).map(|i| PathBuf::from(format!("{i}.flac"))).collect())
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        (q, ids)
    }

    #[test]
    fn clearing_keeps_the_current_one() {
        let (mut q, ids) = q(4);
        q.set_current(Some(ids[2]));
        q.repeat = Repeat::All;
        q.clear_except(ids[2]);
        assert_eq!(q.len(), 1);
        assert_eq!(q.play_order(), &[ids[2]]);
        assert_eq!(q.current(), Some(ids[2]));
        // Repeat All doesn't bring the last one round again.
        assert_eq!(q.upcoming(ids[2]), None);
        assert_eq!(q.ending(), Some(ids[2]));
        // Something queued after: it plays on into that.
        let more = q.append_tracks(vec![TrackInfo::unprobed(std::path::Path::new("x.flac"))]);
        assert_eq!(q.ending(), None);
        assert_eq!(q.upcoming(ids[2]), Some(more[0]));
        // One that isn't there: everything goes.
        q.clear_except(999);
        assert!(q.is_empty());
        assert_eq!(q.current(), None);
    }

    #[test]
    fn upcoming_and_repeat() {
        let (mut q, ids) = q(3);
        assert_eq!(q.upcoming(ids[0]), Some(ids[1]));
        assert_eq!(q.upcoming(ids[2]), None);
        q.repeat = Repeat::All;
        assert_eq!(q.upcoming(ids[2]), Some(ids[0]));
        q.repeat = Repeat::One;
        assert_eq!(q.upcoming(ids[1]), Some(ids[1]));
        assert_eq!(q.step(ids[1], 1), Some(ids[2]), "next ignores repeat one");
    }

    #[test]
    fn shuffle_keeps_current_first_and_all_entries() {
        let (mut q, ids) = q(50);
        q.set_current(Some(ids[17]));
        q.set_shuffle(true);
        assert_eq!(q.play_order()[0], ids[17]);
        let mut sorted = q.play_order().to_vec();
        sorted.sort();
        assert_eq!(sorted, ids);
        q.set_shuffle(false);
        assert_eq!(q.play_order(), ids.as_slice());
    }

    #[test]
    fn move_and_remove_keep_ids_stable() {
        let (mut q, ids) = q(5);
        q.set_current(Some(ids[2]));
        assert!(q.move_to(ids[4], 0));
        assert_eq!(q.play_order(), &[ids[4], ids[0], ids[1], ids[2], ids[3]]);
        assert_eq!(q.upcoming(ids[2]), Some(ids[3]));
        assert!(q.remove(ids[3]));
        assert_eq!(q.upcoming(ids[2]), None);
        assert_eq!(q.path(ids[4]).unwrap(), PathBuf::from("4.flac"));
        // The move holds with shuffle toggled off and back.
        q.set_shuffle(true);
        q.set_shuffle(false);
        assert_eq!(q.play_order(), &[ids[4], ids[0], ids[1], ids[2]]);
    }

    #[test]
    fn ahead_follows_play_order_and_repeat() {
        let (mut q, ids) = q(4);
        assert_eq!(
            q.ahead(2),
            vec![ids[0], ids[1]],
            "nothing playing: from the top"
        );
        q.set_current(Some(ids[2]));
        assert_eq!(q.ahead(10), vec![ids[3]]);
        q.repeat = Repeat::All;
        assert_eq!(q.ahead(10), vec![ids[3], ids[0], ids[1]]);
        q.repeat = Repeat::One;
        assert_eq!(q.ahead(10), vec![ids[2]]);
    }

    #[test]
    fn shuffled_additions_come_up_later_and_keep_the_rest_in_order() {
        let (mut q, _) = q(20);
        q.set_shuffle(true);
        let cur = q.play_order()[5];
        q.set_current(Some(cur));
        let before = q.play_order().to_vec();
        let track = || TrackInfo::unprobed(std::path::Path::new("x.flac"));
        let new = q.append_tracks((0..20).map(|_| track()).collect());
        assert_eq!(q.play_order().len(), 40);
        assert_eq!(q.play_order()[..6], before[..6], "what's played stays");
        let kept = q.play_order().iter().copied();
        let old: Vec<_> = kept.filter(|id| !new.contains(id)).collect();
        assert_eq!(old, before);
        let placed: Vec<_> = q
            .play_order()
            .iter()
            .filter(|id| new.contains(id))
            .collect();
        assert_ne!(placed, new.iter().collect::<Vec<_>>(), "in no order");
    }

    #[test]
    fn taking_out_several_at_once() {
        let (mut q, ids) = q(6);
        q.set_current(Some(ids[2]));
        let gone = HashSet::from([ids[2], ids[3], ids[5]]);
        let left = |e: &Entry| !gone.contains(&e.id);
        assert_eq!(q.next_where(ids[2], left), Some(ids[4]));
        assert_eq!(q.next_where(ids[4], left), None);
        q.repeat = Repeat::All;
        assert_eq!(q.next_where(ids[4], left), Some(ids[0]));
        assert!(q.remove_all(&gone));
        assert_eq!(q.play_order(), &[ids[0], ids[1], ids[4]]);
        assert_eq!(q.current(), None);
        assert_eq!(q.path(ids[4]).unwrap(), PathBuf::from("4.flac"));
        assert!(!q.remove_all(&gone), "they're gone already");
        q.remove(ids[0]);
        q.remove(ids[1]);
        assert_eq!(q.next_where(ids[4], |_| true), None, "never itself");
    }

    #[test]
    fn insert_next_goes_after_current() {
        let (mut q, ids) = q(3);
        q.set_current(Some(ids[0]));
        let new = q.insert_next(vec![TrackInfo::unprobed(&PathBuf::from("x.flac"))]);
        assert_eq!(q.play_order(), &[ids[0], new[0], ids[1], ids[2]]);
        assert_eq!(q.upcoming(ids[0]), Some(new[0]));
    }
}
