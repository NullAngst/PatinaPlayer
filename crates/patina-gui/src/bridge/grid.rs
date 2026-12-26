//! The album grid's tiles.

use super::*;

impl State {
    /// Hand the grid the tiles near the screen: two rows of them either
    /// side of what shows. Updated in place, so scrolling reuses tiles.
    pub(super) fn sync_grid(&mut self, ui: &AppWindow) {
        if ui.get_wall_open() {
            // An album is open over it: it stays as it was.
            return self.finish_wall_art();
        }
        if ui.get_layout() != 1 {
            if self.grid_rows.row_count() > 0 {
                self.grid_rows.set_vec(Vec::new());
            }
            return;
        }
        let n = self.rows.row_count();
        let cols = ui.get_grid_cols().max(1);
        ui.set_grid_total(n as i32);
        let r = if self.on_wall() {
            self.wall_range(ui, n)
        } else {
            window(ui.get_grid_first(), ui.get_grid_count(), cols * 2, n)
        };
        // Start on a row's first tile, so the base keeps tiles in columns.
        let start = if self.on_wall() {
            r.start
        } else {
            r.start - r.start % cols as usize
        };
        let want = r.end.saturating_sub(start);
        if start != self.grid_base {
            self.grid_base = start;
            ui.set_grid_base(start as i32);
        }
        while self.grid_rows.row_count() > want {
            self.grid_rows.remove(self.grid_rows.row_count() - 1);
        }
        for j in 0..want {
            let Some(row) = self.rows.row_data(start + j) else {
                break;
            };
            if j < self.grid_rows.row_count() {
                if self.grid_rows.row_data(j).as_ref() != Some(&row) {
                    self.grid_rows.set_row_data(j, row);
                }
            } else {
                self.grid_rows.push(row);
            }
        }
    }

    // ----- The cover backdrop -----
}
