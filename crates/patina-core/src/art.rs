//! Cover art: for local files the picture embedded in the file if there
//! is one, otherwise a cover image in its folder; for server songs, the
//! server's cover; for a radio station, the picture you gave it
//! ([`crate::station_art`]). Scaled copies are cached
//! on disk at the sizes the frontends draw, so a big library doesn't
//! decode a 3000-pixel JPEG every time a row scrolls into view.

use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::{DynamicImage, ImageFormat, RgbaImage};
use lofty::config::ParseOptions;
use lofty::file::{TaggedFile, TaggedFileExt};
use lofty::picture::PictureType;

/// Names checked, in order, when a file has no embedded art.
const FOLDER_NAMES: &[&str] = &[
    "cover",
    "folder",
    "front",
    "album",
    "albumart",
    "albumartsmall",
    "artwork",
    "thumb",
];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];

/// Where a track's art comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Embedded(PathBuf),
    File(PathBuf),
}

impl Origin {
    fn path(&self) -> &Path {
        match self {
            Origin::Embedded(p) | Origin::File(p) => p,
        }
    }
}

/// An image file next to the music: a known cover name first, then any
/// image if the folder has exactly one. Disc folders (CD1) look one level
/// up as well.
pub fn folder_image(dir: &Path) -> Option<PathBuf> {
    let try_dir = |d: &Path| -> Option<PathBuf> {
        let mut images: Vec<PathBuf> = std::fs::read_dir(d)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| IMAGE_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
            })
            .collect();
        images.sort();
        for name in FOLDER_NAMES {
            if let Some(p) = images.iter().find(|p| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
            }) {
                return Some(p.clone());
            }
        }
        (images.len() == 1).then(|| images.remove(0))
    };
    try_dir(dir).or_else(|| {
        let up = crate::library::tags::album_dir(dir);
        (up != dir).then(|| try_dir(up)).flatten()
    })
}

/// A file's tags, with their pictures. Not how long it plays or at what
/// rate: finding that out can mean reading a lot more of the file.
fn read_tags(track: &Path) -> Option<TaggedFile> {
    let opts = ParseOptions::new().read_properties(false);
    crate::tag_file::read(track, opts)
}

fn embedded_bytes(track: &Path) -> Option<Vec<u8>> {
    let f = read_tags(track)?;
    let mut best: Option<&lofty::picture::Picture> = None;
    for tag in f.tags() {
        for p in tag.pictures() {
            // Front cover beats anything else; otherwise take the first.
            if p.pic_type() == PictureType::CoverFront {
                return Some(p.data().to_vec());
            }
            if best.is_none() {
                best = Some(p);
            }
        }
    }
    best.map(|p| p.data().to_vec())
}

/// The cover image as it's stored, embedded or in the folder, undecoded:
/// for handing to something that decodes it itself (the iPod).
pub fn original_bytes(track: &Path) -> Option<Vec<u8>> {
    if crate::remote::is_remote(track) {
        return None;
    }
    match find(track)? {
        Origin::Embedded(p) => embedded_bytes(&p),
        Origin::File(p) => std::fs::read(p).ok(),
    }
}

/// Find art for a track without decoding it.
pub fn find(track: &Path) -> Option<Origin> {
    // A cover chosen by hand wins: it was picked to replace whatever else
    // there is.
    if let Some(p) = track.parent().and_then(crate::cover::chosen) {
        return Some(Origin::File(p));
    }
    // Reading pictures means reading tags; cheap next to decoding audio.
    if let Some(f) = read_tags(track)
        && f.tags().iter().any(|t| !t.pictures().is_empty())
    {
        return Some(Origin::Embedded(track.to_path_buf()));
    }
    folder_image(track.parent()?).map(Origin::File)
}

/// The same, quicker for a track whose own picture is in the cache at this
/// size: its tags aren't read, and they can be megabytes of picture.
fn find_at(track: &Path, size: u32) -> Option<Origin> {
    let own = Origin::Embedded(track.to_path_buf());
    let chosen = track.parent().and_then(crate::cover::chosen);
    if chosen.is_none() && cache_path(&own, size).exists() {
        return Some(own);
    }
    find(track)
}

pub(crate) fn cache_dir() -> PathBuf {
    crate::config::cache_dir().join("art")
}

