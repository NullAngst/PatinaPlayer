//! The remote button: controlling a device, playing on one, and letting
//! others play on this one, in one list. And, while another player is
//! being controlled, where this device's own sound goes.

use super::other_devices::OWN_SOUND;
use super::settings_page::CHOICE_GONE;
use super::*;
use patina_core::config::REMOTE_PORT;

/// A row of the remote button's list.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum RemoteRow {
    Control,
    /// Back from the player being controlled.
    Exit,
    PlayOn,
    /// Play on several.
    Rooms,
    OwnSound,
    LetOthers,
    /// Whoever plays on this device now: ends that.
    EndGuest,
}

/// A row of the list for this device's own sound.
#[derive(Clone)]
pub(super) enum OwnRow {
    /// One of its outputs, by its value in the setting.
    Output(String),
    To(patina_core::cast::Target),
    Looking,
}

impl State {
    pub(super) fn open_remote_menu(&mut self, ui: &AppWindow) {
        ui.set_dlg_title(ss("Other devices"));
        ui.set_dlg_new_first(false);
        self.fill_remote_menu();
        ui.set_dialog(2);
    }

    fn fill_remote_menu(&mut self) {
        let there = self.there();
        let home = self.home();
        let remote = &home.config.remote;
        let rooms = self.b.output_on();
        let on = match self.b.casting().filter(|_| !rooms.on) {
            Some(t) => format!("Play on a device   (playing on {})", self.b.cast_name(&t)),
            None => "Play on a device".into(),
        };
        let mut rows = vec![
            match there {
                Some(n) => (RemoteRow::Exit, format!("Stop controlling {n}")),
                None => (RemoteRow::Control, "Control a device".into()),
            },
            (RemoteRow::PlayOn, on),
        ];
        if rooms.can {
            rows.push((
                RemoteRow::Rooms,
                match rooms.on {
                    true => format!("Output On   (playing on {})", rooms.checked()),
                    false => "Output On: play on several devices".into(),
                },
            ));
        }
        if self.b.is_far() {
            rows.push((RemoteRow::OwnSound, OWN_SOUND.into()));
        }
        rows.push((
            RemoteRow::LetOthers,
            match (remote.play_here, home.remote_port()) {
                (false, _) => "Let others play here   (off)".into(),
                (true, Some(REMOTE_PORT)) => {
                    format!("Let others play here   (code {})", remote.code)
                }
                (true, Some(p)) => {
                    format!("Let others play here   (code {}, port {p})", remote.code)
                }
                (true, None) => format!("Let others play here   (port {} is taken)", remote.port),
            },
        ));
        if let Some(n) = home.guest_name() {
            rows.push((RemoteRow::EndGuest, format!("Stop {n} playing here")));
        }
        set_strings(&self.dlg_items, rows.iter().map(|(_, l)| ss(l.as_str())));
        self.dlg = Dlg::Remote(rows.into_iter().map(|(r, _)| r).collect());
    }

    pub(super) fn remote_pick(&mut self, ui: &AppWindow, row: RemoteRow) {
        match row {
            RemoteRow::Control => return self.open_players(ui),
            RemoteRow::PlayOn => return self.open_cast(ui),
            RemoteRow::Rooms => return self.open_rooms(ui),
            RemoteRow::OwnSound => return self.open_own_sound(ui),
            RemoteRow::LetOthers => {
                self.home_mut()
                    .change_setting(&SettingKey::PlayHere, Change::Toggle);
                // Stays up: the code to give there is in it now.
                return self.fill_remote_menu();
            }
            RemoteRow::Exit => self.exit_remote(ui),
            RemoteRow::EndGuest => self.home_mut().end_guest(),
        }
        self.dlg = Dlg::None;
        ui.set_dialog(0);
        ui.invoke_focus_root();
    }

    // ----- This device's own sound -----

    /// The outputs of this device, and what its own player can play on,
    /// while the window shows another one's.
    pub(super) fn open_own_sound(&mut self, ui: &AppWindow) {
        self.home_mut().look_for_cast_targets();
        ui.set_dlg_title(ss(OWN_SOUND));
        ui.set_dlg_new_first(false);
        self.dlg = Dlg::Own(Vec::new());
        self.cast_shown = u64::MAX;
        self.fill_own_sound();
        ui.set_dialog(2);
    }

    pub(super) fn fill_own_sound(&mut self) {
        let generation = self.home().cast_generation;
        if !matches!(self.dlg, Dlg::Own(_)) || self.cast_shown == generation {
            return;
        }
        self.cast_shown = generation;
        let home = self.home_mut();
        let on = home.casting();
        let marked = |label: String, now: bool| {
            ss(if now {
                format!("{label}   (current)")
            } else {
                label
            })
        };
        let mut rows = Vec::new();
        let outputs = home.device_setting().filter(|s| s.disabled.is_none());
        if let Some(Control::Choice { options, index }) = outputs.map(|s| s.control) {
            for (i, (v, l)) in options.into_iter().enumerate() {
                rows.push((OwnRow::Output(v), marked(l, i == index && on.is_none())));
            }
        }
        for t in home.cast_targets() {
            let label = home.cast_label(&t);
            let now = on.as_ref() == Some(&t);
            rows.push((OwnRow::To(t), marked(label, now)));
        }
        if home.cast_looking() {
            rows.push((OwnRow::Looking, ss("Looking for devices…")));
        }
        set_strings(&self.dlg_items, rows.iter().map(|(_, l)| l.clone()));
        self.dlg = Dlg::Own(rows.into_iter().map(|(r, _)| r).collect());
    }

    pub(super) fn own_pick(&mut self, ui: &AppWindow, row: OwnRow) {
        match row {
            OwnRow::Output(value) => {
                let home = self.home_mut();
                match home.choice(&SettingKey::Device, &value) {
                    Some(change) => {
                        home.cast_to(None);
                        home.change_setting(&SettingKey::Device, change);
                    }
                    None => self.b.note(CHOICE_GONE),
                }
            }
            OwnRow::To(t) if self.home().needs_code(&t) => {
                return self.ask_play_code(ui, t, true);
            }
            OwnRow::To(t) => self.home_mut().cast_to(Some(t)),
            OwnRow::Looking => return,
        }
        self.dlg = Dlg::None;
        ui.set_dialog(0);
        ui.invoke_focus_root();
    }

    // ----- A PatinaPlayer to play on -----

    /// The code of a device to play on. `own`: for this device's own
    /// player, whatever the window shows.
    pub(super) fn ask_play_code(
        &mut self,
        ui: &AppWindow,
        t: patina_core::cast::Target,
        own: bool,
    ) {
        open_text(
            ui,
            &format!("Play on {}", t.name),
            "Its code or PIN",
            "",
            None,
            "Play there",
        );
        ui.set_dlg_note(ss(
            "It's on its screen, or in its Settings under Remote control.",
        ));
        self.dlg = Dlg::PlayCode(t, own);
    }

    pub(super) fn ask_play_addr(&mut self, ui: &AppWindow) {
        self.dlg = Dlg::PlayAddr;
        open_text(
            ui,
            "Play on another PatinaPlayer",
            "Address: host or host:port",
            "",
            Some(("Its code", "")),
            "Play there",
        );
    }
}
