//! Edit tags: the form for a song's or an album's, and saving it.

use patina_core::browse::info::InfoTarget;
use patina_core::browse::tags::TagForm;

use super::*;

/// The form that's up, and what its fields say by now.
pub(super) struct TagEdit {
    form: TagForm,
    values: Vec<String>,
}

impl State {
    pub(super) fn open_tags(&mut self, ui: &AppWindow, target: Option<InfoTarget>) {
        let Some(form) = target.and_then(|t| self.b.tag_form(&t)) else {
            return;
        };
        let fields: Vec<TagField> = form
            .fields
            .iter()
            .map(|f| TagField {
                label: ss(f.field.label()),
                value: ss(&f.value),
                placeholder: ss(if f.mixed {
                    "Not the same in every song"
                } else {
                    f.field.hint()
                }),
            })
            .collect();
        ui.set_tag_fields(ModelRc::from(Rc::new(VecModel::from(fields))));
        ui.set_dlg_title(ss(format!("Tags of {}", form.title)));
        ui.set_dlg_ok(ss("Save"));
        self.tag_note(ui, "The files themselves are changed.", false);
        self.dlg = Dlg::Tags(TagEdit {
            values: form.fields.iter().map(|f| f.value.clone()).collect(),
            form,
        });
        ui.set_dialog(8);
    }

    pub(super) fn tag_typed(&mut self, i: usize, text: &str) {
        if let Dlg::Tags(e) = &mut self.dlg
            && let Some(v) = e.values.get_mut(i)
        {
            *v = text.to_string();
        }
    }

    /// Save the form. False leaves it up, with what's wrong in it.
    pub(super) fn save_tags(&mut self, ui: &AppWindow, e: TagEdit) -> bool {
        match e.form.changes(&e.values) {
            Ok(changes) => {
                self.b.save_tags(&e.form.target, changes);
                true
            }
            Err(why) => {
                self.tag_note(ui, &why, true);
                self.dlg = Dlg::Tags(e);
                false
            }
        }
    }

    fn tag_note(&self, ui: &AppWindow, note: &str, warn: bool) {
        ui.set_dlg_note(ss(note));
        ui.set_dlg_note_warn(warn);
    }
}
