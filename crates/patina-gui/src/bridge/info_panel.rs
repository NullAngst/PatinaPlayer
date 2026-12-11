//! View info: everything known about a song or an album, in the panel
//! where the lyrics go.

use super::*;

impl State {
    /// Open the Info page on a song or an album. `follow`: it's the song
    /// playing, and moves on with it.
    pub(super) fn open_info(&mut self, ui: &AppWindow, target: Option<InfoTarget>, follow: bool) {
        let Some(t) = target else {
            return self.b.note("There's no song or album there to show");
        };
        let Some(v) = self.b.info(&t) else {
            return self.b.note("That isn't in the library");
        };
        self.info = Some((t, follow));
        show_info(ui, v);
    }

    pub(super) fn close_info(&mut self, ui: &AppWindow) {
        self.info = None;
        ui.set_info_open(false);
    }

    /// Info from Now Playing: the song playing, or closed again.
    pub(super) fn np_info(&mut self, ui: &AppWindow) {
        if matches!(self.info, Some((_, true))) {
            return self.close_info(ui);
        }
        let t = self.b.playing_info_target();
        self.open_info(ui, t, true);
    }

    /// Info opened from Now Playing moves on with the song.
    pub(super) fn follow_info(&mut self, ui: &AppWindow) {
        let Some((shown, true)) = &self.info else {
            return;
        };
        let Some(now) = self.b.playing_info_target() else {
            return;
        };
        if *shown == now {
            return;
        }
        match self.b.info(&now) {
            Some(v) => {
                self.info = Some((now, true));
                show_info(ui, v);
            }
            None => self.close_info(ui),
        }
    }
}

/// Put an Info page on screen.
pub(super) fn show_info(ui: &AppWindow, v: InfoView) {
    let rows: Vec<InfoRow> = v
        .rows
        .into_iter()
        .map(|r| InfoRow {
            label: ss(if r.head {
                r.label.to_uppercase()
            } else {
                r.label
            }),
            value: ss(r.value),
            head: r.head,
            code: r.code,
        })
        .collect();
    ui.set_info_kicker(ss(v.kicker));
    ui.set_info_title(ss(v.title));
    ui.set_info_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_info_open(true);
}
