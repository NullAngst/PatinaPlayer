//! The controller's side: a [`Browser`] that stands for the one on
//! another device. It keeps a copy of what a front end draws, and sends
//! everything that would change anything over to the app itself.
//!
//! What's picked in a list and in the queue is the exception: that's kept
//! here and sent along with what's done to it, so moving through a list
//! doesn't wait for the network.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::super::output_on::OutputOnState;
use super::super::settings::{Control, Key, MINI_PLAYER};
use super::super::{Level, SettingsInfo, Startup, next_rev};
use super::answer::{marked, runs};
use super::*;
use crate::config::{Config, Layout, MiniLook};
use crate::control::link::{Connected, Link};
use crate::control::wire;
use crate::player::{Event, Player, StandIn};

/// Views left behind whose rows are kept, to go back to.
const KEEP: usize = 4;
/// A list shorter than this is as quick to send again.
const WORTH_KEEPING: usize = 200;

/// The other end, as its stand-in here knows it.
pub struct Far {
    pub link: Arc<Link>,
    other: StandIn,
    seen: Seen,
    seq: u64,
    has: Has,
    /// The levels open over there: title, and where the rows are from.
    open: Vec<(String, Source)>,
    /// Waiting for the open view's rows.
    waiting: bool,
    /// The last answer left something out, too long to have waited for.
    more: bool,
    /// Rows of views left behind, by their number over there.
    kept: Vec<(u64, Level)>,
    undo: Option<String>,
    looking: bool,
    /// Devices to play on over there, and those that take a code it
    /// doesn't know.
    play_devices: Vec<Target>,
    locked: Vec<String>,
    guest: Option<String>,
    known: Vec<String>,
    output_on: OutputOnState,
    /// It just started answering, here or at its end.
    pub(super) arrived: bool,
    /// Answers to questions, until something changes over there.
    answers: RefCell<HashMap<String, Value>>,
    side: Side,
    dlna: Option<Vec<Found>>,
    page: Option<String>,
    code: Option<String>,
    /// Why there's nothing left to control.
    over: Option<String>,
    /// This device's own layout and Mini Player, for a front end that has
    /// them.
    look: Option<(Layout, MiniLook)>,
}

impl Drop for Far {
    fn drop(&mut self) {
        self.link.close();
    }
}

impl Browser {
    /// A browser for a front end to show in place of its own: the one of
    /// the player on the other end of `c`.
    pub fn controlling(c: Connected) -> Browser {
        let (player, other) = Player::stand_in();
        // Nothing is read or written here: there's no library to open,
        // and no such file for a setting to land in by mistake.
        let nowhere = PathBuf::from("/nonexistent/patinaplayer");
        let mut config = Config::default();
        config.remote.enabled = false;
        let mut b = Browser::new(Startup {
            player,
            lib: None,
            service: None,
            pod: None,
            remote: None,
            cache: None,
            mixes: None,
            level: None,
            scrobble: None,
            listenbrainz: None,
            config,
            settings_info: SettingsInfo {
                config_path: nowhere.join("config.toml"),
                db_path: nowhere.join("library.db"),
                offline_dir: nowhere.clone(),
                cache_dir: nowhere.clone(),
                pinned_dir: nowhere,
                no_library: true,
                overrides: Vec::new(),
            },
        });
        c.link.start(other.commands.clone(), other.scope.clone());
        b.far = Some(Far {
            link: c.link,
            other,
            seen: Seen::default(),
            seq: 0,
            has: Has::default(),
            open: Vec::new(),
            waiting: false,
            more: false,
            kept: Vec::new(),
            undo: None,
            looking: false,
            play_devices: Vec::new(),
            locked: Vec::new(),
            guest: None,
            known: Vec::new(),
            output_on: OutputOnState::default(),
            arrived: false,
            answers: RefCell::default(),
            side: Side::default(),
            dlna: None,
            page: None,
            code: None,
            over: None,
            look: None,
        });
        b.hear(c.first, Instant::now());
        b.caught_up();
        b
    }

    /// The link to the player this stands for, if it stands for one on
    /// another device. For what doesn't go through the browser: covers.
    pub fn link(&self) -> Option<Arc<Link>> {
        self.far.as_ref().map(|f| f.link.clone())
    }

    /// Keep this device's own layout and Mini Player while the other
    /// player's app is shown. A tablet on the wall stays a wall, whatever
    /// it controls.
    pub fn keep_look(&mut self, layout: Layout, mini: MiniLook) {
        if let Some(f) = &mut self.far {
            f.look = Some((layout, mini));
            self.own_look();
            self.own_look_rows();
        }
    }

