//! The cover backdrop and the cover accent.

use super::*;

impl State {
    /// The playing song's cover, blurred, for the backdrop, made again
    /// when the song or its cover changes.
    pub(super) fn sync_backdrop(&mut self, ui: &AppWindow) {
        if self
            .driving
            .1
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.driving = (platform::driving(), Some(Instant::now()));
        }
        // It's this phone that's in the car, whatever its window shows.
        let drive = self.layout().minimal_driving && self.driving.0;
        let look = self.look().clone();
        ui.set_minimal(look.minimal || drive);
        if ui.get_drive() != drive {
            ui.set_drive(drive);
            // Full app lasts until driving ends; the next drive starts on
            // the Drive screen again.
            ui.set_drive_hidden(false);
        }
        ui.set_backdrop(look.backdrop.index());
        ui.set_backdrop_strength(f32::from(look.backdrop_strength) / 100.0);
        let want_blur = look.backdrop != patina_core::config::Backdrop::Off;
        let want_accent = look.cover_accent;
        let bg = ui.global::<P>().get_bg();
        let flags = (
            want_blur,
            want_accent,
            bg.as_argb_encoded(),
            look.backdrop_strength,
        );
        let everywhere = look.backdrop == patina_core::config::Backdrop::Everywhere;
        ui.global::<P>()
            .set_wash(everywhere && ui.get_np_has_blur());
        let has = ui.get_np_has_art();
        let key = Some((self.playing_path(), has));
        if key == self.blur_key && flags == self.look_flags {
            return;
        }
        self.blur_key = key;
        self.look_flags = flags;
        let art = has.then(|| ui.get_np_art());
        let img = art.as_ref().filter(|_| want_blur).and_then(blurred);
        let veil = img.as_ref().map_or(0.0, |i| {
            wash_veil(
                i,
                f32::from(look.backdrop_strength) / 100.0,
                bg,
                ui.global::<P>().get_muted(),
            )
        });
        ui.global::<P>().set_wash_veil(veil);
        ui.set_np_has_blur(img.is_some());
        ui.set_np_blur(img.unwrap_or_default());
        ui.global::<P>()
            .set_wash(everywhere && ui.get_np_has_blur());
        let tint = ui.global::<Tint>();
        match art
            .as_ref()
            .filter(|_| want_accent)
            .and_then(|a| accent_of(a, luminance(bg) < 0.5))
        {
            Some((c, on)) => {
                tint.set_c(c);
                tint.set_on_c(on);
                tint.set_on(true);
            }
            None => tint.set_on(false),
        }
    }

    // ----- Choosing a cover -----
}
