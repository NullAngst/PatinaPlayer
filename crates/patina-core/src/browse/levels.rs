//! Getting around: the open section, the levels pushed on it (an artist,
//! then one of their albums), back and forward, and building them again
//! when what they show changes.

use super::*;

impl Browser {
    pub fn switch(&mut self, s: Section) {
        self.open_section(s, false);
    }

    /// Step Now Playing's visualizer on to the next style, as a click on
    /// the cover does, and keep it.
    pub fn next_visualizer(&mut self) {
        let next = self.config.appearance.visualizer.next();
        if let Err(e) =
            config::set_value(&self.config_path, "appearance", "visualizer", next.as_str())
        {
            self.error(format!("couldn't save to the config: {e}"));
        }
        self.config.appearance.visualizer = next;
        self.refresh_or_stale(Section::Settings);
    }

    /// Switch, but leave a first build that could take a while (a big
    /// library, a server) for `finish_pending`. The window draws
    /// placeholder rows in between, so the click shows at once.
    pub fn switch_soon(&mut self, s: Section) {
        self.open_section(s, true);
    }

    /// The open section is waiting on its first build.
    pub fn loading(&self) -> bool {
        self.pending == Some(self.section) && !self.stacks.contains_key(&self.section)
    }

    /// Build what `switch_soon` left. Nothing if it was built since, or
    /// another section was opened instead.
    pub fn finish_pending(&mut self) {
        let Some(s) = self.pending.take() else {
            return;
        };
        if s == self.section && !self.stacks.contains_key(&s) {
            self.build_section(s);
            self.touch();
        }
    }

    pub(super) fn build_section(&mut self, s: Section) {
        let level = self.build(&Source::Section(s));
        if level.is_none() {
            log::info!(
                "nav: {s:?} opened with nothing to show ({:?})",
                self.view_error
            );
        }
        self.stacks.insert(s, level.into_iter().collect());
    }

    pub(super) fn open_section(&mut self, s: Section, soon: bool) {
        self.pending = None;
        self.section = s;
        self.view_error = None;
        if s == Section::Snapcast {
            self.snap_page_opened();
        }
        if s == Section::Settings {
            // Cards come and go (a USB DAC); look again each time. Off this
            // thread: asking PipeWire takes a round trip, and Settings
            // opens with what was found last time until the answer's in.
            self.look_for_devices();
        }
        if self.stale.remove(&s) && self.stacks.contains_key(&s) {
            self.refresh_section(s);
        }
        if s != Section::Queue && !self.stacks.contains_key(&s) {
            if soon && self.defer_builds && s.slow_first_build() {
                self.pending = Some(s);
            } else {
                self.build_section(s);
            }
        }
        log::info!("nav: switch to {s:?}, depth {}", self.depth());
        self.sync_sidebar_sel();
        self.touch();
    }

