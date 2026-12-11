//! The sleep timer.

use super::*;

impl State {
    /// The sleep timer's menu: a few lengths, the end of the song, a time
    /// of your own, or off.
    pub(super) fn sleep_act(&mut self, ui: &AppWindow, a: &str) {
        use patina_core::sleep::SleepTimer;
        match a {
            "off" => self.b.set_sleep(None),
            "end" => self.b.set_sleep(Some(SleepTimer::EndOfSong)),
            "custom" => {
                self.dlg = Dlg::Sleep;
                open_text(ui, "Sleep timer", "Pause after, or at", "", None, "Start");
                self.sleep_note(ui, "");
            }
            mins => {
                if let Ok(m) = mins.parse::<u64>() {
                    self.b
                        .set_sleep(Some(SleepTimer::after(Duration::from_secs(m * 60))));
                }
            }
        }
    }

    /// Under the sleep timer's box, as it's typed: when it would pause, or
    /// what's wrong.
    pub(super) fn sleep_note(&self, ui: &AppWindow, text: &str) {
        if text.trim().is_empty() {
            ui.set_dlg_note(ss(patina_core::sleep::HELP));
            ui.set_dlg_note_warn(false);
            return;
        }
        match patina_core::sleep::parse(text) {
            Ok(t) => {
                ui.set_dlg_note(ss(t.describe()));
                ui.set_dlg_note_warn(false);
            }
            Err(e) => {
                ui.set_dlg_note(ss(e));
                ui.set_dlg_note_warn(true);
            }
        }
    }
}
