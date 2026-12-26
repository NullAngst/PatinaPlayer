//! The visualizer on Now Playing: bars, mirrored bars, the oscilloscope
//! and the ring.

use super::*;

impl State {
    fn vis_showing(&self, ui: &AppWindow) -> bool {
        self.b.config.appearance.visualizer != patina_core::config::Visualizer::Off
            && ui.get_cover_shown()
            && self.snap.track.is_some()
    }

    /// Run the visualizer's timer while it shows. Left running, it wakes a
    /// sleeping laptop's or phone's processor 60 times a second for nothing.
    pub(super) fn sync_vis_timer(&mut self, ui: &AppWindow) {
        ui.set_vis_style(self.b.config.appearance.visualizer.index());
        // Paused, it's done once the bars are down.
        let moves = self.snap.state == PlayState::Playing || !self.vis_still;
        let showing = self.vis_showing(ui) && moves;
        if showing == self.vis_timer.running() {
            return;
        }
        if showing {
            self.vis_timer.restart();
        } else {
            self.vis_timer.stop();
        }
        // The first frame, or the renderer told to stop copying.
        self.vis_tick(ui);
    }

    /// Every frame (60 a second): while Now Playing shows a visualizer,
    /// read what's going out and draw it. Otherwise make sure the renderer
    /// isn't copying samples for nobody.
    pub(super) fn vis_tick(&mut self, ui: &AppWindow) {
        let scope = self.b.player.scope();
        let showing = self.vis_showing(ui);
        if scope.is_on() != showing {
            scope.set_on(showing);
        }
        if !showing {
            return;
        }
        let f = self.vis.frame(scope, self.snap.state == PlayState::Playing);
        // The same picture again would still have the window drawn anew.
        self.vis_still = f == self.vis_last;
        if self.vis_still {
            return;
        }
        if ui.get_vis_bars().row_count() != f.bars.len() {
            ui.set_vis_bars(ModelRc::from(self.vis_bars.clone()));
        }
        self.vis_bars.set_vec(f.bars.clone());
        ui.set_vis_wave(ss(wave_path(&f.wave)));
        ui.set_vis_ring(ss(ring_path(&f.bars)));
        self.vis_last = f;
    }

    // ----- Other devices -----
}

/// Bars in Now Playing's visualizer.
pub(super) const VIS_BARS: usize = 40;

/// The oscilloscope's line, in a 100 by 100 box.
pub(super) fn wave_path(wave: &[f32]) -> String {
    use std::fmt::Write;
    let mut p = String::with_capacity(wave.len() * 14);
    let last = wave.len().saturating_sub(1).max(1) as f32;
    for (i, v) in wave.iter().enumerate() {
        let x = i as f32 * 100.0 / last;
        let y = 50.0 - v * 40.0;
        let _ = write!(p, "{}{x:.1} {y:.1} ", if i == 0 { "M " } else { "L " });
    }
    p
}

/// The ring: a ray for each bar, mirrored left and right so it's
/// symmetrical, lows at the top.
pub(super) fn ring_path(bars: &[f32]) -> String {
    use std::fmt::Write;
    let mut p = String::with_capacity(bars.len() * 60);
    let n = bars.len();
    for (i, v) in bars.iter().enumerate() {
        for side in [1.0f32, -1.0] {
            let a = side * std::f32::consts::PI * (i as f32 + 0.5) / n as f32;
            let (sin, cos) = a.sin_cos();
            let (r0, r1) = (24.0, 26.0 + v * 22.0);
            let _ = write!(
                p,
                "M {:.1} {:.1} L {:.1} {:.1} ",
                50.0 + sin * r0,
                50.0 - cos * r0,
                50.0 + sin * r1,
                50.0 - cos * r1
            );
        }
    }
    if p.is_empty() {
        p.push_str("M 50 50");
    }
    p
}
