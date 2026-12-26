//! Getting around in the Library and Record Wall layouts, which have no
//! sidebar: the sections as words, everything else in a menu, and the
//! Library, Up next and Lyrics tabs.

use super::*;
use patina_core::config::Layout;

/// What the page's own row of buttons shows. The rest go behind the dots.
const UP_FRONT: [&str; 11] = [
    "play",
    "shuffle",
    "sort",
    "mode",
    "view",
    "new",
    "new-smart",
    "subscribe",
    "smart-edit",
    "save-mix",
    "genre-mix",
];

/// Places that aren't in the sidebar.
pub(super) const OTHER_DEVICES: i32 = -1;
pub(super) const UP_NEXT: i32 = -2;
pub(super) const LYRICS: i32 = -3;

/// The places behind the dots that are in the sidebar's first group.
const APART: [Section; 2] = [Section::Queue, Section::Downloads];

impl State {
    pub(super) fn classic(&self) -> bool {
        self.b.config.appearance.layout == Layout::Classic
    }

    pub(super) fn sync_look(&mut self, ui: &AppWindow) {
        let look = self.b.config.appearance.layout.index();
        if ui.get_look() == look {
            return;
        }
        ui.set_look(look);
        ui.global::<Ui>().set_look(look);
        // The rows are another height, the buttons are sorted another way
        // and the colors come from somewhere else.
        self.rows_cache.clear();
        self.rows_sig = None;
        self.last_gen = u64::MAX;
        self.blur_key = None;
        ui.set_np_open(false);
        ui.invoke_scroll_top();
    }

