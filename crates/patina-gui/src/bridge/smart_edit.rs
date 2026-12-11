//! Making and editing smart playlists: as rows, like iTunes, or as text.

use super::*;

impl State {
    /// The smart playlist form, new or to change one.
    pub(super) fn open_smart(
        &mut self,
        ui: &AppWindow,
        edit: Option<patina_core::library::smart::SmartRow>,
    ) {
        let (title, name, query, exclude, ok) = match &edit {
            Some(p) => (
                "Edit smart playlist",
                p.name.clone(),
                p.query.clone(),
                p.exclude.clone(),
                "Save",
            ),
            None => (
                "New smart playlist",
                String::new(),
                String::new(),
                String::new(),
                "Create",
            ),
        };
        if let Some(form) = patina_core::library::smart::form::Form::from_text(&query, &exclude) {
            return self.open_smart_rows(ui, SmartEdit::new(edit.map(|p| p.id), name, form));
        }
        self.dlg = match &edit {
            Some(p) => Dlg::SmartEdit(p.id),
            None => Dlg::SmartNew,
        };
        open_text(ui, title, "Name", &name, Some(("Songs where", &query)), ok);
        ui.set_dlg_alt(ss("Edit as rules"));
        // The songs to leave out, under the songs to take.
        ui.set_dlg_label3(ss("Leave out songs where (optional)"));
        ui.set_dlg_text3(ss(&exclude));
        ui.set_dlg_three_fields(true);
        self.smart_note(ui, &query, &exclude);
    }

    /// The smart playlist editor as rows, like iTunes'.
    pub(super) fn open_smart_rows(&mut self, ui: &AppWindow, e: SmartEdit) {
        use patina_core::library::smart::form::{AGE_UNITS, FIELDS, LIMIT_UNITS, ORDERS};
        let strings = |v: Vec<&str>| {
            ModelRc::from(Rc::new(VecModel::from(
                v.into_iter().map(ss).collect::<Vec<_>>(),
            )))
        };
        ui.set_dlg_title(ss(if e.id.is_some() {
            "Edit smart playlist"
        } else {
            "New smart playlist"
        }));
        ui.set_dlg_ok(ss(if e.id.is_some() { "Save" } else { "Create" }));
        ui.set_smart_fields(strings(FIELDS.iter().map(|f| f.1).collect()));
        ui.set_smart_age_units(strings(AGE_UNITS.iter().map(|u| u.1).collect()));
        ui.set_smart_limit_units(strings(LIMIT_UNITS.to_vec()));
        ui.set_smart_orders(strings(ORDERS.iter().map(|o| o.0).collect()));
        ui.set_smart_name(ss(&e.name));
        ui.set_smart_limit_n(ss(&e.limit_n));
        self.smart_edit = Some(e);
        self.dlg = Dlg::SmartRows;
        self.smart_rows_fill(ui);
        ui.set_dialog(6);
    }

    /// Redraw the rows from the form: after a change to their shape (a
    /// field, a condition, a row added), not on each key typed.
    pub(super) fn smart_rows_fill(&mut self, ui: &AppWindow) {
        use patina_core::library::smart::form::{FIELDS, Line, ValueKind, op_label, ops};
        let Some(e) = &self.smart_edit else { return };
        let rows: Vec<SmartRule> = e
            .form
            .lines
            .iter()
            .map(|l| {
                let (r, inner) = match l {
                    Line::Rule { rule, inner } => (rule, *inner),
                    Line::Group { any } => {
                        return SmartRule {
                            line: 2,
                            any: *any,
                            ..Default::default()
                        };
                    }
                };
                let field_ops = ops(r.field);
                SmartRule {
                    line: if inner { 1 } else { 0 },
                    any: false,
                    field: FIELDS.iter().position(|f| f.0 == r.field).unwrap_or(0) as i32,
                    ops: ModelRc::from(Rc::new(VecModel::from(
                        field_ops
                            .iter()
                            .map(|o| ss(op_label(r.field, *o)))
                            .collect::<Vec<_>>(),
                    ))),
                    op: field_ops.iter().position(|o| *o == r.op).unwrap_or(0) as i32,
                    kind: match r.value_kind() {
                        ValueKind::Text => 0,
                        ValueKind::Number => 1,
                        ValueKind::Stars => 2,
                        ValueKind::Range => 3,
                        ValueKind::Age => 4,
                        ValueKind::Date => 5,
                        ValueKind::None => 6,
                    },
                    value: ss(&r.value),
                    value2: ss(&r.value2),
                    unit: r.unit as i32,
                }
            })
            .collect();
        ui.set_smart_rules(ModelRc::from(Rc::new(VecModel::from(rows))));
        ui.set_smart_any(e.form.any);
        ui.set_smart_limit_on(e.limit_on);
        ui.set_smart_limit_unit(e.limit_unit as i32);
        ui.set_smart_order(e.form.order as i32);
        self.smart_rows_note(ui);
    }

