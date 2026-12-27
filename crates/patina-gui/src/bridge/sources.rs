//! Adding and editing sources: servers, Plex sign-in, Icecast, radio
//! stations, DLNA, and a server's backup.

use super::*;

impl State {
    /// The add or edit form for a server.
    pub(super) fn open_server(&mut self, ui: &AppWindow, edit: Option<String>) {
        let cur = edit.as_ref().and_then(|n| self.b.server(n).cloned());
        if let Some(c) = cur
            .as_ref()
            .filter(|c| !c.kind.logs_in() || c.kind == patina_core::remote::ServerKind::Plex)
        {
            open_text(
                ui,
                match c.kind {
                    patina_core::remote::ServerKind::Plex => "Rename Plex server",
                    patina_core::remote::ServerKind::Icecast => "Rename Icecast server",
                    _ => "Rename DLNA server",
                },
                "Name, as the sidebar shows it",
                &c.name,
                None,
                "Rename",
            );
            self.dlg = Dlg::RenameServer(c.name.clone());
            return;
        }
        let (name, url, user) = cur.map(|c| (c.name, c.url, c.user)).unwrap_or_default();
        open_text(
            ui,
            if edit.is_some() {
                "Edit server"
            } else {
                "Add a music server"
            },
            "Name, as the sidebar shows it",
            &name,
            Some(("Address, like https://music.example.com", &url)),
            if edit.is_some() { "Save" } else { "Connect" },
        );
        ui.set_dlg_label3(ss("User name (leave it empty for an API key)"));
        ui.set_dlg_text3(ss(&user));
        ui.set_dlg_label4(ss(if edit.is_some() {
            "Password or API key (empty keeps the saved one)"
        } else {
            "Password or API key"
        }));
        ui.set_dlg_text4(SharedString::new());
        ui.set_dlg_four_fields(true);
        self.dlg = Dlg::Server(edit);
    }

