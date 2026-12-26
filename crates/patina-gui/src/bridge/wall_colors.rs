//! The Record Wall's colors: black behind the covers, and an open album in
//! the color of its own. No window here, so it's tested on its own.

use slint::Color;

use super::cover_color::{hsl_to_rgb, luminance, vivid_hsl};
use crate::Palette;

/// Contrast a small text needs on its ground, with some to spare for the
/// quieter lines, which are the same ink thinned.
const LEAST_CONTRAST: f32 = 5.6;

/// The theme's colors, on black where it's a dark one, so the covers are
/// all there is. A light theme keeps its white, and the pastel ones and
/// true black are what they are.
pub(super) fn black(own: &Palette) -> Palette {
    let grey = |v: u8| Color::from_rgb_u8(v, v + 1, v + 2);
    let warm = i32::from(own.bg.red()) - i32::from(own.bg.green()) > 6;
    if luminance(own.bg) > 0.5 || luminance(own.bg) < 0.02 || warm {
        return own.clone();
    }
    Palette {
        bg: grey(0x0c),
        surface: grey(0x16),
        raised: grey(0x22),
        border: grey(0x33),
        text: Color::from_rgb_u8(255, 255, 255),
        muted: Color::from_rgb_u8(0xa5, 0xab, 0xae),
        wave: grey(0x55),
        hover: grey(0x1b),
        sel_idle: grey(0x18),
        chip_hover: grey(0x2a),
        ..own.clone()
    }
}

/// A page in one flat color of `cover`'s, with everything on it in black
/// or white. Without a cover, or one that's all greys, it's a dark grey.
pub(super) fn poster(own: &Palette, cover: Option<&slint::Image>) -> Palette {
    let found = cover.and_then(strongest);
    let (ground, ink) = found.unwrap_or_else(|| (own.raised, own.text));
    let mix = |a: f32| blend(ground, ink, a);
    Palette {
        bg: ground,
        surface: mix(0.08),
        raised: mix(0.16),
        border: mix(0.32),
        text: ink,
        muted: mix(0.78),
        wave: mix(0.5),
        hover: mix(0.09),
        sel_idle: mix(0.07),
        chip_hover: mix(0.2),
        dots: mix(0.08),
        verdigris: ink,
        verdigris_dim: mix(0.4),
        accent_text: ink,
        accent_hover: mix(0.86),
        on_accent: ground,
        playing_bg: mix(0.14),
        copper: ink,
        copper_dim: mix(0.4),
        ..own.clone()
    }
}

/// A cover's strongest color, and black or white, whichever reads on it.
fn strongest(img: &slint::Image) -> Option<(Color, Color)> {
    let buf = img.to_rgba8()?;
    let rgba = image::RgbaImage::from_raw(buf.width(), buf.height(), buf.as_bytes().to_vec())?;
    let small = image::imageops::resize(&rgba, 32, 32, image::imageops::FilterType::Triangle);
    let (h, s, l) = vivid_hsl(small.pixels().map(|p| [p[0], p[1], p[2]]))?;
    let of = |l: f32| {
        let [r, g, b] = hsl_to_rgb(h, s.max(0.4), l);
        Color::from_rgb_u8(r, g, b)
    };
    Some(readable(of, l))
}

/// The color `of` gives at `l`, moved darker or lighter until black or
/// white reads on it.
fn readable(of: impl Fn(f32) -> Color, l: f32) -> (Color, Color) {
    let black = Color::from_rgb_u8(0x0c, 0x0d, 0x0e);
    let white = Color::from_rgb_u8(255, 255, 255);
    let l = l.clamp(0.2, 0.75);
    if contrast(of(l), black) >= LEAST_CONTRAST {
        return (of(l), black);
    }
    let mut l = l;
    while contrast(of(l), white) < LEAST_CONTRAST && l > 0.05 {
        l -= 0.01;
    }
    (of(l), white)
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    let of = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::from_rgb_u8(
        of(a.red(), b.red()),
        of(a.green(), b.green()),
        of(a.blue(), b.blue()),
    )
}

/// The contrast between two colors as WCAG counts it, 1 to 21.
fn contrast(a: Color, b: Color) -> f32 {
    let light = |c: Color| {
        let of = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * of(c.red()) + 0.7152 * of(c.green()) + 0.0722 * of(c.blue())
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_reads_on_any_color() {
        for h in 0..36 {
            for l in 0..=10 {
                let of = |l: f32| {
                    let [r, g, b] = hsl_to_rgb(h as f32 * 10.0, 0.8, l);
                    Color::from_rgb_u8(r, g, b)
                };
                let (ground, ink) = readable(of, l as f32 / 10.0);
                assert!(contrast(ground, ink) >= LEAST_CONTRAST - 0.1);
                // And the quieter text on it.
                assert!(contrast(ground, blend(ground, ink, 0.78)) >= 3.4);
            }
        }
    }

    #[test]
    fn dark_themes_go_black() {
        let own = crate::system_theme::palette(None).0;
        let p = black(&own);
        assert!(luminance(p.bg) < 0.06);
        assert_eq!(p.verdigris, own.verdigris);
        assert_eq!(poster(&p, None).bg, p.raised);
    }
}