    /// The other player's Appearance came with its own of these.
    fn own_look(&mut self) {
        if let Some((layout, mini)) = self.far.as_ref().and_then(|f| f.look) {
            self.config.appearance.layout = layout;
            self.config.appearance.mini_player = mini;
        }
    }

    /// Settings came from the other player with its layout in it. The rows
    /// for these are about this one's.
    fn own_look_rows(&mut self) {
        let Some((layout, mini)) = self.far.as_ref().and_then(|f| f.look) else {
            return;
        };
        let layout = Layout::ALL.iter().position(|l| *l == layout).unwrap_or(0);
        let mini = MiniLook::ALL.iter().position(|l| *l == mini).unwrap_or(0);
        let Some(l) = self.level_mut() else { return };
        let mut changed = false;
        for i in &mut l.items {
            let Item::Setting(st) = i else { continue };
            let at = match &st.key {
                Key::Layout => layout,
                k if *k == MINI_PLAYER => mini,
                _ => continue,
            };
            if let Control::Choice { index, .. } = &mut st.control
                && *index != at
            {
                *index = at;
                changed = true;
            }
        }
        if changed {
            l.rev = next_rev();
            self.touch();
        }
    }

    /// This is a stand-in for another device's app.
    pub fn is_far(&self) -> bool {
        self.far.is_some()
    }

    /// What the open page does and on which device, to say over its title:
    /// "Browsing on Living room". None for this device's own app.
    pub fn doing_there(&self) -> Option<String> {
        let link = self.link()?;
        let doing = match self.section {
            _ if matches!(self.level().map(|l| &l.source), Some(Source::Search(_))) => {
                "Searching on"
            }
            Section::Settings
            | Section::Plex
            | Section::MusicServers
            | Section::Dlna
            | Section::Icecast
            | Section::Snapcast => "Changing settings for",
            Section::Eq => "Changing the EQ on",
            Section::Amp => "Changing the amp on",
            Section::Queue => "The queue on",
            _ => "Browsing on",
        };
        Some(format!("{doing} {}", link.name()))
    }

    /// Why controlling the other player is over, once it is.
    pub fn far_over(&self) -> Option<String> {
        let f = self.far.as_ref()?;
        f.over.clone().or_else(|| f.link.lost())
    }

    /// A page the other player wants opened, where the person is.
    pub fn take_far_page(&mut self) -> Option<String> {
        self.far.as_mut()?.page.take()
    }

    /// The other player's code, when it was just changed from here, to
    /// save for next time.
    pub fn take_far_code(&mut self) -> Option<String> {
        self.far.as_mut()?.code.take()
    }

    // ----- What the app has, here or there -----

    pub(in crate::browse) fn has(&self) -> Has {
        match &self.far {
            Some(f) => f.has,
            None => Has {
                library: self.lib.is_some(),
                cache: self.cache.is_some(),
                mixes: self.mixes.is_some(),
                servers: self.remote.is_some(),
                ipod: self.ipod.ipod.is_some(),
            },
        }
    }

    pub fn has_library(&self) -> bool {
        self.has().library
    }

    pub fn has_cache(&self) -> bool {
        self.has().cache
    }

    pub fn has_mixes(&self) -> bool {
        self.has().mixes
    }

    /// How the library is getting on. None without one.
    pub fn library_status(&self) -> Option<ServiceStatus> {
        match &self.far {
            Some(f) => f.side.library.clone(),
            None => self.service.as_ref().map(|s| s.status()),
        }
    }

    /// The same for podcasts.
    pub fn podcast_status(&self) -> Option<PodStatus> {
        match &self.far {
            Some(f) => f.side.podcasts.clone(),
            None => self.pod.as_ref().map(|p| p.status()),
        }
    }

    pub(in crate::browse) fn far_undo(&self) -> Option<Option<&str>> {
        self.far.as_ref().map(|f| f.undo.as_deref())
    }

    pub(in crate::browse) fn far_loading(&self) -> Option<bool> {
        self.far.as_ref().map(|f| f.waiting)
    }

    pub(in crate::browse) fn far_looking(&self) -> Option<bool> {
        self.far.as_ref().map(|f| f.looking)
    }

    pub(in crate::browse) fn far_locked(&self) -> Option<&[String]> {
        self.far.as_ref().map(|f| f.locked.as_slice())
    }

