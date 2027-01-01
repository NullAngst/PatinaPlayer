//! What the tray icon looks like: the app's icon, with a play or pause mark
//! in the corner. How a tray takes it is up to the system.

use patina_core::PlayState;

/// The app icon at tray sizes.
pub struct TrayPictures {
    base: Vec<image::RgbaImage>,
}

const SIZES: [u32; 3] = [22, 32, 64];

impl Default for TrayPictures {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayPictures {
    pub fn new() -> Self {
        let load = |bytes: &[u8]| {
            image::load_from_memory(bytes)
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| image::RgbaImage::new(1, 1))
        };
        let big = load(include_bytes!("../../../assets/patinaplayer.png"));
        // The simple drawing for tray sizes: the full one's buttons and
        // stripes turn to mush at 22 px.
        let small = load(include_bytes!("../../../assets/patinaplayer-small.png"));
        Self {
            base: SIZES
                .iter()
                .map(|&s| {
                    let src = if s <= 32 { &small } else { &big };
                    image::imageops::resize(src, s, s, image::imageops::FilterType::Lanczos3)
                })
                .collect(),
        }
    }

    /// Every size of it, smallest first.
    pub fn for_state(&self, state: PlayState) -> Vec<image::RgbaImage> {
        self.base
            .iter()
            .map(|b| {
                let mut img = b.clone();
                mark(&mut img, state);
                img
            })
            .collect()
    }
}

/// A small badge in the bottom-right corner: a triangle while playing,
/// two bars while paused, nothing when stopped.
fn mark(img: &mut image::RgbaImage, state: PlayState) {
    if state == PlayState::Stopped {
        return;
    }
    let s = img.width() as f64;
    let r = s * 0.24;
    let (cx, cy) = (s - r - 0.5, s - r - 0.5);
    // The icon's orange, on its dark brown, for "something's happening".
    let disc = image::Rgba([0xE0, 0x7A, 0x2E, 0xFF]);
    let ink = image::Rgba([0x2B, 0x24, 0x20, 0xFF]);
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            if d > r {
                continue;
            }
            let (u, v) = ((px - cx) / r, (py - cy) / r);
            let on = match state {
                // Triangle pointing right.
                PlayState::Playing => u > -0.35 && u < 0.5 && v.abs() < (0.5 - u) * 0.62,
                // Two bars.
                _ => v.abs() < 0.45 && ((u > -0.42 && u < -0.12) || (u > 0.12 && u < 0.42)),
            };
            img.put_pixel(x, y, if on { ink } else { disc });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_carry_the_state() {
        let t = TrayPictures::new();
        let stopped = t.for_state(PlayState::Stopped);
        let playing = t.for_state(PlayState::Playing);
        let paused = t.for_state(PlayState::Paused);
        assert_eq!(stopped.len(), SIZES.len());
        for (k, s) in SIZES.iter().enumerate() {
            assert_eq!(playing[k].width(), *s);
            assert_eq!(playing[k].as_raw().len(), (s * s * 4) as usize);
            assert_ne!(playing[k], stopped[k]);
            assert_ne!(playing[k], paused[k]);
        }
    }
}
