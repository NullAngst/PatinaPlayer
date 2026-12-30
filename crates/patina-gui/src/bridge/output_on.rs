//! Output On: the panel with the devices that play together.

use patina_core::browse::output_on::{OutputOnState, RoomRow};
use patina_core::output_on::RoomState;

use super::*;

/// The dialog box shows the panel.
const PANEL: i32 = 9;

fn line(s: &OutputOnState, r: &RoomRow) -> RoomLine {
    RoomLine {
        name: ss(r.name.as_str()),
        says: ss(r.says()),
        explains: ss(r.explains()),
        light: match r.state {
            _ if r.cant.is_some() || r.needs_code => 0,
            RoomState::Off => 0,
            RoomState::InSync(_) => 1,
            RoomState::Connecting | RoomState::CatchingUp => 2,
            RoomState::Approximate => 3,
            RoomState::Away(_) => 4,
        },
        known: r.known,
        checked: r.checked,
        can_check: !s.is_full() && r.cant.is_none(),
        volume: f32::from(r.volume) / 100.0,
        delay: r.delay_ms,
        delay_most: r.delay_most,
        delay_says: ss(r.delay_says()),
    }
}

impl State {
    /// The devices to play on, all at once. Looks for more each time.
    pub(super) fn open_rooms(&mut self, ui: &AppWindow) {
        if !self.b.output_on().can {
            let name = self.there().unwrap_or_default();
            return self
                .b
                .note(format!("{name} needs PatinaPlayer 5.4 for that"));
        }
        self.b.look_for_cast_targets();
        self.show_rooms(ui);
    }

    /// The same, back from asking for a code.
    pub(super) fn show_rooms(&mut self, ui: &AppWindow) {
        ui.set_dlg_title(ss("Output On"));
        ui.set_dlg_note(SharedString::new());
        self.dlg = Dlg::Rooms;
        self.rooms_shown = u64::MAX;
        self.sync_rooms(ui);
        ui.set_dialog(PANEL);
    }

    /// Every tick: what the panel and its buttons show.
    pub(super) fn sync_rooms(&mut self, ui: &AppWindow) {
        if self.rooms_shown == self.b.cast_generation {
            return;
        }
        self.rooms_shown = self.b.cast_generation;
        let s = self.b.output_on();
        let g = ui.global::<Rooms>();
        g.set_can(s.can);
        g.set_on(s.on);
        g.set_clicks(s.clicks);
        g.set_looking(self.b.cast_looking());
        g.set_count(ss(s.count()));
        g.set_tip(ss(match (s.on, s.checked()) {
            (true, 1) => "Playing on 1 device".to_string(),
            (true, n) => format!("Playing on {n} devices"),
            _ => "Output On: play on several devices".to_string(),
        }));
        // Each device keeps its row, so one that's open, or being dragged,
        // stays that while others come and go.
        let key = |r: &RoomRow| r.addr().map(str::to_string);
        let now: Vec<Option<String>> = s.rooms.iter().map(key).collect();
        for i in (0..self.rooms_at.len()).rev() {
            if !now.contains(&self.rooms_at[i]) {
                self.rooms_at.remove(i);
                self.rooms.remove(i);
            }
        }
        for (i, r) in s.rooms.iter().enumerate() {
            let l = line(&s, r);
            if self.rooms_at.get(i) != Some(&now[i]) {
                if let Some(old) = self.rooms_at.iter().position(|a| *a == now[i]) {
                    self.rooms_at.remove(old);
                    self.rooms.remove(old);
                }
                self.rooms_at.insert(i, now[i].clone());
                self.rooms.insert(i, l);
            } else if self.rooms.row_data(i).as_ref() != Some(&l) {
                self.rooms.set_row_data(i, l);
            }
        }
    }

    fn room(&self, i: usize) -> Option<RoomRow> {
        self.b.output_on().rooms.into_iter().nth(i)
    }

    pub(super) fn rooms_toggle(&mut self) {
        let on = self.b.is_output_on();
        self.b.set_output_on(!on);
    }

    pub(super) fn room_check(&mut self, ui: &AppWindow, i: usize) {
        let Some(r) = self.room(i) else { return };
        if let (false, true, Some(t)) = (r.checked, r.needs_code, r.to.clone()) {
            open_text(ui, &r.name, "Its code or PIN", "", None, "Check it");
            ui.set_dlg_note(ss(
                "It's on its screen, or in its Settings under Remote control.",
            ));
            self.dlg = Dlg::RoomCode(t);
            return;
        }
        self.b.check_room(r.to, !r.checked);
    }

    pub(super) fn room_volume(&mut self, i: usize, v: f32) {
        if let Some(r) = self.room(i) {
            let volume = (v.clamp(0.0, 1.0) * 100.0).round() as u8;
            self.b.tune_room(r.to, volume, r.delay_ms);
        }
    }

    pub(super) fn room_delay(&mut self, i: usize, ms: i32) {
        if let Some(r) = self.room(i) {
            self.b.tune_room(r.to, r.volume, ms);
        }
    }

    pub(super) fn room_forget(&mut self, i: usize) {
        if let Some(t) = self.room(i).and_then(|r| r.to) {
            self.b.forget_play_device(&t.addr);
        }
    }

    pub(super) fn rooms_clicks(&mut self) {
        let on = self.b.output_on().clicks;
        self.b.set_test_clicks(!on);
    }

    pub(super) fn room_by_address(&mut self, ui: &AppWindow) {
        open_text(
            ui,
            "Another PatinaPlayer",
            "Address: host or host:port",
            "",
            Some(("Its code", "")),
            "Check it",
        );
        self.dlg = Dlg::RoomAddr;
    }
}