    pub(in crate::browse) fn far_play_devices(&self) -> Option<Vec<Target>> {
        self.far.as_ref().map(|f| f.play_devices.clone())
    }

    pub(in crate::browse) fn far_guest(&self) -> Option<Option<String>> {
        self.far.as_ref().map(|f| f.guest.clone())
    }

    pub(in crate::browse) fn far_known_addrs(&self) -> Option<Vec<String>> {
        self.far.as_ref().map(|f| f.known.clone())
    }

    pub(in crate::browse) fn far_output_on(&self) -> Option<OutputOnState> {
        self.far.as_ref().map(|f| f.output_on.clone())
    }

    pub(in crate::browse) fn far_dlna(&mut self) -> Option<Vec<Found>> {
        self.far.as_mut()?.dlna.take()
    }

    // ----- Asking -----

    /// Have the app on the other device do something, and wait for what
    /// it gives back. Without an answer it's as if nothing came of it,
    /// and a note says why.
    pub(in crate::browse) fn ask<T: DeserializeOwned + Default>(&mut self, cmd: Cmd) -> T {
        let asked = Instant::now();
        let r = self.send(cmd);
        match r {
            Ok(mut r) => {
                let refused = r.refused.take();
                let ret = std::mem::take(&mut r.ret);
                self.hear(r, asked);
                self.caught_up();
                if let Some(why) = refused {
                    self.note(why);
                }
                parse(ret)
            }
            Err(e) => {
                self.error(e);
                T::default()
            }
        }
    }

    /// Ask it something, or use what it said last if nothing has changed.
    pub(in crate::browse) fn look<T: DeserializeOwned + Default>(&self, cmd: Cmd) -> T {
        let Some(f) = &self.far else {
            return T::default();
        };
        // Not one about the rows picked: that's a new question each time.
        let keep = cmd.need() == Need::Nothing;
        let key = serde_json::to_string(&cmd).unwrap_or_default();
        if keep && let Some(v) = f.answers.borrow().get(&key) {
            return parse(v.clone());
        }
        let asked = Instant::now();
        match self.send(cmd) {
            Ok(mut r) => {
                let ret = std::mem::take(&mut r.ret);
                // The rest of the answer waits for the next poll: nothing
                // may change in the middle of drawing.
                f.link.put(r, asked);
                if keep {
                    f.answers.borrow_mut().insert(key, ret.clone());
                }
                parse(ret)
            }
            Err(e) => {
                log::info!("remote control: {e}");
                T::default()
            }
        }
    }

    fn send(&self, cmd: Cmd) -> Result<Reply, String> {
        let Some(f) = &self.far else {
            return Err("not controlling anything".into());
        };
        let cursor = (cmd.need() != Need::Nothing).then(|| {
            let l = self.level();
            Cursor {
                section: self.section,
                source: match l {
                    Some(l) => Some(l.source.clone()),
                    None => f.open.last().map(|(_, s)| s.clone()),
                },
                level: if f.waiting { 0 } else { f.seen.level },
                selected: l.map_or(0, |l| l.selected),
                key: l.and_then(|l| l.selected_item()).map(Item::key),
                marked: l.map(runs).unwrap_or_default(),
                anchor: l.and_then(|l| l.anchor),
            }
        });
        let sync = Sync {
            seen: f.seen,
            have: f.have(),
            cursor,
            waves: self.waves.wanted(),
        };
        f.link.send(cmd, sync)
    }

    // ----- Hearing -----

    /// [`Browser::poll`], for a stand-in.
    pub(in crate::browse) fn poll_far(&mut self) -> Vec<Event> {
        let news = match &self.far {
            Some(f) => f.link.take(),
            None => return Vec::new(),
        };
        if !news.is_empty() {
            for (r, asked) in news {
                self.hear(r, asked);
            }
            self.caught_up();
        }
        self.take_sound();
        let mut moved = false;
        let events: Vec<Event> = self.player.events().try_iter().collect();
        for e in &events {
            if matches!(e, Event::QueueChanged | Event::TrackChanged(_)) {
                moved = true;
            }
        }
        if moved {
            self.prune_queue_marks();
            self.touch();
        }
        if let Some(f) = &self.far {
            f.other.count_on();
            if let Some(why) = f.link.trouble() {
                self.error(why);
            }
        }
        events
    }

