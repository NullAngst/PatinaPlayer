//! Keys that work everywhere: play, pause, skip, volume, seek.

use super::*;

impl App {
    /// Keys for Radio and Podcasts. True if the key was theirs.
    pub(super) fn media_key(&mut self, k: KeyEvent) -> bool {
        let src = self.b.level().map(|l| l.source.clone());
        let item = self.b.selected_item();
        match (src, k.code) {
            (Some(Source::Section(Section::Radio)), code) => match code {
                KeyCode::Char('N') => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::StationName { edit: None },
                        buf: String::new(),
                    }
                }
                KeyCode::Char('E' | 'D' | 'J' | 'K')
                    if matches!(
                        item,
                        Some(Item::Station {
                            server: Some(_),
                            ..
                        })
                    ) =>
                {
                    self.b
                        .note("Stations from a server are changed on the server");
                }
                KeyCode::Char('E') => {
                    if let Some(Item::Station { index, station, .. }) = item {
                        self.modal = Modal::Input {
                            purpose: InputPurpose::StationName { edit: Some(index) },
                            buf: station.name,
                        }
                    }
                }
                KeyCode::Char('D') => {
                    // At once; Ctrl+Z puts it back.
                    if let Some(Item::Station { index, .. }) = item {
                        self.b.delete_station(index);
                    }
                }
                KeyCode::Char('T') => {
                    if let Some(Item::Station { station, .. }) = item {
                        self.b.test_station(station.url);
                    }
                }
                KeyCode::Char(c @ ('J' | 'K')) => {
                    if let Some(Item::Station { index, .. }) = item {
                        self.b.move_station(index, if c == 'J' { 1 } else { -1 });
                    }
                }
                _ => return false,
            },
            (Some(Source::Section(Section::Podcasts)), code) => match code {
                KeyCode::Char('N') => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::FeedUrl,
                        buf: String::new(),
                    }
                }
                KeyCode::Char('D') => {
                    if let Some(Item::Podcast(p)) = item {
                        self.modal = Modal::Confirm {
                            msg: format!(
                                "Unsubscribe from \"{}\" and delete its downloads?",
                                p.title
                            ),
                            action: ConfirmAction::RemoveFeed(p.feed_url),
                        }
                    }
                }
                _ => return false,
            },
            (Some(Source::Section(Section::Downloads)), KeyCode::Char('W')) => {
                self.b.list_action(if self.b.cache_status.paused {
                    ListAction::ResumeDownloads
                } else {
                    ListAction::PauseDownloads
                });
            }
            (Some(Source::Section(Section::Downloads)), KeyCode::Char('C')) => {
                self.ask_clear_cache()
            }
            (Some(Source::Section(Section::Downloads)), KeyCode::Enter)
                if matches!(
                    item,
                    Some(Item::Action {
                        action: ListAction::ClearCache,
                        ..
                    })
                ) =>
            {
                self.ask_clear_cache();
            }
            (Some(Source::Section(Section::Downloads)), code)
                if matches!(item, Some(Item::Job(_) | Item::Pinned(_))) =>
            {
                match (item, code) {
                    (Some(Item::Job(j)), KeyCode::Char('w')) => self.b.toggle_job_pause(&j),
                    (Some(Item::Job(j)), KeyCode::Char('x') | KeyCode::Delete) => {
                        self.b.cancel_job(&j)
                    }
                    (Some(Item::Pinned(p)), KeyCode::Char('x' | 'd') | KeyCode::Delete) => {
                        self.b.unpin(p.pin.id)
                    }
                    _ => return false,
                }
            }
            (Some(Source::Podcast { .. } | Source::Section(Section::Downloads)), code) => {
                let Some(Item::Episode(e)) = item else {
                    return false;
                };
                match code {
                    KeyCode::Char('w') => self.b.toggle_download(&e),
                    KeyCode::Char('x') => self.b.delete_download(e.id),
                    KeyCode::Char('P') => self.b.toggle_played(&e),
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }
}
