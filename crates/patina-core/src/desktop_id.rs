//! The name the desktop knows this app by: its desktop file's. That's how
//! it finds the icon for the window and for the media controls.

const PLAIN: &str = "patinaplayer";

/// In a Flatpak, the desktop file is named after the Flatpak.
pub fn desktop_id() -> String {
    flatpak().unwrap_or_else(|| PLAIN.into())
}

/// The Flatpak this is running in, if it is.
pub fn flatpak() -> Option<String> {
    std::env::var("FLATPAK_ID")
        .ok()
        // A program that a Flatpak started outside of it has this too.
        .filter(|id| !id.is_empty() && std::path::Path::new("/.flatpak-info").exists())
}
