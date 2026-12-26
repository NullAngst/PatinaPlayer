//! The sheet a long press opens on a touch screen: the item on top, big
//! buttons, then the rest of the menu as rows.

use super::*;

impl State {
    /// Lyrics: up for the song playing, or closed if they already are.
    /// The touch menu for a row in the list or the grid: what its
    /// right-click menu has, from the same row.
    pub(super) fn open_row_sheet(&mut self, ui: &AppWindow, i: usize) {
        let Some(r) = ui.get_rows().row_data(i) else {
            return;
        };
        let icons = ui.global::<Icons>();
        let ctx = SheetCtx {
            album_tracks: ui.get_album_tracks(),
            hearted: ui.get_hearted_open(),
            ipod: ui.get_ipod(),
            play: icons.get_play(),
            next: icons.get_next(),
            queue: icons.get_plus(),
            playlist: icons.get_playlists(),
        };
        let (quick, items) = row_sheet(&r, &ctx);
        if quick.is_empty() && items.is_empty() && r.rating < 0 {
            return;
        }
        self.sheet_for = Some(SheetFor::Row(i));
        show_sheet(ui, &r.title, &r.sub, quick, items, r.rating);
    }

    /// The touch menu for a line in the queue.
    pub(super) fn open_queue_sheet(&mut self, ui: &AppWindow, i: usize) {
        let Some(q) = ui.get_queue().row_data(i) else {
            return;
        };
        let icons = ui.global::<Icons>();
        let quick = vec![
            sheet_item("play", "Play", icons.get_play()),
            sheet_item("playlist", "Playlist", icons.get_playlists()),
        ];
        let select = if q.marked { "Unselect" } else { "Select" };
        let mut items = vec![sheet_item("select", select, "")];
        // The song playing stays on top in Up next.
        if self.classic() || !q.playing {
            items.push(sheet_item("up", "Move up", ""));
            items.push(sheet_item("down", "Move down", ""));
        }
        items.extend([
            sheet_item("go-album", "Go to album", ""),
            sheet_item("go-artist", "Go to artist", ""),
            sheet_item("info", "View info", ""),
            danger_item("remove", "Remove from the queue"),
        ]);
        self.sheet_for = Some(SheetFor::Queue(i));
        show_sheet(ui, &q.title, &q.sub, quick, items, -1);
    }

    /// An entry picked in the touch menu: what the right-click menu's
    /// entry would have done.
    pub(super) fn sheet_pick(&mut self, ui: &AppWindow, a: &str) {
        match self.sheet_for.take() {
            Some(SheetFor::Row(i)) => {
                self.select_row(ui, i);
                self.row_act(ui, a);
            }
            Some(SheetFor::Queue(i)) => self.queue_act(ui, i, a),
            None => {}
        }
    }
}

/// What the touch menu was opened on.
#[derive(Debug, Clone, Copy)]
pub(super) enum SheetFor {
    Row(usize),
    Queue(usize),
}

/// What a row's touch menu depends on besides the row: the list it's in,
/// whether an iPod is plugged in, and the icons for the big buttons.
pub(super) struct SheetCtx {
    pub(super) album_tracks: bool,
    pub(super) hearted: bool,
    pub(super) ipod: bool,
    pub(super) play: SharedString,
    pub(super) next: SharedString,
    pub(super) queue: SharedString,
    pub(super) playlist: SharedString,
}

pub(super) fn sheet_item(action: &str, label: &str, icon: impl Into<SharedString>) -> SheetItem {
    SheetItem {
        action: ss(action),
        label: ss(label),
        icon: icon.into(),
        danger: false,
    }
}

pub(super) fn danger_item(action: &str, label: &str) -> SheetItem {
    SheetItem {
        danger: true,
        ..sheet_item(action, label, "")
    }
}

