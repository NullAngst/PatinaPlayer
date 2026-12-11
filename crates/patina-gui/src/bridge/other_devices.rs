//! Other devices: playing on one (Play on), and controlling another
//! PatinaPlayer.

use super::*;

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
        rows.extend(self.b.cast_targets().into_iter().map(CastRow::To));
        if self.b.cast_looking() {
            rows.push(CastRow::Looking);
        }
        rows.push(CastRow::Snapcast);
        let items = rows.iter().map(|r| {
            ss(match r {
                CastRow::Here if on.is_none() => "This device   (playing)".to_string(),
                CastRow::Here => "This device".to_string(),
                CastRow::To(t) if on.as_ref() == Some(t) => format!("{}   (playing)", t.label()),
                CastRow::To(t) => t.label(),
                CastRow::Looking => "Looking for devices…".to_string(),
                CastRow::Snapcast => "A Snapcast server, by address…".to_string(),
            })
        });
        set_strings(&self.dlg_items, items);
        self.dlg = Dlg::Cast(rows);
    }

    pub(super) fn cast_pick(&mut self, ui: &AppWindow, row: CastRow) {
        match row {
            CastRow::Here => self.b.cast_to(None),
            CastRow::To(t) => self.b.cast_to(Some(t)),
            // Still looking: leave the list up.
            CastRow::Looking => {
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

    /// Control another player: the ones that answer on the network.
    pub(super) fn open_players(&mut self, ui: &AppWindow) {
        self.b.look_for_players();
        ui.set_dlg_title(ss("Control another player"));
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
        if self.b.players_looking() {
            rows.push(PlayerRow::Looking);
        }
        rows.push(PlayerRow::Type);
        let items = rows.iter().map(|r| {
            ss(match r {
                PlayerRow::Found(f) => format!("{}  ·  {}", f.name, f.addr),
                PlayerRow::Looking => "Looking for players…".to_string(),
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
                    ui.set_dialog(0);
                    self.connect_player(&f.addr, &code, &f.name);
                }
                None => {
                    self.dlg = Dlg::PlayerCode(f.addr.clone(), f.name.clone());
                    open_text(
                        ui,
                        &format!("Control {}", f.name),
                        "Its code (Settings, Other devices, on that one)",
                        "",
                        None,
                        "Connect",
                    );
                }
            },
            PlayerRow::Looking => {
                self.dlg = Dlg::Players(Vec::new());
                self.players_shown = u64::MAX;
                self.fill_players();
            }
            PlayerRow::Type => {
                self.dlg = Dlg::PlayerAddr;
                let last = self.b.config.remote.control.clone().unwrap_or_default();
                open_text(
                    ui,
                    "Control another player",
                    "Address: host or host:port",
                    &last,
                    Some(("Its code", "")),
                    "Connect",
                );
            }
        }
    }

    pub(super) fn connect_player(&mut self, addr: &str, code: &str, name: &str) {
        match patina_core::control::Client::new(addr, code) {
            Ok(c) => {
                self.remote = Some(crate::remote_view::RemoteView::start(
                    c,
                    name.trim_end_matches(" (last time)").to_string(),
                    code.to_string(),
                ));
            }
            Err(e) => self.b.error(format!("Can't control {addr}: {e}")),
        }
    }

    /// Every tick: pickers whose search finished, and the player being
    /// steered.
    pub(super) fn other_devices_tick(&mut self, ui: &AppWindow) {
        self.fill_cast();
        self.fill_players();
        let Some(r) = &mut self.remote else {
            ui.set_rm_open(false);
            return;
        };
        for h in r.poll() {
            match h {
                crate::remote_view::Heard::Connected => {
                    let (addr, code, name) = (r.addr.clone(), r.code.clone(), r.name.clone());
                    self.b.remember_player(&addr, &code);
                    self.b.note(format!("Controlling {name}"));
                }
                crate::remote_view::Heard::Error(e) if e == "wrong code" => {
                    let (addr, name) = (r.addr.clone(), r.name.clone());
                    self.remote = None;
                    ui.set_rm_open(false);
                    self.b.error(format!("{name} says that's the wrong code"));
                    self.dlg = Dlg::PlayerCode(addr, name.clone());
                    open_text(
                        ui,
                        &format!("Control {name}"),
                        "Its code (Settings, Other devices, on that one)",
                        "",
                        None,
                        "Connect",
                    );
                    return;
                }
                crate::remote_view::Heard::Error(e) => self.b.error(e),
            }
        }
        if let Some(r) = &self.remote {
            r.show(ui);
            ui.set_rm_open(true);
        }
    }

    pub(super) fn remote_cmd(&mut self, name: &str) {
        use patina_core::control::Cmd;
        let c = match name {
            "toggle" => Cmd::Toggle,
            "next" => Cmd::Next,
            "prev" => Cmd::Prev,
            "shuffle" => Cmd::Shuffle,
            "repeat" => Cmd::Repeat,
            "mute" => Cmd::Mute,
            "love" => Cmd::Love,
            _ => return,
        };
        if let Some(r) = &mut self.remote {
            r.send(c);
        }
    }

    pub(super) fn open_remote_queue(&mut self, ui: &AppWindow) {
        let Some(r) = &self.remote else { return };
        let q = &r.queue;
        let items = q.items.iter().map(|i| {
            let mark = if Some(i.id) == q.current { "▶  " } else { "" };
            ss(if i.artist.is_empty() {
                format!("{mark}{}", i.title)
            } else {
                format!("{mark}{}  ·  {}", i.title, i.artist)
            })
        });
        set_strings(&self.dlg_items, items);
        ui.set_dlg_title(ss(format!("Queue on {}", r.name)));
        ui.set_dlg_new_first(false);
        self.dlg = Dlg::RemoteQueue(q.items.iter().map(|i| i.id).collect());
        ui.set_dialog(2);
    }
}
