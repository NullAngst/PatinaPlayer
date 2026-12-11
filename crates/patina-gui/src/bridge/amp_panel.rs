//! The amp stack panel: its units and their knobs.

use super::*;

impl State {
    /// The rack above the Amp view's rows, and the AMP badge.
    pub(super) fn sync_amp_panel(&mut self, ui: &AppWindow) {
        let a = self.b.amp_settings().clone();
        ui.set_amp_lit(a.changes_sound());
        let show = matches!(
            self.b.level().map(|l| &l.source),
            Some(Source::Section(Section::Amp))
        );
        ui.set_amp_panel(show);
        if !show {
            return;
        }
        ui.set_amp_on(a.on);
        let knobs_of = |u: &patina_core::dsp::amp::Unit| -> Vec<AmpKnob> {
            u.kind
                .params()
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let pos = patina_core::browse::amp::knob_pos(s, u.p[i]);
                    AmpKnob {
                        label: ss(s.label),
                        text: ss(patina_core::browse::amp::knob_text(s, u.p[i])),
                        pos: pos as f32,
                        arc: ss(dial_arc(pos)),
                        choice: !s.choices.is_empty(),
                    }
                })
                .collect()
        };
        let kinds: Vec<AmpKind> = a.units.iter().map(|u| u.kind).collect();
        if kinds != self.amp_kinds {
            self.amp_knobs = a
                .units
                .iter()
                .map(|u| Rc::new(VecModel::from(knobs_of(u))))
                .collect();
            let rows: Vec<AmpUnit> = a
                .units
                .iter()
                .zip(&self.amp_knobs)
                .map(|(u, k)| AmpUnit {
                    name: ss(u.kind.label()),
                    on: u.on,
                    knobs: ModelRc::from(k.clone()),
                })
                .collect();
            self.amp_units.set_vec(rows);
            self.amp_kinds = kinds;
        } else {
            for (i, u) in a.units.iter().enumerate() {
                if let Some(mut row) = self.amp_units.row_data(i)
                    && row.on != u.on
                {
                    row.on = u.on;
                    self.amp_units.set_row_data(i, row);
                }
                let m = &self.amp_knobs[i];
                for (j, k) in knobs_of(u).into_iter().enumerate() {
                    if m.row_data(j).as_ref() != Some(&k) {
                        m.set_row_data(j, k);
                    }
                }
            }
        }
        let st = self.b.amp_state();
        let mut info = format!("{} · {}x oversampling", st.preset_label(), a.oversample);
        if let Some(d) = &st.device {
            info.push_str(&format!(" · {}", d.name));
            if st.linked.is_some() {
                info.push_str(" (its own stack)");
            }
        }
        ui.set_amp_info(ss(info));
    }

    /// A dial turned on the rack: its place 0 to 1, to the knob's value.
    pub(super) fn amp_knob(&mut self, i: usize, j: usize, pos: f64) {
        let Some(u) = self.b.amp_settings().units.get(i).copied() else {
            return;
        };
        let Some(s) = u.kind.params().get(j) else {
            return;
        };
        let v = s.min + pos * (s.max - s.min);
        if (v - u.p[j]).abs() >= s.step / 2.0 {
            self.b.amp_set_param(u.kind, j, v);
        }
    }

    /// A choice on the rack clicked: the next one.
    pub(super) fn amp_step(&mut self, i: usize, j: usize) {
        let Some(u) = self.b.amp_settings().units.get(i).copied() else {
            return;
        };
        let Some(s) = u.kind.params().get(j) else {
            return;
        };
        let n = s.choices.len().max(1) as f64;
        self.b.amp_set_param(u.kind, j, (u.p[j] + 1.0) % n);
    }

    pub(super) fn open_amp_save(&mut self, ui: &AppWindow) {
        let cur = self.b.amp_settings().preset.clone();
        let name = if patina_core::amp::is_builtin(&cur) {
            String::new()
        } else {
            cur
        };
        self.dlg = Dlg::AmpSave;
        open_text(
            ui,
            "Save the amp stack as a preset",
            "Name",
            &name,
            None,
            "Save",
        );
    }
}

/// The lit part of a rack dial: an arc from the bottom left, clockwise
/// through the top, `pos` of the way to the bottom right, in a 100 x 100
/// box. Matches the track drawn under it.
pub(super) fn dial_arc(pos: f64) -> String {
    let pos = pos.clamp(0.0, 1.0);
    let at = |deg: f64| {
        let r = deg.to_radians();
        (50.0 + 38.0 * r.cos(), 50.0 + 38.0 * r.sin())
    };
    let (x0, y0) = at(135.0);
    if pos < 0.004 {
        return format!("M {x0:.2} {y0:.2} L {x0:.2} {y0:.2}");
    }
    let (x, y) = at(135.0 + 270.0 * pos);
    let large = if 270.0 * pos > 180.0 { 1 } else { 0 };
    format!("M {x0:.2} {y0:.2} A 38 38 0 {large} 1 {x:.2} {y:.2}")
}
