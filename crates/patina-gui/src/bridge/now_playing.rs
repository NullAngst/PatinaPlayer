//! Now Playing: its buttons, and keeping it current.

use super::*;

impl State {
    /// Now Playing's own menu.
    pub(super) fn np_act(&mut self, ui: &AppWindow, a: &str) {
        match a {
            "cover-find" | "cover-file" => {
                let t = self.b.playing_cover_target();
                self.cover_action(ui, a, t);
            }
            "go-album" | "go-artist" => {
                let Some(t) = self.snap.track.clone() else {
                    return;
                };
                let row = self
                    .b
                    .lib
                    .as_ref()
                    .and_then(|l| l.track_by_path(&t.path).ok().flatten());
                match row {
                    Some(r) => {
                        self.b.go_to_track(&r, a == "go-artist");
                        ui.set_np_open(false);
                        self.after_go_to(ui);
                    }
                    None => self.b.note("That song isn't in the library"),
                }
            }
            "chain" => {
                let np = self.b.now_playing(&self.snap);
                let mut text = String::new();
                if !np.format.is_empty() {
                    text.push_str(&format!("{}\n", np.format));
                }
                if !np.output.is_empty() {
                    text.push_str(&format!("Output: {}\n", np.output));
                }
                if !np.path.is_empty() {
                    text.push_str(&format!("{}\n", np.path));
                }
                if !np.chain.is_empty() {
                    text.push('\n');
                    for (name, state) in &np.chain {
                        text.push_str(&format!("{name:<14} {state}\n"));
                    }
                }
                self.dlg = Dlg::Help;
                ui.set_dlg_title(ss("Sound chain"));
                ui.set_dlg_message(ss(text.trim_end()));
                ui.set_dialog(4);
            }
            _ => {}
        }
    }

    /// The Now Playing page, while it's open.
    pub(super) fn sync_now_playing(&mut self, ui: &AppWindow) {
        let np = self.b.now_playing(&self.snap);
        ui.set_np_artist(ss(&np.artist));
        ui.set_np_album(ss(&np.album));
        ui.set_np_format(ss(&np.format));
        ui.set_np_path(ss(&np.path));
        ui.set_np_output(ss(&np.output));
        let rows: Vec<ChainRow> = np
            .chain
            .iter()
            .map(|(name, state)| ChainRow {
                name: ss(name),
                state: ss(state),
                on: !(state == "off"
                    || state.starts_with("skipped")
                    || state.contains("not touching")),
            })
            .collect();
        if self.np_chain.row_count() != rows.len() {
            self.np_chain.set_vec(rows);
        } else {
            for (i, r) in rows.into_iter().enumerate() {
                if self.np_chain.row_data(i).as_ref() != Some(&r) {
                    self.np_chain.set_row_data(i, r);
                }
            }
        }
    }
}