    /// Take in what the other player said, to a request made at `asked`.
    fn hear(&mut self, r: Reply, asked: Instant) {
        let Some(f) = &mut self.far else { return };
        // Said once, so taken from every answer, late ones too.
        if r.dlna.is_some() {
            f.dlna = r.dlna;
        }
        if r.page.is_some() {
            f.page = r.page;
        }
        if let Some(c) = r.code {
            f.link.set_code(&c);
            f.code = Some(c);
        }
        if r.off {
            f.over = Some(format!("Remote control is off on {} now", f.link.name()));
        }
        let fresh = r.boot != f.seen.boot;
        if !fresh && r.seq <= f.seq {
            // Overtaken by a later answer, which had all of this in it.
            return;
        }
        if fresh {
            f.seen = Seen {
                boot: r.boot,
                ..Seen::default()
            };
            f.arrived = true;
            f.kept.clear();
            f.answers.borrow_mut().clear();
            self.avail = Availability::default();
        }
        f.seq = r.seq;
        f.more = r.more;
        if let Some(q) = r.queue {
            f.seen.queue = f.other.heard_queue(q, fresh);
        }
        f.link.plays_on(r.snap.cast.as_ref());
        f.other.heard(r.snap, asked);
        for (n, note) in r.notes {
            if n > f.seen.note {
                f.seen.note = n;
                self.notes.push(note);
            }
        }
        f.seen.note = r.noted;
        if let Some(a) = r.away {
            f.seen.away = a.stamp;
            self.avail = a;
            self.touch();
        }
        if let Some((v, side)) = r.side {
            self.hear_side(v, side);
        }
        if let Some((v, main)) = r.main {
            self.hear_main(v, *main);
        }
        if let Some(l) = r.level {
            self.hear_level(l);
        } else if let Some(p) = r.pick
            && let Some(l) = self.level_sel()
        {
            take_pick(l, &p);
            self.touch();
        }
        self.own_look_rows();
    }

    /// Everything there was has been taken in: time to ask for more.
    fn caught_up(&self) {
        if let Some(f) = &self.far {
            let sync = Sync {
                seen: f.seen,
                have: f.have(),
                cursor: None,
                waves: self.waves.wanted(),
            };
            f.link.now(sync, f.more || f.waiting);
        }
    }

    fn hear_side(&mut self, v: u64, side: Side) {
        let Some(f) = &mut self.far else { return };
        f.seen.side = v;
        if self.sidebar != side.entries {
            self.sidebar.clone_from(&side.entries);
        }
        // Where the selection is here stays, until it moves over there.
        if side.sel != f.side.sel {
            self.sidebar_sel = side.sel;
        }
        f.side = side;
        self.touch_side();
    }

    fn hear_main(&mut self, v: u64, m: Main) {
        // The view first: whether it's the one shown here already.
        let there = m.open.last().map(|(_, s)| s.clone());
        let here = self.level().map(|l| l.source.clone());
        let same = m.section == self.section && !m.loading && there.is_some() && there == here;
        if !same && let Some(l) = self.stacks.remove(&self.section).and_then(|mut s| s.pop()) {
            self.leave(l);
        }
        self.section = m.section;
        let Some(f) = &mut self.far else { return };
        f.seen.main = v;
        f.link.set_name(&m.name);
        f.has = m.has;
        f.undo = m.undo;
        f.looking = m.cast.looking;
        f.locked = m.cast.locked;
        f.play_devices = m.cast.players;
        f.guest = m.cast.guest;
        f.known = m.cast.known;
        f.output_on = m.cast.output_on;
        *f.answers.borrow_mut() = m
            .facts
            .into_iter()
            .map(|(c, v)| (serde_json::to_string(&c).unwrap_or_default(), v))
            .collect();
        if !same {
            f.seen.level = 0;
            f.waiting = m.loading || there.is_some();
        }
        f.open = m.open;
        if same && let Some(stack) = self.stacks.get_mut(&self.section) {
            // The way here can have changed names.
            let top = stack.pop();
            *stack = f.above();
            if let Some(mut l) = top {
                if let Some((title, _)) = f.open.last() {
                    l.title.clone_from(title);
                }
                stack.push(l);
            }
        }
        self.forward.clear();
        if m.forward {
            self.forward
                .insert(self.section, vec![Source::Section(self.section)]);
        }
        self.view_error = m.view_error;
        self.prefs = m.prefs;
        self.settings_filter = m.settings_filter;
        self.genre_marks = m.genre_marks;
        self.mix = m.mix;
        self.loved_now = m.loved;
        self.podcast_tempo = m.podcast_tempo;
        self.podcast_trim = m.podcast_trim;
        self.lyrics = m.lyrics;
        self.waves.heard(m.wave);
        self.eq.show(m.eq);
        self.amp.show(m.amp);
        self.cache_status.pins = m.pins;
        self.cache_status.paused = m.paused;
        self.cache_status.episodes = m.episodes.into_iter().collect();
        self.config.library.scope = m.scope;
        self.config.library.folders = wire::unpaths(m.folders);
        self.config.servers = m.servers;
        self.config.lyrics.center = m.lyrics_center;
        self.config.channel.on = m.channel_on;
        (self.config.limiter.on, self.config.limiter.ceiling_db) = m.limiter;
        self.config.cast.snapcast = m.snapcast;
        let strength = m.appearance.backdrop_strength.min(100);
        self.config.appearance = m.appearance;
        self.config.appearance.backdrop_strength = strength;
        self.own_look();
        self.system_colors = m.system_colors;
        self.stations = m.stations;
        self.config.remote.stream_to_controller = m.stream_to_controller;
        self.cast_generation = m.cast.generation;
        self.controllers = m.cast.controllers;
        self.cast_found = m.cast.found;
        self.show_plex(m.plex.0, m.plex.1);
        self.touch();
    }

