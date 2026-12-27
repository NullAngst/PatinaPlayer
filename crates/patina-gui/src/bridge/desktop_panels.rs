//! Desktop-only: the tray's and the queue panel's toggles.

use super::*;

impl State {
    /// MPRIS and the tray: publish the state, and do what they asked.
    pub(super) fn desktop_tick(&mut self, ui: &AppWindow) {
        let own = &self.home().config.desktop;
        let (tray, close) = (own.tray, own.close_to_tray);
        let had_tray = self.desktop.has_tray();
        self.desktop.set_tray(tray);
        // Turned off from another device while the window was hidden there:
        // nothing would be left to bring it back with.
        if had_tray && !self.desktop.has_tray() && !ui.window().is_visible() {
            show_window(ui);
        }
        self.hide_on_close.set(close && self.desktop.has_tray());
        // Media keys and the tray go with what's heard on this device,
        // whatever the window shows.
        let heard = self.heard().heard();
        for a in self.desktop.tick(heard) {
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
        if !self.classic() {
            let up_next = self.b.section == Section::Queue && self.b.lyrics().is_none();
            return self.go_tab(ui, i32::from(!up_next));
        }
        // Lyrics and Info stay open beside it, as tabs.
        ui.set_queue_panel(!ui.get_queue_panel());
    }
}