/// Cache file for an origin at a size. Keyed on the source path and its
/// modification time, so editing the art makes a new entry.
fn cache_path(origin: &Origin, size: u32) -> PathBuf {
    let meta = std::fs::metadata(origin.path()).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let mtime = modified.map(|d| d.as_secs()).unwrap_or(0);
    // Tracks with embedded art share one entry per folder when the folder
    // is one album, but tracks can carry different art, so key on the file.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    origin.path().hash(&mut h);
    matches!(origin, Origin::Embedded(_)).hash(&mut h);
    mtime.hash(&mut h);
    // A cover chosen by hand can be replaced twice within a second; its
    // size and the finer time keep each one its own entry.
    if crate::cover::is_chosen_file(origin.path()) {
        modified.map(|d| d.subsec_nanos()).hash(&mut h);
        meta.map(|m| m.len()).hash(&mut h);
    }
    cache_dir().join(format!("{:016x}-{size}.png", h.finish()))
}

fn decode(origin: &Origin) -> Option<DynamicImage> {
    let bytes = match origin {
        Origin::Embedded(p) => embedded_bytes(p)?,
        Origin::File(p) => std::fs::read(p).ok()?,
    };
    image::load_from_memory(&bytes).ok()
}

/// Scale to fit inside `size`×`size`, square-cropping from the center so a
/// slightly off-square scan doesn't letterbox.
pub fn square(img: DynamicImage, size: u32) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    let img = if w != h {
        img.crop_imm((w - side) / 2, (h - side) / 2, side, side)
    } else {
        img
    };
    img.resize_exact(size, size, image::imageops::FilterType::CatmullRom)
        .to_rgba8()
}

/// Art for a track at `size` pixels square, from the cache when possible.
/// Server songs get their cover from the server.
pub fn load(track: &Path, size: u32) -> Option<RgbaImage> {
    if crate::station_art::is_station(track) {
        return load_origin(&Origin::File(crate::cover::chosen(track)?), size);
    }
    if crate::remote::is_remote(track) {
        if let Some(p) = track.parent().and_then(crate::cover::chosen) {
            return load_origin(&Origin::File(p), size);
        }
        return load_remote(track, size);
    }
    load_origin(&find_at(track, size)?, size)
}

/// Art for a folder: a cover image in it, or for a server folder, the
/// cover of the first song in it.
pub fn load_dir(dir: &Path, size: u32) -> Option<RgbaImage> {
    if let Some(p) = crate::cover::chosen(dir) {
        return load_origin(&Origin::File(p), size);
    }
    if crate::remote::is_remote(dir) {
        return load_remote(dir, size);
    }
    load_origin(&Origin::File(folder_image(dir)?), size)
}

/// A server cover, from the disk cache if it's been fetched before at
/// this size, else from the server.
fn remote_cache_path(path: &Path, size: u32) -> Option<(PathBuf, String, String)> {
    let (server, cover) = crate::remote::registry().cover_id(path)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    server.hash(&mut h);
    cover.hash(&mut h);
    let cached = cache_dir().join(format!("srv-{:016x}-{size}.png", h.finish()));
    Some((cached, server, cover))
}

fn load_remote(path: &Path, size: u32) -> Option<RgbaImage> {
    let (cached, server, cover) = remote_cache_path(path, size)?;
    if let Ok(img) = image::open(&cached) {
        return Some(img.to_rgba8());
    }
    let bytes = crate::remote::registry()
        .client(&server)
        .ok()?
        .cover(&cover, size)
        .ok()?;
    let img = square(image::load_from_memory(&bytes).ok()?, size);
    if let Some(dir) = cached.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut buf = Cursor::new(Vec::new());
    if img.write_to(&mut buf, ImageFormat::Png).is_ok() {
        let _ = std::fs::write(&cached, buf.into_inner());
    }
    Some(img)
}

