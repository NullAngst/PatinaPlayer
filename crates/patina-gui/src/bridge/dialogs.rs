//! The window's own dialogs: what OK and a choice in them do.

use super::settings_page::CHOICE_GONE;
use super::*;

impl State {
    pub(super) fn dlg_accept(&mut self, ui: &AppWindow) {
        let t1 = ui.get_dlg_text1().trim().to_string();
        let t2 = ui.get_dlg_text2().trim().to_string();
        // The Plex code stays up while you enter it elsewhere.
        if let Dlg::PlexCode(link) = &self.dlg {
            if !link.is_empty() && !patina_core::browse::lastfm::open_url(link) {
                self.b.note(format!("Open {link} in a browser"));
            }
            return;
        }
        match std::mem::replace(&mut self.dlg, Dlg::None) {
            Dlg::Backup => {
                let p = self.typed_path(&t1);
                self.b.backup_library(Some(p));
            }
            Dlg::AddPlex => {
                let t3 = ui.get_dlg_text3().trim().to_string();
                self.b.add_plex_by_token(&t1, &t2, &t3);
            }
            Dlg::AddIcecast => self.b.add_icecast(&t1, &t2),
            Dlg::PlexCode(_) | Dlg::PlexChoose(_) => {}
            Dlg::AddFolder => {
                if !self.b.add_folder(&t1) {
                    // Leave the dialog up to fix the path.
                    self.dlg = Dlg::AddFolder;
                    return;
                }
            }
            Dlg::SetValue(key) => self.change_setting(ui, key, Change::Set(t1)),
            Dlg::CastSnapcast => match patina_core::cast::Target::snapcast(&t1) {
                Some(t) => {
                    self.b
                        .change_setting(&SettingKey::CastSnapcast, Change::Set(t1));
                    self.b.cast_to(Some(t));
                }
                None => {
                    self.dlg = Dlg::CastSnapcast;
                    ui.set_dlg_note(ss("Type the snapserver's address"));
                    ui.set_dlg_note_warn(true);
                    return;
                }
            },
            Dlg::PlayerCode(addr, name) => {
                if t1.is_empty() {
                    self.dlg = Dlg::PlayerCode(addr, name);
                    return no_code(ui);
                }
                self.b.call_player(&addr, &t1, &name);
            }
            Dlg::PlayerAddr => {
                if t1.is_empty() {
                    self.dlg = Dlg::PlayerAddr;
                    ui.set_dlg_note(ss("Type the other player's address"));
                    ui.set_dlg_note_warn(true);
                    return;
                }
                self.b.call_player(&t1, &t2, &t1);
            }
            Dlg::PlayCode(t, own) => {
                if t1.is_empty() {
                    self.dlg = Dlg::PlayCode(t, own);
                    return no_code(ui);
                }
                let b = if own { self.home_mut() } else { &mut self.b };
                b.play_on_device(&t.addr, &t1, &t.name);
            }
            Dlg::RoomCode(t) => {
                if t1.is_empty() {
                    self.dlg = Dlg::RoomCode(t);
                    return no_code(ui);
                }
                self.b.check_room_with_code(&t.addr, &t1, &t.name);
                return self.show_rooms(ui);
            }
            Dlg::RoomAddr => {
                if t1.is_empty() {
                    self.dlg = Dlg::RoomAddr;
                    ui.set_dlg_note(ss("Type its address"));
                    ui.set_dlg_note_warn(true);
                    return;
                }
                self.b.check_room_with_code(&t1, &t2, "");
                return self.show_rooms(ui);
            }
            Dlg::PlayAddr => {
                if t1.is_empty() {
                    self.dlg = Dlg::PlayAddr;
                    ui.set_dlg_note(ss("Type the other device's address"));
                    ui.set_dlg_note_warn(true);
                    return;
                }
                self.b.play_on_device(&t1, &t2, &t1);
            }
            Dlg::EqSave => self.b.eq_save_preset(&t1),
            Dlg::AmpSave => self.b.amp_save_preset(&t1),
            Dlg::EqImportPath => {
                let p = self.typed_path(&t1);
                self.b.eq_import(&p);
            }
            Dlg::NewPlaylist(paths) => self.b.create_playlist(&t1, &paths),
            Dlg::RenamePlaylist(id) => self.b.rename_playlist(id, &t1),
            Dlg::Tags(e) => {
                if !self.save_tags(ui, e) {
                    return;
                }
            }
            Dlg::RenameMix(id) => self.b.rename_mix(id, &t1),
            Dlg::Station(edit) => {
                if t1.is_empty() || t2.is_empty() {
                    self.b.error("A station needs a name and a URL");
                    self.dlg = Dlg::Station(edit);
                    return;
                }
                self.b.save_station(edit, &t1, &t2);
            }
            Dlg::Feed => self.b.subscribe(&t1),
            Dlg::Server(old) => {
                let t3 = ui.get_dlg_text3().trim().to_string();
                // The password exactly as typed.
                let t4 = ui.get_dlg_text4().to_string();
                if t1.is_empty() || t2.is_empty() {
                    self.b.error("A server needs a name and an address");
                    self.dlg = Dlg::Server(old);
                    return;
                }
                match &old {
                    Some(o) => {
                        let secret = (!t4.is_empty()).then_some(t4.as_str());
                        self.b.edit_server(o, &t1, &t2, &t3, secret);
                    }
                    None => self.b.add_server(&t1, &t2, &t3, &t4),
                }
            }
            Dlg::RenameServer(old) => self.b.edit_server(&old, &t1, "", "", None),
            Dlg::SmartRows => {
                let Some(e) = &mut self.smart_edit else {
                    return;
                };
                let text = e.text();
                let ok = match e.id {
                    Some(id) => self.b.update_smart(id, &e.name, &text, ""),
                    None => self.b.create_smart(&e.name, &text, ""),
                };
                if !ok {
                    self.dlg = Dlg::SmartRows;
                    self.smart_rows_note(ui);
                    return;
                }
                self.smart_edit = None;
            }
            Dlg::SmartNew => {
                let t3 = ui.get_dlg_text3().trim().to_string();
                if !self.b.create_smart(&t1, &t2, &t3) {
                    self.dlg = Dlg::SmartNew;
                    self.smart_note(ui, &t2, &t3);
                    return;
                }
            }
            Dlg::SmartEdit(id) => {
                let t3 = ui.get_dlg_text3().trim().to_string();
                if !self.b.update_smart(id, &t1, &t2, &t3) {
                    self.dlg = Dlg::SmartEdit(id);
                    self.smart_note(ui, &t2, &t3);
                    return;
                }
            }
            Dlg::Export(kind) => {
                let path = std::path::PathBuf::from(&t1);
                match kind {
                    ExportKind::List => self.b.export_to(&path),
                    ExportKind::Queue => self.b.export_queue_to(&path),
                    ExportKind::SmartRules => self.b.export_smart_to(&path),
                }
            }
            Dlg::ImportPath => self.b.import_playlist_file(std::path::Path::new(&t1)),
            Dlg::CoverTerms(mut t) => {
                let t3 = ui.get_dlg_text3().trim().to_string();
                t.artist = t1.trim().to_string();
                if t.kind == CoverKind::Album {
                    t.album = t2.trim().to_string();
                    t.year = t3.parse().ok();
                }
                if t.artist.is_empty() && t.album.is_empty() {
                    self.dlg = Dlg::CoverTerms(t);
                    ui.set_dlg_note(ss("Type something to look for"));
                    ui.set_dlg_note_warn(true);
                    return;
                }
                ui.set_dlg_note(SharedString::new());
                // The covers dialog comes back up with what's found.
                return self.open_cover_find(ui, t);
            }
            Dlg::Sleep => {
                if let Err(e) = self.b.set_sleep_text(&t1) {
                    // Leave it up to fix.
                    self.dlg = Dlg::Sleep;
                    ui.set_dlg_note(ss(e));
                    ui.set_dlg_note_warn(true);
                    return;
                }
            }
            Dlg::ServerPlaylist(server, paths) => {
                self.b.create_server_playlist(&server, &t1, &paths)
            }
            Dlg::Confirm(c) => match c {
                Confirm::Setting(key, change) => self.b.change_setting(&key, change),
                Confirm::RemoveFolder(p) => self.b.remove_folder(&p),
                Confirm::DeletePlaylist(id) => self.b.delete_playlist(id),

                Confirm::Unsubscribe(url) => self.b.unsubscribe(&url),
                Confirm::RemoveServer(n) => self.b.remove_server(&n),
                Confirm::ClearCache => self.b.list_action(ListAction::ClearCache),

                Confirm::IpodRemove(row) => self.b.remove_from_ipod(&row),
            },
            Dlg::Pick(..)
            | Dlg::Choose(..)
            | Dlg::Dlna(_)
            | Dlg::Scope(_)
            | Dlg::Help
            | Dlg::Covers
            | Dlg::Cast(_)
            | Dlg::Players(_)
            | Dlg::Rooms
            | Dlg::Remote(_)
            | Dlg::Own(_)
            | Dlg::None => {}
        }
        ui.set_dlg_note(SharedString::new());
        ui.set_dialog(0);
        ui.invoke_focus_root();
    }

