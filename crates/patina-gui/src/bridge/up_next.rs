//! Up next in the Library and Record Wall layouts: the song playing on
//! top, what follows it below, and nothing of what has played. Classic's
//! Queue has all of the queue.

use super::*;

impl State {
    /// The first place in the queue that the Queue view shows.
    pub(super) fn queue_from(&self) -> usize {
        if self.classic() {
            return 0;
        }
        let q = self.b.player.queue();
        q.current().and_then(|id| q.position(id)).unwrap_or(0)
    }

    /// Where a song moved from one place to another goes. Nothing goes
    /// above the one playing in Up next, and that one stays put: moved
    /// down, it would take what it passes out of the list.
    pub(super) fn queue_slot(&self, from: usize, to: usize) -> usize {
        if self.classic() || self.b.player.queue().current().is_none() {
            return to;
        }
        slot(self.queue_from(), from, to)
    }

    /// What has played isn't shown there, so it's let go of too. Remove
    /// would take it out unseen.
    pub(super) fn drop_played_marks(&mut self) {
        if self.classic() || self.b.queue_marks.is_empty() {
            return;
        }
        let from = self.queue_from();
        let shown: std::collections::HashSet<_> = {
            let q = self.b.player.queue();
            q.play_order().iter().skip(from).copied().collect()
        };
        self.b.queue_marks.retain(|id| shown.contains(id));
    }

    /// The line under Up next, about what follows the song playing:
    /// "9 tracks · 43 min".
    pub(super) fn sync_up_next(&self, ui: &AppWindow, n: usize, current: i32, after: Duration) {
        let to_come = usize::try_from(current).map_or(n, |at| n.saturating_sub(at + 1));
        ui.set_queue_from(current.max(0));
        ui.set_up_next_summary(ss(summary(n, to_come, after, self.b.mix_title())));
    }
}

fn slot(playing: usize, from: usize, to: usize) -> usize {
    if from == playing {
        from
    } else {
        to.max(playing + 1)
    }
}

fn summary(all: usize, to_come: usize, after: Duration, mix: Option<String>) -> String {
    if all == 0 {
        return String::new();
    }
    let tracks = match to_come {
        0 => "Nothing after this one".to_string(),
        n => format!("{n} track{} · {}", s_(n as i64), fmt_length(after)),
    };
    match mix {
        Some(mix) => format!("{mix} · {tracks}"),
        None => tracks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_goes_above_the_song_playing() {
        assert_eq!(slot(4, 7, 5), 5);
        assert_eq!(slot(4, 7, 4), 5);
        assert_eq!(slot(4, 7, 0), 5);
        assert_eq!(slot(4, 5, 9), 9);
        assert_eq!(slot(4, 4, 6), 4);
    }

    #[test]
    fn says_whats_to_come() {
        let m = |n: u64| Duration::from_secs(60 * n);
        assert_eq!(summary(0, 0, m(0), None), "");
        assert_eq!(summary(5, 0, m(0), None), "Nothing after this one");
        assert_eq!(summary(5, 1, m(4), None), "1 track · 4 min");
        let mix = Some("Rock mix".to_string());
        assert_eq!(summary(12, 9, m(43), mix), "Rock mix · 9 tracks · 43 min");
    }
}
