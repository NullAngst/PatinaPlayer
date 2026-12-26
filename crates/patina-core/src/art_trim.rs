//! Keeping the cover cache ([`crate::art`]) from growing for ever: past a
//! limit, the pictures nobody has looked at for the longest go. They're
//! only copies, made again when they're needed.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The most the pictures may take: a grid of some ten thousand albums.
/// Phones have less room to spare.
const MOST: u64 = if cfg!(target_os = "android") {
    512 << 20
} else {
    2 << 30
};

/// Trim the cache, off this thread. Once per start is enough.
pub(crate) fn start() {
    let _ = std::thread::Builder::new()
        .name("patina-art-trim".into())
        .spawn(|| trim(&crate::art::cache_dir(), MOST));
}

struct Picture {
    path: PathBuf,
    size: u64,
    /// When it was last looked at, or made, where the disk doesn't say.
    used: SystemTime,
}

/// With more than `most` bytes in `dir`, take out the oldest files until
/// there's a tenth to spare, so it isn't at the limit again right away.
fn trim(dir: &Path, most: u64) {
    let mut all = pictures(dir);
    let mut total: u64 = all.iter().map(|p| p.size).sum();
    if total <= most {
        return;
    }
    all.sort_by_key(|p| p.used);
    let (before, goal) = (total, most / 10 * 9);
    for p in all {
        if total <= goal {
            break;
        }
        if std::fs::remove_file(&p.path).is_ok() {
            total -= p.size;
        }
    }
    log::info!("covers: the cache went from {before} to {total} bytes");
}

/// The files right in `dir`. Not in folders under it, and no symlinks:
/// nothing in there is the app's.
fn pictures(dir: &Path) -> Vec<Picture> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let picture = |e: std::fs::DirEntry| {
        let m = e.metadata().ok().filter(|m| m.is_file())?;
        let made = m.modified().ok()?;
        Some(Picture {
            path: e.path(),
            size: m.len(),
            used: m.accessed().map_or(made, |a| a.max(made)),
        })
    };
    entries.flatten().filter_map(picture).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_ones_not_used_for_the_longest_go() {
        let d = tempfile::tempdir().unwrap();
        let file = |name: &str, age: u64| {
            let p = d.path().join(name);
            std::fs::write(&p, [0; 100]).unwrap();
            let t = SystemTime::now() - Duration::from_secs(age * 3600);
            let times = std::fs::FileTimes::new().set_accessed(t).set_modified(t);
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_times(times).unwrap();
            p
        };
        let (old, older, new) = (file("b.png", 5), file("a.png", 9), file("c.png", 1));
        trim(d.path(), 300);
        assert!(older.exists(), "there's room for all of them");
        trim(d.path(), 250);
        assert!(!older.exists() && old.exists() && new.exists());
    }
}
