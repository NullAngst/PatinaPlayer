//! Picking several rows and acting on them, and dragging rows to
//! reorder them.

use super::*;

impl State {
    /// A button on the picked-rows bar.
    pub(super) fn sel_action(&mut self, ui: &AppWindow, a: &str) {
        if let Some(q) = a.strip_prefix("q-") {
            match q {
                "remove" => self.b.remove_queue_selection(self.queue_sel),
                "playlist" => {
                    let paths = self.b.queue_selection_paths(self.queue_sel);
                    self.open_pick(ui, "", paths);
                }
                "all" => {
                    let n = self.b.player.queue().len();
                    if n > 0 {
                        self.b.clear_queue_marks();
                        self.b.toggle_queue_mark(self.queue_from());
                        self.b.mark_queue_range(n - 1);
                    }
                }
                "clear" => {
                    self.b.clear_queue_marks();
                    self.queue_marking = false;
                }
                // Let go of every pick, still picking.
                "none" => {
                    self.b.clear_queue_marks();
                }
                "invert" => self.b.invert_queue_marks(),
                _ => {}
            }
            return;
        }
        match a {
            "play" => self.play_selected(),
            "next" => self.b.add_selected_to_queue(true),
            "queue" => self.b.add_selected_to_queue(false),
            "playlist" => {
                let paths = self.b.playlist_paths_for_selection();
                self.open_pick(ui, "", paths);
            }
            "ipod" => self.b.send_selection_to_ipod(),
            "remove" => self.b.edit_playlist(true, 0),
            "all" => self.b.mark_all(),
            "none" => {
                self.b.clear_marks();
            }
            "invert" => self.b.invert_marks(),
            "clear" => {
                self.b.clear_marks();
                self.marking = false;
            }
            _ => {}
        }
        self.marks_dirty = true;
    }

    /// A playlist row dragged (or lifted and dropped) to `to`.
    pub(super) fn row_drag(&mut self, from: usize, to: usize) {
        self.lifted = None;
        self.b.move_playlist_item(from, to);
    }

    pub(super) fn queue_drag(&mut self, ui: &AppWindow, from: usize, to: usize) {
        self.queue_lifted = None;
        let n = self.b.player.queue().len();
        let to = self.queue_slot(from, to).min(n.saturating_sub(1));
        self.b.move_queue_to(from, to);
        self.queue_sel = to;
        self.follow = false;
        ui.set_queue_sel(to as i32);
    }
}
