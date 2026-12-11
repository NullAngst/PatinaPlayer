//! The EQ panel, and saving and loading EQ presets.

use super::*;

impl State {
    /// A band handle dragged on the EQ panel: `x` is 0 to 1 across the
    /// graph (20 Hz to 20 kHz), `gain` in dB.
    pub(super) fn eq_point(&mut self, i: usize, x: f64, gain: f64) {
        // Close to 0 dB snaps to it, so flat is easy to find again.
        let gain = if gain.abs() < 0.25 {
            0.0
        } else {
            (gain * 10.0).round() / 10.0
        };
        let s = self.b.eq_settings();
        match s.mode {
            EqMode::Graphic => self.b.eq_set_gain(i, gain),
            EqMode::Parametric => {
                if let Some(mut b) = s.parametric.get(i).copied() {
                    b.freq = (20.0 * 1000f64.powf(x.clamp(0.0, 1.0))).round();
                    if b.kind.has_gain() {
                        b.gain = gain;
                    }
                    self.b.eq_set_band(i, b);
                }
            }
        }
    }

    /// The EQ panel: curve, band handles, the line above them.
    pub(super) fn sync_eq_panel(&self, ui: &AppWindow) {
        let eq = self.b.eq_settings();
        ui.set_eq_lit(eq.on && !eq.is_flat());
        ui.set_love_state(match self.b.loved_now {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        });
        let show = matches!(
            self.b.level().map(|l| &l.source),
            Some(Source::Section(Section::Eq))
        );
        ui.set_eq_panel(show);
        if !show {
            return;
        }
        let eq = self.b.eq_settings();
        let bands = eq.bands();
        let curve = eq.curve(240);
        let range = match eq.mode {
            EqMode::Graphic => 12.0,
            EqMode::Parametric => {
                let m = curve
                    .iter()
                    .map(|p| p.1.abs())
                    .chain(
                        bands
                            .iter()
                            .filter(|b| b.kind.has_gain())
                            .map(|b| b.gain.abs()),
                    )
                    .fold(12.0f64, f64::max);
                (m / 6.0).ceil() * 6.0
            }
        };
        let xf = |f: f64| ((f.max(20.0).log10() - 20f64.log10()) / 3.0).clamp(0.0, 1.0);
        let mut cmd = String::new();
        for (k, (f, db)) in curve.iter().enumerate() {
            let x = xf(*f) * 1000.0;
            let y = ((0.5 - db / (2.0 * range)) * 200.0).clamp(-5.0, 205.0);
            cmd.push_str(&format!("{}{x:.1} {y:.1} ", if k == 0 { "M" } else { "L" }));
        }
        ui.set_eq_curve(ss(cmd));
        ui.set_eq_range(range as f32);
        ui.set_eq_on(eq.on);
        ui.set_eq_graphic(eq.mode == EqMode::Graphic);
        let views: Vec<EqBand> = bands
            .iter()
            .map(|b| EqBand {
                x: xf(b.freq) as f32,
                gain: if b.kind.has_gain() {
                    b.gain as f32
                } else {
                    0.0
                },
                label: ss(patina_core::eq::freq_label(b.freq)),
                has_gain: b.kind.has_gain(),
            })
            .collect();
        if self.eq_bands.row_count() == views.len() {
            for (i, v) in views.into_iter().enumerate() {
                if self.eq_bands.row_data(i).as_ref() != Some(&v) {
                    self.eq_bands.set_row_data(i, v);
                }
            }
        } else {
            self.eq_bands.set_vec(views);
        }
        let mut info = format!(
            "{} · preamp {:+.1} dB",
            self.b.eq.preset_label(),
            eq.total_preamp()
        );
        if let Some(d) = &self.b.eq.device {
            info.push_str(&format!(" · {}", d.name));
            if self.b.eq.linked.is_some() {
                info.push_str(" (its own EQ)");
            }
        }
        ui.set_eq_info(ss(info));
    }

    pub(super) fn open_eq_save(&mut self, ui: &AppWindow) {
        let cur = self.b.eq_settings().preset.clone();
        let name = if patina_core::eq::presets::is_builtin(&cur) {
            String::new()
        } else {
            cur
        };
        self.dlg = Dlg::EqSave;
        open_text(ui, "Save the EQ as a preset", "Name", &name, None, "Save");
    }

    pub(super) fn pick_eq_file(&mut self) {
        if self.eq_pick.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(match platform::hooks() {
                Some(h) => h.pick_eq_file(),
                None => pick_eq_dialog(),
            });
        });
        self.eq_pick = Some((rx, Instant::now()));
    }

    pub(super) fn poll_eq_pick(&mut self, ui: &AppWindow) {
        let Some((rx, opened)) = &self.eq_pick else {
            return;
        };
        let Ok(picked) = rx.try_recv() else { return };
        // Back that fast from the desktop's picker means none showed up.
        let quick = opened.elapsed() < Duration::from_millis(700) && platform::hooks().is_none();
        self.eq_pick = None;
        match picked {
            Picked::Path(p) => self.b.eq_import(&p),
            Picked::Unavailable(why) => {
                self.b.note(why);
                self.dlg = Dlg::EqImportPath;
                open_text(
                    ui,
                    "Import an AutoEq or APO file",
                    "Path to ParametricEQ.txt or GraphicEQ.txt",
                    "~/",
                    None,
                    "Import",
                );
            }
            // No picker showed up: type the path.
            Picked::Cancelled if quick => {
                self.dlg = Dlg::EqImportPath;
                open_text(
                    ui,
                    "Import an AutoEq or APO file",
                    "Path to ParametricEQ.txt or GraphicEQ.txt",
                    "~/",
                    None,
                    "Import",
                );
            }
            Picked::Cancelled => {}
        }
    }
}
