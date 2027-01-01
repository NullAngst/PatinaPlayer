//! Paths as `canonicalize` gives them on Windows, `\\?\C:\Music`, turned
//! into the ones people write: `C:\Music`. Everything else has them that
//! way, so the library would otherwise have a folder twice.

use std::path::PathBuf;

pub fn plain(p: PathBuf) -> PathBuf {
    let Some(s) = p.to_str() else { return p };
    // A share on the network: \\?\UNC\nas\music.
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}").into();
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_come_out_as_people_write_them() {
        for (p, want) in [
            (r"\\?\C:\Music\Björk", r"C:\Music\Björk"),
            (r"\\?\UNC\nas\music\A", r"\\nas\music\A"),
            (r"C:\Music", r"C:\Music"),
            (r"\\nas\music", r"\\nas\music"),
            // A disk without a letter has no other way to be written.
            (r"\\?\Volume{1234}\x", r"\\?\Volume{1234}\x"),
        ] {
            assert_eq!(plain(p.into()), PathBuf::from(want));
        }
    }

    #[test]
    fn a_folder_that_is_there() {
        let d = tempfile::tempdir().unwrap();
        let real = plain(std::fs::canonicalize(d.path()).unwrap());
        assert!(real.is_dir());
        assert!(!real.to_str().unwrap().starts_with(r"\\?\"));
    }
}
