//! Android's own dialogs, for the questions the window asks in a box on
//! the desktop.

use super::*;

impl State {
    /// Android: answers from the system's text dialogs, and the window's
    /// text dialog shown as one of them whenever it opens.
    pub(super) fn native_prompts(&mut self, ui: &AppWindow) {
        if !ui.get_native_text() {
            return;
        }
        let Some(h) = platform::hooks() else { return };
        for (id, ev) in platform::take_prompt_events() {
            if Some(id) == self.search_prompt {
                match ev {
                    PromptEvent::Edited { text, .. } => self.search_typed(ui, &text),
                    PromptEvent::Done(Some(v)) => {
                        self.search_prompt = None;
                        let t = v.into_iter().next().unwrap_or_default();
                        self.search_typed(ui, &t);
                    }
                    PromptEvent::Done(None) => {
                        self.search_prompt = None;
                        self.search_cancel(ui);
                    }
                }
                continue;
            }
            if Some(id) != self.prompt_open {
                continue;
            }
            match ev {
                PromptEvent::Edited { .. } => {}
                PromptEvent::Done(Some(v)) => {
                    self.prompt_open = None;
                    let mut v = v.into_iter();
                    ui.set_dlg_text1(ss(v.next().unwrap_or_default()));
                    ui.set_dlg_text2(ss(v.next().unwrap_or_default()));
                    ui.set_dlg_text3(ss(v.next().unwrap_or_default()));
                    ui.set_dlg_text4(ss(v.next().unwrap_or_default()));
                    if ui.get_dialog() == 1 {
                        self.dlg_accept(ui);
                        // Still open: what was typed didn't take.
                        self.prompt_retry = ui.get_dialog() == 1;
                    }
                }
                PromptEvent::Done(None) => {
                    self.prompt_open = None;
                    if ui.get_dialog() == 1 {
                        self.dlg = Dlg::None;
                        ui.set_dialog(0);
                        ui.invoke_focus_root();
                    }
                }
            }
        }
        if ui.get_dialog() != 1 || self.prompt_open.is_some() {
            return;
        }
        // Whatever an answer just set off is on the toast before the next
        // dialog reads it.
        self.notes(ui);
        let mut fields = vec![PromptField {
            label: ui.get_dlg_label1().to_string(),
            value: ui.get_dlg_text1().to_string(),
            secret: false,
        }];
        if ui.get_dlg_two_fields() || ui.get_dlg_three_fields() || ui.get_dlg_four_fields() {
            fields.push(PromptField {
                label: ui.get_dlg_label2().to_string(),
                value: ui.get_dlg_text2().to_string(),
                secret: false,
            });
        }
        // Three fields: the third is a token when it's Plex's.
        if ui.get_dlg_three_fields() && !ui.get_dlg_four_fields() {
            fields.push(PromptField {
                label: ui.get_dlg_label3().to_string(),
                value: ui.get_dlg_text3().to_string(),
                secret: matches!(self.dlg, Dlg::AddPlex),
            });
        }
        if ui.get_dlg_four_fields() {
            fields.push(PromptField {
                label: ui.get_dlg_label3().to_string(),
                value: ui.get_dlg_text3().to_string(),
                secret: false,
            });
            fields.push(PromptField {
                label: ui.get_dlg_label4().to_string(),
                value: ui.get_dlg_text4().to_string(),
                secret: true,
            });
        }
        let message = if std::mem::take(&mut self.prompt_retry) && ui.get_toast_error() {
            ui.get_toast().to_string()
        } else {
            ui.get_dlg_note().to_string()
        };
        self.prompt_seq += 1;
        let id = self.prompt_seq;
        let p = Prompt {
            title: ui.get_dlg_title().to_string(),
            message,
            fields,
            ok: ui.get_dlg_ok().to_string(),
            live: false,
            light: ui.global::<P>().get_light(),
            suggestions: Vec::new(),
        };
        if h.prompt(id, &p) {
            self.prompt_open = Some(id);
        } else {
            // The system couldn't show it: the window's own dialog does.
            ui.set_native_text(false);
        }
    }
}
