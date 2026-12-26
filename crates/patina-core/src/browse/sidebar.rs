//! The sidebar's entries, moving through them, and which groups are
//! folded.

use super::*;

impl Browser {
    pub fn rebuild_sidebar(&mut self) {
        self.build_sidebar();
        self.touch();
    }

    /// The sidebar again, for a change that only shows there (a server's
    /// status), so the open view isn't rebuilt with it.
    pub(crate) fn rebuild_sidebar_status(&mut self) {
        self.build_sidebar();
        self.touch_side();
    }

    pub(super) fn build_sidebar(&mut self) {
        let mut s: Vec<SideEntry> = Section::NUMBERED
            .iter()
            .map(|&x| SideEntry::Section(x))
            .collect();
        if self.lib.is_some() {
            s.push(SideEntry::Gap);
            s.push(SideEntry::Label("Listening"));
            s.extend(Section::STATS.iter().map(|&x| SideEntry::Section(x)));
            let favs = self.favorites();
            if !favs.is_empty() {
                s.push(SideEntry::Gap);
                s.push(SideEntry::Label("Favorites"));
                s.extend(favs.into_iter().map(|f| SideEntry::Favorite {
                    id: f.id,
                    label: f.label,
                    kind: f.kind,
                }));
            }
            let saved = self.saved_mixes();
            if !saved.is_empty() {
                s.push(SideEntry::Gap);
                s.push(SideEntry::Label("Mixes"));
                s.extend(saved.into_iter().map(|m| SideEntry::Mix {
                    id: m.id,
                    name: m.name,
                }));
            }
        }
        let sources = self
            .lib
            .as_ref()
            .and_then(|l| l.sources().ok())
            .unwrap_or_default();
        let mut entries: Vec<SideEntry> = sources
            .iter()
            .filter(|src| !crate::remote::is_remote(&src.root))
            .map(|src| SideEntry::Source {
                present: self.roots.present(&src.root),
                path: src.root.clone(),
                tracks: src.tracks,
                server: None,
            })
            .collect();
        if self.ipod_connected() {
            entries.push(SideEntry::Section(Section::Ipod));
        }
        // Each kind of source has its page, where its servers are set up.
        // Servers' songs are in Artists, Albums and the rest already.
        if self.lib.is_some() {
            entries.extend(Section::SOURCES.iter().map(|&x| SideEntry::Section(x)));
        }
        if !entries.is_empty() {
            s.push(SideEntry::Gap);
            s.push(SideEntry::Label("Sources"));
            s.extend(entries);
        }
        // Where music goes: Snapcast's rooms. A sink, not a source, though
        // its page can listen to a snapserver's streams too.
        if self.lib.is_some() {
            s.push(SideEntry::Gap);
            s.push(SideEntry::Label("Play on"));
            s.extend(Section::OUTPUTS.iter().map(|&x| SideEntry::Section(x)));
        }
        s.push(SideEntry::Gap);
        s.push(SideEntry::Section(Section::Eq));
        s.push(SideEntry::Section(Section::Amp));
        s.push(SideEntry::Section(Section::Settings));
        // On the same entry as before, if it's still there: a sync builds
        // this again and again while somebody moves through it.
        let was = self.sidebar.get(self.sidebar_sel).cloned();
        self.sidebar = s;
        let same = |w: SideEntry| self.sidebar.iter().position(|e| e.same_place(&w));
        match was.and_then(same) {
            Some(i) => self.sidebar_sel = i,
            None => self.sync_sidebar_sel(),
        }
    }

    pub(super) fn sync_sidebar_sel(&mut self) {
        if let Some(i) = self
            .sidebar
            .iter()
            .position(|e| *e == SideEntry::Section(self.section))
        {
            self.sidebar_sel = i;
        }
    }

    /// Move the sidebar selection to the next selectable entry, opening it.
    pub fn sidebar_move(&mut self, d: isize) {
        let n = self.sidebar.len() as isize;
        let mut i = self.sidebar_sel as isize;
        loop {
            i += d;
            if !(0..n).contains(&i) {
                return;
            }
            if matches!(
                self.sidebar[i as usize],
                SideEntry::Section(_)
                    | SideEntry::Source { .. }
                    | SideEntry::Mix { .. }
                    | SideEntry::Favorite { .. }
            ) {
                break;
            }
        }
        // Moving onto a saved mix or a favorite selects it; Enter opens
        // it. (A favorite moved by J and K stays put this way.)
        if matches!(
            self.sidebar[i as usize],
            SideEntry::Mix { .. } | SideEntry::Favorite { .. }
        ) {
            self.sidebar_sel = i as usize;
            self.touch();
            return;
        }
        self.activate_sidebar(i as usize);
    }

    /// Open a sidebar entry. A source opens its folder tree under Folders.
    pub fn activate_sidebar(&mut self, index: usize) {
        if self.far.is_some() {
            if let Some(entry) = self.sidebar.get(index).cloned() {
                self.sidebar_sel = index;
                self.ask::<()>(far::Cmd::ActivateSidebar { entry });
            }
            return;
        }
        match self.sidebar.get(index).cloned() {
            Some(SideEntry::Section(s)) => self.switch_soon(s),
            Some(SideEntry::Source { path, .. }) => {
                self.switch(Section::Folders);
                if let Some(stack) = self.stacks.get_mut(&Section::Folders) {
                    stack.truncate(1);
                }
                self.push(Source::Folder(path));
                self.sidebar_sel = index;
            }
            Some(SideEntry::Mix { id, .. }) => {
                self.sidebar_sel = index;
                self.play_saved_mix(id);
            }
            Some(SideEntry::Favorite { id, .. }) => {
                if let Some(f) = self.favorites().into_iter().find(|f| f.id == id) {
                    self.open_favorite(&f);
                }
                self.sidebar_sel = index;
            }
            _ => return,
        }
        self.touch();
    }

    /// Fold a sidebar group to its heading, or open it, and keep it so.
    pub fn set_sidebar_folded(&mut self, folded: Vec<String>) {
        far!(self, SetSidebarFolded { folded });
        let arr: toml_edit::Array = folded.iter().map(String::as_str).collect();
        if let Err(e) = config::set_value(&self.config_path, "appearance", "sidebar_folded", arr) {
            self.error(format!("couldn't save the sidebar: {e}"));
        }
        self.config.appearance.sidebar_folded = Some(folded);
        self.touch();
    }

    pub fn set_sidebar(&mut self, landscape: bool, fold: bool) {
        far!(self, SetSidebar { landscape, fold });
        let mode = if fold {
            config::SidebarMode::Folded
        } else {
            config::SidebarMode::Expanded
        };
        if let Err(e) = self.save_sidebar(landscape, mode) {
            self.error(format!("couldn't save the sidebar setting: {e}"));
        }
        self.refresh_section(Section::Settings);
        self.touch();
    }

    pub(super) fn save_sidebar(
        &mut self,
        landscape: bool,
        mode: config::SidebarMode,
    ) -> Result<(), String> {
        let key = if landscape {
            "sidebar_landscape"
        } else {
            "sidebar_portrait"
        };
        config::set_value(&self.config_path, "appearance", key, mode.as_str())
            .map_err(|e| e.to_string())?;
        if landscape {
            self.config.appearance.sidebar_landscape = mode;
        } else {
            self.config.appearance.sidebar_portrait = mode;
        }
        Ok(())
    }
}