/// A PNG file of a track's art at `size` pixels, for things outside the
/// app that want a path rather than pixels (the desktop's media controls).
/// Fills the cache entry first if it isn't there yet. Can be slow: it may
/// decode the art, or fetch it from a server.
pub fn cached_file(track: &Path, size: u32) -> Option<PathBuf> {
    let station = crate::station_art::is_station(track);
    let chosen = match station {
        true => Some(crate::cover::chosen(track)?),
        false => crate::remote::is_remote(track)
            .then(|| track.parent().and_then(crate::cover::chosen))
            .flatten(),
    };
    let path = if let Some(c) = chosen {
        cache_path(&Origin::File(c), size)
    } else if crate::remote::is_remote(track) {
        remote_cache_path(track, size)?.0
    } else {
        cache_path(&find_at(track, size)?, size)
    };
    if !path.exists() {
        load(track, size)?;
    }
    path.exists().then_some(path)
}

/// The same for [`load_dir`].
pub fn cached_dir_file(dir: &Path, size: u32) -> Option<PathBuf> {
    let path = match crate::cover::chosen(dir) {
        Some(c) => cache_path(&Origin::File(c), size),
        None if crate::remote::is_remote(dir) => remote_cache_path(dir, size)?.0,
        None => cache_path(&Origin::File(folder_image(dir)?), size),
    };
    if !path.exists() {
        load_dir(dir, size)?;
    }
    path.exists().then_some(path)
}

/// The most a picture from another device may measure each way: several
/// times what's asked for.
const SENT_MAX: u32 = 4096;

/// Decode a picture another device sent. A small file can say it's a huge
/// one, and the memory for that would be taken before the first pixel.
pub fn decode_sent(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut r = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SENT_MAX);
    limits.max_image_height = Some(SENT_MAX);
    r.limits(limits);
    r.decode()
}

/// A file in the cache for a picture that came from another device.
pub(crate) fn keep(bytes: &[u8]) -> Option<PathBuf> {
    let ext = image::guess_format(bytes).ok()?.extensions_str().first()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    let dir = cache_dir();
    let path = dir.join(format!("far-{:016x}.{ext}", h.finish()));
    if !path.exists() {
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path)
}

pub fn load_origin(origin: &Origin, size: u32) -> Option<RgbaImage> {
    let cached = cache_path(origin, size);
    if let Ok(img) = image::open(&cached) {
        return Some(img.to_rgba8());
    }
    let img = square(decode(origin)?, size);
    if let Some(dir) = cached.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut buf = Cursor::new(Vec::new());
    if img.write_to(&mut buf, ImageFormat::Png).is_ok() {
        let _ = std::fs::write(&cached, buf.into_inner());
    }
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_and_disc_dirs() {
        let d = tempfile::tempdir().unwrap();
        let album = d.path().join("Album");
        std::fs::create_dir_all(album.join("CD1")).unwrap();
        let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 100, 50]));
        img.save(album.join("Cover.JPG")).unwrap();
        img.save(album.join("back.png")).unwrap();
        assert_eq!(folder_image(&album).unwrap(), album.join("Cover.JPG"));
        assert_eq!(
            folder_image(&album.join("CD1")).unwrap(),
            album.join("Cover.JPG")
        );
        let s = square(DynamicImage::ImageRgb8(img), 16);
        assert_eq!((s.width(), s.height()), (16, 16));
    }

    #[test]
    fn a_huge_picture_from_afar_is_refused() {
        let png = |w| {
            let mut out = Cursor::new(Vec::new());
            let img = image::GrayImage::new(w, 1);
            img.write_to(&mut out, ImageFormat::Png).unwrap();
            out.into_inner()
        };
        assert_eq!(decode_sent(&png(SENT_MAX)).unwrap().width(), SENT_MAX);
        assert!(decode_sent(&png(SENT_MAX + 1)).is_err());
        assert!(decode_sent(b"not one").is_err());
    }

    #[test]
    fn a_chosen_cover_wins() {
        let d = tempfile::tempdir().unwrap();
        let album = d.path().join("Album");
        std::fs::create_dir_all(&album).unwrap();
        let img = image::RgbImage::from_pixel(40, 40, image::Rgb([9, 9, 9]));
        img.save(album.join("cover.jpg")).unwrap();
        let track = album.join("01.flac");
        assert_eq!(find(&track), Some(Origin::File(album.join("cover.jpg"))));
        img.save(album.join("album_art.png")).unwrap();
        assert_eq!(
            find(&track),
            Some(Origin::File(album.join("album_art.png")))
        );
    }
}