    /// The page's actions: those to show, and those for the "…" menu.
    pub(super) fn split_actions(&self, all: Vec<(&'static str, String)>) -> (Actions, Actions) {
        if self.classic() {
            // Three fit on a phone; past that, two and the menu.
            let more = if all.len() > 3 {
                all[2..].to_vec()
            } else {
                Vec::new()
            };
            return (all, more);
        }
        // An album's page has a Play button of its own.
        let album = matches!(
            self.b.level().map(|l| &l.source),
            Some(Source::Album { .. })
        );
        all.into_iter()
            .filter(|(a, _)| !(album && *a == "play"))
            .partition(|(a, _)| UP_FRONT.contains(a))
    }

    /// What the library's own part of the sidebar has: all up to the
    /// first gap.
    fn library_sections(&self) -> Vec<Section> {
        let head = self.b.sidebar.iter().map_while(|e| match e {
            SideEntry::Section(s) => Some(*s),
            _ => None,
        });
        head.filter(|s| !APART.contains(s)).collect()
    }

    /// The words and the menu, from the sidebar's entries.
    pub(super) fn sync_places(&mut self, ui: &AppWindow) {
        let now = self.b.section;
        if self.classic() {
            // Kept for the layouts that have a Library tab.
            if self.library_sections().contains(&now) {
                self.library_section = now;
            }
            return;
        }
        if now != Section::Queue {
            self.page_before = now;
        }
        let mut in_library = false;
        let mut words = Vec::new();
        let mut places = Vec::new();
        if self.on_wall() {
            // The wall has no other word for it.
            if let Some(e) = self.side.row_data(0) {
                places.push(Place {
                    label: e.label,
                    icon: e.icon,
                    active: e.active,
                    at: 0,
                    ..Default::default()
                });
            }
            // Its player only has buttons for these where there's room.
            let icons = ui.global::<Icons>();
            for (label, icon, at, tab) in [
                ("Up next", icons.get_queue(), UP_NEXT, now == Section::Queue),
                (
                    "Lyrics",
                    icons.get_lyrics(),
                    LYRICS,
                    self.b.lyrics().is_some(),
                ),
            ] {
                places.push(Place {
                    label: ss(label),
                    icon,
                    active: tab,
                    at,
                    ..Default::default()
                });
            }
            places.push(other_devices(ui));
        }
        let mut last = Vec::new();
        // Up to the first gap are the library's own sections.
        let mut head = true;
        // The group being read, and whether its name is in already.
        let mut group: Option<&str> = None;
        let mut named = true;
        for (at, e) in self
            .side_map
            .iter()
            .zip(self.side.iter())
            .enumerate()
            .map(|(i, (t, e))| ((i, *t), e))
        {
            let (i, SideTarget::Core(j)) = at else {
                if e.kind == 3 {
                    head = false;
                    group = None;
                    named = true;
                } else if let SideTarget::Fold(l) = at.1 {
                    group = Some(l);
                    named = false;
                }
                continue;
            };
            let place = Place {
                kind: if e.kind == 4 { 4 } else { 0 },
                label: e.label.clone(),
                icon: e.icon.clone(),
                count: e.count.clone(),
                active: e.active,
                at: i as i32,
            };
            let section = match self.b.sidebar.get(j) {
                Some(SideEntry::Section(s)) => Some(*s),
                _ => None,
            };
            // Up next is a tab, and where music comes from is in the
            // source menu. An iPod is somewhere to look for music.
            if section == Some(Section::Ipod)
                || (head && !section.is_some_and(|s| APART.contains(&s)))
            {
                in_library |= section == Some(now);
                words.push(place);
            } else if section == Some(Section::Downloads) || (group.is_none() && !head) {
                last.push(place);
            } else if section != Some(Section::Queue) && group != Some("Sources") {
                if !named {
                    places.push(Place {
                        kind: 2,
                        label: ss(group.unwrap_or_default()),
                        ..Default::default()
                    });
                    named = true;
                }
                places.push(place);
            }
        }
        places.push(Place {
            kind: 2,
            label: ss("PatinaPlayer"),
            ..Default::default()
        });
        places.append(&mut last);
        if !self.on_wall() {
            places.push(other_devices(ui));
        }
        // Settings and the rest of the menu aren't the library: its tab
        // leads back out of them.
        if in_library {
            self.library_section = now;
        }
        ui.set_in_library(in_library);
        ui.set_at_word(words.iter().any(|w| w.active));
        update_model(&self.words, words);
        update_model(&self.places, places);
        let crumbs = self.b.crumbs();
        ui.set_up_to(ss(match crumbs.len() {
            0 | 1 => "",
            // A section's own name, without how it's sorted.
            2 => self.b.section.label(),
            n => &crumbs[n - 2],
        }));
    }

    /// One of the tabs: 0 Library, 1 Up next, 2 Lyrics. -1 shuts the one
    /// that's open, for whatever was there before it.
    pub(super) fn go_tab(&mut self, ui: &AppWindow, tab: i32) {
        ui.set_np_open(false);
        if tab == 2 {
            if self.b.lyrics().is_none() || self.b.lyrics_stale() {
                self.b.lyrics_show();
            }
            return;
        }
        let from_lyrics = self.b.lyrics().is_some();
        if from_lyrics {
            self.b.lyrics_hide();
        }
        let now = self.b.section;
        match tab {
            -1 if from_lyrics => {}
            -1 if now == Section::Queue => self.b.switch_soon(self.page_before),
            0 if now != self.library_section => self.b.switch_soon(self.library_section),
            // Library again, in it already: back out to the top.
            0 if !from_lyrics => self.b.pop_to(1),
            1 if now != Section::Queue => self.b.switch_soon(Section::Queue),
            _ => {}
        }
    }
}

/// The remote button's list, as a place.
fn other_devices(ui: &AppWindow) -> Place {
    Place {
        label: ss("Other devices"),
        icon: ui.global::<Icons>().get_remote(),
        at: OTHER_DEVICES,
        ..Default::default()
    }
}

pub(super) type Actions = Vec<(&'static str, String)>;

/// Set a model's rows, leaving the ones that are the same alone.
pub(super) fn update_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        return model.set_vec(rows);
    }
    for (i, r) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&r) {
            model.set_row_data(i, r);
        }
    }
}
