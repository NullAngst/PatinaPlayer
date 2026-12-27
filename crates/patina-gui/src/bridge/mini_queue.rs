//! The Mini Player's lists, and Up next: the queue on either side of the
//! song playing.

use std::cell::Cell;

use slint::{ModelNotify, ModelTracker};

use super::*;

/// A part of the queue's rows as a list of its own, nearest to the song
/// playing first. It reads them from the queue's model, so a queue of
/// 85,000 isn't copied for each song.
pub(super) struct QueuePart {
    queue: Rc<VecModel<QueueRow>>,
    /// What played before, rather than what's next.
    back: bool,
    /// The song playing, by its place. None: nothing is.
    at: Cell<Option<usize>>,
    len: Cell<usize>,
    notify: ModelNotify,
}

impl QueuePart {
    pub fn new(queue: Rc<VecModel<QueueRow>>, back: bool) -> Rc<Self> {
        Rc::new(Self {
            queue,
            back,
            at: Cell::new(None),
            len: Cell::new(0),
            notify: ModelNotify::default(),
        })
    }

    /// The place in the queue of row `i`.
    fn place(&self, i: usize) -> Option<usize> {
        let at = self.at.get();
        if i >= self.len.get() {
            None
        } else if self.back {
            at?.checked_sub(1 + i)
        } else {
            Some(at.map_or(0, |a| a + 1) + i)
        }
    }

    /// The queue's rows were set anew, with the song playing at `at`.
    fn reset(&self, at: Option<usize>) {
        let n = self.queue.row_count();
        self.at.set(at);
        self.len.set(match (at, self.back) {
            (Some(a), true) if a < n => a,
            (_, true) => 0,
            (Some(a), false) => n.saturating_sub(a + 1),
            (None, false) => n,
        });
        self.notify.reset();
    }

    /// The same, when the queue is as long as it was and the rows that
    /// changed were told of: only what's no longer in the list goes, so a
    /// row that's being dragged or picked is left alone.
    fn move_on(&self, at: Option<usize>) {
        let first = |at: Option<usize>| at.map_or(0, |a| a + 1);
        let (was, now) = (first(self.at.get()), first(at));
        let n = self.queue.row_count();
        if self.back || was + self.len.get() != n || !(was..=n).contains(&now) {
            return self.reset(at);
        }
        self.at.set(at);
        self.len.set(n - now);
        if now > was {
            self.notify.row_removed(0, now - was);
        }
    }

    /// The row at `place` in the queue changed.
    pub(super) fn changed(&self, place: usize) {
        let row = match (self.at.get(), self.back) {
            (Some(a), true) => a.checked_sub(place + 1),
            (Some(a), false) => place.checked_sub(a + 1),
            (None, true) => None,
            (None, false) => Some(place),
        };
        if let Some(i) = row.filter(|i| *i < self.len.get()) {
            self.notify.row_changed(i);
        }
    }

    /// Rows in view, as places in the queue.
    fn in_view(&self, first: i32, count: i32, margin: i32) -> Option<Range<usize>> {
        let r = window(first, count, margin, self.len.get());
        if r.is_empty() {
            return None;
        }
        let (a, b) = (self.place(r.start)?, self.place(r.end - 1)?);
        Some(a.min(b)..a.max(b) + 1)
    }
}

impl Model for QueuePart {
    type Data = QueueRow;

    fn row_count(&self) -> usize {
        self.len.get()
    }

    fn row_data(&self, row: usize) -> Option<QueueRow> {
        self.queue.row_data(self.place(row)?)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

impl State {
    /// The queue's rows were set anew, or with `kept`, one by one where
    /// they changed.
    pub(super) fn sync_queue_parts(&self, ui: &AppWindow, current: i32, kept: bool) {
        let at = usize::try_from(current).ok();
        // Up next has the song playing on top.
        let above = at.and_then(|a| a.checked_sub(1));
        if kept {
            self.queue_up_next.move_on(above);
        } else {
            self.queue_up_next.reset(above);
        }
        self.queue_before.reset(at);
        self.queue_after.reset(at);
        let after: Duration = {
            let q = self.b.player.queue();
            let next = q.play_order().iter().skip(at.map_or(0, |a| a + 1));
            next.filter_map(|id| q.get(*id)?.info.duration).sum()
        };
        let n = self.queue_after.row_count();
        ui.set_queue_after_summary(ss(format!(
            "{n} track{} · {}",
            s_(n as i64),
            fmt_length(after)
        )));
        self.sync_up_next(ui, self.queue.row_count(), current, after);
    }

    /// Change one of the queue's rows, wherever it's shown.
    pub(super) fn set_queue_row(&self, i: usize, row: QueueRow) {
        self.queue.set_row_data(i, row);
        self.queue_before.changed(i);
        self.queue_after.changed(i);
        self.queue_up_next.changed(i);
    }

    /// The part of the queue in view in Up next.
    pub(super) fn up_next_range(&self, ui: &AppWindow) -> Option<Range<usize>> {
        self.queue_up_next
            .in_view(ui.get_qlist_first(), ui.get_qlist_count(), 10)
    }

    /// The part of the queue in view in the Mini Player.
    pub(super) fn mini_range(&self, ui: &AppWindow) -> Option<Range<usize>> {
        let list = match ui.get_mini_tab() {
            0 => &self.queue_before,
            _ => &self.queue_after,
        };
        let count = ui.get_mini_count();
        (count > 0)
            .then(|| list.in_view(ui.get_mini_first(), count, 10))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(n: usize, at: Option<usize>, back: bool) -> Rc<QueuePart> {
        let row = |i: usize| QueueRow {
            title: ss(i.to_string()),
            ..Default::default()
        };
        let queue = Rc::new(VecModel::from((0..n).map(row).collect::<Vec<_>>()));
        let p = QueuePart::new(queue, back);
        p.reset(at);
        p
    }

    fn titles(p: &QueuePart) -> Vec<String> {
        p.iter().map(|r| r.title.to_string()).collect()
    }

    #[test]
    fn nearest_first_on_either_side() {
        assert_eq!(titles(&part(6, Some(2), false)), ["3", "4", "5"]);
        assert_eq!(titles(&part(6, Some(2), true)), ["1", "0"]);
        // The first and the last song, and nothing playing.
        assert!(titles(&part(3, Some(0), true)).is_empty());
        assert!(titles(&part(3, Some(2), false)).is_empty());
        assert_eq!(titles(&part(2, None, false)), ["0", "1"]);
        assert!(titles(&part(2, None, true)).is_empty());
        assert!(titles(&part(0, None, false)).is_empty());
        // A place the queue doesn't have any more.
        assert!(titles(&part(2, Some(9), false)).is_empty());
    }

    #[test]
    fn moving_on_takes_what_played_off_the_top() {
        // As Up next has it: the song playing is the first one.
        let p = part(5, None, false);
        assert_eq!(titles(&p), ["0", "1", "2", "3", "4"]);
        p.move_on(Some(0));
        assert_eq!(titles(&p), ["1", "2", "3", "4"]);
        p.move_on(Some(2));
        assert_eq!(titles(&p), ["3", "4"]);
        // Back to the one before.
        p.move_on(Some(1));
        assert_eq!(titles(&p), ["2", "3", "4"]);
    }

    #[test]
    fn covers_for_whats_in_view() {
        let next = part(100, Some(10), false);
        assert_eq!(next.in_view(20, 5, 2), Some(29..38));
        let back = part(100, Some(50), true);
        assert_eq!(back.in_view(0, 5, 0), Some(45..50));
        assert_eq!(part(1, Some(0), true).in_view(0, 5, 2), None);
    }
}