    /// What the rows match so far, or what's wrong.
    pub(super) fn smart_rows_note(&mut self, ui: &AppWindow) {
        let Some(e) = &mut self.smart_edit else {
            return;
        };
        let text = e.text();
        let c = self.b.check_smart(&text, "");
        ui.set_dlg_note(ss(c.message));
        ui.set_dlg_note_warn(!c.ok);
    }

    /// A change in the editor. `reshape` redraws the rows too.
    pub(super) fn smart_rows_change(
        &mut self,
        ui: &AppWindow,
        reshape: bool,
        f: impl FnOnce(&mut SmartEdit),
    ) {
        if let Some(e) = &mut self.smart_edit {
            f(e);
        }
        if reshape {
            self.smart_rows_fill(ui);
        } else {
            self.smart_rows_note(ui);
        }
    }

    /// From the rows to the text form, for what the rows can't say.
    pub(super) fn smart_rows_to_text(&mut self, ui: &AppWindow) {
        let Some(mut e) = self.smart_edit.take() else {
            return;
        };
        let text = e.text();
        self.dlg = match e.id {
            Some(id) => Dlg::SmartEdit(id),
            None => Dlg::SmartNew,
        };
        let title = if e.id.is_some() {
            "Edit smart playlist"
        } else {
            "New smart playlist"
        };
        let ok = if e.id.is_some() { "Save" } else { "Create" };
        open_text(ui, title, "Name", &e.name, Some(("Songs where", &text)), ok);
        ui.set_dlg_label3(ss("Leave out songs where (optional)"));
        ui.set_dlg_text3(SharedString::new());
        ui.set_dlg_three_fields(true);
        ui.set_dlg_alt(ss("Edit as rules"));
        self.smart_note(ui, &text, "");
    }

    /// From the text form back to rows, when the rules fit them.
    pub(super) fn smart_text_to_rows(&mut self, ui: &AppWindow) {
        let id = match self.dlg {
            Dlg::SmartEdit(id) => Some(id),
            Dlg::SmartNew => None,
            _ => return,
        };
        let (name, q, x) = (
            ui.get_dlg_text1().to_string(),
            ui.get_dlg_text2().to_string(),
            ui.get_dlg_text3().to_string(),
        );
        match patina_core::library::smart::form::Form::from_text(&q, &x) {
            Some(form) => self.open_smart_rows(ui, SmartEdit::new(id, name, form)),
            None => {
                ui.set_dlg_note(ss(if !x.trim().is_empty() {
                    "Rows can't show the leave-out box. Clear it to edit these as rows, or keep them as text."
                } else if patina_core::library::smart::parse(&q).is_err() {
                    "Fix the rules first: they don't read yet."
                } else {
                    "These rules have a group inside a group, \"not\" in front of brackets, or something else rows can't show, so they stay as text."
                }));
                ui.set_dlg_note_warn(true);
            }
        }
    }

    /// Under the rules: what they match and how many the second box
    /// leaves out, or why they don't work.
    pub(super) fn smart_note(&self, ui: &AppWindow, query: &str, exclude: &str) {
        if query.trim().is_empty() && exclude.trim().is_empty() {
            ui.set_dlg_note(ss(format!(
                "Like: {}. Empty matches every song. {}",
                patina_core::library::smart::EXAMPLES[0].0,
                patina_core::library::smart::HELP
            )));
            ui.set_dlg_note_warn(false);
            return;
        }
        let c = self.b.check_smart(query, exclude);
        ui.set_dlg_note(ss(c.message));
        ui.set_dlg_note_warn(!c.ok);
    }
}

/// The smart playlist editor's rows being worked on.
pub(super) struct SmartEdit {
    /// The playlist being changed; None for a new one.
    pub(super) id: Option<i64>,
    pub(super) name: String,
    pub(super) form: patina_core::library::smart::form::Form,
    pub(super) limit_on: bool,
    pub(super) limit_n: String,
    pub(super) limit_unit: usize,
}

impl SmartEdit {
    pub(super) fn new(
        id: Option<i64>,
        name: String,
        form: patina_core::library::smart::form::Form,
    ) -> Self {
        use patina_core::library::smart::Limit;
        let (limit_on, limit_n, limit_unit) = match form.limit {
            None => (false, "25".to_string(), 0),
            Some(l) => (
                true,
                l.count().to_string(),
                match l {
                    Limit::Songs(_) => 0,
                    Limit::Minutes(_) => 1,
                    Limit::Hours(_) => 2,
                    Limit::Mb(_) => 3,
                    Limit::Gb(_) => 4,
                },
            ),
        };
        Self {
            id,
            name,
            form,
            limit_on,
            limit_n,
            limit_unit,
        }
    }

    /// The query, with the limit as the form shows it.
    pub(super) fn text(&mut self) -> String {
        use patina_core::library::smart::Limit;
        let n = self.limit_n.trim().parse::<u32>().ok().filter(|n| *n > 0);
        self.form.limit = match (self.limit_on, n) {
            (true, Some(n)) => Some(match self.limit_unit {
                1 => Limit::Minutes(n),
                2 => Limit::Hours(n),
                3 => Limit::Mb(n),
                4 => Limit::Gb(n),
                _ => Limit::Songs(n),
            }),
            _ => None,
        };
        self.form.to_text()
    }
}
