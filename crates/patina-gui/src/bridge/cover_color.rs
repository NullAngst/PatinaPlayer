//! Color from a cover, for the backdrop and the cover accent: blurring
//! it, how much veil the theme's text needs over it, and its most vivid
//! color. No window here, so it's all tested on its own.

/// A cover blurred for the backdrop: shrunk to a small square and blurred
/// there, cheap at any size. Drawn stretched over the window, which
/// softens it further.
pub(super) fn blurred(img: &slint::Image) -> Option<slint::Image> {
    let buf = img.to_rgba8()?;
    let rgba = image::RgbaImage::from_raw(buf.width(), buf.height(), buf.as_bytes().to_vec())?;
    let small = image::imageops::resize(&rgba, 48, 48, image::imageops::FilterType::Triangle);
    let soft = image::imageops::blur(&small, 4.0);
    Some(slint::Image::from_rgba8(slint::SharedPixelBuffer::<
        slint::Rgba8Pixel,
    >::clone_from_slice(
        soft.as_raw(),
        soft.width(),
        soft.height(),
    )))
}

/// How light a color is, 0 to 1 (relative luminance, roughly).
pub(super) fn luminance(c: slint::Color) -> f32 {
    (0.2126 * f32::from(c.red()) + 0.7152 * f32::from(c.green()) + 0.0722 * f32::from(c.blue()))
        / 255.0
}

/// How light a color is as WCAG counts it: 0 to 1, by the light it gives
/// off rather than by its numbers.
pub(super) fn light(c: slint::Color) -> f32 {
    let of = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * of(c.red()) + 0.7152 * of(c.green()) + 0.0722 * of(c.blue())
}