    pub(super) fn ctx(&self) -> Ctx<'_> {
        Ctx {
            lib: self.lib.as_ref(),
            prefs: &self.prefs,
            settings: SettingsState {
                config: &self.config,
                info: &self.settings_info,
                devices: &self.devices,
                podcast_tempo: self.podcast_tempo,
                podcast_trim: self.podcast_trim,
                measuring: self.measuring_library(),
                lastfm: self.scrobble.as_ref().map(|s| s.status()),
                listenbrainz: self.listenbrainz.as_ref().map(|l| l.status()),
                outputs: &self.outputs,
                remote_port: self.remote_server.as_ref().map(|s| s.port()),
                snap: self.snap.live.clone(),
                open_groups: &self.settings_open,
                filter: &self.settings_filter,
            },
            stations: &self.stations,
            checks: &self.checks,
            servers: &self.servers,
            cache: self.cache.as_ref().map(|_| &self.cache_status),
            eq: &self.eq,
            amp: &self.amp,
            ipod: self.ipod_view(),
        }
    }

    pub(super) fn build(&mut self, src: &Source) -> Option<Level> {
        match build(&self.ctx(), src) {
            Ok((title, items)) => {
                let mut l = Level::new(title, src.clone(), items);
                // Start on content, not on a button like "Pause downloads"
                // that Enter would press by accident.
                l.selected = l
                    .items
                    .iter()
                    .position(|i| i.selectable() && !matches!(i, Item::Action { .. }))
                    .unwrap_or_else(|| l.snap(0, 1));
                Some(l)
            }
            Err(e) => {
                log::warn!("nav: couldn't open {src:?}: {e}");
                self.view_error = Some(e);
                None
            }
        }
    }

    pub fn level(&self) -> Option<&Level> {
        self.stacks.get(&self.section).and_then(|s| s.last())
    }

    pub fn level_mut(&mut self) -> Option<&mut Level> {
        self.generation += 1;
        self.stacks
            .get_mut(&self.section)
            .and_then(|s| s.last_mut())
    }

    /// The open level, to move its selection. Unlike [`Self::level_mut`]
    /// this doesn't count as a change: a new selection is not new rows, and
    /// the GUI rebuilding every row on each click made big lists stall.
    /// Frontends show the selection from [`Level::selected`] themselves.
    pub(super) fn level_sel(&mut self) -> Option<&mut Level> {
        self.stacks
            .get_mut(&self.section)
            .and_then(|s| s.last_mut())
    }

    pub fn depth(&self) -> usize {
        self.stacks.get(&self.section).map(|s| s.len()).unwrap_or(0)
    }

    /// Breadcrumb titles for the open stack.
    pub fn crumbs(&self) -> Vec<String> {
        self.stacks
            .get(&self.section)
            .map(|s| s.iter().map(|l| l.title.clone()).collect())
            .unwrap_or_default()
    }

    pub fn push(&mut self, src: Source) {
        // Opened on top of a section still waiting: its root goes first.
        self.finish_pending();
        if let Some(l) = self.build(&src) {
            log::info!(
                "nav: open {src:?} in {:?}, {} items, title {:?}",
                self.section,
                l.items.len(),
                l.title
            );
            self.stacks.entry(self.section).or_default().push(l);
            self.forward.remove(&self.section);
            self.touch();
        }
    }

    /// Back up one level. False if already at the top.
    pub fn pop(&mut self) -> bool {
        if let Some(stack) = self.stacks.get_mut(&self.section)
            && stack.len() > 1
        {
            let l = stack.pop().unwrap();
            log::info!("nav: back from {:?}, depth {}", l.source, stack.len());
            // A search isn't worth going forward to; everything else is.
            if !matches!(l.source, Source::Search(_)) {
                self.forward.entry(self.section).or_default().push(l.source);
            }
            self.touch();
            return true;
        }
        false
    }

    pub fn can_go_forward(&self) -> bool {
        self.forward
            .get(&self.section)
            .is_some_and(|f| !f.is_empty())
    }

    /// Re-open the level last backed out of.
    pub fn go_forward(&mut self) -> bool {
        let Some(src) = self.forward.get_mut(&self.section).and_then(|f| f.pop()) else {
            return false;
        };
        let rest = self.forward.remove(&self.section);
        if let Some(l) = self.build(&src) {
            self.stacks.entry(self.section).or_default().push(l);
            self.touch();
        }
        if let Some(rest) = rest {
            self.forward.insert(self.section, rest);
        }
        true
    }

    /// Back up to a breadcrumb.
    pub fn pop_to(&mut self, depth: usize) {
        if let Some(stack) = self.stacks.get_mut(&self.section)
            && depth >= 1
        {
            stack.truncate(depth);
            log::info!("nav: back to depth {}", stack.len());
            self.touch();
        }
    }

    /// Re-run the query behind one level, keeping the selection on the
    /// same row if it's still there.
    pub(super) fn rebuild_level(&mut self, section: Section, idx: usize) {
        let Some(level) = self.stacks.get(&section).and_then(|s| s.get(idx)) else {
            return;
        };
        let src = level.source.clone();
        let key = level.selected_item().map(Item::key);
        let (old_sel, old_off) = (level.selected, level.offset);
        let built = build(&self.ctx(), &src);
        let Some(level) = self.stacks.get_mut(&section).and_then(|s| s.get_mut(idx)) else {
            return;
        };
        match built {
            Ok((title, items)) => {
                level.title = title;
                level.items = items;
                level.rev = next_rev();
                if !level.marked.is_empty() {
                    let keys: std::collections::HashSet<String> =
                        level.items.iter().map(Item::key).collect();
                    level.marked.retain(|k| keys.contains(k));
                }
                level.selected = key
                    .and_then(|k| level.items.iter().position(|i| i.key() == k))
                    .unwrap_or(old_sel);
                level.selected = level.snap(level.selected, 1);
                level.offset = old_off;
            }
            Err(e) => {
                log::warn!("nav: couldn't refresh {src:?}: {e}");
                self.view_error = Some(e);
            }
        }
        self.touch();
    }

    pub fn refresh_current(&mut self) {
        if let Some(n) = self.stacks.get(&self.section).map(|s| s.len())
            && n > 0
        {
            self.rebuild_level(self.section, n - 1);
        }
    }

    pub fn refresh_section(&mut self, s: Section) {
        // The Sources pages are Settings' rows too.
        if s == Section::Settings {
            for p in Section::PAGES {
                self.refresh_or_stale(p);
            }
        }
        if let Some(n) = self.stacks.get(&s).map(|v| v.len()) {
            for i in 0..n {
                self.rebuild_level(s, i);
            }
        }
    }

    /// Refresh what's on screen now, and leave the other sections to be
    /// refreshed when they're opened. For changes that come from the
    /// background (a sync, a scan), which can come every half second.
    pub fn refresh_visible(&mut self) {
        let t = Instant::now();
        let sections: Vec<Section> = self.stacks.keys().copied().collect();
        for s in sections {
            if self.stacks[&s].is_empty() {
                self.stacks.remove(&s);
            } else if s != self.section {
                self.stale.insert(s);
            }
        }
        if self.stacks.contains_key(&self.section) {
            self.refresh_section(self.section);
        } else {
            self.switch(self.section);
        }
        self.refresh_cost = t.elapsed();
    }

    /// Refresh a section now if it's open, or when it's next opened.
    pub fn refresh_or_stale(&mut self, s: Section) {
        if s == Section::Settings && self.section != Section::Settings {
            for p in Section::PAGES {
                if p == self.section {
                    self.refresh_section(p);
                } else if self.stacks.contains_key(&p) {
                    self.stale.insert(p);
                }
            }
        }
        if s == self.section {
            self.refresh_section(s);
        } else if self.stacks.contains_key(&s) {
            self.stale.insert(s);
        }
    }

    pub fn refresh_all(&mut self) {
        self.stale.clear();
        let sections: Vec<Section> = self.stacks.keys().copied().collect();
        for s in sections {
            let n = self.stacks[&s].len();
            if n == 0 {
                // A section that failed to open (no library yet) may work now.
                self.stacks.remove(&s);
                continue;
            }
            for i in 0..n {
                self.rebuild_level(s, i);
            }
        }
        if !self.stacks.contains_key(&self.section) {
            self.switch(self.section);
        }
    }
}
