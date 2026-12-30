//! Your radio stations: saving, deleting, reordering and testing them.

use super::*;

impl Browser {
    pub(super) fn save_stations(&mut self) {
        if let Err(e) = config::set_stations(&self.config_path, &self.stations) {
            self.error(format!("couldn't save stations: {e}"));
        }
        self.refresh_section(Section::Radio);
        self.sync_settings();
    }

    /// Add a station, or replace station `edit`. Tests it straight away.
    pub fn save_station(&mut self, edit: Option<usize>, name: &str, url: &str) {
        if self.far.is_some() {
            let was = edit
                .and_then(|i| self.stations.get(i))
                .map(|s| s.url.clone());
            let (name, url) = (name.to_string(), url.to_string());
            return self.ask(far::Cmd::SaveStation {
                edit,
                was,
                name,
                url,
            });
        }
        let (name, url) = (name.trim(), url.trim());
        if name.is_empty() || url.is_empty() {
            return self.error("A station needs a name and a URL");
        }
        let st = Station {
            name: name.to_string(),
            url: url.to_string(),
        };
        match edit {
            Some(i) if i < self.stations.len() => {
                let was = std::mem::replace(&mut self.stations[i], st).url;
                if was != url {
                    // One at the old address keeps it as well.
                    let both = self.stations.iter().any(|s| s.url == was);
                    crate::station_art::moved(&was, url, both);
                }
            }
            _ => self.stations.push(st),
        }
        self.save_stations();
        self.test_station(url.to_string());
    }

    pub fn delete_station(&mut self, i: usize) {
        if self.far.is_some() {
            let was = self.stations.get(i).map(|s| s.url.clone());
            return self.ask(far::Cmd::DeleteStation { i, was });
        }
        if i < self.stations.len() {
            let station = self.stations.remove(i);
            self.save_stations();
            self.offer_undo(
                format!("Deleted the station \"{}\"", station.name),
                undo::Undo::Station { index: i, station },
            );
        }
    }

    /// Move station `i` by `delta`. Returns its new index.
    pub fn move_station(&mut self, i: usize, delta: isize) -> usize {
        if self.far.is_some() {
            let was = self.stations.get(i).map(|s| s.url.clone());
            return self.ask(far::Cmd::MoveStation { i, delta, was });
        }
        let n = self.stations.len();
        let Some(to) = i.checked_add_signed(delta).filter(|to| i.max(*to) < n) else {
            return i;
        };
        self.stations.swap(i, to);
        self.save_stations();
        if let Some(l) = self.level_mut() {
            l.selected = to;
        }
        to
    }

    /// Resolve and open a station in the background; the result arrives
    /// through [`poll`](Self::poll) as a note and in `checks`.
    pub fn test_station(&mut self, url: String) {
        far!(self, TestStation { url });
        self.note(format!("Testing {url}"));
        let tx = self.check_tx.clone();
        std::thread::spawn(move || {
            let summary = match crate::radio::check(&url) {
                Ok(c) => c.summary(),
                Err(e) => format!("Not working: {e}"),
            };
            let _ = tx.send((url, summary));
        });
    }
}
