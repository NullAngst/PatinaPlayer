//! The Minimal Mini Player's colors: the whole window in one hue, the
//! cover's, from its ground up to its buttons, with a second hue for the
//! play button. Each is set by how light it looks rather than by its
//! numbers, so yellow and blue covers read the same. No window here, so
//! it's tested on its own.

use slint::Color;

use super::cover_color::{hsl_to_rgb, light, rgb_to_hsl};
use crate::Palette;

/// The most color grounds and text take, and the buttons: how far apart
/// the red, green and blue of it are at most. Greens and teals are
/// glaring without it where a violet as light is pale.
const DARK_GROUNDS: f32 = 0.27;
const PALE_GROUNDS: f32 = 0.17;
const BUTTONS: f32 = 0.38;

/// How far round the color wheel the play button is from the rest.
const SECOND_HUE: f32 = 65.0;

/// The hue of the warnings, which are copper in the themes too.
const WARM: f32 = 28.0;

/// Where the hue comes from.
#[derive(Clone, Copy)]
pub(super) enum Seed {
    /// A color of the cover's, or the theme's own where that's what the
    /// theme is about.
    Strong(Color),
    /// The theme's accent, for a cover that has no color to speak of: only
    /// a hint of it.
    Faint(Color),
}

/// The window's colors, and the play button's with what reads on it.
pub(super) struct Flat {
    pub palette: Palette,
    pub play: Color,
    pub on_play: Color,
}

/// `own` in the one hue of `seed`. A light theme gets a light window. True
/// black keeps its ground, since that's what it's for.
pub(super) fn flat(own: &Palette, seed: Seed) -> Flat {
    let (color, strong) = match seed {
        Seed::Strong(c) => (c, 1.0),
        Seed::Faint(c) => (c, 0.3),
    };
    let (hue, _, _) = rgb_to_hsl(color.red(), color.green(), color.blue());
    let pale = light(own.bg) > 0.5;
    let second = (hue + SECOND_HUE).rem_euclid(360.0);
    // A yellow dark enough for a light window is a brown: the other way
    // round the wheel then.
    let second = if pale && (35.0..85.0).contains(&second) {
        (hue - SECOND_HUE).rem_euclid(360.0)
    } else {
        second
    };
    let most = if pale { PALE_GROUNDS } else { DARK_GROUNDS };
    let of = |sat: f32, tone: f32| toned(hue, sat * strong, tone, most);
    let button = |hue: f32, sat: f32, tone: f32| toned(hue, sat * strong, tone, BUTTONS);
    let warm = |tone: f32| toned(WARM, 0.8, tone, BUTTONS);
    if pale {
        return Flat {
            play: button(second, 0.5, 40.0),
            on_play: of(0.6, 98.0),
            palette: Palette {
                bg: of(0.75, 91.0),
                surface: of(0.6, 85.0),
                raised: of(0.6, 95.0),
                border: of(0.4, 78.0),
                text: of(0.6, 13.0),
                muted: of(0.35, 35.0),
                verdigris: button(hue, 0.6, 40.0),
                verdigris_dim: button(hue, 0.55, 76.0),
                accent_text: button(hue, 0.65, 36.0),
                accent_hover: button(hue, 0.6, 46.0),
                on_accent: of(0.6, 98.0),
                accent_edge: Color::from_argb_u8(0, 0, 0, 0),
                playing_bg: button(hue, 0.6, 40.0).with_alpha(0.12),
                copper: warm(37.0),
                copper_dim: warm(78.0),
                wave: of(0.4, 70.0),
                hover: of(0.6, 86.0),
                sel_idle: of(0.6, 87.0),
                chip_hover: of(0.55, 80.0),
                dots: of(0.6, 87.0),
                ..own.clone()
            },
        };
    }
    let black = light(own.bg) < 0.001;
    let ground = |tone: f32, on_black: f32| of(0.6, if black { on_black } else { tone });
    Flat {
        play: button(second, 0.7, 80.0),
        on_play: button(second, 0.6, 18.0),
        palette: Palette {
            bg: if black { own.bg } else { ground(27.0, 0.0) },
            surface: ground(16.0, 9.0),
            raised: ground(23.0, 17.0),
            border: ground(38.0, 24.0),
            text: of(0.6, 92.0),
            muted: of(0.35, 77.0),
            verdigris: button(hue, 0.75, 80.0),
            verdigris_dim: ground(42.0, 34.0),
            accent_text: button(hue, 0.75, 80.0),
            accent_hover: button(hue, 0.75, 86.0),
            on_accent: of(0.6, 18.0),
            accent_edge: Color::from_argb_u8(0, 0, 0, 0),
            playing_bg: button(hue, 0.75, 80.0).with_alpha(0.14),
            copper: warm(80.0),
            copper_dim: warm(38.0),
            wave: ground(48.0, 34.0),
            hover: ground(32.0, 10.0),
            sel_idle: ground(31.0, 8.0),
            chip_hover: ground(33.0, 26.0),
            dots: ground(30.0, 8.0),
            ..own.clone()
        },
    }
}

