//! Reading a file's tags without trusting the file. Lofty panics at some
//! damaged ones (an Opus header with no channels), and FFmpeg hands on
//! whatever bytes are in a tag, which its wrapper takes for UTF-8.

use std::ffi::CStr;
use std::io::{Read, Seek};
use std::path::Path;

use ffmpeg_next as ffmpeg;
use lofty::config::ParseOptions;
use lofty::file::TaggedFile;
use lofty::probe::Probe;

/// A file and its tags. None when lofty can't make anything of it.
pub fn read(path: &Path, opts: ParseOptions) -> Option<TaggedFile> {
    let parsed = Probe::open(path).ok()?.options(opts);
    match parse(parsed) {
        Ok(f) => Some(f),
        Err(e) => {
            log::debug!("tags of {}: {e}", path.display());
            None
        }
    }
}

/// Parse what `probe` has. A panic in there is an error like any other.
pub fn parse<R: Read + Seek>(probe: Probe<R>) -> Result<TaggedFile, String> {
    crate::crash::caught(|| probe.read())
        .ok_or_else(|| "it's damaged".to_string())?
        .map_err(|e| e.to_string())
}

/// The first of `keys` that FFmpeg has a value for, without the space
/// around it. Tags from before UTF-8 are mostly Latin-1.
pub fn from_ffmpeg(d: &ffmpeg::DictionaryRef, keys: &[&str]) -> Option<String> {
    use ffmpeg::ffi;
    let mut at = std::ptr::null();
    loop {
        // SAFETY: the dictionary outlives the borrow, `at` is null or an
        // entry of it, and an entry's key and value are C strings.
        let (key, value) = unsafe {
            at = ffi::av_dict_get(d.as_ptr(), c"".as_ptr(), at, ffi::AV_DICT_IGNORE_SUFFIX);
            if at.is_null() {
                return None;
            }
            (CStr::from_ptr((*at).key), CStr::from_ptr((*at).value))
        };
        if keys
            .iter()
            .any(|k| k.as_bytes().eq_ignore_ascii_case(key.to_bytes()))
        {
            let v = text(value.to_bytes());
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
}

/// Bytes that should be text: UTF-8 when they are, Latin-1 when not.
pub fn text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&b| char::from(b)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_tags_are_latin_1() {
        assert_eq!(text(b"Bj\xf6rk"), "Björk");
        assert_eq!(text("Björk".as_bytes()), "Björk");
    }
}
