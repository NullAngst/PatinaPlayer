//! Choosing a cover: Find cover art, Cover from an image file, and
//! artist pictures the same way.

use super::*;

impl State {
    /// A menu's cover action, for the album it was picked on.
    pub(super) fn cover_action(&mut self, ui: &AppWindow, a: &str, target: Option<CoverTarget>) {
        let Some(t) = target else {
            return self
                .b
                .note("That has no album or artist to find a picture for");
        };
        match a {
            "cover-find" => self.open_cover_find(ui, t),
            "cover-file" => self.pick_cover_file(t),
            _ => {}
        }
    }

    pub(super) fn cover_channel(&mut self) -> crossbeam_channel::Sender<CoverMsg> {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.covers.rx = Some(rx);
        tx
    }

    /// Look online for covers, and show them as they come in.
    pub(super) fn open_cover_find(&mut self, ui: &AppWindow, t: CoverTarget) {
        self.covers.seq += 1;
        let seq = self.covers.seq;
        self.covers.found.clear();
        self.covers_model.set_vec(Vec::new());
        let what = t.what();
        let year = t.year.map(|y| format!(" ({y})")).unwrap_or_default();
        ui.set_covers_note(ss(match t.kind {
            CoverKind::Album => {
                format!("Looking for {what}{year} on iTunes, Deezer and MusicBrainz…")
            }
            CoverKind::Artist => format!("Looking for pictures of {what} on Deezer…"),
        }));
        ui.set_dlg_title(ss(match t.kind {
            CoverKind::Album => format!("Cover for {}", t.label),
            CoverKind::Artist => format!("Picture of {}", t.label),
        }));
        let search = t.clone();
        ui.set_covers_artist(ss(&t.artist));
        ui.set_covers_album(ss(&t.album));
        ui.set_covers_year(ss(t.year.map(|y| y.to_string()).unwrap_or_default()));
        ui.set_covers_for_artist(t.kind == CoverKind::Artist);
        self.covers.target = Some(t);
        self.dlg = Dlg::Covers;
        ui.set_dialog(5);
        let tx = self.cover_channel();
        std::thread::Builder::new()
            .name("patina-covers".into())
            .spawn(move || {
                let found = search.search();
                let thumbs: Vec<String> = found.iter().map(|f| f.thumb.clone()).collect();
                if tx.send(CoverMsg::Found(seq, found)).is_err() {
                    return;
                }
                // A few at a time: quick, without hammering one server.
                let next = std::sync::atomic::AtomicUsize::new(0);
                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            loop {
                                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                let Some(url) = thumbs.get(i) else { return };
                                let img = patina_core::cover::fetch(url)
                                    .ok()
                                    .and_then(|b| patina_core::cover::thumbnail(&b, THUMB));
                                if tx.send(CoverMsg::Thumb(seq, i, img)).is_err() {
                                    return;
                                }
                            }
                        });
                    }
                });
                let _ = tx.send(CoverMsg::Done(seq));
            })
            .ok();
    }

    /// Search for other words than the tags': the artist, the album and the
    /// year, or the artist's name for a picture of them.
    pub(super) fn open_cover_terms(&mut self, ui: &AppWindow) {
        let Some(t) = self.covers.target.clone() else {
            return;
        };
        match t.kind {
            CoverKind::Album => {
                open_text(
                    ui,
                    "Search for a cover",
                    "Artist",
                    &t.artist,
                    Some(("Album", &t.album)),
                    "Search",
                );
                ui.set_dlg_label3(ss("Year (optional)"));
                ui.set_dlg_text3(ss(t.year.map(|y| y.to_string()).unwrap_or_default()));
                ui.set_dlg_three_fields(true);
            }
            CoverKind::Artist => {
                open_text(
                    ui,
                    "Search for a picture",
                    "Artist",
                    &t.artist,
                    None,
                    "Search",
                );
            }
        }
        ui.set_dlg_note(ss(
            "What to look for online. The tags stay as they are; the picture goes to the same album or artist.",
        ));
        self.dlg = Dlg::CoverTerms(t);
    }

    /// One of the covers found was picked: fetch it whole and save it.
    pub(super) fn cover_pick(&mut self, ui: &AppWindow, i: usize) {
        let (Some(t), Some(f)) = (
            self.covers.target.clone(),
            self.covers.found.get(i).cloned(),
        ) else {
            return;
        };
        self.dlg = Dlg::None;
        ui.set_dialog(0);
        self.b.note(format!("Saving the cover from {}…", f.source));
        let tx = self.cover_channel();
        let link = self.b.link();
        std::thread::spawn(move || {
            // The big one, or the small one if the big one won't come.
            let bytes =
                patina_core::cover::fetch(&f.full).or_else(|_| patina_core::cover::fetch(&f.thumb));
            let r = bytes
                .map_err(|e| format!("Couldn't download that picture: {e}"))
                .and_then(|b| t.save_on(link.as_deref(), &b))
                .map(|s| (s, t));
            let _ = tx.send(CoverMsg::Saved(r));
        });
    }

    /// Pick an image file for an album's cover.
    pub(super) fn pick_cover_file(&mut self, t: CoverTarget) {
        if self.cover_file_pick.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(match platform::hooks() {
                Some(h) => h.pick_image(),
                None => pick_image_dialog(),
            });
        });
        self.cover_file_pick = Some((rx, t));
    }

    pub(super) fn poll_covers(&mut self, ui: &AppWindow) {
        if let Some((rx, _)) = &self.cover_file_pick
            && let Ok(picked) = rx.try_recv()
        {
            let (_, t) = self.cover_file_pick.take().unwrap();
            match picked {
                Picked::Path(p) => {
                    // The image is on this device, the album perhaps not.
                    if let Some(link) = self.b.link() {
                        self.b
                            .note(format!("Sending the picture to {}…", link.name()));
                        let tx = self.cover_channel();
                        std::thread::spawn(move || {
                            let r = std::fs::read(&p)
                                .map_err(|e| format!("Can't read {}: {e}", p.display()))
                                .and_then(|b| t.save_on(Some(&link), &b))
                                .map(|s| (s, t));
                            forget_copy(&p);
                            let _ = tx.send(CoverMsg::Saved(r));
                        });
                        return;
                    }
                    match t.save_file(&p) {
                        Ok(saved) => self.cover_done(ui, &saved, &t),
                        Err(e) => self.b.error(e),
                    }
                    forget_copy(&p);
                }
                Picked::Unavailable(why) => self.b.error(why),
                Picked::Cancelled => {}
            }
        }
        let Some(rx) = &self.covers.rx else { return };
        let msgs: Vec<CoverMsg> = rx.try_iter().collect();
        for m in msgs {
            match m {
                CoverMsg::Found(seq, found) if seq == self.covers.seq => {
                    self.covers_model.set_vec(
                        found
                            .iter()
                            .map(|f| CoverPick {
                                title: ss(&f.title),
                                source: ss(f.source),
                                ..Default::default()
                            })
                            .collect::<Vec<_>>(),
                    );
                    ui.set_covers_note(ss(if found.is_empty() {
                        "Nothing found. Search for other words, or use an image file instead."
                            .to_string()
                    } else {
                        "Loading the pictures… Tap one to use it.".to_string()
                    }));
                    self.covers.found = found;
                }
                CoverMsg::Thumb(seq, i, img) if seq == self.covers.seq => {
                    if let (Some(img), Some(mut row)) = (img, self.covers_model.row_data(i)) {
                        row.art = slint::Image::from_rgba8(slint::SharedPixelBuffer::<
                            slint::Rgba8Pixel,
                        >::clone_from_slice(
                            img.as_raw(),
                            img.width(),
                            img.height(),
                        ));
                        row.has_art = true;
                        self.covers_model.set_row_data(i, row);
                    }
                }
                CoverMsg::Done(seq) if seq == self.covers.seq => {
                    // Those with no picture after all (MusicBrainz knows the
                    // album, but nobody gave it a cover) aren't worth showing.
                    let keep: Vec<usize> = (0..self.covers_model.row_count())
                        .filter(|&i| self.covers_model.row_data(i).is_some_and(|r| r.has_art))
                        .collect();
                    let rows: Vec<CoverPick> = keep
                        .iter()
                        .filter_map(|&i| self.covers_model.row_data(i))
                        .collect();
                    self.covers.found = keep
                        .iter()
                        .filter_map(|&i| self.covers.found.get(i).cloned())
                        .collect();
                    self.covers_model.set_vec(rows);
                    let artist = self
                        .covers
                        .target
                        .as_ref()
                        .is_some_and(|t| t.kind == CoverKind::Artist);
                    ui.set_covers_note(ss(match self.covers.found.len() {
                        0 => "None of what was found has a picture. Search for other words, or use an image file instead."
                            .to_string(),
                        n if artist => format!(
                            "{n} found. Tap one to use it; it's saved as artist.jpg in the artist's folder."
                        ),
                        n => format!(
                            "{n} found. Tap one to use it; it's saved as album_art.jpg in the album's folder."
                        ),
                    }));
                }
                CoverMsg::Saved(Ok((saved, t))) => self.cover_done(ui, &saved, &t),
                CoverMsg::Saved(Err(e)) => self.b.error(e),
                _ => {}
            }
        }
    }

    /// An album or an artist has a new picture: load it again, everywhere
    /// it shows.
    pub(super) fn forget_cover(&mut self, t: &CoverTarget) {
        match t.kind {
            CoverKind::Album => self.art.forget_under(&t.dir),
            CoverKind::Artist => self.art.forget_artist(&t.artist),
        }
        self.blur_key = None;
        // The album header and any list kept for later show it too.
        self.rows_sig = None;
        self.rows_cache.clear();
        // The rows draw again with it.
        self.row_shown.clear();
        self.queue_shown.clear();
        self.queue_built = None;
    }

    /// A cover or an artist's picture is saved: say so, and be done.
    pub(super) fn cover_done(
        &mut self,
        ui: &AppWindow,
        saved: &patina_core::cover::Saved,
        t: &CoverTarget,
    ) {
        self.b.cover_saved(t, saved);
        if matches!(self.dlg, Dlg::Covers) {
            self.dlg = Dlg::None;
            ui.set_dialog(0);
        }
    }
}

/// Android hands over a copy in the app's cache.
fn forget_copy(p: &std::path::Path) {
    if cfg!(target_os = "android") {
        let _ = std::fs::remove_file(p);
    }
}
