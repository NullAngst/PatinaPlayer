//! A menu entry and an icon for the AppImage, put in place from Settings,
//! Desktop.
//!
//! Besides starting the app from the menu, it's what gives the window its
//! own icon on Wayland: there the desktop finds the icon by the desktop
//! file named after the window, and an AppImage that was only downloaded
//! and started has none.
//!
//! It points at the AppImage last started, so a newer one takes over by
//! being run. One put there by hand, or by an AppImage manager, is left as
//! it is.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::atomic_write;

const ENTRY: &str = include_str!("../../../assets/patinaplayer.desktop");
const ICON: &[u8] = include_bytes!("../../../assets/patinaplayer.svg");
/// The line that says an entry is this app's own, to replace and remove.
const OURS: &str = "X-PatinaPlayer-Added=true";

/// The AppImage this is running from, if it is.
pub fn appimage() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mounted = PathBuf::from(std::env::var_os("APPDIR")?);
    // Both are passed on to whatever an AppImage starts. A terminal from
    // one shouldn't make this look like part of it.
    let me = std::env::current_exe().ok()?;
    (file.is_file() && me.starts_with(mounted)).then_some(file)
}

/// Put the entry in place, or bring it up to date. Nothing without an
/// AppImage to point it at.
pub fn add() -> io::Result<()> {
    match (appimage(), dirs::data_dir()) {
        (Some(app), Some(share)) => add_to(&share, &app),
        _ => Ok(()),
    }
}

pub fn remove() -> io::Result<()> {
    dirs::data_dir().map_or(Ok(()), |share| remove_from(&share))
}

fn paths(share: &Path) -> (PathBuf, PathBuf) {
    (
        share.join("applications/patinaplayer.desktop"),
        share.join("icons/hicolor/scalable/apps/patinaplayer.svg"),
    )
}

fn add_to(share: &Path, app: &Path) -> io::Result<()> {
    let (entry, icon) = paths(share);
    let there = read(&entry)?;
    if there.as_deref().is_some_and(|t| !is_ours(t)) {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            format!("{} is there already, and not from here", entry.display()),
        ));
    }
    if std::fs::read(&icon).ok().as_deref() != Some(ICON) {
        put(&icon, ICON)?;
    }
    let text = entry_for(app);
    if there.as_deref() != Some(&text) {
        put(&entry, text.as_bytes())?;
    }
    Ok(())
}

fn remove_from(share: &Path) -> io::Result<()> {
    let (entry, icon) = paths(share);
    if read(&entry)?.is_some_and(|t| is_ours(&t)) {
        std::fs::remove_file(&entry)?;
        match std::fs::remove_file(&icon) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn read(p: &Path) -> io::Result<Option<String>> {
    match std::fs::read(p) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn put(p: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    atomic_write::write(p, bytes)
}

fn is_ours(entry: &str) -> bool {
    entry.lines().any(|l| l.trim() == OURS)
}

/// The app's desktop file, started from `app`.
fn entry_for(app: &Path) -> String {
    let run = format!("Exec={} %F", quoted(&app.to_string_lossy()));
    let mut out: Vec<&str> = ENTRY
        .lines()
        .map(|l| if l.starts_with("Exec=") { &run } else { l })
        .collect();
    out.push(OURS);
    out.join("\n") + "\n"
}

/// A path as one argument of an `Exec` line: in quotes, with what's
/// special inside them escaped. A backslash is escaped twice, since the
/// line is unescaped once as text and again as an argument. `%` starts a
/// field, so a real one is doubled.
fn quoted(path: &str) -> String {
    let mut s = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                s.push_str("\\\\");
                s.push(c);
            }
            '\\' => s.push_str("\\\\\\\\"),
            '%' => s.push_str("%%"),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exec(text: &str) -> &str {
        text.lines().find(|l| l.starts_with("Exec=")).unwrap()
    }

    #[test]
    fn it_points_at_the_appimage_and_goes_away_again() {
        let d = tempfile::tempdir().unwrap();
        let (entry, icon) = paths(d.path());
        add_to(d.path(), Path::new("/home/me/My Apps/Patina.AppImage")).unwrap();
        let text = std::fs::read_to_string(&entry).unwrap();
        assert_eq!(exec(&text), "Exec=\"/home/me/My Apps/Patina.AppImage\" %F");
        assert!(text.contains("\nIcon=patinaplayer\n"));
        assert!(icon.exists());

        // A newer one, started: it takes over.
        add_to(d.path(), Path::new("/home/me/New.AppImage")).unwrap();
        let text = std::fs::read_to_string(&entry).unwrap();
        assert_eq!(exec(&text), "Exec=\"/home/me/New.AppImage\" %F");
        assert_eq!(text.matches("Exec=").count(), 1);

        remove_from(d.path()).unwrap();
        assert!(!entry.exists() && !icon.exists());
        remove_from(d.path()).unwrap();
    }

    #[test]
    fn one_from_somewhere_else_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let (entry, _) = paths(d.path());
        put(&entry, ENTRY.as_bytes()).unwrap();
        assert!(add_to(d.path(), Path::new("/a.AppImage")).is_err());
        remove_from(d.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), ENTRY);
    }

    #[test]
    fn odd_paths_stay_one_argument() {
        assert_eq!(quoted("/a b/50%.x"), "\"/a b/50%%.x\"");
        assert_eq!(quoted("/a\"$`"), "\"/a\\\\\"\\\\$\\\\`\"");
        assert_eq!(quoted("/a\\b"), "\"/a\\\\\\\\b\"");
    }
}
