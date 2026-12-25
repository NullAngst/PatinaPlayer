//! A picture for an artist or a folder that has none of its own: the cover
//! of one of the albums there, the one you've played the most. Better to
//! look for something by than a grid of empty tiles.

use std::path::{Path, PathBuf};

use image::RgbaImage;

use crate::library::{AlbumRow, ArtistMode, Library};

/// Albums looked at before giving up. Their covers come out of the files,
/// so a folder of a thousand albums without one shouldn't mean opening all
/// of them.
const TRIES: usize = 5;

/// The songs whose cover can stand in for the artist, best first.
fn of_artist(lib: &Library, name: &str) -> Vec<PathBuf> {
    // One who's only on compilations has none as an album artist.
    let mut albums: Vec<AlbumRow> = [ArtistMode::AlbumArtist, ArtistMode::TrackArtist]
        .into_iter()
        .filter_map(|mode| lib.artist_albums(name, mode).ok())
        .find(|albums| !albums.is_empty())
        .unwrap_or_default();
    albums.sort_by_key(|a| std::cmp::Reverse((a.play_count, a.track_count)));
    albums
        .into_iter()
        .filter_map(|a| a.cover_track)
        .take(TRIES)
        .collect()
}

fn of_folder(lib: &Library, dir: &Path) -> Vec<PathBuf> {
    lib.album_covers_under(dir, TRIES).unwrap_or_default()
}

/// A cover for the artist called `name`.
pub fn artist(lib: &Library, name: &str, size: u32) -> Option<RgbaImage> {
    of_artist(lib, name)
        .iter()
        .find_map(|t| crate::art::load(t, size))
}

/// The same, as a file.
pub fn artist_file(lib: &Library, name: &str, size: u32) -> Option<PathBuf> {
    of_artist(lib, name)
        .iter()
        .find_map(|t| crate::art::cached_file(t, size))
}

/// A cover for the folder `dir`, from the music at or under it.
pub fn folder(lib: &Library, dir: &Path, size: u32) -> Option<RgbaImage> {
    of_folder(lib, dir)
        .iter()
        .find_map(|t| crate::art::load(t, size))
}

/// The same, as a file.
pub fn folder_file(lib: &Library, dir: &Path, size: u32) -> Option<PathBuf> {
    of_folder(lib, dir)
        .iter()
        .find_map(|t| crate::art::cached_file(t, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file of a tenth of a second.
    fn silence() -> Vec<u8> {
        let (rate, len) = (44_100u32, 8820u32);
        let mut out = b"RIFF".to_vec();
        out.extend((36 + len).to_le_bytes());
        out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend(b"\x02\0\x10\0data");
        out.extend(len.to_le_bytes());
        out.resize(out.len() + len as usize, 0);
        out
    }

    /// Two albums of one untagged song each, with a cover next to it.
    fn library() -> (tempfile::TempDir, PathBuf, Library) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        for (n, album) in ["Rock/Album A", "Rock/Album B"].iter().enumerate() {
            let album = root.join(album);
            std::fs::create_dir_all(&album).unwrap();
            std::fs::write(album.join("song.wav"), silence()).unwrap();
            let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200 * n as u8, 0, 0]));
            img.save(album.join("cover.png")).unwrap();
        }
        let mut lib = Library::open_in_memory().unwrap();
        lib.index_folders(std::slice::from_ref(&root)).unwrap();
        (dir, root, lib)
    }

    #[test]
    fn the_most_played_album_stands_in_for_a_folder_and_an_artist() {
        let (_dir, root, lib) = library();
        let (a, b) = (
            root.join("Rock/Album A/song.wav"),
            root.join("Rock/Album B/song.wav"),
        );
        assert_eq!(of_folder(&lib, &root.join("Rock")), [a.clone(), b.clone()]);
        lib.record_play(&b).unwrap();
        assert_eq!(of_folder(&lib, &root.join("Rock")), [b.clone(), a.clone()]);
        assert_eq!(of_folder(&lib, &root.join("Rock/Album A")).len(), 1);
        assert!(of_folder(&lib, &root.join("Jazz")).is_empty());
        assert_eq!(of_artist(&lib, "Unknown artist"), [b, a]);
    }
}
