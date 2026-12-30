//! The queue panel beside the list.

use super::*;

/// What the queue's rows were made from, and what came of it.
pub(super) struct QueueBuilt {
    ver: u64,
    decor: u64,
    marks: std::collections::HashSet<patina_core::queue::EntryId>,
    n: usize,
    /// The song playing, by its place. -1: nothing is.
    current: i32,
    total: Duration,
}

impl State {
    pub(super) fn sync_queue(&mut self, ui: &AppWindow) {
        // Each entry's row is kept by its id and revision, and only built
        // again when its tags change. A shuffled library of 85,000 songs
        // used to be built whole on every new song.
        let decor = if self.b.avail.any_offline() {
            self.b.avail.stamp
        } else {
            0
        };
        if decor != self.queue_decor {
            self.queue_rows.clear();
            self.queue_decor = decor;
        }
        self.drop_played_marks();
        // Opening another view gets here too. With the queue as it was,
        // its rows are as they were.
        let ver = self.b.player.queue().version;
        let built = match self.queue_built.take() {
            Some(q) if q.ver == ver && q.decor == decor && q.marks == self.b.queue_marks => q,
            _ => self.build_queue(ui, ver, decor),
        };
        self.show_queue(ui, &built);
        self.queue_built = Some(built);
    }

    /// Make the queue's rows.
    fn build_queue(&mut self, ui: &AppWindow, ver: u64, decor: u64) -> QueueBuilt {
        let mut ids: Vec<patina_core::queue::EntryId> = Vec::new();
        let mut models: Vec<QueueRow> = Vec::new();
        let mut rows_art: Vec<Option<Req>> = Vec::new();
        let (current, total) = {
            let q = self.b.player.queue();
            let cur = q.current();
            let order = q.play_order();
            ids.reserve(order.len());
            models.reserve(order.len());
            rows_art.reserve(order.len());
            let mut total = Duration::ZERO;
            let mut current = -1;
            for (pos, &id) in order.iter().enumerate() {
                let Some(e) = q.get(id) else { continue };
                total += e.info.duration.unwrap_or_default();
                if cur == Some(id) {
                    current = pos as i32;
                }
                let mut row = match self.queue_rows.get(&id) {
                    Some((rev, row)) if *rev == e.rev => row.clone(),
                    _ => {
                        let row = QueueRow {
                            off: !self.b.avail.info_plays(&e.info),
                            title: ss(e.info.display_title()),
                            sub: ss(sub_line(&e.info)),
                            failed: e.failed,
                            time: ss(e.info.duration.map(fmt_duration).unwrap_or_default()),
                            ..Default::default()
                        };
                        self.queue_rows.insert(id, (e.rev, row.clone()));
                        row
                    }
                };
                row.playing = cur == Some(id);
                row.marked = self.b.queue_marks.contains(&id);
                models.push(row);
                rows_art.push(
                    (e.info.kind != MediaKind::Podcast)
                        .then(|| e.info.art_path().map(Req::Track))
                        .flatten(),
                );
                ids.push(id);
            }
            (current, total)
        };
        if self.queue_rows.len() > ids.len() * 2 + 64 {
            let keep: std::collections::HashSet<_> = ids.iter().copied().collect();
            self.queue_rows.retain(|id, _| keep.contains(id));
        }
        let n = models.len();
        self.queue_art = rows_art;
        let shown = self.queue_ranges(ui, models.len());
        for r in &shown {
            for i in r.clone() {
                if let Some(req) = self.queue_art[i].clone() {
                    match self.art.get(req.clone(), THUMB) {
                        Some(img) => {
                            models[i].art = img;
                            models[i].has_art = true;
                        }
                        None => models[i].wait = self.art.loading(&req, THUMB),
                    }
                }
            }
        }
        self.queue_shown = shown;
        let kept = self.queue.row_count() == models.len();
        if kept {
            for (i, m) in models.into_iter().enumerate() {
                if self.queue.row_data(i).as_ref() != Some(&m) {
                    self.queue.set_row_data(i, m);
                    self.queue_up_next.changed(i);
                }
            }
        } else {
            self.queue.set_vec(models);
        }
        self.sync_queue_parts(ui, current, kept);
        QueueBuilt {
            ver,
            decor,
            marks: self.b.queue_marks.clone(),
            n,
            current,
            total,
        }
    }

    /// What goes with the rows: what's selected, marked and playing.
    fn show_queue(&mut self, ui: &AppWindow, built: &QueueBuilt) {
        let QueueBuilt {
            n, current, total, ..
        } = *built;
        if self.follow && current >= 0 {
            self.queue_sel = current as usize;
        }
        let first = self.queue_from();
        self.queue_sel = self.queue_sel.max(first).min(n.saturating_sub(1));
        ui.set_queue_sel(if n == 0 { -1 } else { self.queue_sel as i32 });
        ui.set_queue_current(current);
        ui.set_queue_marked_count(self.b.queue_marks.len() as i32);
        if self.b.queue_marks.is_empty() && !is_touch(ui) {
            self.queue_marking = false;
        }
        ui.set_queue_marking(self.queue_marking);
        if self.queue_lifted.is_some_and(|i| i >= n || i < first) {
            self.queue_lifted = None;
        }
        ui.set_queue_lifted(self.queue_lifted.map(|i| i as i32).unwrap_or(-1));
        ui.set_queue_summary(ss(match (n, self.b.mix_title()) {
            (0, _) => String::new(),
            (_, Some(mix)) => format!("{mix} · {n} track{} so far", s_(n as i64)),
            _ => format!("{n} track{} · {}", s_(n as i64), fmt_length(total)),
        }));
    }
}
