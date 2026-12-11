//! Desktop-only: the tray's and the queue panel's toggles.

use super::*;

impl State {
    /// MPRIS and the tray: publish the state, and do what they asked.
    pub(super) fn desktop_tick(&mut self, ui: &AppWindow) {
        let d = &self.b.config.desktop;
        self.desktop.set_tray(d.tray);
        self.hide_on_close
            .set(d.close_to_tray && self.desktop.has_tray());
        for a in self.desktop.tick(&self.snap) {
            match a {
                Action::Show => show_window(ui),
                Action::Toggle => {
                    if ui.window().is_visible() {
                        let _ = ui.window().hide();
                    } else {
                        show_window(ui);
                    }
                }
                Action::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
    }

    pub(super) fn toggle_queue_panel(&mut self, ui: &AppWindow) {
        // Lyrics and Info stay open beside it, as tabs.
        ui.set_queue_panel(!ui.get_queue_panel());
    }
}