/// The contrast between two colors as WCAG counts it, 1 to 21.
pub(super) fn contrast(a: slint::Color, b: slint::Color) -> f32 {
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// How much of the theme's ground has to lie over the blurred cover for
/// the theme's text to stay readable on it: 0 when the cover is already
/// dark enough (or light enough, on a light theme), up to nearly all of it
/// for a white cover under light text. Judged on the cover's brightest
/// tenth (darkest, on a light theme), since that's where text gets lost,
/// as blended on screen: the cover at `strength` over the ground. Measured
/// against the theme's muted text, the faintest that has to stay readable
/// (placeholders, second lines).
pub(super) fn wash_veil(
    blur: &slint::Image,
    strength: f32,
    bg: slint::Color,
    text: slint::Color,
) -> f32 {
    let Some(buf) = blur.to_rgba8() else {
        return 0.0;
    };
    let mut lumas: Vec<f32> = buf
        .as_slice()
        .iter()
        .map(|p| luminance(slint::Color::from_rgb_u8(p.r, p.g, p.b)))
        .collect();
    if lumas.is_empty() {
        return 0.0;
    }
    lumas.sort_by(f32::total_cmp);
    let (lb, lt) = (luminance(bg), luminance(text));
    let dark = lt > lb;
    let at = if dark {
        lumas.len() * 9 / 10
    } else {
        lumas.len() / 10
    };
    let art = lumas[at.min(lumas.len() - 1)];
    let shown = strength * art + (1.0 - strength) * lb;
    let v = if dark {
        // Light text: keep what's behind it at most this bright.
        let most = (lt - 0.32).clamp(0.12, 0.35);
        if shown > most {
            (shown - most) / (shown - lb).max(0.01)
        } else {
            0.0
        }
    } else {
        // Dark text: at least this bright.
        let least = (lt + 0.35).clamp(0.65, 0.88);
        if shown < least {
            (least - shown) / (lb - shown).max(0.01)
        } else {
            0.0
        }
    };
    v.clamp(0.0, 0.92)
}

/// A strong color from a cover, for the transport and Now Playing, and
/// what reads on top of it. The most common vivid hue wins, then it's
/// lightened or darkened to stand out from the theme's ground. None for a
/// cover with no strong color (black and white, washed out), which keeps
/// the theme's own.
pub(super) fn accent_of(img: &slint::Image, dark: bool) -> Option<(slint::Color, slint::Color)> {
    let buf = img.to_rgba8()?;
    let rgba = image::RgbaImage::from_raw(buf.width(), buf.height(), buf.as_bytes().to_vec())?;
    let small = image::imageops::resize(&rgba, 32, 32, image::imageops::FilterType::Triangle);
    let (h, s, l) = vivid_hsl(small.pixels().map(|p| [p[0], p[1], p[2]]))?;
    let s = s.max(0.45);
    let l = if dark {
        l.clamp(0.55, 0.7)
    } else {
        l.clamp(0.32, 0.45)
    };
    let [r, g, b] = hsl_to_rgb(h, s, l);
    let c = slint::Color::from_rgb_u8(r, g, b);
    let on = if luminance(c) > 0.55 {
        slint::Color::from_rgb_u8(0x10, 0x12, 0x12)
    } else {
        slint::Color::from_rgb_u8(0xff, 0xff, 0xff)
    };
    Some((c, on))
}

/// A color of the cover's own hue, for the look that's in one color all
/// over. Where nothing on it is vivid, the deep color of a dark cover does,
/// or the wash of a pale one. None for one that's all greys.
pub(super) fn hue_of(img: &slint::Image) -> Option<slint::Color> {
    let buf = img.to_rgba8()?;
    let rgba = image::RgbaImage::from_raw(buf.width(), buf.height(), buf.as_bytes().to_vec())?;
    let small = image::imageops::resize(&rgba, 32, 32, image::imageops::FilterType::Triangle);
    let pixels = || small.pixels().map(|p| [p[0], p[1], p[2]]);
    let (h, s, _) = vivid_hsl(pixels()).or_else(|| deep_hsl(pixels()))?;
    let [r, g, b] = hsl_to_rgb(h, s, 0.5);
    Some(slint::Color::from_rgb_u8(r, g, b))
}

/// The hue most of a picture's vivid pixels share, and their average
/// saturation and lightness. Each pixel counts by how vivid it is, and
/// under a twentieth of the picture vivid is no strong color to take.
pub(super) fn vivid_hsl(pixels: impl Iterator<Item = [u8; 3]>) -> Option<(f32, f32, f32)> {
    common_hsl(pixels, 0.05, |s, l| {
        (s >= 0.3 && (0.15..=0.88).contains(&l)).then(|| s * (1.0 - (l - 0.5).abs() * 1.4))
    })
}

/// The same with nearly black and nearly white pixels in it, each by how
/// far it is from grey.
fn deep_hsl(pixels: impl Iterator<Item = [u8; 3]>) -> Option<(f32, f32, f32)> {
    common_hsl(pixels, 0.02, |s, l| {
        (s >= 0.25 && l >= 0.04).then(|| s * (1.0 - (2.0 * l - 1.0).abs()))
    })
}

/// The hue that weighs the most in a picture, in twelve buckets, with its
/// average lightness. `weigh` says how much a pixel counts by its saturation
/// and lightness, and `least` how much of the picture it takes.
fn common_hsl(
    pixels: impl Iterator<Item = [u8; 3]>,
    least: f32,
    weigh: impl Fn(f32, f32) -> Option<f32>,
) -> Option<(f32, f32, f32)> {
    let mut weight = [0f32; 12];
    let mut sums = [[0f32; 3]; 12];
    let mut total = 0usize;
    for [r, g, b] in pixels {
        total += 1;
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let Some(w) = weigh(s, l) else { continue };
        let k = ((h / 30.0) as usize).min(11);
        weight[k] += w;
        // Hue as a point on a circle, so red near 0 and 360 averages right.
        let rad = h.to_radians();
        sums[k][0] += rad.cos() * w;
        sums[k][1] += rad.sin() * w;
        sums[k][2] += l * w;
    }
    let (k, &w) = weight
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    if total == 0 || w <= 0.0 || w < total as f32 * least {
        return None;
    }
    let h = sums[k][1].atan2(sums[k][0]).to_degrees().rem_euclid(360.0);
    Some((h, 0.65, sums[k][2] / w))
}

pub(super) fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, s, l)
}

