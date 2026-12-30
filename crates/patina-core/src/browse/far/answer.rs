//! Being controlled: doing what a controller asks, in the app that's
//! running here, and telling it what's new.
//!
//! The server's threads take requests off the network and hand them to
//! the browser's own thread, which answers them between everything else
//! it does ([`Browser::poll`]). So a controller's click and one made here
//! are the same thing, one after the other, and nothing in the app needs
//! to know there are two.

use std::collections::{HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use super::*;
use crate::control::wire;

/// Notes kept for controllers that haven't asked in a while.
const NOTES: usize = 40;

const MOVED_ON: &str = "Something else was opened on the other player. Try again.";
const CHANGED: &str = "That list just changed. Try again.";

/// The controlled app's side of its controllers.
pub struct Answering {
    /// Different for every run of the app.
    pub(super) boot: u64,
    seq: u64,
    notes: VecDeque<(u64, Note)>,
    /// The newest note's number.
    noted: u64,
    /// How many of the notes waiting for the screen here are in `notes`.
    logged: usize,
    /// A controller opened a section whose rows take a moment to read:
    /// it's been told, and they're read when it asks again.
    build: bool,
    /// The answers worked out ahead, and what they were worked out from.
    facts: Option<Facts>,
    /// What a DLNA search finds.
    dlna: Owed<Vec<Found>>,
    /// A page to sign in on.
    page: Owed<String>,
    /// The ids of every controller there has been.
    pub(super) met: HashSet<String>,
}

/// Something a controller asked for that takes a while to come. It goes
/// to that one, not on the screen here or to another controller.
struct Owed<T> {
    to: Option<(String, Instant)>,
    come: Option<(String, T)>,
}

impl<T> Default for Owed<T> {
    fn default() -> Self {
        Self {
            to: None,
            come: None,
        }
    }
}

/// How long it may take. After that, someone here asked again.
const OWED: Duration = Duration::from_secs(60);

impl<T> Owed<T> {
    fn ask(&mut self, who: &str) {
        self.to = Some((who.into(), Instant::now()));
    }

    /// It's here. Gives it back if nobody else asked for it.
    fn settle(&mut self, v: T) -> Option<T> {
        match self.to.take().filter(|(_, t)| t.elapsed() < OWED) {
            Some((who, _)) => self.come = Some((who, v)),
            None => return Some(v),
        }
        None
    }

    fn collect(&mut self, who: &str) -> Option<T> {
        self.come.take_if(|(w, _)| w == who).map(|(_, v)| v)
    }
}

/// Answers, with the app's count of its changes and the playing song they
/// were worked out for.
type Facts = (u64, Option<PathBuf>, Vec<(Cmd, Value)>);

impl Default for Answering {
    fn default() -> Self {
        Self {
            boot: crate::random::number(),
            seq: 0,
            notes: VecDeque::new(),
            noted: 0,
            logged: 0,
            build: false,
            facts: None,
            dlna: Owed::default(),
            page: Owed::default(),
            met: HashSet::new(),
        }
    }
}

/// A number for how something is now, to tell when it has changed.
fn stamp<T: Serialize>(v: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(v).unwrap_or_default().hash(&mut h);
    // 0 is for never having seen it.
    h.finish().max(1)
}

impl Browser {
    /// Before the screen here takes its notes: keep them for controllers.
    pub(in crate::browse) fn log_notes(&mut self) {
        let a = &mut self.answering;
        for n in &self.notes[a.logged.min(self.notes.len())..] {
            a.noted += 1;
            a.notes.push_back((a.noted, n.clone()));
        }
        a.logged = self.notes.len();
        while a.notes.len() > NOTES {
            a.notes.pop_front();
        }
    }

    pub(in crate::browse) fn notes_taken(&mut self) {
        self.answering.logged = 0;
    }

    /// What a DLNA search found, unless a controller asked for it: then
    /// it's kept for that one.
    pub(in crate::browse) fn dlna_for_here(&mut self, found: Vec<Found>) -> Option<Vec<Found>> {
        self.answering.dlna.settle(found)
    }

    /// Hand a page to sign in on to the controller that asked for it.
    /// False when it was asked for here.
    pub(in crate::browse) fn page_for_controller(&mut self, url: &str) -> bool {
        self.answering.page.settle(url.to_string()).is_none()
    }

    /// The station at `i` is still the one the controller meant.
    pub(super) fn still_station(&mut self, i: Option<usize>, was: Option<&str>) -> bool {
        let now = i.and_then(|i| self.stations.get(i)).map(|s| s.url.as_str());
        let same = now.is_some() && now == was;
        if !same {
            self.note("Your stations just changed. Try again.");
        }
        same
    }

    /// Read the rows of a section a controller opened and hasn't come back
    /// for: they show on the screen here too.
    pub(in crate::browse) fn build_for_controller(&mut self) {
        if std::mem::take(&mut self.answering.build) {
            self.finish_pending();
        }
    }

    /// Do what the controller `from` asks, and say what's new to it.
    pub(in crate::browse) fn answer(
        &mut self,
        cmd: Option<Cmd>,
        sync: Sync,
        from: String,
    ) -> Reply {
        self.answering.seq += 1;
        let seq = self.answering.seq;
        let boot = self.answering.boot;
        let fresh = sync.seen.boot != boot;
        let seen = if fresh { Seen::default() } else { sync.seen };
        let quick = cmd.is_some();
        if !quick {
            // It knows a list is on its way, and is back for that.
            self.finish_pending();
        }

        let (mut ret, mut refused, mut pick) = (Value::Null, None, false);
        let (mut code, mut off) = (None, false);
        if let Some(cmd) = cmd {
            match self.take_cursor(cmd.need(), sync.cursor) {
                Ok(()) => {
                    pick = cmd.need() != Need::Nothing;
                    let new_code = matches!(cmd, Cmd::NewRemoteCode {});
                    match &cmd {
                        Cmd::FindDlna {} => self.answering.dlna.ask(&from),
                        Cmd::LastfmLink {} => self.answering.page.ask(&from),
                        _ => {}
                    }
                    // Not reading a long list while the controller's
                    // window waits: it's told the list is on its way.
                    let was = std::mem::replace(&mut self.defer_builds, true);
                    ret = cmd.run(self);
                    self.defer_builds = was;
                    self.answering.build |= self.loading();
                    if new_code {
                        code = Some(self.config.remote.code.clone());
                    }
                    // One that's only for playing here may still run.
                    let server = self.remote_server.as_ref();
                    off = server.is_none_or(|s| !s.controls());
                }
                Err(why) => refused = Some(why.to_string()),
            }
        }

        let mut more = self.loading();
        let snap = self.player.snapshot();
        if sync.waves {
            self.waveform(&snap);
        }
        let queue = {
            let q = self.player.queue();
            let (version, top) = seen.queue;
            if !fresh && version == q.version {
                None
            } else if quick && q.changed_since(version, top) > BIG {
                more = true;
                None
            } else {
                Some(q.news(version, top))
            }
        };
        let level = match self.level() {
            Some(l) if !self.loading() && l.rev != seen.level => {
                let have = !fresh && sync.have.contains(&l.rev);
                let touched = l.touched.as_ref().filter(|t| !fresh && t.0 == seen.level);
                if let Some((_, places)) = touched {
                    let row = |&i: &usize| Some((i, l.items.get(i)?.clone()));
                    Some(LevelNews {
                        rev: l.rev,
                        items: None,
                        changed: places.iter().filter_map(row).collect(),
                        pick: picked(l),
                    })
                } else if quick && !have && l.items.len() > BIG {
                    more = true;
                    None
                } else {
                    Some(LevelNews {
                        rev: l.rev,
                        items: (!have).then(|| l.items.clone()),
                        changed: Vec::new(),
                        pick: picked(l),
                    })
                }
            }
            _ => None,
        };
        let main = self.main_state(&snap);
        let v = stamp(&main);
        let main = (v != seen.main).then(|| (v, Box::new(main)));
        let side = Side {
            entries: self.sidebar.clone(),
            sel: self.sidebar_sel,
            library: self.library_status(),
            podcasts: self.podcast_status(),
        };
        let v = stamp(&side);
        let side = (v != seen.side).then_some((v, side));
        self.log_notes();
        let pick = self.level().filter(|_| pick).map(picked);
        let a = &mut self.answering;
        Reply {
            boot,
            seq,
            ret,
            refused,
            snap,
            queue,
            main,
            side,
            level,
            away: (seen.away != self.avail.stamp).then(|| self.avail.clone()),
            notes: if fresh {
                // What was said before it came isn't for it.
                Vec::new()
            } else {
                a.notes
                    .iter()
                    .filter(|(n, _)| *n > seen.note)
                    .cloned()
                    .collect()
            },
            noted: a.noted,
            pick,
            more,
            dlna: a.dlna.collect(&from),
            page: a.page.collect(&from),
            code,
            off,
        }
    }

    /// Pick the rows the controller has picked, if they're still what's
    /// here. A list that changed under it at that very moment isn't
    /// guessed at: the wrong song played is a nuisance, the wrong one
    /// taken out of a playlist is worse.
    fn take_cursor(&mut self, need: Need, c: Option<Cursor>) -> Result<(), &'static str> {
        if need == Need::Nothing {
            return Ok(());
        }
        let c = c.ok_or(MOVED_ON)?;
        if c.section != self.section || self.level().map(|l| &l.source) != c.source.as_ref() {
            return Err(MOVED_ON);
        }
        let Some(l) = self.level_sel() else {
            return Ok(());
        };
        let same = l.rev == c.level;
        match need {
            Need::Nothing | Need::View if !same => return Ok(()),
            Need::Exact if !same => return Err(CHANGED),
            // Which rows were picked is told by their places.
            Need::Rows if !same && !c.marked.is_empty() => return Err(CHANGED),
            _ => {}
        }
        l.selected = if same {
            c.selected
        } else {
            let key = c.key.ok_or(CHANGED)?;
            l.items.iter().position(|i| i.key() == key).ok_or(CHANGED)?
        };
        l.marked = marked(&l.items, &c.marked);
        l.anchor = c.anchor;
        Ok(())
    }

    fn main_state(&mut self, snap: &Snapshot) -> Main {
        let open = self
            .stacks
            .get(&self.section)
            .map(|s| {
                s.iter()
                    .map(|l| (l.title.clone(), l.source.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let facts = self.facts(snap);
        let wave = (self.waves.wanted())
            .then(|| self.known_waveform(snap))
            .flatten();
        let mut appearance = self.config.appearance.clone();
        // Only Android has the Drive screen, and a setting for it.
        appearance.minimal_driving &= cfg!(target_os = "android");
        Main {
            generation: self.generation,
            has: self.has(),
            section: self.section,
            open,
            forward: self.can_go_forward(),
            loading: self.loading(),
            view_error: self.view_error.clone(),
            prefs: self.prefs.clone(),
            settings_filter: self.settings_filter.clone(),
            undo: self.undo_offer().map(str::to_string),
            genre_marks: self.genre_marks.clone(),
            mix: self.mix.clone(),
            loved: self.loved_now,
            podcast_tempo: self.podcast_tempo,
            podcast_trim: self.podcast_trim,
            lyrics: self.lyrics.clone(),
            wave: wave.map(|w| w.to_vec()),
            eq: self.eq.shown(),
            amp: self.amp.shown(),
            pins: self.cache_status.pins.clone(),
            paused: self.cache_status.paused,
            episodes: self
                .cache_status
                .episodes
                .iter()
                .map(|(k, v)| (*k, *v))
                .collect(),
            scope: self.config.library.scope.clone(),
            folders: wire::paths(&self.config.library.folders),
            servers: self.config.servers.clone(),
            stations: self.stations.clone(),
            lyrics_center: self.config.lyrics.center,
            channel_on: self.config.channel.on,
            limiter: (self.config.limiter.on, self.config.limiter.ceiling_db),
            snapcast: self.config.cast.snapcast.clone(),
            appearance,
            system_colors: self.system_colors.clone(),
            name: self.config.remote.player_name().to_string(),
            stream_to_controller: self.config.remote.stream_to_controller,
            cast: CastState {
                generation: self.cast_generation,
                controllers: self.controllers.clone(),
                found: self.cast_found.clone(),
                looking: self.cast_looking(),
                locked: self.locked_devices(),
                players: self.play_devices(),
                guest: self.guest_name(),
                known: self.known_addrs(),
                output_on: self.output_on(),
            },
            plex: (self.plex_generation(), self.plex_sign_in_state().cloned()),
            facts,
        }
    }

    /// What a front end asks on its way through drawing a view. Worked
    /// out here once for each change, so drawing doesn't stop for a trip
    /// over the network at each.
    fn facts(&mut self, snap: &Snapshot) -> Vec<(Cmd, Value)> {
        let playing = snap.track.as_ref().map(|t| t.path.clone());
        if let Some((generation, path, facts)) = &self.answering.facts
            && *generation == self.generation
            && *path == playing
        {
            return facts.clone();
        }
        let mut ask = vec![
            Cmd::Favorites {},
            Cmd::ViewItem {},
            Cmd::ViewPinState {},
            Cmd::LevelRating {},
            Cmd::LevelFavTarget {},
            Cmd::PlayingRating {},
            Cmd::ConnectedServers {},
            Cmd::QueueServers {},
            Cmd::IpodName {},
        ];
        if let Some(t) = self.level_fav_target() {
            ask.push(Cmd::IsFavorite { t });
        }
        if self.in_playlist().is_some() {
            ask.push(Cmd::Playlists {});
        }
        if let Some(Source::Album { key }) = self.level().map(|l| &l.source) {
            ask.push(Cmd::Album { key: key.clone() });
        }
        let facts: Vec<(Cmd, Value)> = ask.into_iter().map(|c| (c.clone(), c.run(self))).collect();
        self.answering.facts = Some((self.generation, playing, facts.clone()));
        facts
    }
}

/// The selection in a level, by the places of its rows.
fn picked(l: &crate::browse::Level) -> Picked {
    Picked {
        selected: l.selected,
        marked: runs(l),
        anchor: l.anchor,
    }
}

/// The marked rows' places, as runs.
pub(super) fn runs(l: &crate::browse::Level) -> Runs {
    let mut out: Runs = Vec::new();
    if l.marked.is_empty() {
        return out;
    }
    for (i, it) in l.items.iter().enumerate() {
        if !l.marked.contains(&it.key()) {
            continue;
        }
        match out.last_mut() {
            Some((_, to)) if *to + 1 == i => *to = i,
            _ => out.push((i, i)),
        }
    }
    out
}

/// And back: the names of the rows at those places.
pub(super) fn marked(items: &[Item], runs: &Runs) -> std::collections::HashSet<String> {
    runs.iter()
        .filter_map(|&(a, b)| items.get(a..b.saturating_add(1).min(items.len())))
        .flatten()
        .map(Item::key)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_asked_gets_it() {
        let mut o = Owed::default();
        assert_eq!(o.settle(1), Some(1), "it was asked for here");
        o.ask("a");
        assert_eq!(o.settle(2), None);
        assert_eq!(o.collect("b"), None);
        assert_eq!(o.collect("a"), Some(2));
        assert_eq!(o.collect("a"), None);
        // Nothing came of that, and later someone here asks.
        o.ask("a");
        o.to = Instant::now().checked_sub(OWED).map(|t| ("a".into(), t));
        assert_eq!(o.settle(3), Some(3));
    }
}
