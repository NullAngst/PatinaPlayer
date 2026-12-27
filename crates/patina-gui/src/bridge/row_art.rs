//! Covers for the rows on screen, fetched as they scroll in.

use super::*;

impl State {
    /// Rows of the main view on screen now, with a margin either side so
    /// covers are ready a little before they scroll in.
    pub(super) fn row_ranges(&self, ui: &AppWindow, n: usize) -> Vec<Range<usize>> {
        let (first, count, margin) = match ui.get_layout() {
            0 => (ui.get_list_first(), ui.get_list_count(), 20),
            1 if self.on_wall() => return vec![self.wall_range(ui, n)],
            1 => {
                let cols = ui.get_grid_cols().max(1);
                (ui.get_grid_first(), ui.get_grid_count(), cols * 2)
            }
            _ => return Vec::new(),
        };
        vec![window(first, count, margin, n)]
    }

    /// The Record Wall's covers are bigger than the rest, and so is any
    /// tile on a screen with small pixels.
    pub(super) fn row_art_size(&self, ui: &AppWindow) -> u32 {
        let fine = ui.window().scale_factor() > 1.2;
        if ui.get_layout() == 1 && (fine || self.on_wall()) {
            LARGE
        } else {
            THUMB
        }
    }

    /// Queue entries on screen: the Queue view, the queue panel, the Mini
    /// Player, or a few of those.
    pub(super) fn queue_ranges(&self, ui: &AppWindow, n: usize) -> Vec<Range<usize>> {
        let mut v = Vec::new();
        if ui.get_layout() == 2 && self.classic() {
            v.push(window(ui.get_qlist_first(), ui.get_qlist_count(), 10, n));
        } else if ui.get_layout() == 2 {
            v.extend(self.up_next_range(ui).filter(|r| r.end <= n));
        }
        if ui.get_queue_panel() {
            v.push(window(ui.get_panel_first(), ui.get_panel_count(), 10, n));
        }
        v.extend(self.mini_range(ui).filter(|r| r.end <= n));
        v
    }

    pub(super) fn update_row_art(&mut self, ui: &AppWindow, arrived: bool) {
        let shown = self.row_ranges(ui, self.row_art.len());
        if !arrived && shown == self.row_shown {
            return;
        }
        let size = self.row_art_size(ui);
        let mut old = std::mem::replace(&mut self.row_shown, shown.clone());
        if std::mem::replace(&mut self.row_size, size) != size {
            old.clear();
        }
        for i in touched(&old, &shown) {
            let want = shown.iter().any(|r| r.contains(&i));
            let Some(mut row) = self.rows.row_data(i) else {
                continue;
            };
            if want && row.has_art && old.iter().any(|r| r.contains(&i)) {
                // It has its cover. On a big wall there are more on screen
                // than are kept, and asking again would never end.
                continue;
            }
            let (img, wait) = match (want, self.row_art.get(i).cloned().flatten()) {
                (true, Some(req)) => {
                    let img = self.art.get(req.clone(), size);
                    let wait = img.is_none() && self.art.loading(&req, size);
                    (img, wait)
                }
                _ => (None, false),
            };
            if row.has_art != img.is_some()
                || row.wait != wait
                || (img.is_some() && img.as_ref() != Some(&row.art))
            {
                row.has_art = img.is_some();
                row.wait = wait;
                row.art = img.unwrap_or_default();
                self.rows.set_row_data(i, row);
            }
        }
    }

    /// The cover at the top of an album's page, once it has loaded.
    pub(super) fn update_hero_art(&mut self, ui: &AppWindow) {
        let Some(p) = self.hero_wait.take() else {
            return;
        };
        let req = Req::Track(p.clone());
        if let Some(art) = self.art.get(req.clone(), LARGE) {
            let mut hero = ui.get_hero();
            hero.art = art;
            hero.has_art = true;
            ui.set_hero(hero);
        } else if self.art.loading(&req, LARGE) {
            self.hero_wait = Some(p);
        }
    }

    pub(super) fn update_queue_art(&mut self, ui: &AppWindow, arrived: bool) {
        let shown = self.queue_ranges(ui, self.queue_art.len());
        if !arrived && shown == self.queue_shown {
            return;
        }
        let old = std::mem::replace(&mut self.queue_shown, shown.clone());
        for i in touched(&old, &shown) {
            let want = shown.iter().any(|r| r.contains(&i));
            let Some(mut row) = self.queue.row_data(i) else {
                continue;
            };
            if want && row.has_art && old.iter().any(|r| r.contains(&i)) {
                continue;
            }
            let (img, wait) = match (want, self.queue_art.get(i).cloned().flatten()) {
                (true, Some(req)) => {
                    let img = self.art.get(req.clone(), THUMB);
                    let wait = img.is_none() && self.art.loading(&req, THUMB);
                    (img, wait)
                }
                _ => (None, false),
            };
            if row.has_art != img.is_some()
                || row.wait != wait
                || (img.is_some() && img.as_ref() != Some(&row.art))
            {
                row.has_art = img.is_some();
                row.wait = wait;
                row.art = img.unwrap_or_default();
                self.set_queue_row(i, row);
            }
        }
    }

    // ----- Actions -----
}