    /// Keep a view's rows for coming back to it.
    fn leave(&mut self, l: Level) {
        let Some(f) = &mut self.far else { return };
        if f.seen.level == 0 || f.waiting {
            return;
        }
        f.kept
            .retain(|(rev, k)| *rev != f.seen.level && k.source != l.source);
        f.kept.push((f.seen.level, l));
        if f.kept.len() > KEEP {
            f.kept.remove(0);
        }
    }

    fn hear_level(&mut self, n: LevelNews) {
        if !n.changed.is_empty() {
            return self.hear_rows(n);
        }
        let Some(f) = &mut self.far else { return };
        let Some((title, source)) = f.open.last().cloned() else {
            return;
        };
        let old = f.kept.iter().position(|(_, k)| k.source == source);
        let old = old.map(|i| f.kept.remove(i));
        let (items, offset) = match (n.items, old) {
            (Some(items), old) => (items, old.map_or(0, |(_, k)| k.offset)),
            (None, Some((rev, k))) if rev == n.rev => (k.items, k.offset),
            // It was let go in the meantime. Asked for again by the next
            // request, which says so.
            (None, _) => {
                f.waiting = true;
                return;
            }
        };
        let was_waiting = std::mem::take(&mut f.waiting);
        f.seen.level = n.rev;
        let above = f.above();
        let stack = self.stacks.entry(self.section).or_default();
        match stack.last_mut() {
            // New rows for the view that's open: what's picked here stays.
            Some(l) if !was_waiting && l.source == source => {
                l.title = title;
                l.refill(items);
            }
            _ => {
                let mut l = Level::new(title, source, items);
                l.offset = offset;
                take_pick(&mut l, &n.pick);
                *stack = above;
                stack.push(l);
            }
        }
        self.touch();
    }
}

impl Browser {
    /// A few rows changed in the view that's open.
    fn hear_rows(&mut self, n: LevelNews) {
        let Some(f) = &mut self.far else { return };
        if f.waiting || f.seen.level == 0 {
            // It isn't the one shown here. The next request says so, and
            // brings all of it.
            return;
        }
        f.seen.level = n.rev;
        let Some(l) = self.level_mut() else { return };
        for (i, item) in n.changed {
            if let Some(row) = l.items.get_mut(i) {
                *row = item;
            }
        }
        l.rev = next_rev();
        self.touch();
    }
}

impl Far {
    /// The rows still here from views left behind.
    fn have(&self) -> Vec<u64> {
        self.kept
            .iter()
            .filter(|(_, l)| l.items.len() >= WORTH_KEEPING)
            .map(|(rev, _)| *rev)
            .collect()
    }

    /// The levels above the open one: only their names are shown.
    fn above(&self) -> Vec<Level> {
        let n = self.open.len().saturating_sub(1);
        self.open[..n]
            .iter()
            .map(|(t, s)| Level::new(t.clone(), s.clone(), Vec::new()))
            .collect()
    }
}

fn take_pick(l: &mut Level, p: &Picked) {
    l.selected = p.selected.min(l.items.len().saturating_sub(1));
    l.marked = marked(&l.items, &p.marked);
    l.anchor = p.anchor;
}

fn parse<T: DeserializeOwned + Default>(v: Value) -> T {
    serde_json::from_value(v).unwrap_or_else(|e| {
        // Both ends are the same version, so this is a bug, not news.
        log::error!("remote control: can't read an answer: {e}");
        T::default()
    })
}
