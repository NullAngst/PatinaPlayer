//! Search: typing, the phone's search prompt, and the recent searches
//! kept in recent-searches.txt.

use super::*;

impl State {
    /// Keep a search among the recent ones: newest first, no repeats, at
    /// most [`RECENT_MAX`].
    pub(super) fn remember_search(&mut self, q: &str) {
        let q = q.trim();
        if q.chars().count() < 2 {
            return;
        }
        self.recent.retain(|r| !r.eq_ignore_ascii_case(q));
        self.recent.insert(0, q.to_string());
        self.recent.truncate(RECENT_MAX);
        save_recent(&self.recent);
        set_strings(&self.recent_model, self.recent.iter().map(ss));
    }

    /// Into the search box, from the keyboard. In Settings it finds a
    /// setting.
    pub(super) fn open_search(&mut self, ui: &AppWindow) {
        if self.b.section == Section::Settings {
            ui.set_np_open(false);
        } else {
            let q = self.b.start_search();
            ui.set_search_text(ss(q));
        }
        ui.invoke_focus_search();
    }

    /// A recent search picked under the search box: search for it again.
    pub(super) fn recent_search(&mut self, ui: &AppWindow, q: &str) {
        if !self.b.in_search() {
            self.b.start_search();
        }
        self.search_typed(ui, q);
    }

    pub(super) fn clear_recent(&mut self) {
        self.recent.clear();
        save_recent(&self.recent);
        set_strings(&self.recent_model, std::iter::empty());
    }

    /// The search box's text changed.
    pub(super) fn search_typed(&mut self, ui: &AppWindow, t: &str) {
        if ui.get_search_text().as_str() != t {
            ui.set_search_text(ss(t));
        }
        // In Settings, the box finds settings instead.
        if self.b.section == Section::Settings {
            return self.b.set_settings_filter(t.trim());
        }
        if t.trim().is_empty() {
            if self.b.in_search() {
                self.b.set_search("");
            }
        } else {
            if !self.b.in_search() {
                self.b.start_search();
            }
            self.b.set_search(t);
        }
    }

    /// Search dropped: the box emptied and the results closed.
    pub(super) fn search_cancel(&mut self, ui: &AppWindow) {
        ui.set_search_text(SharedString::new());
        self.b.set_settings_filter("");
        if self.b.in_search() {
            self.b.pop();
        }
    }

    /// Android: search in the system's own text box, the results updating
    /// below it as you type.
    pub(super) fn open_search_prompt(&mut self, ui: &AppWindow) {
        let Some(h) = platform::hooks() else { return };
        if self.search_prompt.is_some() {
            return;
        }
        self.prompt_seq += 1;
        let id = self.prompt_seq;
        let p = Prompt {
            title: "Search".into(),
            fields: vec![PromptField {
                label: "Artists, albums, songs".into(),
                value: ui.get_search_text().to_string(),
                secret: false,
            }],
            ok: "Done".into(),
            live: true,
            light: ui.global::<P>().get_light(),
            suggestions: self.recent.clone(),
            ..Default::default()
        };
        if h.prompt(id, &p) {
            self.search_prompt = Some(id);
        }
    }
}

/// How many recent searches are kept.
pub(super) const RECENT_MAX: usize = 8;

pub(super) fn recent_path() -> std::path::PathBuf {
    patina_core::config::data_dir().join("recent-searches.txt")
}

/// The recent searches, newest first: one a line.
pub(super) fn load_recent() -> Vec<String> {
    std::fs::read_to_string(recent_path())
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(RECENT_MAX)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn save_recent(v: &[String]) {
    let p = recent_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut t = v.join("\n");
    t.push('\n');
    if let Err(e) = std::fs::write(&p, t) {
        log::warn!("couldn't save recent searches to {}: {e}", p.display());
    }
}
