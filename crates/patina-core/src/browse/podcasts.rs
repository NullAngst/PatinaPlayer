//! Podcasts: subscriptions, episode downloads, played marks and playback
//! speed.

use super::*;

impl Browser {
    pub fn subscribe(&mut self, url: &str) {
        far!(
            self,
            Subscribe {
                url: url.to_string()
            }
        );
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        if self.feeds.contains(&url) {
            return self.note("Already subscribed");
        }
        match config::edit_podcast_feed(&self.config_path, &url, true) {
            Ok(_) => {
                self.feeds.push(url);
                if let Some(pod) = &self.pod {
                    pod.set_feeds(self.feeds.clone());
                }
                self.sync_settings();
                self.note("Subscribed. Fetching the feed…");
            }
            Err(e) => self.error(format!("couldn't save the feed: {e}")),
        }
    }

    pub fn unsubscribe(&mut self, url: &str) {
        far!(
            self,
            Unsubscribe {
                url: url.to_string()
            }
        );
        if url.starts_with(crate::remote::SCHEME) {
            return self.note("That podcast comes from your server; unsubscribe from it there");
        }
        match config::edit_podcast_feed(&self.config_path, url, false) {
            Ok(_) => {
                self.feeds.retain(|f| f != url);
                if let Some(lib) = &self.lib
                    && let Err(e) = crate::podcast::delete_downloads_of(lib, url)
                {
                    self.error(format!("couldn't delete its downloads: {e}"));
                }
                if let Some(pod) = &self.pod {
                    pod.set_feeds(self.feeds.clone());
                }
                self.sync_settings();
                if let Some(stack) = self.stacks.get_mut(&Section::Podcasts) {
                    stack.truncate(1);
                }
                self.refresh_section(Section::Downloads);
                self.note("Unsubscribed");
            }
            Err(e) => self.error(format!("couldn't save: {e}")),
        }
    }

    /// Start a download, or cancel the one running or queued.
    pub fn toggle_download(&mut self, e: &EpisodeRow) {
        far!(self, ToggleDownload { e: e.clone() });
        let Some(cache) = &self.cache else {
            return self.error("Downloads need the library");
        };
        if self.cache_status.episodes.remove(&e.id).is_some() {
            cache.cancel_episode(e.id);
            self.note("Download cancelled");
        } else if e.download.is_some() {
            self.note("Already downloaded");
        } else {
            cache.download_episode(e.id);
            self.cache_status
                .episodes
                .insert(e.id, crate::cache::EpisodeState::Queued);
            self.note(format!("Downloading \"{}\"", e.title));
        }
        self.refresh_section(Section::Downloads);
        self.touch();
    }

    /// Where an episode's download stands, if it's queued or running.
    pub fn episode_download(&self, id: i64) -> Option<crate::cache::EpisodeState> {
        self.cache_status.episodes.get(&id).copied()
    }

    pub fn delete_download(&mut self, id: i64) {
        far!(self, DeleteDownload { id });
        if let Some(lib) = &self.lib {
            match crate::podcast::delete_download(lib, id) {
                Ok(()) => self.note("Download deleted"),
                Err(err) => self.error(err.to_string()),
            }
        }
        self.refresh_or_stale(Section::Podcasts);
        self.refresh_section(Section::Downloads);
    }

    pub fn toggle_played(&mut self, e: &EpisodeRow) {
        far!(self, TogglePlayed { e: e.clone() });
        if let Some(lib) = &self.lib
            && let Err(err) = lib.set_episode_played(e.id, !e.played)
        {
            self.error(err.to_string());
        }
        if self.section != Section::Podcasts {
            self.refresh_current();
        }
        self.refresh_or_stale(Section::Podcasts);
    }

    pub fn set_podcast_playback(&mut self, tempo: f64, trim: bool) {
        far!(self, SetPodcastPlayback { tempo, trim });
        let tempo = ((tempo * 10.0).round() / 10.0).clamp(0.5, 3.0);
        self.player.send(Command::SetPodcastPlayback {
            tempo,
            trim_silence: trim,
        });
        self.podcast_tempo = tempo;
        self.podcast_trim = trim;
        if let Err(e) = config::set_podcast_playback(&self.config_path, tempo, trim) {
            self.error(format!("couldn't save to the config: {e}"));
        }
        self.sync_settings();
        self.touch();
    }

    pub fn nudge_tempo(&mut self, d: f64) {
        far!(self, NudgeTempo { d });
        let t = self.podcast_tempo + d;
        self.set_podcast_playback(t, self.podcast_trim);
        let t = self.podcast_tempo;
        self.note(format!("Podcast speed {t:.1}x"));
    }

    pub fn toggle_trim(&mut self) {
        far!(self, ToggleTrim {});
        let trim = !self.podcast_trim;
        self.set_podcast_playback(self.podcast_tempo, trim);
        self.note(if trim {
            "Silence trimming on (podcasts)"
        } else {
            "Silence trimming off"
        });
    }
}
