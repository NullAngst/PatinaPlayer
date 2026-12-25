//! Edit tags: the form's fields, one of them being typed in.

use patina_core::browse::tags::TagForm;

use super::*;

pub struct TagEdit {
    pub form: TagForm,
    /// What each field says by now.
    pub values: Vec<String>,
    pub selected: usize,
    /// What's wrong with one, after trying to save.
    pub error: Option<String>,
}

impl App {
    /// The form for the selected song or album.
    pub(super) fn open_tags(&mut self) {
        let Some(target) = self.b.selected_info_target() else {
            return self.b.note("Pick a song or an album to change its tags");
        };
        let Some(form) = self.b.tag_form(&target) else {
            return;
        };
        self.modal = Modal::Tags(TagEdit {
            values: form.fields.iter().map(|f| f.value.clone()).collect(),
            form,
            selected: 0,
            error: None,
        });
    }

    pub(super) fn tags_key(&mut self, k: KeyEvent, mut e: TagEdit) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let last = e.values.len().saturating_sub(1);
        match k.code {
            KeyCode::Esc => return,
            KeyCode::Enter => match e.form.changes(&e.values) {
                Ok(changes) => return self.b.save_tags(&e.form.target, changes),
                Err(why) => e.error = Some(why),
            },
            KeyCode::Up | KeyCode::BackTab => e.selected = e.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => e.selected = (e.selected + 1).min(last),
            KeyCode::Backspace => {
                e.values[e.selected].pop();
            }
            KeyCode::Char('u') if ctrl => e.values[e.selected].clear(),
            KeyCode::Char(c) if !ctrl => e.values[e.selected].push(c),
            _ => {}
        }
        self.modal = Modal::Tags(e);
    }
}
