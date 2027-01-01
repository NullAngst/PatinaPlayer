//! What Windows hides: its own folders on every disk ($RECYCLE.BIN, System
//! Volume Information), and whatever somebody has marked as hidden.

use std::os::windows::fs::MetadataExt;
use std::path::Path;

const HIDDEN: u32 = 0x2;

pub fn is_hidden(p: &Path) -> bool {
    // The top of a disk is marked too.
    if p.parent().is_none() {
        return false;
    }
    // Not through a link: it's the link that's hidden, or isn't. What's
    // only marked as the system's is left: that's how a folder gets an icon
    // of its own.
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & HIDDEN != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_marked_is_hidden() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Music");
        std::fs::create_dir(&p).unwrap();
        assert!(!is_hidden(&p));
        let marked = std::process::Command::new("attrib")
            .arg("+h")
            .arg(&p)
            .status()
            .unwrap();
        assert!(marked.success());
        assert!(is_hidden(&p));
        assert!(!is_hidden(Path::new("C:\\")));
        assert!(!is_hidden(&d.path().join("gone")));
    }
}
