//! Whether the library's folders are there: a drive can be unplugged, and
//! the sidebar says so. Looked at on a thread of its own, since a network
//! folder whose server is gone can take minutes to say anything, and the
//! window would stand still for that.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, bounded};

use super::{Browser, SideEntry};

/// How often to look.
const EVERY: Duration = Duration::from_secs(5);

type There = Vec<(PathBuf, bool)>;

#[derive(Default)]
pub(super) struct Roots {
    /// What the last look found.
    there: HashMap<PathBuf, bool>,
    looked: Option<Instant>,
    /// A look that's going. Another only starts once it's done.
    job: Option<Receiver<There>>,
}

impl Roots {
    /// One that wasn't looked at yet is taken for there.
    pub(super) fn present(&self, root: &Path) -> bool {
        self.there.get(root).copied().unwrap_or(true)
    }

    /// Whether it's time to look at `roots`.
    fn due(&self, roots: &[PathBuf]) -> bool {
        let new = roots.iter().any(|r| !self.there.contains_key(r));
        self.job.is_none() && (new || self.looked.is_none_or(|t| t.elapsed() >= EVERY))
    }

    fn look(&mut self, roots: Vec<PathBuf>) {
        self.looked = Some(Instant::now());
        let (tx, rx) = bounded(1);
        std::thread::spawn(move || {
            let there = |r: PathBuf| {
                let is = r.is_dir();
                (r, is)
            };
            let _ = tx.send(roots.into_iter().map(there).collect());
        });
        self.job = Some(rx);
    }

    /// Take in what a look found. Gives the ones that are back.
    fn found(&mut self) -> Vec<PathBuf> {
        let Some(found) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return Vec::new();
        };
        self.job = None;
        let before = std::mem::replace(&mut self.there, found.into_iter().collect());
        let back = self.there.iter().filter(|(_, is)| **is).map(|(r, _)| r);
        back.filter(|r| before.get(*r) == Some(&false))
            .cloned()
            .collect()
    }
}

impl Browser {
    /// Look now and then, and show what changed.
    pub(super) fn poll_roots(&mut self) {
        let back = self.roots.found();
        if !back.is_empty()
            && let Some(s) = &self.service
        {
            // Nobody watched it while it was away.
            log::info!("library: {back:?} is back");
            s.rescan();
        }
        let mut folders = Vec::new();
        let mut flipped = false;
        for e in &mut self.sidebar {
            if let SideEntry::Source {
                path,
                present,
                server: None,
                ..
            } = e
            {
                let now = self.roots.present(path);
                flipped |= now != *present;
                *present = now;
                folders.push(path.clone());
            }
        }
        if flipped {
            self.touch();
        }
        if !folders.is_empty() && self.roots.due(&folders) {
            self.roots.look(folders);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_comes_back_is_noticed_once() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("usb");
        let mut r = Roots::default();
        let look = |r: &mut Roots| {
            r.look(vec![root.clone()]);
            let start = Instant::now();
            loop {
                let back = r.found();
                if r.job.is_none() {
                    return back;
                }
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        assert!(r.present(&root), "not looked at yet");
        assert!(look(&mut r).is_empty());
        assert!(!r.present(&root));
        std::fs::create_dir(&root).unwrap();
        assert_eq!(look(&mut r), std::slice::from_ref(&root));
        assert!(r.present(&root));
        assert!(look(&mut r).is_empty(), "it was there already");
    }
}
