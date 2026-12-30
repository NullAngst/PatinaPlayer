//! Other devices: playing on one (Play on), and picking another
//! PatinaPlayer to control.

use patina_core::cast::Kind;

use super::controlling::EXIT_FIRST;
use super::*;

/// What the row for this device's own sound is called.
pub(super) const OWN_SOUND: &str = "This device's own sound";

/// The row for when nothing answered. Picking it looks again.
const NOTHING_FOUND: &str = "Nothing found. Look again";

impl State {
    /// Play on: this device or one on the network. Looks again each time,
    /// listing what was found before until the new answer's in.
    pub(super) fn open_cast(&mut self, ui: &AppWindow) {
        self.b.look_for_cast_targets();
        ui.set_dlg_title(ss("Play on"));
        ui.set_dlg_new_first(false);
        self.dlg = Dlg::Cast(Vec::new());
        self.cast_shown = u64::MAX;
        self.fill_cast();
        ui.set_dialog(2);
    }

    pub(super) fn fill_cast(&mut self) {
        if !matches!(self.dlg, Dlg::Cast(_)) || self.cast_shown == self.b.cast_generation {
            return;
        }
        self.cast_shown = self.b.cast_generation;
        let on = self.b.casting();
        let mut rows = vec![CastRow::Here];
        // Players controlling this one, then what it has played on, then
        // the rest: those in the middle can be forgotten.
        let known = self.b.known_addrs();
        let place = |t: &patina_core::cast::Target| match known.iter().position(|a| *a == t.addr) {
            _ if t.kind == Kind::Controller => 0,
            Some(i) => 1 + i,
            None => usize::MAX,
        };
        let mut all = self.b.cast_targets();
        all.sort_by_key(place);
        rows.extend(all.into_iter().map(CastRow::To));
        let looking = self.b.cast_looking();
        if looking || rows.len() == 1 {
            rows.push(CastRow::Looking);
        }
        rows.push(CastRow::Patina);
        rows.push(CastRow::Snapcast);
        if self.b.is_far() {
            rows.push(CastRow::OwnSound);
        }
        let here = self.there().unwrap_or_else(|| "This device".into());
        let items = rows.iter().map(|r| {
            ss(match r {
                CastRow::Here if on.is_none() => format!("{here}   (playing)"),
                CastRow::Here => here.clone(),
                CastRow::To(t) if on.as_ref() == Some(t) => {
                    format!("{}   (playing)", self.b.cast_label(t))
                }
                CastRow::To(t) => self.b.cast_label(t),
                CastRow::Looking if looking => "Looking for devices…".to_string(),
                CastRow::Looking => NOTHING_FOUND.to_string(),
                CastRow::Patina => "A PatinaPlayer, by address…".to_string(),
                CastRow::OwnSound => format!("{OWN_SOUND}…"),
                CastRow::Snapcast => "A Snapcast server, by address…".to_string(),
            })
        });
        set_strings(&self.dlg_items, items);
        self.dlg = Dlg::Cast(rows);
    }

    pub(super) fn cast_pick(&mut self, ui: &AppWindow, row: CastRow) {
        match row {
            CastRow::Here => self.b.cast_to(None),
            CastRow::To(t) if self.b.needs_code(&t) => return self.ask_play_code(ui, t, false),
            CastRow::To(t) => self.b.cast_to(Some(t)),
            CastRow::Patina => return self.ask_play_addr(ui),
            CastRow::OwnSound => return self.open_own_sound(ui),
            // Still looking: leave the list up.
            CastRow::Looking => {
                if !self.b.cast_looking() {
                    self.b.look_for_cast_targets();
                }
                self.dlg = Dlg::Cast(Vec::new());
                self.cast_shown = u64::MAX;
                self.fill_cast();
                return;
            }
            CastRow::Snapcast => {
                self.dlg = Dlg::CastSnapcast;
                let now = self.b.config.cast.snapcast.clone().unwrap_or_default();
                open_text(
                    ui,
                    "A Snapcast server",
                    "Address: host or host:port (its TCP source, 4953 unless you changed it)",
                    &now,
                    None,
                    "Play there",
                );
                return;
            }
        }
        ui.set_dialog(0);
        ui.invoke_focus_root();
    }

