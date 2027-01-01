//! Which file a file is: the disk's serial number, and the file's own
//! number on it. It keeps that when it's renamed or moved on the same disk.

use std::path::Path;

use file_id::FileId;
use patina_core::system::FileNumbers;

pub fn of(p: &Path) -> Option<FileNumbers> {
    // High resolution first: ReFS has numbers the older kind can't hold.
    let id = file_id::get_high_res_file_id(p)
        .or_else(|_| file_id::get_low_res_file_id(p))
        .ok()?;
    Some(match id {
        FileId::HighRes {
            volume_serial_number,
            file_id,
        } => FileNumbers {
            disk: volume_serial_number,
            file: format!("{file_id:x}"),
        },
        FileId::LowRes {
            volume_serial_number,
            file_index,
        } => FileNumbers {
            disk: volume_serial_number.into(),
            file: format!("{file_index:x}"),
        },
        FileId::Inode {
            device_id,
            inode_number,
        } => FileNumbers {
            disk: device_id,
            file: format!("{inode_number:x}"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_file_is_still_the_same_one() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.flac"), d.path().join("sub"));
        std::fs::write(&a, "one").unwrap();
        std::fs::create_dir(&b).unwrap();
        let before = of(&a).unwrap();
        let moved = b.join("other name.flac");
        std::fs::rename(&a, &moved).unwrap();
        assert_eq!(of(&moved).unwrap(), before);
        // A new one in its place isn't.
        std::fs::write(&a, "two").unwrap();
        let new = of(&a).unwrap();
        assert_eq!(new.disk, before.disk);
        assert_ne!(new.file, before.file);
        assert_eq!(of(&d.path().join("nothing")), None);
    }
}
