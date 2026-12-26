//! The Record Wall: which covers are big, and which are near the screen.
//! `wall_at` in `wall.slint` places them the same way; the test here
//! checks that every cell of the pattern is filled once.
//!
//! The wall repeats every four rows: two with one cover four times the
//! size of the others in them, then two plain ones. That makes a cover's
//! place a sum rather than a search, so a wall of ten thousand albums
//! opens as fast as one of ten.

use super::*;

/// Fewer columns than this have no big covers.
const LEAST_COLS: usize = 3;

/// How many covers four rows hold.
fn block(cols: usize) -> usize {
    if cols < LEAST_COLS {
        cols * 4
    } else {
        cols * 4 - 3
    }
}

/// The covers in the blocks from the one at row `top` to the one `rows`
/// further down.
fn near(top: usize, rows: usize, cols: usize, n: usize) -> Range<usize> {
    let from = (top / 4) * block(cols);
    let to = ((top + rows) / 4 + 1) * block(cols);
    from.min(n)..to.min(n)
}

impl State {
    pub(super) fn on_wall(&self) -> bool {
        self.b.config.appearance.layout == patina_core::config::Layout::RecordWall
    }

    /// The tiles the wall needs, from what the window says it shows.
    pub(super) fn wall_range(&self, ui: &AppWindow, n: usize) -> Range<usize> {
        near(
            ui.get_wall_top().max(0) as usize,
            ui.get_wall_rows().max(1) as usize,
            ui.get_grid_cols().max(1) as usize,
            n,
        )
    }

    /// The covers of the tiles still waiting for one when an album was
    /// opened over them.
    pub(super) fn finish_wall_art(&mut self) {
        for j in 0..self.grid_rows.row_count() {
            let Some(mut row) = self.grid_rows.row_data(j).filter(|r| r.wait) else {
                continue;
            };
            let req = self.wall_art.get(self.grid_base + j).cloned().flatten();
            if let Some(img) = req.and_then(|r| self.art.get(r, LARGE)) {
                row.art = img;
                row.has_art = true;
                row.wait = false;
                self.grid_rows.set_row_data(j, row);
            }
        }
    }

    /// An album opens in the wall, under its own cover, when it was opened
    /// from there. `was` is the layout and `at` the tile picked before.
    pub(super) fn sync_wall_open(&mut self, ui: &AppWindow, was: i32, at: i32) {
        let album = matches!(
            self.b.level().map(|l| &l.source),
            Some(Source::Album { .. })
        );
        let inside = self.on_wall() && album && was == 1 && at >= 0;
        ui.set_wall_open(inside);
        if inside {
            ui.invoke_wall_show(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `wall-at` in `wall.slint` has it: column, row and size.
    fn at(i: usize, cols: usize) -> (usize, usize, usize) {
        if cols < LEAST_COLS {
            return (i % cols, i / cols, 1);
        }
        let (k, o) = (i / block(cols), i % block(cols));
        let big = [0, cols - 2, (cols - 2) / 2][k % 3];
        let small = 2 * cols - 4;
        if o == 0 {
            (big, k * 4, 2)
        } else if o <= small {
            let (row, col) = ((o - 1) / (cols - 2), (o - 1) % (cols - 2));
            (if col >= big { col + 2 } else { col }, k * 4 + row, 1)
        } else {
            let q = o - small - 1;
            (q % cols, k * 4 + 2 + q / cols, 1)
        }
    }

    #[test]
    fn every_cell_has_one_cover() {
        for cols in 1..12 {
            let mut seen = std::collections::HashSet::new();
            for i in 0..block(cols) * 3 {
                let (c, r, size) = at(i, cols);
                for x in 0..size {
                    for y in 0..size {
                        assert!(c + x < cols, "{i} of {cols} is off the wall");
                        assert!(seen.insert((c + x, r + y)), "{i} of {cols} is on another");
                    }
                }
            }
            assert_eq!(seen.len(), cols * 12, "{cols} columns have a hole");
        }
    }

    #[test]
    fn what_shows_is_in_range() {
        for cols in 1..12 {
            let n = block(cols) * 5;
            for (top, rows) in [(0, 4), (3, 5), (9, 2)] {
                let r = near(top, rows, cols, n);
                for i in 0..n {
                    let (_, row, size) = at(i, cols);
                    if row + size > top && row <= top + rows {
                        assert!(r.contains(&i), "{i} of {cols} shows from row {top}");
                    }
                }
            }
        }
        assert_eq!(near(40, 4, 5, 10), 10..10);
    }
}
