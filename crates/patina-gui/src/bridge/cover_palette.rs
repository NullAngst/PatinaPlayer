//! The window's colors made from the cover playing: the theme's own, with
//! its greys turned to the cover's hue and its accent the cover's. The
//! Library and Record Wall layouts wear it. Each color keeps how light it
//! is, so what was readable on what still is. No window here, so it's
//! tested on its own.

use slint::Color;

use super::cover_color::{hsl_to_rgb, luminance, rgb_to_hsl};
use crate::Palette;

/// `own` in the colors of a cover, whose accent is `accent` with `on` read
/// on top of it. `greys` turns the greys too: the pastel themes and true
/// black keep theirs.
pub(super) fn from_cover(own: &Palette, accent: Color, on: Color, greys: bool) -> Palette {
    let (hue, _, _) = rgb_to_hsl(accent.red(), accent.green(), accent.blue());
    let turn = |c: Color| if greys { turned(c, hue) } else { c };
    let dark = luminance(own.bg) < 0.5;
    let alpha = |a: f32| accent.with_alpha(a);
    Palette {
        bg: turn(own.bg),
        surface: turn(own.surface),
        raised: turn(own.raised),
        border: turn(own.border),
        text: own.text,
        muted: turn(own.muted),
        wave: turn(own.wave),
        hover: turn(own.hover),
        sel_idle: turn(own.sel_idle),
        chip_hover: turn(own.chip_hover),
        dots: turn(own.dots),
        verdigris: accent,
        verdigris_dim: alpha(if dark { 0.45 } else { 0.35 }),
        accent_text: accent,
        accent_hover: accent.brighter(0.12),
        accent_edge: if own.accent_edge.alpha() == 0 {
            own.accent_edge
        } else {
            accent.darker(0.3)
        },
        on_accent: on,
        playing_bg: alpha(if dark { 0.13 } else { 0.1 }),
        ..own.clone()
    }
}

/// A grey in another hue: as light as it was, a little colored.
fn turned(c: Color, hue: f32) -> Color {
    let (_, s, l) = rgb_to_hsl(c.red(), c.green(), c.blue());
    // Dark grounds can take more color than light ones, where it reads as
    // a stain, and the lighter greys are for text.
    let most = if l < 0.3 { 0.32 } else { 0.12 };
    let least = if l < 0.3 { 0.24 } else { 0.0 };
    let [r, g, b] = hsl_to_rgb(hue, s.clamp(least, most), l);
    Color::from_argb_u8(c.alpha(), r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Color, b: Color) -> bool {
        (luminance(a) - luminance(b)).abs() < 0.06
    }

    #[test]
    fn greys_turn_and_stay_as_light() {
        let own = crate::system_theme::palette(None).0;
        let accent = Color::from_rgb_u8(0xe0, 0x60, 0x40);
        let on = Color::from_rgb_u8(0, 0, 0);
        let p = from_cover(&own, accent, on, true);
        assert!(close(p.bg, own.bg) && close(p.raised, own.raised) && close(p.muted, own.muted));
        assert!(p.bg.red() > p.bg.blue(), "the ground is warm now");
        assert_eq!(
            (p.verdigris, p.accent_text, p.on_accent),
            (accent, accent, on)
        );
        // What isn't the accent's or a grey stays: warnings are the theme's.
        assert_eq!(
            (p.copper, p.text, p.scrim),
            (own.copper, own.text, own.scrim)
        );
        // See-through colors stay so.
        assert_eq!(p.hover.alpha(), own.hover.alpha());
    }

    #[test]
    fn a_theme_can_keep_its_greys() {
        let own = crate::system_theme::palette(None).0;
        let accent = Color::from_rgb_u8(0x40, 0x60, 0xe0);
        let p = from_cover(&own, accent, Color::from_rgb_u8(255, 255, 255), false);
        assert_eq!((p.bg, p.muted, p.border), (own.bg, own.muted, own.border));
        assert_eq!(p.verdigris, accent);
    }
}