    /// Back up the library. On Android the copy goes to the app's cache
    /// first and the system's save dialog takes it from there; elsewhere
    /// it's saved to the path typed, Downloads to start with.
    pub(super) fn start_backup(&mut self, ui: &AppWindow) {
        let name = patina_core::library::backup_name();
        if self.b.is_far() && self.b.has_library() {
            let label = self.on_there("Save a copy to");
            let dest = format!("~/{name}");
            open_text(ui, "Back up the library", &label, &dest, None, "Save");
            self.dlg = Dlg::Backup;
            return;
        }
        let Some(db) = self.b.library_db() else {
            return self.b.error("There's no library to back up");
        };
        let Some(hooks) = platform::hooks() else {
            let dest = patina_core::library::backup_dest();
            open_text(
                ui,
                "Back up the library",
                "Save a copy to",
                &dest.display().to_string(),
                None,
                "Save",
            );
            self.dlg = Dlg::Backup;
            return;
        };
        if self.backup.is_some() {
            return;
        }
        let tmp = patina_core::library::backup_scratch(&name);
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let r = match patina_core::library::backup(&db, &tmp) {
                Ok(_) => match hooks.save_file(&tmp, &name) {
                    Picked::Path(p) => Ok(Some(format!(
                        "Saved a copy of the library as {}",
                        p.display()
                    ))),
                    Picked::Cancelled => Ok(None),
                    Picked::Unavailable(why) => Err(why),
                },
                Err(e) => Err(format!("Couldn't back up the library: {e}")),
            };
            let _ = std::fs::remove_file(&tmp);
            let _ = tx.send(r);
        });
        self.backup = Some(rx);
        self.b.note("Backing up the library…");
    }

    pub(super) fn poll_backup(&mut self) {
        if let Some(rx) = &self.backup
            && let Ok(r) = rx.try_recv()
        {
            self.backup = None;
            match r {
                Ok(Some(m)) => self.b.note(m),
                Ok(None) => {}
                Err(e) => self.b.error(e),
            }
        }
    }

    pub(super) fn open_add_plex(&mut self, ui: &AppWindow) {
        open_text(
            ui,
            "Add a Plex server by hand",
            "Name, as PatinaPlayer shows it",
            "Plex",
            Some(("Address, like http://192.168.1.50:32400", "")),
            "Connect",
        );
        ui.set_dlg_three_fields(true);
        ui.set_dlg_label3(ss(
            "X-Plex-Token (Plex's support article \"Finding an authentication token\" shows where)",
        ));
        ui.set_dlg_text3(SharedString::new());
        self.dlg = Dlg::AddPlex;
    }

    pub(super) fn open_add_icecast(&mut self, ui: &AppWindow) {
        open_text(
            ui,
            "Add an Icecast server",
            "Name (empty uses the address)",
            "",
            Some(("Address, like radio.example.com:8000", "")),
            "Add",
        );
        self.dlg = Dlg::AddIcecast;
    }

    /// The Plex sign-in, as it moves along: the code to enter, then the
    /// servers to pick from.
    pub(super) fn sync_plex_sign_in(&mut self, ui: &AppWindow) {
        let g = self.b.plex_generation();
        if g == self.plex_shown {
            return;
        }
        self.plex_shown = g;
        match self.b.plex_sign_in_state().cloned() {
            Some(PlexSignIn::Starting) => {
                ui.set_dlg_title(ss("Sign in with Plex"));
                ui.set_dlg_message(ss("Asking plex.tv for a code…"));
                ui.set_dlg_code(SharedString::new());
                ui.set_dlg_ok(SharedString::new());
                ui.set_dialog(7);
                // Out of the box of the dialog before, so Escape is heard.
                ui.invoke_focus_root();
                self.dlg = Dlg::PlexCode(String::new());
            }
            Some(PlexSignIn::Waiting { code, link }) => {
                ui.set_dlg_title(ss("Sign in with Plex"));
                ui.set_dlg_message(ss(
                    "On any device, go to plex.tv/link, sign in to Plex there, and enter this code. This window carries on by itself once it's in.",
                ));
                ui.set_dlg_code(ss(&code));
                ui.set_dlg_ok(ss(if platform::hooks().is_some() {
                    ""
                } else {
                    "Open plex.tv/link"
                }));
                ui.set_dialog(7);
                self.dlg = Dlg::PlexCode(link);
            }
            Some(PlexSignIn::Choose { account, servers }) => {
                let items = servers.iter().map(|c| {
                    ss(format!(
                        "{}{}{}",
                        c.name,
                        if c.owned { "" } else { "   (shared with you)" },
                        if c.added { "   (added)" } else { "" }
                    ))
                });
                set_strings(&self.dlg_items, items);
                ui.set_dlg_title(ss(format!("Signed in as {account}. Add which server?")));
                ui.set_dlg_new_first(false);
                ui.set_dialog(2);
                self.dlg = Dlg::PlexChoose(servers.into_iter().map(|c| c.id).collect());
            }
            None => {
                if matches!(self.dlg, Dlg::PlexCode(_) | Dlg::PlexChoose(_)) {
                    self.dlg = Dlg::None;
                    ui.set_dialog(0);
                    ui.invoke_focus_root();
                }
            }
        }
    }

    pub(super) fn open_feed(&mut self, ui: &AppWindow) {
        self.dlg = Dlg::Feed;
        open_text(
            ui,
            "Subscribe to a podcast",
            "Feed URL",
            "",
            None,
            "Subscribe",
        );
    }

    /// Ask before taking a server out.
    pub(super) fn ask_remove_server(&mut self, ui: &AppWindow, n: String) {
        let kind = self.b.server(&n).map(|c| c.kind);
        let what = if kind == Some(patina_core::remote::ServerKind::Icecast) {
            format!("Remove {n}? Its streams leave Radio here. Nothing changes on the server.")
        } else if kind.is_some_and(|k| k.logs_in()) {
            format!(
                "Remove {n}? Its songs and playlists leave the library here, and its password leaves the keyring. Nothing changes on the server."
            )
        } else {
            format!(
                "Remove {n}? Its songs leave the library here. Nothing changes on the server, and Find servers can add it again."
            )
        };
        self.confirm(ui, what, "Remove", Confirm::RemoveServer(n));
    }

    pub(super) fn open_station(&mut self, ui: &AppWindow, edit: Option<usize>) {
        let (name, url) = edit
            .and_then(|i| self.b.stations.get(i))
            .map(|s| (s.name.clone(), s.url.clone()))
            .unwrap_or_default();
        self.dlg = Dlg::Station(edit);
        open_text(
            ui,
            if edit.is_some() {
                "Edit station"
            } else {
                "New station"
            },
            "Name",
            &name,
            Some((
                "Stream or playlist URL (.pls, .m3u, .m3u8 or a direct stream)",
                &url,
            )),
            "Save and test",
        );
    }

    /// The servers a DLNA search found, to pick one to add.
    pub(super) fn open_dlna(
        &mut self,
        ui: &AppWindow,
        found: Vec<patina_core::remote::dlna::Found>,
    ) {
        let items = found.iter().map(|f| ss(f.label()));
        set_strings(&self.dlg_items, items);
        ui.set_dlg_title(ss(if found.len() == 1 {
            "Found a DLNA server. Add it?"
        } else {
            "Found DLNA servers. Add which?"
        }));
        ui.set_dlg_new_first(false);
        ui.set_dialog(2);
        self.dlg = Dlg::Dlna(found);
    }
}
