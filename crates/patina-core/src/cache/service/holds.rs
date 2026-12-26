//! Holding downloads back: while the disk is full, and from a server that
//! fails on one song after the other. Trying the rest would only put up a
//! message for each, and ask a server that has had enough for more.

use super::*;

/// How long nothing in the background downloads after the disk was full.
const DISK_HOLD: Duration = Duration::from_secs(10 * 60);
/// Failures in a row before a server is left alone, and for how long.
const TROUBLE_MAX: u32 = 3;
const TROUBLE_HOLD: Duration = Duration::from_secs(5 * 60);

impl Worker {
    /// This side can't take a download. Said once, however many wait.
    pub(super) fn hold_for_disk(&mut self, why: &str) {
        if self.disk_hold.is_none() {
            self.emit(CacheEvent::Error(format!(
                "Downloads wait a while: they can't be written here ({why})"
            )));
        }
        self.disk_hold = Some(Instant::now() + DISK_HOLD);
    }

    /// A download from this server failed.
    pub(super) fn count_trouble(&mut self, server: &str) {
        let t = self.trouble.entry(server.to_string()).or_default();
        t.0 += 1;
        if t.0 >= TROUBLE_MAX {
            t.1 = Some(Instant::now() + TROUBLE_HOLD);
            log::info!("{server} failed {} downloads in a row; the rest wait", t.0);
        }
    }

    /// Whether a server isn't asked for more for now.
    pub(super) fn left_alone(&self, server: &str) -> bool {
        self.trouble.get(server).is_some_and(|t| t.1.is_some())
    }

    /// Let go of the holds that are over. True when there was one.
    pub(super) fn holds_over(&mut self) -> bool {
        let now = Instant::now();
        let mut over = self.disk_hold.take_if(|t| *t <= now).is_some();
        for t in self.trouble.values_mut() {
            over |= t.1.take_if(|t| *t <= now).is_some();
        }
        over
    }
}
