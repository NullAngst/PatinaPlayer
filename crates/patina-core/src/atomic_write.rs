//! Replacing a file in one step: written beside it, flushed to disk, then
//! renamed over it. A crash or a power cut leaves the old file or the new
//! one, never half of either. The config, presets, playlists, covers and
//! the secrets file all go through here.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Who can read the file once it's written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// What the file had before, or the usual (umask) for a new one.
    Keep,
    /// Only you (0600), from the moment the file exists. Without Unix's
    /// modes it's up to the folder: the app's own are yours alone anyway.
    Private,
}

/// Write `data` to `path`, replacing it whole.
pub fn write(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_with(path, Access::Keep, |f| f.write_all(data.as_ref()))
}

/// Like [`write`], readable only by you.
pub fn write_private(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_with(path, Access::Private, |f| f.write_all(data.as_ref()))
}

/// Write `path` through `fill`, for contents written a piece at a time.
/// Nothing at `path` changes unless `fill` and the flush both succeed.
pub fn write_with(
    path: &Path,
    access: Access,
    fill: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&dir)?;
    let tmp = temp_name(&dir, path);
    let result = (|| {
        let mut opts = OpenOptions::new();
        // create_new: never write through a file someone else put there.
        opts.write(true).create_new(true);
        #[cfg(unix)]
        if access == Access::Private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        }
        let mut out = BufWriter::new(opts.open(&tmp)?);
        fill(&mut out)?;
        let file = out.into_inner().map_err(|e| e.into_error())?;
        #[cfg(unix)]
        if access == Access::Keep
            && let Ok(old) = std::fs::metadata(path)
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = old.permissions().mode() & 0o7777;
            file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        let _ = access;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return result;
    }
    // The rename itself lives in the folder: flush that too. Some
    // filesystems can't, which costs nothing but the guarantee.
    if let Ok(d) = File::open(&dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// The end of `name`, short enough that what goes around it still fits in
/// the 255 bytes a file name can have. The end, for its extension.
fn shortened(name: &str) -> &str {
    let from = name.len().saturating_sub(200);
    &name[name.ceil_char_boundary(from)..]
}

/// Whether this is a song that was being written here when the app was
/// killed: one of [`temp_name`]'s names, and older than any write takes.
pub fn left_behind(p: &Path) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ours = || {
        let name = p.file_name()?.to_str()?.strip_prefix('.')?;
        let (rest, n) = name.strip_suffix(".tmp")?.rsplit_once('.')?;
        let (song, pid) = rest.rsplit_once('.')?;
        Some(number(n) && number(pid) && crate::track::is_audio_file(Path::new(song)))
    };
    ours().unwrap_or(false)
        && std::fs::symlink_metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok()?.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 3600))
}

/// A hidden name beside `path`, unique to this process and call, so two
/// writers (the desktop and terminal apps, two threads) never share one.
fn temp_name(dir: &Path, path: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    dir.join(format!(
        ".{}.{}.{}.tmp",
        shortened(&name),
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn a_long_name_still_fits() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(format!("{}.flac", "あ".repeat(83)));
        write(&p, "one").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "one");
    }

    #[test]
    fn only_our_own_old_ones_are_left_behind() {
        let d = tempfile::tempdir().unwrap();
        let ours = temp_name(d.path(), &d.path().join("a.b.flac"));
        let made = |p: &Path, days: u64| {
            let f = File::create(p).unwrap();
            let then = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 3600);
            f.set_modified(then).unwrap();
        };
        made(&ours, 0);
        assert!(!left_behind(&ours), "it may still be written");
        made(&ours, 2);
        assert!(left_behind(&ours));
        for other in [
            "a.flac",
            ".a.flac.tmp",
            ".a.flac.12.x.tmp",
            ".a.txt.12.3.tmp",
        ] {
            let p = d.path().join(other);
            made(&p, 2);
            assert!(!left_behind(&p), "{other}");
        }
    }

    #[test]
    fn replaces_whole_and_leaves_nothing_behind() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/config.toml");
        write(&p, "one").unwrap();
        write(&p, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "two");
        assert!(leftovers(p.parent().unwrap()).is_empty());
    }

    #[test]
    fn a_failed_fill_keeps_the_old_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("presets.toml");
        write(&p, "old").unwrap();
        let r = write_with(&p, Access::Keep, |f| {
            f.write_all(b"half")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "old");
        assert!(leftovers(d.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn private_is_0600_and_keep_keeps_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let s = d.path().join("secrets.toml");
        write_private(&s, "x").unwrap();
        let mode = std::fs::metadata(&s).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let c = d.path().join("config.toml");
        write(&c, "a").unwrap();
        std::fs::set_permissions(&c, std::fs::Permissions::from_mode(0o640)).unwrap();
        write(&c, "b").unwrap();
        let mode = std::fs::metadata(&c).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }
}
