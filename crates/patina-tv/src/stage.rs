//! The picture behind the words: the cover with a shadow under it, on
//! itself, blurred and darkened. Made once per cover, since a TV box is
//! too slow to put that together for every frame.

use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, Luma, RgbImage};
use patina_core::art;
use slint::{Rgb8Pixel, SharedPixelBuffer};

pub type Stage = SharedPixelBuffer<Rgb8Pixel>;

/// The screen and 8 more on each side, to drift.
const WIDE: u32 = 1936;
const HIGH: u32 = 1096;
/// Where the cover goes, and how big. `ui/tv.slint` has the words to the
/// right of it.
const COVER: u32 = 700;
const LEFT: u32 = 148;
const TOP: u32 = 188;
const ROUND: f32 = 28.0;
/// The shadow is made at a quarter of the size: it has no detail to lose.
const SMALL: u32 = 4;
/// How dark the backdrop gets, at the top and at the bottom.
const VEIL: (f32, f32) = (0.6, 0.8);
const DARK: [f32; 3] = [10.0, 18.0, 16.0];

/// The waiting screen's own picture.
pub fn waiting() -> Stage {
    let i = image::load_from_memory(include_bytes!("../ui/idle.jpg"));
    buffer(&i.expect("it's built in").to_rgb8())
}

/// For `cover`, a picture file, or for a song without one.
pub fn with_cover(cover: Option<&[u8]>) -> Stage {
    let own = || image::load_from_memory(include_bytes!("../ui/no-cover.jpg"));
    let picture = cover
        .and_then(|c| art::decode_sent(c).ok())
        .or_else(|| own().ok())
        .expect("one is built in");
    // Cut to a square from the middle, as the app shows it. Before anything
    // else: made as wide as the screen first, a sliver would be miles high.
    let picture = DynamicImage::from(art::square(picture, COVER));
    buffer(&compose(&picture))
}

fn buffer(i: &RgbImage) -> Stage {
    SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height())
}

fn compose(picture: &DynamicImage) -> RgbImage {
    let mut out = backdrop(picture);
    let shadow = shadow();
    let cover = picture.to_rgb8();
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (cx, cy) = (x.wrapping_sub(LEFT), y.wrapping_sub(TOP));
        let on = if cx < COVER && cy < COVER {
            inside(cx, cy)
        } else {
            0.0
        };
        if on < 1.0 {
            let s = f32::from(shadow.get_pixel(x, y).0[0]) / 255.0;
            px.0 = px.0.map(|c| (f32::from(c) * (1.0 - 0.6 * s)) as u8);
        }
        if on > 0.0 {
            let c = cover.get_pixel(cx, cy);
            for (to, from) in px.0.iter_mut().zip(c.0) {
                *to = (f32::from(*to) * (1.0 - on) + f32::from(from) * on).round() as u8;
            }
        }
    }
    out
}

/// The picture all over the screen, blurred: a few pixels of it, drawn
/// large.
fn backdrop(picture: &DynamicImage) -> RgbImage {
    let few = picture
        .resize_to_fill(48, 27, FilterType::Triangle)
        .to_rgb8();
    let few = imageops::blur(&few, 2.5);
    let mid = imageops::resize(&few, WIDE / 8, HIGH / 8, FilterType::CatmullRom);
    let mut out = imageops::resize(&mid, WIDE, HIGH, FilterType::Triangle);
    let mut noise = 0x2545_f491_u32;
    for (_, y, px) in out.enumerate_pixels_mut() {
        let veil = VEIL.0 + (VEIL.1 - VEIL.0) * y as f32 / HIGH as f32;
        // A little noise, or a big TV shows the steps of a slow gradient.
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let jitter = (noise & 0xff) as f32 / 255.0;
        for (c, dark) in px.0.iter_mut().zip(DARK) {
            *c = (f32::from(*c) * (1.0 - veil) + dark * veil + jitter) as u8;
        }
    }
    out
}

/// How much of the pixel is inside the cover's rounded corners.
fn inside(x: u32, y: u32) -> f32 {
    let far = |v: u32| {
        let v = v as f32 + 0.5;
        (ROUND - v).max(v - (COVER as f32 - ROUND)).max(0.0)
    };
    (ROUND + 0.5 - far(x).hypot(far(y))).clamp(0.0, 1.0)
}

fn shadow() -> GrayImage {
    let (l, t, size) = (LEFT / SMALL, TOP / SMALL + 4, COVER / SMALL);
    let hard = GrayImage::from_fn(WIDE / SMALL, HIGH / SMALL, |x, y| {
        let on = (l..l + size).contains(&x) && (t..t + size).contains(&y);
        Luma([if on { 255 } else { 0 }])
    });
    imageops::resize(
        &imageops::blur(&hard, 9.0),
        WIDE,
        HIGH,
        FilterType::Triangle,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn a_cover_or_none_fills_the_stage() {
        let red = RgbImage::from_pixel(300, 200, Rgb([200, 20, 20]));
        let mut file = std::io::Cursor::new(Vec::new());
        red.write_to(&mut file, image::ImageFormat::Png).unwrap();
        let s = with_cover(Some(file.get_ref()));
        assert_eq!((s.width(), s.height()), (WIDE, HIGH));
        let at = |x: u32, y: u32| s.as_slice()[(y * WIDE + x) as usize];
        // The cover as it is, and darker around it.
        let on = at(LEFT + COVER / 2, TOP + COVER / 2);
        assert!(on.r > 190 && on.g < 30, "{on:?}");
        let off = at(1700, 400);
        assert!(off.r > off.g && off.r < 120, "{off:?}");
        // Whatever comes, there's a picture.
        let mut file = std::io::Cursor::new(Vec::new());
        let sliver = RgbImage::from_pixel(1, 4000, Rgb([200, 20, 20]));
        sliver.write_to(&mut file, image::ImageFormat::Png).unwrap();
        assert_eq!(with_cover(Some(file.get_ref())).height(), HIGH);
        assert_eq!(with_cover(None).width(), WIDE);
        assert_eq!(with_cover(Some(b"not a picture")).width(), WIDE);
    }

    #[test]
    fn corners_are_round() {
        assert_eq!(inside(0, 0), 0.0);
        assert_eq!(inside(COVER - 1, COVER - 1), 0.0);
        assert_eq!(inside(COVER / 2, 0), 1.0);
        assert_eq!(inside(40, 40), 1.0);
    }
}
