//! Search.

use super::*;

impl Browser {
    /// Open (or reuse) a search level. Returns the query already there.
    pub fn start_search(&mut self) -> String {
        far!(self, StartSearch {});
        if self.section.source_group().is_some()
            || matches!(
                self.section,
                Section::Queue
                    | Section::Settings
                    | Section::Eq
                    | Section::Amp
                    | Section::Downloads
                    | Section::Radio
                    | Section::Podcasts
                    | Section::MostListened
                    | Section::TopAlbums
                    | Section::TopArtists
                    | Section::ByMonth
            )
        {
            self.switch(Section::Songs);
        }
        let existing = match self.level().map(|l| &l.source) {
            Some(Source::Search(q)) => Some(q.clone()),
            _ => None,
        };
        if existing.is_none() {
            self.push(Source::Search(String::new()));
        }
        existing.unwrap_or_default()
    }

    pub fn in_search(&self) -> bool {
        matches!(self.level().map(|l| &l.source), Some(Source::Search(_)))
    }

    pub fn set_search(&mut self, q: &str) {
        far!(self, SetSearch { q: q.to_string() });
        if let Some(l) = self.level_mut()
            && let Source::Search(_) = l.source
        {
            l.source = Source::Search(q.to_string());
            l.offset = 0;
            l.selected = 0;
        }
        self.refresh_current();
        if let Some(l) = self.level_mut() {
            l.selected = l.snap(0, 1);
        }
    }
}