pub(super) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let f = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [f(r), f(g), f(b)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trips() {
        for c in [
            [200u8, 40, 30],
            [20, 160, 90],
            [60, 90, 220],
            [128, 128, 128],
        ] {
            let (h, s, l) = rgb_to_hsl(c[0], c[1], c[2]);
            let back = hsl_to_rgb(h, s, l);
            for k in 0..3 {
                assert!(
                    (i16::from(back[k]) - i16::from(c[k])).abs() <= 1,
                    "{c:?} {back:?}"
                );
            }
        }
    }

    #[test]
    fn the_vivid_hue_wins_over_grey() {
        // Mostly grey, with a red patch: red is the accent.
        let mut px = vec![[120u8, 120, 120]; 900];
        px.extend(vec![[210u8, 30, 40]; 124]);
        let (h, _, _) = vivid_hsl(px.into_iter()).unwrap();
        assert!(!(15.0..=345.0).contains(&h), "{h}");
        // All grey: none.
        assert_eq!(vivid_hsl(vec![[90u8, 90, 90]; 100].into_iter()), None);
    }

    #[test]
    fn a_dark_cover_has_a_hue_too() {
        // Midnight blue, too dark to be vivid.
        assert!(accent_of(&flat([6, 14, 34]), true).is_none());
        let c = hue_of(&flat([6, 14, 34])).unwrap();
        assert!(c.blue() > c.green() && c.green() > c.red());
        // Greys, black and white have none.
        for v in [0, 90, 255] {
            assert_eq!(hue_of(&flat([v, v, v])), None);
        }
    }

    fn flat(c: [u8; 3]) -> slint::Image {
        let px: Vec<u8> = (0..16).flat_map(|_| [c[0], c[1], c[2], 255]).collect();
        slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&px, 4, 4))
    }

    fn rgb(c: [u8; 3]) -> slint::Color {
        slint::Color::from_rgb_u8(c[0], c[1], c[2])
    }

    /// The backdrop as it lands on screen, veil included.
    fn shown(cover: [u8; 3], strength: f32, bg: [u8; 3], veil: f32) -> f32 {
        let (a, b) = (luminance(rgb(cover)), luminance(rgb(bg)));
        let img = strength * a + (1.0 - strength) * b;
        veil * b + (1.0 - veil) * img
    }

    #[test]
    fn a_white_cover_is_veiled_under_light_text() {
        // Runout's ground and muted text.
        let (bg, text) = ([0x0e, 0x19, 0x17], [0x8f, 0xa3, 0x9d]);
        let v = wash_veil(&flat([250, 250, 250]), 0.8, rgb(bg), rgb(text));
        assert!(v > 0.5, "{v}");
        assert!(shown([250, 250, 250], 0.8, bg, v) <= 0.31);
        // A dark cover needs nothing.
        assert_eq!(wash_veil(&flat([20, 30, 40]), 0.8, rgb(bg), rgb(text)), 0.0);
    }

    #[test]
    fn a_black_cover_is_veiled_under_dark_text() {
        // Light's ground and muted text.
        let (bg, text) = ([0xff, 0xff, 0xff], [0x68, 0x6d, 0x76]);
        let v = wash_veil(&flat([5, 5, 5]), 0.6, rgb(bg), rgb(text));
        assert!(v > 0.3, "{v}");
        assert!(shown([5, 5, 5], 0.6, bg, v) >= 0.77);
        assert_eq!(
            wash_veil(&flat([240, 235, 230]), 0.6, rgb(bg), rgb(text)),
            0.0
        );
    }
}