    /// Control a device: the ones that answer on the network.
    pub(super) fn open_players(&mut self, ui: &AppWindow) {
        if self.b.is_far() {
            return self.b.note(EXIT_FIRST);
        }
        self.b.look_for_players();
        ui.set_dlg_title(ss("Control a device"));
        ui.set_dlg_new_first(false);
        self.dlg = Dlg::Players(Vec::new());
        self.players_shown = u64::MAX;
        self.fill_players();
        ui.set_dialog(2);
    }

    pub(super) fn fill_players(&mut self) {
        if !matches!(self.dlg, Dlg::Players(_)) || self.players_shown == self.b.control_generation {
            return;
        }
        self.players_shown = self.b.control_generation;
        let mut rows: Vec<PlayerRow> = self
            .b
            .players_found()
            .into_iter()
            .map(PlayerRow::Found)
            .collect();
        let looking = self.b.players_looking();
        if looking || rows.is_empty() {
            rows.push(PlayerRow::Looking);
        }
        rows.push(PlayerRow::Type);
        let items = rows.iter().map(|r| {
            ss(match r {
                PlayerRow::Found(f) => f.label(),
                PlayerRow::Looking if looking => "Looking for players…".to_string(),
                PlayerRow::Looking => NOTHING_FOUND.to_string(),
                PlayerRow::Type => "By address…".to_string(),
            })
        });
        set_strings(&self.dlg_items, items);
        self.dlg = Dlg::Players(rows);
    }

    pub(super) fn player_pick(&mut self, ui: &AppWindow, row: PlayerRow) {
        match row {
            PlayerRow::Found(f) => match self.b.player_code(&f.addr) {
                Some(code) => {
                    self.dlg = Dlg::None;
                    ui.set_dialog(0);
                    ui.invoke_focus_root();
                    self.b.call_player(&f.addr, &code, &f.name);
                }
                None => self.ask_player_code(ui, f.addr, f.name),
            },
            PlayerRow::Looking => {
                if !self.b.players_looking() {
                    self.b.look_for_players();
                }
                self.dlg = Dlg::Players(Vec::new());
                self.players_shown = u64::MAX;
                self.fill_players();
            }
            PlayerRow::Type => {
                self.dlg = Dlg::PlayerAddr;
                let last = self.b.config.remote.players.first();
                let last = last.map(|p| p.addr.clone()).unwrap_or_default();
                open_text(
                    ui,
                    "Control a device",
                    "Address: host or host:port",
                    &last,
                    Some(("Its code", "")),
                    "Connect",
                );
            }
        }
    }

    /// The x on a row of either picker: it isn't remembered any more.
    pub(super) fn player_forget(&mut self, i: usize) {
        match &self.dlg {
            Dlg::Players(rows) => {
                if let Some(PlayerRow::Found(f)) = rows.get(i) {
                    self.b.forget_player(&f.addr);
                }
            }
            Dlg::Cast(rows) => {
                if let Some(CastRow::To(t)) = rows.get(i) {
                    let addr = t.addr.clone();
                    self.b.forget_play_device(&addr);
                }
            }
            _ => {}
        }
    }

    /// Every tick: pickers whose search finished.
    pub(super) fn other_devices_tick(&mut self, ui: &AppWindow) {
        self.fill_cast();
        self.fill_own_sound();
        self.fill_players();
        let known = |r: &&PlayerRow| matches!(r, PlayerRow::Found(f) if f.known);
        let (from, n) = match &self.dlg {
            Dlg::Players(rows) => (0, rows.iter().take_while(known).count()),
            Dlg::Cast(rows) => {
                let all = self.b.known_addrs();
                let known = |r: &CastRow| matches!(r, CastRow::To(t) if all.contains(&t.addr));
                let from = rows.iter().position(known).unwrap_or(0);
                (from, rows.iter().filter(|r| known(r)).count())
            }
            _ => (0, 0),
        };
        ui.set_dlg_known_from(from as i32);
        ui.set_dlg_known(n as i32);
        self.sync_rooms(ui);
    }
}
