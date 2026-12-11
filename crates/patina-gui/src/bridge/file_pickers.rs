//! The system's file dialogs on the desktop. Android's go through
//! `platform`.

use super::*;

/// The desktop's folder picker. Cancelled when there isn't one too (rfd
/// can't tell them apart); the app then asks for a typed path.
#[cfg(not(target_os = "android"))]
pub(super) fn pick_folder_dialog() -> Picked {
    match rfd::FileDialog::new()
        .set_title("Add a music folder")
        .pick_folder()
    {
        Some(p) => Picked::Path(p),
        None => Picked::Cancelled,
    }
}

/// Android picks through the hooks patina-android sets; without them
/// there's nothing to pick with.
#[cfg(target_os = "android")]
pub(super) fn pick_folder_dialog() -> Picked {
    Picked::Unavailable("No folder picker is available here. Use \"Type a path\" instead.".into())
}

#[cfg(not(target_os = "android"))]
pub(super) fn pick_eq_dialog() -> Picked {
    match rfd::FileDialog::new()
        .set_title("Import an AutoEq or Equalizer APO file")
        .add_filter("EQ settings", &["txt"])
        .pick_file()
    {
        Some(p) => Picked::Path(p),
        None => Picked::Cancelled,
    }
}

#[cfg(target_os = "android")]
pub(super) fn pick_eq_dialog() -> Picked {
    Picked::Unavailable("No file picker is available here.".into())
}

#[cfg(not(target_os = "android"))]
pub(super) fn pick_image_dialog() -> Picked {
    match rfd::FileDialog::new()
        .set_title("Pick a cover")
        .add_filter("Images", &["jpg", "jpeg", "png", "webp", "gif", "bmp"])
        .pick_file()
    {
        Some(p) => Picked::Path(p),
        None => Picked::Cancelled,
    }
}

#[cfg(target_os = "android")]
pub(super) fn pick_image_dialog() -> Picked {
    Picked::Unavailable("No picker for images is available here.".into())
}

#[cfg(not(target_os = "android"))]
pub(super) fn pick_playlist_dialog() -> Picked {
    match rfd::FileDialog::new()
        .set_title("Import a playlist")
        .add_filter(
            "Playlists and smart playlists",
            &["m3u", "m3u8", "pls", "toml"],
        )
        .pick_file()
    {
        Some(p) => Picked::Path(p),
        None => Picked::Cancelled,
    }
}

#[cfg(target_os = "android")]
pub(super) fn pick_playlist_dialog() -> Picked {
    Picked::Unavailable("Type the playlist file's path.".into())
}
