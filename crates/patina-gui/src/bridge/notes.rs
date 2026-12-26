//! Notes and errors from the browser, shown as toasts.

use super::*;

impl State {
    pub(super) fn notes(&mut self, ui: &AppWindow) {
        // This device's own app has things to say too while the window
        // shows another player's: a device it plays on going away, say.
        let mut notes = self.b.take_notes();
        if let Some(h) = &mut self.home {
            notes.extend(h.b.take_notes());
        }
        for n in notes {
            let (msg, err) = match n {
                Note::Info(m) => (m, false),
                Note::Error(m) => (m, true),
            };
            // The note for something that can be undone carries Undo, and
            // stays as long as the offer does.
            let undo = !err && self.b.undo_offer() == Some(msg.as_str());
            ui.set_toast(ss(msg));
            ui.set_toast_error(err);
            ui.set_toast_undo(undo);
            self.toast_screen = undo.then(|| (self.b.section, self.b.depth()));
            self.toast_until = Some(
                Instant::now()
                    + if undo {
                        patina_core::browse::undo::UNDO_FOR
                    } else if err {
                        Duration::from_secs(8)
                    } else {
                        Duration::from_secs(3)
                    },
            );
        }
        let left = self
            .toast_screen
            .is_some_and(|at| at != (self.b.section, self.b.depth()));
        if left || self.toast_until.is_some_and(|t| Instant::now() > t) {
            self.dismiss_toast(ui);
        }
    }

    /// Takes the note down now: a tap on it, or the screen it was about
    /// left behind.
    pub(super) fn dismiss_toast(&mut self, ui: &AppWindow) {
        self.toast_until = None;
        self.toast_screen = None;
        ui.set_toast(SharedString::new());
        ui.set_toast_undo(false);
    }
}
