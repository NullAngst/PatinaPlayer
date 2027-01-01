//! A path as bytes, and back: the one way the library, the favorites, the
//! cache, playlists and remote control write one down.
//!
//! Folders are always parted by "/". The library finds what's in a folder
//! by the range from "dir/" to "dir0", and a server's songs have paths too
//! ("server://Home/Nirvana/Bleach/01 Blew.flac"), so that has to hold on a
//! system that parts them with something else, and between two players that
//! run on different ones.
//!
//! On Unix a path is its bytes already, and nothing here changes any.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The path's bytes, parted by "/".
#[cfg(unix)]
pub fn path_bytes(p: &Path) -> Cow<'_, [u8]> {
    use std::os::unix::ffi::OsStrExt;
    Cow::Borrowed(p.as_os_str().as_bytes())
}

/// The path those bytes stand for.
#[cfg(unix)]
pub fn bytes_path(b: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(b).into()
}

/// One name out of such a path: a folder's, or a file's.
#[cfg(unix)]
pub fn bytes_name(b: &[u8]) -> Cow<'_, OsStr> {
    use std::os::unix::ffi::OsStrExt;
    Cow::Borrowed(OsStr::from_bytes(b))
}

/// The path's bytes, parted by "/".
#[cfg(not(unix))]
pub fn path_bytes(p: &Path) -> Cow<'_, [u8]> {
    match forward(&p.to_string_lossy()) {
        Some(s) => Cow::Owned(s.into_bytes()),
        None => match p.to_str() {
            Some(s) => Cow::Borrowed(s.as_bytes()),
            None => Cow::Owned(p.to_string_lossy().into_owned().into_bytes()),
        },
    }
}

/// The path those bytes stand for, parted the way this system does it. One
/// that isn't on a disk ("server://", "station://") stays as it is, and so
/// does one from a Unix computer ("/mnt/music") that this one controls.
#[cfg(not(unix))]
pub fn bytes_path(b: Vec<u8>) -> PathBuf {
    let s = match String::from_utf8(b) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    backward(&s).unwrap_or(s).into()
}

/// One name out of such a path: a folder's, or a file's.
#[cfg(not(unix))]
pub fn bytes_name(b: &[u8]) -> Cow<'_, OsStr> {
    match String::from_utf8_lossy(b) {
        Cow::Borrowed(s) => Cow::Borrowed(OsStr::new(s)),
        Cow::Owned(s) => Cow::Owned(s.into()),
    }
}

/// A path that was put together here, parted the way [`bytes_path`] does:
/// adding a name to a server's path would otherwise use this system's
/// separator.
pub fn tidy(p: PathBuf) -> PathBuf {
    if cfg!(unix) {
        return p;
    }
    bytes_path(path_bytes(&p).into_owned())
}

/// `s` with "/" for the system's own separator. None if it has none.
#[cfg(not(unix))]
fn forward(s: &str) -> Option<String> {
    use std::path::MAIN_SEPARATOR as SEP;
    (SEP != '/' && s.contains(SEP)).then(|| s.replace(SEP, "/"))
}

/// And the other way round.
#[cfg(not(unix))]
fn backward(s: &str) -> Option<String> {
    use std::path::{MAIN_SEPARATOR as SEP, MAIN_SEPARATOR_STR};
    let made_up = s.find("://").is_some_and(|i| i > 1);
    let unix = s.starts_with('/') && !s.starts_with("//");
    (SEP != '/' && !made_up && !unix && s.contains('/')).then(|| s.replace('/', MAIN_SEPARATOR_STR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_comes_back_the_same() {
        let here: PathBuf = ["music", "Björk", "Post", "01 Army of Me.flac"]
            .iter()
            .collect();
        let b = path_bytes(&here).into_owned();
        assert_eq!(b, "music/Björk/Post/01 Army of Me.flac".as_bytes());
        // To the letter, not just as paths go.
        assert_eq!(bytes_path(b).as_os_str(), here.as_os_str());
    }

    #[test]
    fn a_servers_path_keeps_its_slashes() {
        for s in [
            "server://Home/Nirvana/Bleach/01 Blew.flac",
            "station://http://x.example/live",
        ] {
            let p = bytes_path(s.as_bytes().to_vec());
            assert_eq!(p.to_str(), Some(s));
            assert_eq!(&*path_bytes(&p), s.as_bytes());
        }
        // Also when names are added to it.
        let p = tidy(Path::new("server://Home").join("Nirvana").join("Bleach"));
        assert_eq!(p.to_str(), Some("server://Home/Nirvana/Bleach"));
    }

    /// As it comes from a player on another system.
    #[test]
    fn somebody_elses_path_splits_into_its_folders() {
        for s in ["C:/Music/Nirvana/01 Blew.flac", "/mnt/Nirvana/01 Blew.flac"] {
            let p = bytes_path(s.as_bytes().to_vec());
            assert_eq!(p.file_name().unwrap(), "01 Blew.flac");
            assert_eq!(p.parent().unwrap().file_name().unwrap(), "Nirvana");
            assert_eq!(&*path_bytes(&p), s.as_bytes());
        }
    }
}
