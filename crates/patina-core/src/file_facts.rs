//! What the system knows about a file: which one it is, which disk it's on
//! and when it changed. Unix has all of it at hand; anywhere else, what the
//! standard library doesn't say comes from [`crate::system`].

use std::fs::{File, Metadata};
use std::path::Path;

/// When the file's contents changed, in whole seconds since 1970.
#[cfg(unix)]
pub fn changed_at(m: &Metadata) -> i64 {
    std::os::unix::fs::MetadataExt::mtime(m)
}

/// When the file was put where it is, in whole seconds since 1970. A copy
/// keeps the time its contents have, so that one doesn't tell.
#[cfg(unix)]
pub fn put_at(m: &Metadata) -> i64 {
    std::os::unix::fs::MetadataExt::ctime(m)
}

/// The disk `p` is on.
#[cfg(unix)]
pub fn disk(p: &Path) -> Option<u64> {
    std::fs::metadata(p)
        .ok()
        .map(|m| std::os::unix::fs::MetadataExt::dev(&m))
}

/// Which file this is on its disk, whatever it's called. None where the
/// disk doesn't tell.
#[cfg(unix)]
pub fn number(_p: &Path, m: &Metadata) -> Option<String> {
    Some(std::os::unix::fs::MetadataExt::ino(m).to_string())
}

/// Where a folder really is, the same by whichever link it's reached.
#[cfg(unix)]
pub fn place(dir: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(dir).ok()?;
    Some(format!("{}:{}", m.dev(), m.ino()))
}

/// Read at `pos`, wherever the file was last read.
#[cfg(unix)]
pub fn read_at(f: &File, buf: &mut [u8], pos: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, pos)
}

#[cfg(not(unix))]
pub fn changed_at(m: &Metadata) -> i64 {
    seconds(m.modified())
}

#[cfg(not(unix))]
pub fn put_at(m: &Metadata) -> i64 {
    seconds(m.created())
}

#[cfg(not(unix))]
pub fn disk(p: &Path) -> Option<u64> {
    crate::system::get().file_numbers?(p).map(|n| n.disk)
}

#[cfg(not(unix))]
pub fn number(p: &Path, _m: &Metadata) -> Option<String> {
    crate::system::get().file_numbers?(p).map(|n| n.file)
}

#[cfg(not(unix))]
pub fn place(dir: &Path) -> Option<String> {
    let real = std::fs::canonicalize(dir).ok()?;
    Some(real.to_string_lossy().into_owned())
}

/// Moves where the file is read from, so only for a file that's read by
/// one reader, and only through this.
#[cfg(not(unix))]
pub fn read_at(mut f: &File, buf: &mut [u8], pos: u64) -> std::io::Result<usize> {
    use std::io::{Read, Seek, SeekFrom};
    f.seek(SeekFrom::Start(pos))?;
    f.read(buf)
}

#[cfg(not(unix))]
fn seconds(t: std::io::Result<std::time::SystemTime>) -> i64 {
    use std::time::UNIX_EPOCH;
    let Ok(t) = t else { return 0 };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}
