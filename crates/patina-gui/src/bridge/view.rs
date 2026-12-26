//! Putting the browser's current view on screen.

use super::*;

impl State {
    pub(super) fn sync_view(&mut self, ui: &AppWindow) {
        ui.set_loading(self.b.loading());
        ui.set_loading_thumbs(matches!(
            self.b.section,
            Section::Folders | Section::Artists | Section::Albums
        ));
        let (layout, cols, acts) = self.chrome();
        // Where an album was opened from, for the Record Wall.
        let (was, at) = (ui.get_layout(), ui.get_selected());
        ui.set_layout(layout);
        ui.set_here(ss(match self.b.section {
            Section::Queue => "Up next",
            s => s.label(),
        }));
        let (acts, more) = self.split_actions(acts);
        set_strings(&self.actions, acts.iter().map(|(a, _)| ss(a)));
        set_strings(&self.action_labels, acts.iter().map(|(_, l)| ss(l)));
        set_strings(&self.more_actions, more.iter().map(|(a, _)| ss(a)));
        set_strings(&self.more_labels, more.iter().map(|(_, l)| ss(l)));
        set_strings(&self.crumbs, self.b.crumbs().iter().map(ss));
        ui.set_remote_doing(ss(self.b.doing_there().unwrap_or_default()));
        if self.b.is_far() {
            // It can be given another one from here.
            self.show_there(ui);
        }
        ui.set_can_back(self.b.depth() > 1);
        ui.set_can_forward(self.b.can_go_forward());
        let mut empty = self.empty_text(is_touch(ui));
        if self.b.config.appearance.theme.is_kawaii() {
            empty.push_str("  (´・ω・`)");
        }
        ui.set_empty_text(ss(empty));
        ui.set_no_music(self.no_music());
        ui.set_album_tracks(self.b.in_playlist().is_none());
        ui.set_hearted_open(self.b.in_playlist() == Some(HEARTED));
        self.sync_eq_panel(ui);
        self.sync_amp_panel(ui);
        ui.set_queue_mix_unsaved(
            self.b
                .mix
                .as_ref()
                .is_some_and(|m| m.started && m.saved.is_none()),
        );

        let key = format!(
            "{:?}/{}/{:?}",
            self.b.section,
            self.b.depth(),
            self.b.level().map(|l| &l.source)
        );
        let level_changed = key != self.level_key;
        if level_changed {
            self.keep_scroll(ui);
            // The lyrics are a page there, and this is another one.
            if !self.classic() && !self.level_key.is_empty() {
                self.b.lyrics_hide();
            }
        }
        self.level_key = key;
        // Leaving a search (for one of its results, or back out of it)
        // keeps it as a recent search.
        let now_q = match self.b.level().map(|l| &l.source) {
            Some(Source::Search(q)) => Some(q.clone()),
            _ => None,
        };
        if level_changed
            && now_q.is_none()
            && let Some(q) = self.search_q.take()
        {
            self.remember_search(&q);
            if !self.classic() {
                // The box is where this page's name and Back go.
                ui.set_searching(false);
                ui.set_search_text(SharedString::new());
            }
        }
        if let Some(q) = now_q.as_ref().filter(|_| self.search_q.is_none())
            && ui.get_search_text().is_empty()
        {
            // Back at one: what it was for.
            ui.set_search_text(ss(q));
        }
        self.search_q = now_q;

        let empty = Vec::new();
        let (items, selected, title) = match self.b.level() {
            Some(l) => (&l.items, l.selected as i32, l.title.clone()),
            None => (&empty, -1, self.b.section.label().to_string()),
        };
        let ctx = match self.b.level().map(|l| &l.source) {
            Some(Source::Album { .. }) => RowCtx::Album,
            Some(Source::Section(s)) if Section::STATS.contains(s) && *s != Section::History => {
                RowCtx::Ranked
            }
            Some(Source::Period(_)) => RowCtx::Ranked,
            _ => RowCtx::Plain,
        };
        // Numbers count within each headed group, so search results read
        // 1, 2, 3 under Songs instead of carrying on from Albums.
        let mut n = 0;
        let fav_keys = self
            .b
            .favorites()
            .into_iter()
            .map(|f| (f.kind, f.key))
            .collect();
        self.fav_keys = fav_keys;
        let playing = self.playing_path();
        // The same rows as last time, apart from which song plays: move
        // the playing mark and keep the rest. Building every row again for
        // a new song made 85,000 songs stall the window.
        let library_view = matches!(
            self.b.section,
            Section::Folders
                | Section::Artists
                | Section::Albums
                | Section::Songs
                | Section::Genres
                | Section::Playlists
                | Section::History
                | Section::MostListened
                | Section::TopAlbums
                | Section::TopArtists
                | Section::ByMonth
        );
        let sig = (
            self.level_key.clone(),
            self.b.level().map(|l| l.rev).unwrap_or(0),
            self.decor_stamp(),
        );
        if library_view
            && self.rows_sig.as_ref() == Some(&sig)
            && self.rows.row_count() == items.len()
        {
            if playing != self.rows_playing {
                for (i, it) in items.iter().enumerate() {
                    let Item::Track(t) = it else { continue };
                    let now = playing.as_deref() == Some(t.path.as_path());
                    let was = self.rows_playing.as_deref() == Some(t.path.as_path());
                    if now != was
                        && let Some(mut r) = self.rows.row_data(i)
                    {
                        r.playing = now;
                        self.rows.set_row_data(i, r);
                    }
                }
                self.rows_playing = playing;
            }
            let sel_ok = items
                .get(selected.max(0) as usize)
                .is_some_and(Item::selectable);
            ui.set_selected(if sel_ok { selected } else { -1 });
            let had_marks = ui.get_marked_count() > 0;
            ui.set_marked_count(self.b.marked_count() as i32);
            if had_marks || self.b.marked_count() > 0 {
                self.refresh_marks(ui);
            }
            if self.b.marked_count() == 0 && !is_touch(ui) {
                self.marking = false;
            }
            ui.set_marking(self.marking);
            ui.set_ipod(self.b.ipod_connected());
            return;
        }
        self.rows_sig = Some(sig.clone());
        self.rows_playing = playing.clone();
        let marked: std::collections::HashSet<String> =
            self.b.level().map(|l| l.marked.clone()).unwrap_or_default();
        // A big list opened again (back to Songs from Albums) takes the
        // rows built last time, with the playing mark and picks redone.
        let cached = self
            .rows_cache
            .iter()
            .position(|c| c.sig == sig && c.rows.len() == items.len())
            .map(|i| self.rows_cache.remove(i));
        let (rows, row_art, rows_h) = match cached {
            Some(c) => {
                let mut rows = c.rows.clone();
                for (r, it) in rows.iter_mut().zip(items) {
                    if let Item::Track(t) = it {
                        r.playing = playing.as_deref() == Some(t.path.as_path());
                    }
                    r.marked = !marked.is_empty() && marked.contains(&it.key());
                }
                let out = (rows, c.art.clone(), c.height);
                self.rows_cache.push(c);
                out
            }
            None => {
                // Settings rows under an open group are drawn nested in it.
                let mut in_group = false;
                let mut rows: Vec<Row> = items
                    .iter()
                    .map(|it| {
                        if matches!(it, Item::Header(_)) {
                            n = 0;
                        } else {
                            n += 1;
                        }
                        let mut r = self.row(it, n.max(1) - 1, ctx, playing.as_deref());
                        r.marked = !marked.is_empty() && marked.contains(&it.key());
                        match it {
                            Item::Group { open, .. } => in_group = *open,
                            Item::Setting(_) | Item::Info { .. } if in_group => r.nest = 1,
                            _ => in_group = false,
                        }
                        r
                    })
                    .collect();
                mark_group_ends(&mut rows);
                // Songs in a list don't show covers; everything else that
                // has one does.
                let row_art: Vec<Option<Req>> = items
                    .iter()
                    .map(|it| match it {
                        Item::Track(_) => None,
                        other => Self::art_req(other),
                    })
                    .collect();
                // The rows' whole height, for views where the page scrolls
                // as one (the Amp and EQ panels on a phone).
                let row_h = ui.global::<Ui>().get_row_h();
                let rows_h: f32 = rows.iter().map(|r| row_height(r.kind, row_h)).sum();
                if library_view && rows.len() >= CACHE_ROWS {
                    self.rows_cache.push(RowsCache {
                        sig,
                        rows: rows.clone(),
                        art: row_art.clone(),
                        height: rows_h,
                    });
                    if self.rows_cache.len() > 2 {
                        self.rows_cache.remove(0);
                    }
                }
                (rows, row_art, rows_h)
            }
        };
        ui.set_marked_count(self.b.marked_count() as i32);
        if self.b.marked_count() == 0 && !is_touch(ui) {
            self.marking = false;
        }
        ui.set_marking(self.marking);
        let draggable = self.b.in_playlist().is_some_and(|id| {
            id != HEARTED && !self.b.playlists().iter().any(|p| p.id == id && p.readonly)
        });
        ui.set_draggable(draggable);
        if !draggable {
            self.lifted = None;
        }
        ui.set_lifted(self.lifted.map(|i| i as i32).unwrap_or(-1));
        ui.set_ipod(self.b.ipod_connected());
        ui.set_view_title(ss(match self.b.level().map(|l| &l.source) {
            Some(Source::Search(_)) => "Search".to_string(),
            // Top levels are named after their section; the sort and mode
            // show on the chips beside the title.
            Some(Source::Section(s)) => s.label().to_string(),
            _ => title.split(" · ").next().unwrap_or(&title).to_string(),
        }));
        // A column every row leaves empty, or where every row says the
        // same thing (one artist's songs in a playlist, a folder of one
        // album), gives its width to the title. A shared value moves up
        // under the view's title instead.
        // The letter scrubber, for a long list in A to Z order (by its
        // title, artist or album column, whichever it's sorted by).
        let (letters, starts) = if rows.len() >= SCRUB_MIN_ROWS {
            scrub_index(&rows)
        } else {
            (Vec::new(), Vec::new())
        };
        set_strings(&self.scrub_letters, letters.into_iter().map(ss));
        if self.scrub_rows.iter().ne(starts.iter().copied()) {
            self.scrub_rows.set_vec(starts);
        }
        let sub_col = column_use(&rows, |r| &r.sub);
        let meta_col = column_use(&rows, |r| &r.meta);
        ui.set_drop_sub(!matches!(sub_col, ColumnUse::Varies));
        ui.set_drop_meta(!matches!(meta_col, ColumnUse::Varies));
        {
            let mut heads: Vec<SharedString> = cols.iter().map(ss).collect();
            if heads.len() == 5 {
                if !matches!(sub_col, ColumnUse::Varies) {
                    heads[2] = SharedString::new();
                }
                if !matches!(meta_col, ColumnUse::Varies) {
                    heads[3] = SharedString::new();
                }
                let timed = rows
                    .iter()
                    .any(|r| counts_for_columns(r) && !r.right.is_empty());
                if !timed && !rows.is_empty() {
                    heads[4] = SharedString::new();
                }
            }
            set_strings(&self.columns, heads.into_iter());
        }
        let shared: Vec<String> = [&sub_col, &meta_col]
            .into_iter()
            .filter_map(|c| match c {
                // "13 artists · 1 album each", which isn't 1 album in all.
                ColumnUse::Same(v)
                    if matches!(items.first(), Some(Item::Artist(_) | Item::Genre(_))) =>
                {
                    Some(format!("{v} each"))
                }
                ColumnUse::Same(v) => Some(v.clone()),
                _ => None,
            })
            .collect();
        let with_shared = |base: String| -> String {
            if shared.is_empty() || base.is_empty() {
                base
            } else {
                format!("{base}  ·  {}", shared.join("  ·  "))
            }
        };
        ui.set_view_sub(ss(match self.b.level().map(|l| &l.source) {
            Some(Source::Section(Section::Settings)) => {
                if self.b.is_far() {
                    "Changes are saved there as you make them".to_string()
                } else {
                    "Changes are saved to config.toml as you make them".to_string()
                }
            }
            Some(Source::Section(Section::Plex)) => {
                "Your Plex servers. Their songs are in Artists, Albums and the rest.".to_string()
            }
            Some(Source::Section(Section::MusicServers)) => {
                "Navidrome, Gonic, Airsonic, Ampache. Their songs are in Artists, Albums and the rest.".to_string()
            }
            Some(Source::Section(Section::Dlna)) => {
                "Media servers on your network. Their songs are in Artists, Albums and the rest.".to_string()
            }
            Some(Source::Section(Section::Icecast)) => {
                "Live streams from Icecast servers. They're in Radio too.".to_string()
            }
            Some(Source::Section(Section::Snapcast)) => {
                "Which rooms hear PatinaPlayer, and how loud. Its streams can play here too.".to_string()
            }
            _ if items.is_empty() => String::new(),
            _ => with_shared(count_label(items)),
        }));
        ui.set_covers(items.iter().any(|i| {
            matches!(
                i,
                Item::Album(_) | Item::Dir { .. } | Item::Root { .. } | Item::Artist(_)
            )
        }));
        let mut rows = rows;
        let shown = self.row_ranges(ui, rows.len());
        let size = self.row_art_size(ui);
        for r in &shown {
            for i in r.clone() {
                if let Some(req) = row_art[i].clone() {
                    match self.art.get(req.clone(), size) {
                        Some(img) => {
                            rows[i].art = img;
                            rows[i].has_art = true;
                        }
                        None => rows[i].wait = self.art.loading(&req, size),
                    }
                }
            }
        }
        self.row_shown = shown;
        let before = std::mem::replace(&mut self.row_art, row_art);
        if level_changed && was == 1 && self.on_wall() {
            // An album opened from the wall leaves it in sight, and its
            // covers may still be on their way.
            self.wall_art = before;
        }
        ui.set_rows_height(rows_h);
        update_rows(&self.rows, rows);
        let sel_ok = items
            .get(selected.max(0) as usize)
            .is_some_and(Item::selectable);
        ui.set_selected(if sel_ok { selected } else { -1 });

        // Album header.
        self.hero_wait = None;
        let hero = match self.b.level().map(|l| l.source.clone()) {
            Some(Source::Album { key }) => self.b.album(&key).map(|a| {
                let mut meta = Vec::new();
                if let Some(y) = a.year {
                    meta.push(y.to_string());
                }
                if let Some(g) = &a.genre {
                    meta.push(g.clone());
                }
                meta.push(format!("{} track{}", a.track_count, s_(a.track_count)));
                meta.push(fmt_length(a.duration));
                if a.lossless {
                    meta.push("lossless".into());
                }
                let art = a
                    .cover_track
                    .clone()
                    .and_then(|p| self.art.get(Req::Track(p), LARGE));
                if art.is_none() {
                    self.hero_wait = a.cover_track.clone();
                }
                Hero {
                    show: true,
                    rating: self.b.level_rating().map(i32::from).unwrap_or(-1),
                    fav: self
                        .b
                        .level_fav_target()
                        .map(|t| i32::from(self.b.is_favorite(&t)))
                        .unwrap_or(-1),
                    kicker: ss(if self.b.config.appearance.theme.is_kawaii() {
                        "ALBUM · アルバム"
                    } else {
                        "ALBUM"
                    }),
                    title: ss(&a.name),
                    sub: ss(a.artist_line()),
                    meta: ss(meta.join(" · ")),
                    has_art: art.is_some(),
                    art: art.unwrap_or_default(),
                }
            }),
            _ => None,
        };
        let hero = hero.unwrap_or_default();
        let word = hero.title.split_whitespace().map(|w| w.chars().count());
        ui.set_hero_word(word.max().unwrap_or(0) as i32);
        ui.set_hero(hero);
        if level_changed {
            // Back to a view seen before: where it was. Opened from the
            // sidebar, or new: the top.
            let fresh = std::mem::take(&mut self.fresh_view);
            match self.scroll_mem.get(&self.level_key) {
                Some(&[l, g, b]) if !fresh => ui.invoke_set_scroll(l, g, b),
                _ => {
                    self.scroll_mem.remove(&self.level_key);
                    ui.invoke_scroll_top();
                }
            }
            // Browsing somewhere (search, back, Go to album, a link in a
            // menu) shows where it went, rather than leaving Now Playing
            // over it.
            ui.set_np_open(false);
            self.sync_wall_open(ui, was, at);
        }
    }

    /// Where the open view is scrolled to, for coming back to it. Not a
    /// search's, whose key changes with every letter typed.
    pub(super) fn keep_scroll(&mut self, ui: &AppWindow) {
        if self.level_key.is_empty() || self.search_q.is_some() {
            return;
        }
        if self.scroll_mem.len() >= 64 {
            self.scroll_mem.clear();
        }
        self.scroll_mem.insert(
            self.level_key.clone(),
            [ui.get_list_y(), ui.get_grid_y(), ui.get_body_y()],
        );
    }
}