/// The color of this hue that looks `tone` light, 0 for black to 100 for
/// white, as CIELAB's L* counts it. `most` is the most color it takes.
fn toned(hue: f32, sat: f32, tone: f32, most: f32) -> Color {
    let want = if tone > 8.0 {
        ((tone + 16.0) / 116.0).powi(3)
    } else {
        tone / 903.3
    };
    let at = |l: f32| {
        let room = 1.0 - (2.0 * l - 1.0).abs();
        let [r, g, b] = hsl_to_rgb(hue, sat.min(most / room.max(0.01)), l);
        Color::from_rgb_u8(r, g, b)
    };
    let (mut low, mut high) = (0.0, 1.0);
    // Down to less than a step of one color channel.
    for _ in 0..10 {
        let mid = (low + high) / 2.0;
        if light(at(mid)) < want {
            low = mid;
        } else {
            high = mid;
        }
    }
    at((low + high) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::super::cover_color::contrast;
    use super::*;

    fn themes() -> Vec<Palette> {
        let dark = crate::system_theme::palette(None).0;
        let ground = |v: u8| Palette {
            bg: Color::from_rgb_u8(v, v, v),
            ..dark.clone()
        };
        vec![dark.clone(), ground(0), ground(255)]
    }

    #[test]
    fn everything_reads_on_every_hue() {
        for own in themes() {
            for h in 0..36 {
                let [r, g, b] = hsl_to_rgb(h as f32 * 10.0, 0.8, 0.5);
                let c = Color::from_rgb_u8(r, g, b);
                for seed in [Seed::Strong(c), Seed::Faint(c)] {
                    let f = flat(&own, seed);
                    let p = &f.palette;
                    let on = |a: Color, b: Color, least: f32| {
                        let is = contrast(a, b);
                        assert!(is >= least, "hue {h}0: {is} under {least}, {a:?} on {b:?}");
                    };
                    for ground in [p.bg, p.surface, p.raised] {
                        on(p.text, ground, 7.0);
                        on(p.muted, ground, 4.5);
                        on(p.accent_text, ground, 4.5);
                        on(p.copper, ground, 4.5);
                    }
                    on(p.on_accent, p.verdigris, 5.0);
                    on(f.on_play, f.play, 5.0);
                }
            }
        }
    }

    #[test]
    fn a_tone_is_as_light_as_it_says() {
        for h in [0.0, 60.0, 120.0, 240.0, 300.0] {
            // The middle of the scale, by definition: 18.4 % of the light.
            assert!((light(toned(h, 0.5, 50.0, BUTTONS)) - 0.184).abs() < 0.01);
        }
        assert_eq!(toned(200.0, 0.6, 0.0, BUTTONS), Color::from_rgb_u8(0, 0, 0));
    }

    #[test]
    fn true_black_stays_black() {
        let own = &themes()[1];
        let c = Color::from_rgb_u8(40, 90, 200);
        assert_eq!(flat(own, Seed::Strong(c)).palette.bg, own.bg);
    }
}