/// A row's touch menu: the big buttons, then the list. The same entries,
/// under the same conditions, as `ListRow`'s and `AlbumTile`'s menus in
/// `app.slint`; keep them in step. The stars go separately.
pub(super) fn row_sheet(r: &Row, c: &SheetCtx) -> (Vec<SheetItem>, Vec<SheetItem>) {
    let k = r.kind;
    let mut quick = Vec::new();
    let mut items = Vec::new();
    if !r.selectable || matches!(k, 9 | 10 | 12 | 15 | 19) {
        return (quick, items);
    }
    if k <= 8 || k == 13 || k == 16 || k == 20 {
        let label = if k == 8 { "Resume" } else { "Play" };
        quick.push(sheet_item("play", label, c.play.clone()));
    }
    if k <= 8 || k == 13 || k == 20 {
        quick.push(sheet_item("next", "Play next", c.next.clone()));
        quick.push(sheet_item("queue", "Queue", c.queue.clone()));
    }
    if k <= 5 || k == 17 || k == 20 {
        quick.push(sheet_item("playlist", "Playlist", c.playlist.clone()));
    }
    let markable = k <= 8 || k == 11 || k == 16 || k == 17;
    if markable {
        let label = if r.marked { "Unselect" } else { "Select" };
        items.push(sheet_item("select", label, ""));
    }
    if r.can_mix {
        let label = match k {
            0 => "Track mix",
            4 => "Genre mix",
            _ => "Artist mix",
        };
        items.push(sheet_item("mix", label, ""));
    }
    if k == 4 {
        let label = if r.on {
            "Unmark for a mix"
        } else {
            "Mark for a mix"
        };
        items.push(sheet_item("mark", label, ""));
    }
    if c.ipod && (k <= 5 || k == 16 || k == 17) {
        items.push(sheet_item("ipod", "Send to iPod", ""));
    }
    if k == 0 {
        items.push(sheet_item("go-album", "Go to album", ""));
        items.push(sheet_item("go-artist", "Go to artist", ""));
    }
    if k == 0 || k == 1 {
        items.push(sheet_item("info", "View info", ""));
    }
    if r.can_tag {
        items.push(sheet_item("tags", "Edit tags…", ""));
    }
    if k == 0 || k == 1 || k == 3 {
        items.push(sheet_item("cover-find", "Find cover art…", ""));
        items.push(sheet_item("cover-file", "Cover from an image file…", ""));
    }
    if k == 2 {
        items.push(sheet_item("cover-find", "Find artist picture…", ""));
        items.push(sheet_item(
            "cover-file",
            "Artist picture from an image file…",
            "",
        ));
    }
    if r.can_leave_out {
        items.push(sheet_item("leave-out", "Leave out of the library", ""));
    }
    if r.fav >= 0 {
        let label = if r.fav == 1 {
            "Remove from Favorites"
        } else {
            "Add to Favorites"
        };
        items.push(sheet_item("fav", label, ""));
    }
    if (k == 0 || k == 11) && !c.album_tracks && !r.dim {
        let label = if c.hearted {
            "Unheart"
        } else {
            "Remove from this playlist"
        };
        items.push(danger_item("pl-remove", label));
    }
    match k {
        6 => {
            items.push(sheet_item("st-edit", "Edit…", ""));
            items.push(sheet_item("st-test", "Test", ""));
            items.push(sheet_item("st-up", "Move up", ""));
            items.push(sheet_item("st-down", "Move down", ""));
            items.push(danger_item("st-delete", "Delete"));
        }
        7 => items.push(danger_item("unsubscribe", "Unsubscribe…")),
        8 => {
            items.push(if r.downloaded {
                danger_item("dl-delete", "Delete download")
            } else {
                sheet_item("download", "Download", "")
            });
            let label = if r.dim {
                "Mark as not played"
            } else {
                "Mark as played"
            };
            items.push(sheet_item("played", label, ""));
        }
        _ => {}
    }
    if r.can_pin {
        let label = if r.pinned {
            "Stop keeping offline"
        } else {
            "Keep offline"
        };
        items.push(sheet_item("pin", label, ""));
    }
    match k {
        13 => items.push(sheet_item("unpin", "Unpin", "")),
        14 => {
            let label = if r.on { "Resume" } else { "Pause" };
            items.push(sheet_item("job-pause", label, ""));
            items.push(danger_item("job-cancel", "Cancel"));
        }
        16 => {
            items.push(sheet_item("mix-rename", "Rename…", ""));
            items.push(sheet_item("export", "Export as M3U8…", ""));
            items.push(danger_item("mix-delete", "Delete"));
        }
        5 => {
            if !r.fixed {
                items.push(sheet_item("pl-rename", "Rename…", ""));
            }
            items.push(sheet_item("export", "Export as M3U8…", ""));
            if !r.fixed {
                items.push(danger_item("pl-delete", "Delete"));
            }
        }
        17 => {
            items.push(sheet_item("smart-edit", "Edit…", ""));
            items.push(sheet_item("export", "Export as M3U8…", ""));
            items.push(sheet_item("smart-export", "Export rules…", ""));
            items.push(danger_item("smart-delete", "Delete"));
        }
        18 => items.push(danger_item("ipod-remove", "Remove from iPod…")),
        _ => {}
    }
    (quick, items)
}

/// Put the touch menu on screen.
pub(super) fn show_sheet(
    ui: &AppWindow,
    title: &str,
    sub: &str,
    quick: Vec<SheetItem>,
    items: Vec<SheetItem>,
    rating: i32,
) {
    ui.set_sheet_title(ss(title));
    ui.set_sheet_sub(ss(sub));
    ui.set_sheet_quick(ModelRc::from(Rc::new(VecModel::from(quick))));
    ui.set_sheet_items(ModelRc::from(Rc::new(VecModel::from(items))));
    ui.set_sheet_rating(rating);
    ui.set_sheet_open(true);
}
