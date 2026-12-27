//! Folders inside the library's that stay out of it: "Podcasts",
//! "*demo*", or one folder by its whole path. A folder that's left out
//! takes everything in it along.
//!
//! A line is one of three things. A name matches a folder called that,
//! wherever it is. Names with a / between match folders inside each other
//! ("Classical/Rehearsals"). Starting with / or ~/, it's that one folder.
//! In any of them * stands for any letters and ? for one, and capitals
//! don't matter.

use std::path::{Path, PathBuf};

/// What to leave out, ready to match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftOut(Vec<Line>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    /// It's from the top: the whole path has to match, not just its end.
    whole: bool,
    names: Vec<String>,
}

impl LeftOut {
    pub fn new(lines: &[String]) -> Self {
        Self(lines.iter().filter_map(|l| Line::new(l)).collect())
    }

    /// Whether this folder is one of them.
    pub fn folder(&self, dir: &Path) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let names: Vec<String> = names(dir);
        self.0.iter().any(|l| l.matches(&names))
    }

    /// Whether `path`, in the library folder `root`, is in one of them, or
    /// is one. The library folder itself never is: it was added on purpose.
    pub fn covers(&self, root: &Path, path: &Path) -> bool {
        !self.0.is_empty()
            && path
                .ancestors()
                .take_while(|p| *p != root)
                .any(|p| self.folder(p))
    }
}

impl Line {
    fn new(line: &str) -> Option<Self> {
        let line = line.trim();
        let full = crate::config::expand_tilde(line);
        let names = names(&full);
        (!names.is_empty()).then(|| Self {
            whole: full.has_root(),
            names,
        })
    }

    fn matches(&self, path: &[String]) -> bool {
        let Some(skip) = path.len().checked_sub(self.names.len()) else {
            return false;
        };
        (skip == 0 || !self.whole)
            && self
                .names
                .iter()
                .zip(&path[skip..])
                .all(|(pattern, name)| fits(pattern, name))
    }
}

/// The folders of a path, from the top, in small letters.
fn names(p: &Path) -> Vec<String> {
    use std::path::Component;
    p.components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Whether `name` fits `pattern`, with * for any letters and ? for one.
fn fits(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut i, mut j) = (0, 0);
    // The last * and where in the name it has got to: when the rest stops
    // fitting, it takes one letter more.
    let mut star: Option<(usize, usize)> = None;
    while j < n.len() {
        match p.get(i) {
            Some('*') => {
                star = Some((i, j));
                i += 1;
            }
            Some(c) if *c == '?' || *c == n[j] => {
                i += 1;
                j += 1;
            }
            _ => match star {
                Some((at, taken)) => {
                    star = Some((at, taken + 1));
                    i = at + 1;
                    j = taken + 1;
                }
                None => return false,
            },
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// The lines typed in Settings, with ; between them. A comma can be part
/// of a folder's name, and so can a ;, which is written twice then.
pub fn parse(text: &str) -> Vec<String> {
    // No name has this one in it.
    const ITS_OWN: &str = "\0";
    let mut lines: Vec<String> = Vec::new();
    for l in text.replace(";;", ITS_OWN).split(';') {
        let l = l.replace(ITS_OWN, ";");
        let l = l.trim().trim_end_matches('/');
        if !l.is_empty() && !lines.iter().any(|x| x == l) {
            lines.push(l.to_string());
        }
    }
    lines
}

/// The lines as Settings shows them, for [`parse`] to read back.
pub fn shown(lines: &[String]) -> String {
    let lines: Vec<String> = lines.iter().map(|l| l.replace(';', ";;")).collect();
    lines.join("; ")
}

/// The line for one folder, by its whole path. A * or ? in its name would
/// stand for other letters too, which still fits the folder itself.
pub fn line_for(dir: &Path) -> String {
    crate::config::contract_tilde(&PathBuf::from(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(lines: &str) -> LeftOut {
        LeftOut::new(&parse(lines))
    }

    #[test]
    fn a_name_with_a_semicolon_stays_whole() {
        let lines = ["~/Music/Stop; Go", "a;", "Podcasts"].map(String::from);
        assert_eq!(parse(&shown(&lines)), lines);
    }

    #[test]
    fn a_name_matches_that_folder_anywhere() {
        let l = out("podcasts; *demo*");
        assert!(l.folder(Path::new("/m/Podcasts")));
        assert!(l.folder(Path::new("/m/Björk/Early Demos")));
        assert!(!l.folder(Path::new("/m/Podcasts (old)")));
        assert!(!l.folder(Path::new("/m/Björk")));
    }

    #[test]
    fn names_with_a_slash_match_folders_inside_each_other() {
        let l = out("Classical/Rehearsal ?");
        assert!(l.folder(Path::new("/m/Classical/rehearsal 2")));
        assert!(!l.folder(Path::new("/m/Jazz/Rehearsal 2")));
        assert!(!l.folder(Path::new("/m/Classical/Rehearsal 12")));
    }

    #[test]
    fn a_whole_path_is_one_folder() {
        let l = out("/m/Old");
        assert!(l.folder(Path::new("/m/Old")));
        assert!(!l.folder(Path::new("/x/m/Old")));
        assert!(!l.folder(Path::new("/m/New/Old")));
        assert_eq!(line_for(Path::new("/m/Old")), "/m/Old");
    }

    #[test]
    fn whats_inside_goes_too_but_never_a_library_folder() {
        let l = out("Podcasts");
        let (root, file) = (Path::new("/m"), Path::new("/m/Podcasts/a/1.mp3"));
        assert!(l.covers(root, file));
        assert!(!l.covers(Path::new("/m/Podcasts"), file));
        assert!(!out("").covers(root, file));
    }

    #[test]
    fn a_star_fits_any_letters() {
        for (pattern, name, fit) in [
            ("*", "", true),
            ("a*b*c", "a-x-b-bc", true),
            ("a*b", "ab-", false),
            ("**x", "x", true),
            ("?", "", false),
        ] {
            assert_eq!(fits(pattern, name), fit, "{pattern} on {name}");
        }
    }
}