    pub(super) fn dlg_pick(&mut self, ui: &AppWindow, i: usize) {
        // The output picker's last row: another device.
        if let Dlg::Choose(SettingKey::Device, values) = &self.dlg
            && i >= values.len()
        {
            return self.open_cast(ui);
        }
        match std::mem::replace(&mut self.dlg, Dlg::None) {
            Dlg::Cast(rows) => {
                if let Some(r) = rows.get(i).cloned() {
                    self.dlg = Dlg::Cast(rows);
                    return self.cast_pick(ui, r);
                }
                ui.set_dialog(0);
                return;
            }
            Dlg::Remote(rows) => {
                if let Some(&r) = rows.get(i) {
                    self.dlg = Dlg::Remote(rows);
                    return self.remote_pick(ui, r);
                }
                ui.set_dialog(0);
                return;
            }
            Dlg::Own(rows) => {
                if let Some(r) = rows.get(i).cloned() {
                    self.dlg = Dlg::Own(rows);
                    return self.own_pick(ui, r);
                }
                ui.set_dialog(0);
                return;
            }
            Dlg::Players(rows) => {
                if let Some(r) = rows.get(i).cloned() {
                    self.dlg = Dlg::Players(rows);
                    return self.player_pick(ui, r);
                }
                ui.set_dialog(0);
                return;
            }
            other => self.dlg = other,
        }
        if let Dlg::Choose(key, values) = &self.dlg {
            let (key, value) = (key.clone(), values.get(i).cloned());
            self.dlg = Dlg::None;
            ui.set_dialog(0);
            ui.invoke_focus_root();
            let Some(value) = value else { return };
            let Some(change) = self.b.choice(&key, &value) else {
                return self.b.note(CHOICE_GONE);
            };
            // A device picked here plays here again, rather than on the
            // other device.
            if key == SettingKey::Device {
                self.b.cast_to(None);
            }
            // A confirm may open in place of the picker.
            self.change_setting(ui, key, change);
            return;
        }
        if let Dlg::PlexChoose(ids) = &self.dlg {
            // Stays up: an account can have more than one server to add.
            if let Some(id) = ids.get(i) {
                let id = id.clone();
                self.b.add_plex_choice(&id);
            }
            return;
        }
        if let Dlg::Scope(picks) = &self.dlg {
            if let Some(p) = picks.get(i) {
                let p = p.clone();
                self.b.set_scope(p);
            }
            self.dlg = Dlg::None;
            ui.set_dialog(0);
            ui.invoke_focus_root();
            return;
        }
        if let Dlg::Dlna(found) = &self.dlg {
            if let Some(f) = found.get(i) {
                let f = f.clone();
                self.b.add_dlna_server(&f);
            }
            self.dlg = Dlg::None;
            ui.set_dialog(0);
            ui.invoke_focus_root();
            return;
        }
        if let Dlg::Pick(paths, servers, rows) = std::mem::replace(&mut self.dlg, Dlg::None) {
            if i == 0 {
                self.dlg = Dlg::NewPlaylist(paths);
                open_text(ui, "New playlist", "Name", "", None, "Create");
                return;
            }
            if let Some(server) = servers.get(i - 1) {
                let title = format!("New playlist on {server}");
                self.dlg = Dlg::ServerPlaylist(server.clone(), paths);
                open_text(ui, &title, "Name", "", None, "Create");
                return;
            }
            if let Some(p) = rows.get(i - 1 - servers.len()) {
                self.b.add_to_playlist(p.id, &p.name, &paths);
            }
        }
        ui.set_dialog(0);
        ui.invoke_focus_root();
    }
}

/// The code's box stays up: there's nothing in it.
fn no_code(ui: &AppWindow) {
    ui.set_dlg_note(ss("Type the code"));
    ui.set_dlg_note_warn(true);
}
