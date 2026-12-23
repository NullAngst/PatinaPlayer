//! Playlists in and out: export and import of M3U, PLS and smart
//! playlist files.

use super::*;

impl State {
    /// Write the selected playlist, the open list or the queue as a
    /// file, or a smart playlist's rules. Where there's a save dialog
    /// (Android) it's written to the cache and the dialog takes it from
    /// there; elsewhere it goes to the path typed.
    pub(super) fn open_export(&mut self, ui: &AppWindow, kind: ExportKind) {
        if let Some(hooks) = platform::hooks().filter(|_| !self.b.is_far()) {
            return self.export_through_dialog(hooks, kind);
        }
        if kind == ExportKind::SmartRules {
            let Some(s) = self.b.smart_target() else {
                return self.b.note("Pick a smart playlist to export its rules");
            };
            let path = self.b.default_smart_export_path(&s.name);
            self.dlg = Dlg::Export(kind);
            open_text(
                ui,
                &format!("Export the rules of \"{}\"", s.name),
                &self.on_there("Save as"),
                &path.display().to_string(),
                None,
                "Export",
            );
            ui.set_dlg_note(ss(
                "The name and rules only. Import the file on another device, in Playlists, Import, and the songs come from its library.",
            ));
            return;
        }
        let name = if kind == ExportKind::Queue {
            Some("Queue".to_string())
        } else {
            self.b.export_name()
        };
        let Some(name) = name else {
            return self
                .b
                .note("Pick a playlist, or open a list of songs, to export");
        };
        let path = self.b.default_export_path(&name);
        self.dlg = Dlg::Export(kind);
        open_text(
            ui,
            &format!("Export \"{name}\""),
            &self.on_there("Save as (M3U8)"),
            &path.display().to_string(),
            None,
            "Export",
        );
        ui.set_dlg_note(ss(
            "Local songs go in as their full paths. Songs on a server go in as server:// paths, which only PatinaPlayer reads back.",
        ));
    }

    /// An export through the system's save dialog: written to the cache,
    /// then copied wherever it's saved (Downloads, a cloud drive).
    pub(super) fn export_through_dialog(
        &mut self,
        hooks: &'static dyn platform::Hooks,
        kind: ExportKind,
    ) {
        if self.backup.is_some() {
            return self.b.note("A save dialog is open already");
        }
        let Some(f) = self.b.export_scratch(kind) else {
            return;
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let r = match hooks.save_file(&f.path, &f.file_name) {
                Picked::Path(p) => {
                    let mut m = format!("Exported {} as {}", f.what, p.display());
                    if !f.caveat.is_empty() {
                        m.push_str(". ");
                        m.push_str(&f.caveat);
                    }
                    Ok(Some(m))
                }
                Picked::Cancelled => Ok(None),
                Picked::Unavailable(why) => Err(why),
            };
            let _ = std::fs::remove_file(&f.path);
            let _ = tx.send(r);
        });
        self.backup = Some(rx);
    }

    /// Read an M3U, M3U8 or PLS file into a new playlist, or a smart
    /// playlist file into smart playlists: the system's file picker
    /// (DocumentsUI on Android), or a typed path where there isn't one.
    pub(super) fn import_playlist(&mut self, ui: &AppWindow) {
        if self.b.is_far() {
            return self.import_path_dialog(ui);
        }
        if self.import_pick.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(match platform::hooks() {
                Some(h) => h.pick_document(),
                None => pick_playlist_dialog(),
            });
        });
        self.import_pick = Some((rx, Instant::now()));
    }

    pub(super) fn import_path_dialog(&mut self, ui: &AppWindow) {
        self.dlg = Dlg::ImportPath;
        open_text(
            ui,
            "Import a playlist",
            &self.on_there("Path to an .m3u, .m3u8, .pls or .smart.toml file"),
            "~/",
            None,
            "Import",
        );
    }

    pub(super) fn poll_import_pick(&mut self, ui: &AppWindow) {
        let Some((rx, opened)) = &self.import_pick else {
            return;
        };
        let Ok(picked) = rx.try_recv() else { return };
        let quick = opened.elapsed() < Duration::from_millis(700) && platform::hooks().is_none();
        self.import_pick = None;
        match picked {
            Picked::Path(p) => {
                self.b.import_playlist_file(&p);
                // Android's picker copied it into the cache to be read.
                if platform::hooks().is_some() {
                    let _ = std::fs::remove_file(&p);
                }
            }
            Picked::Unavailable(why) => {
                self.b.note(why);
                self.import_path_dialog(ui);
            }
            Picked::Cancelled if quick => self.import_path_dialog(ui),
            Picked::Cancelled => {}
        }
    }
}
