//! Names Windows won't have for a file: some characters, a dot or a space
//! at the end, and the names that have been devices since DOS.

/// The name for a new file, changed as little as it takes.
pub fn allowed(name: String) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    while s.ends_with(['.', ' ']) {
        s.pop();
    }
    // Reserved with any extension: "con.flac" is the console too.
    let stem = s.split('.').next().unwrap_or_default().trim_end();
    if is_device(stem) {
        let at = stem.len();
        s.insert(at, '_');
    }
    s
}

fn is_device(stem: &str) -> bool {
    let up = stem.to_uppercase();
    if matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let numbered = up.strip_prefix("COM").or_else(|| up.strip_prefix("LPT"));
    numbered.is_some_and(|n| {
        let mut c = n.chars();
        let digit = c
            .next()
            .is_some_and(|c| matches!(c, '0'..='9' | '¹' | '²' | '³'));
        digit && c.next().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_windows_wont_have_are_changed() {
        for (name, want) in [
            ("01 Blew.flac", "01 Blew.flac"),
            ("Björk: Post?", "Björk_ Post_"),
            ("AC/DC", "AC_DC"),
            ("R.E.M.", "R.E.M"),
            ("Con", "Con_"),
            ("con.flac", "con_.flac"),
            ("NUL", "NUL_"),
            ("COM1.mp3", "COM1_.mp3"),
            ("Common People", "Common People"),
            ("COM10", "COM10"),
            ("Aux Armes", "Aux Armes"),
            ("dots...", "dots"),
        ] {
            assert_eq!(allowed(name.into()), want, "{name}");
        }
    }

    #[test]
    fn windows_takes_them() {
        let d = tempfile::tempdir().unwrap();
        for n in ["Con", "What?", "a\"b", "nul.flac", "x ", "COM1"] {
            let p = d.path().join(allowed(n.into()));
            std::fs::write(&p, n).unwrap();
            assert_eq!(std::fs::read_to_string(&p).unwrap(), n);
        }
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 6);
    }
}
