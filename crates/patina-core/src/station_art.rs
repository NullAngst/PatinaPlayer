//! Pictures for radio stations. A station has no files and no folder, so
//! nothing says what it looks like: you pick an image for it.
//!
//! Everything that shows covers asks for them by a song's path. A
//! station's is `station://` and its address, which is no file: it only
//! says which picture is meant. The picture itself is kept with the
//! app's own covers ([`crate::cover`]), under that path.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

const SCHEME: &str = "station://";

/// The longest side a logo is kept at when it's made square.
const SIDE: u32 = 1200;
/// The room around a logo without a background, as a part of its size.
const MARGIN: f32 = 0.1;
/// Behind such a logo: light ones go on dark, dark ones on light.
const DARK: [u8; 4] = [24, 26, 30, 255];
const LIGHT: [u8; 4] = [250, 250, 250, 255];
/// As good as square: cutting off the rest is what covers do.
const NEARLY: f32 = 0.05;
/// Corners this alike are a background, which goes on past the edge.
const ALIKE: u8 = 24;

/// What the picture of the station at `url` goes by.
pub fn path(url: &str) -> PathBuf {
    PathBuf::from(format!("{SCHEME}{url}"))
}

pub fn is_station(path: &Path) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .starts_with(SCHEME.as_bytes())
}

/// A station has another address now, and its picture goes along. It
/// stays at the old one too if `both`, for another station there.
pub fn moved(old: &str, new: &str, both: bool) {
    crate::cover::station_moved(&path(old), &path(new), both);
}

/// Take away what goes by `station`. False if it had none.
pub fn forget(station: &Path) -> bool {
    is_station(station) && crate::cover::forget_station(station)
}

/// A logo as a square picture that shows whole on any background. Covers
/// are cut to a square, and that would take the ends off a wide logo, and
/// black letters on nothing can't be read in a dark window. None for a
/// picture that's fine as it is.
pub(crate) fn squared(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    let clear = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 250);
    let square = w.abs_diff(h) as f32 <= NEARLY * w.max(h) as f32;
    let back = match (clear, square) {
        (true, _) => behind(&img.to_rgba8()),
        (false, true) => return None,
        // A photo: cut like any cover.
        (false, false) => background(&img.to_rgba8())?,
    };
    let longest = w.max(h).min(SIDE);
    let img = match w.max(h) > SIDE {
        true => img.resize(SIDE, SIDE, image::imageops::FilterType::CatmullRom),
        false => img,
    };
    let room = if clear { MARGIN } else { 0.0 };
    let side = (longest as f32 * (1.0 + 2.0 * room)).round() as u32;
    let mut out = RgbaImage::from_pixel(side, side, Rgba(back));
    let at = |len: u32| i64::from((side - len.min(side)) / 2);
    let (x, y) = (at(img.width()), at(img.height()));
    image::imageops::overlay(&mut out, &img.to_rgba8(), x, y);
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(out)
        .into_rgb8()
        .write_to(&mut png, ImageFormat::Png)
        .ok()?;
    Some(png.into_inner())
}

/// What a logo without a background can be read on.
fn behind(img: &RgbaImage) -> [u8; 4] {
    let (mut light, mut all) = (0.0, 0.0);
    for p in img.pixels() {
        let seen = f64::from(p[3]) / 255.0;
        let l = 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
        light += l / 255.0 * seen;
        all += seen;
    }
    if light > all * 0.5 { DARK } else { LIGHT }
}

/// The color all four corners have, if they have one.
fn background(img: &RgbaImage) -> Option<[u8; 4]> {
    let (r, b) = (img.width() - 1, img.height() - 1);
    let first = img.get_pixel(0, 0).0;
    let all = [(r, 0), (0, b), (r, b)].map(|(x, y)| img.get_pixel(x, y).0);
    let alike = |p: &[u8; 4]| (0..3).all(|c| p[c].abs_diff(first[c]) <= ALIKE);
    all.iter().all(alike).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(img: RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// `middle` in the middle half of a `w` by `h` picture of `back`.
    fn logo(w: u32, h: u32, middle: [u8; 4], back: [u8; 4]) -> Vec<u8> {
        png(RgbaImage::from_fn(w, h, |x, y| {
            let inside = (w / 4..w * 3 / 4).contains(&x) && (h / 4..h * 3 / 4).contains(&y);
            Rgba(if inside { middle } else { back })
        }))
    }

    fn made(bytes: &[u8]) -> RgbaImage {
        let out = squared(bytes).expect("made square");
        image::load_from_memory(&out).unwrap().to_rgba8()
    }

    #[test]
    fn a_wide_logo_keeps_its_ends_and_its_background() {
        let red = [200, 0, 0, 255];
        let out = made(&logo(400, 100, [255, 255, 255, 255], red));
        assert_eq!(out.dimensions(), (400, 400));
        assert_eq!(out.get_pixel(5, 5).0, red, "it goes on to the edge");
        assert_eq!(out.get_pixel(200, 200).0, [255, 255, 255, 255]);
        assert_eq!(out.get_pixel(110, 200).0, [255, 255, 255, 255]);
    }

    #[test]
    fn one_without_a_background_can_be_read() {
        let none = [0, 0, 0, 0];
        let black = made(&logo(300, 300, [0, 0, 0, 255], none));
        assert_eq!(black.get_pixel(1, 1).0, LIGHT);
        assert_eq!(black.dimensions(), (360, 360), "with room around it");
        let white = made(&logo(300, 300, [255, 255, 255, 255], none));
        assert_eq!(white.get_pixel(1, 1).0, DARK);
    }

    #[test]
    fn a_big_one_is_made_smaller() {
        let out = made(&logo(4000, 1000, [0, 0, 0, 255], [9, 99, 9, 255]));
        assert_eq!(out.dimensions(), (SIDE, SIDE));
    }

    #[test]
    fn a_square_picture_and_a_photo_stay_as_they_are() {
        let red = [200, 0, 0, 255];
        assert!(squared(&logo(300, 300, red, red)).is_none());
        let photo = RgbaImage::from_fn(300, 200, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        assert!(squared(&png(photo)).is_none());
    }

    #[test]
    fn a_station_is_told_from_a_file() {
        assert!(is_station(&path("http://example.com/live")));
        assert!(!is_station(Path::new("/music/station.flac")));
        assert!(!is_station(Path::new("server://Home/a.flac")));
    }
}
