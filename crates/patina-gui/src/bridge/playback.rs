//! The bottom bar: what's playing, the seek bar, and what shows the volume.

use super::*;

impl State {
    /// The seek bar stays where it was let go of until the player is there:
    /// for a moment it's still at the old place, and one on another device
    /// for longer.
    fn hold_seek(&mut self) {
        const WAIT: Duration = Duration::from_secs(2);
        /// Near enough to be there, and played on a little since.
        const NEAR: Duration = Duration::from_millis(600);
        let Some((song, to, since)) = self.seeking else {
            return;
        };
        // One on another device tells where it is now and then, and an
        // answer from before the seek can come after one from past it.
        let far = self.b.is_far();
        let passed = since.elapsed();
        let at = self.snap.position;
        let there = at + NEAR >= to && at <= to + passed + NEAR;
        if (there && !far) || passed > WAIT || self.snap.current != song {
            self.seeking = None;
        } else {
            let playing = far && self.snap.state == PlayState::Playing;
            self.snap.position = if playing { to + passed } else { to };
        }
    }

    pub(super) fn sync_playback(&mut self, ui: &AppWindow) {
        // Every tick: the stars follow the song, and synced lyrics the
        // position.
        ui.set_np_rating(self.b.playing_rating().map(i32::from).unwrap_or(-1));
        self.sync_lyrics(ui);
        self.follow_info(ui);
        if ui.get_song_shown() || ui.get_np_open() {
            self.sync_now_playing(ui);
        }
        self.sync_mini(ui);
        let s = &self.snap;
        let track = s.track.clone();
        ui.set_has_track(track.is_some());
        ui.set_playing(s.state == PlayState::Playing);
        ui.set_live(s.live);
        ui.set_sleep_label(ss(s.sleep.map(|t| t.short()).unwrap_or_default()));
        match &track {
            Some(t) => {
                ui.set_np_title(ss(t.display_title()));
                ui.set_np_sub(ss(if t.is_live() {
                    s.live_title.clone().unwrap_or_else(|| "Live radio".into())
                } else {
                    sub_line(t)
                }));
                let art = (!t.path.as_os_str().is_empty())
                    .then(|| self.art.get(Req::Track(t.path.clone()), LARGE))
                    .flatten();
                // Its colors and the backdrop are made from the small one,
                // which goes on showing until the big one is here.
                let fine = ui.window().scale_factor() > 1.2;
                let big = (art.is_some() && fine)
                    .then(|| self.art.get(Req::Track(t.path.clone()), HUGE))
                    .flatten();
                ui.set_np_has_art(art.is_some());
                ui.set_np_art(big.or_else(|| art.clone()).unwrap_or_default());
                self.np_cover = art;
                ui.set_badge(ss(t.badge()));
                let (bp, tone, tip) = match (&s.exclusive, &s.bit_perfect_refused) {
                    (Some(e), _) if e.exact => (
                        "BIT-PERFECT",
                        0,
                        format!("Bit-perfect to {} as {}", e.device, e.format),
                    ),
                    (Some(e), _) => (
                        "EXCLUSIVE",
                        1,
                        format!(
                            "Exclusive and unprocessed to {}, but the source isn't integer PCM",
                            e.device
                        ),
                    ),
                    (None, Some(r)) => ("NOT BIT-PERFECT", 2, r.clone()),
                    (None, None) => ("", 0, String::new()),
                };
                ui.set_bp_badge(ss(bp));
                ui.set_bp_tone(tone);
                ui.set_bp_tip(ss(tip));
                ui.set_limit_label(ss(if s.limiting_db >= 0.1 {
                    format!("LIM -{:.1} dB", s.limiting_db.min(99.9))
                } else {
                    String::new()
                }));
                match s.level {
                    Some(l) => {
                        ui.set_level_label(ss(l.short()));
                        ui.set_level_tip(ss(format!(
                            "Leveling {}. {}",
                            l.text(),
                            l.source.detail()
                        )));
                    }
                    None => {
                        ui.set_level_label(SharedString::new());
                        ui.set_level_tip(SharedString::new());
                    }
                }
            }
            None => {
                ui.set_np_title(SharedString::new());
                ui.set_np_sub(SharedString::new());
                ui.set_np_has_art(false);
                ui.set_badge(SharedString::new());
                ui.set_bp_badge(SharedString::new());
                ui.set_limit_label(SharedString::new());
                ui.set_level_label(SharedString::new());
            }
        }
        self.hold_seek();
        let s = &self.snap;
        // In whole pixels of the seek bar. Any change draws the window
        // again, and one too small to see did that 20 times a second.
        let pixels = (ui.get_seek_w() * ui.window().scale_factor()).max(100.0) as f64;
        ui.set_position(match s.duration {
            Some(d) if !d.is_zero() => {
                let at = (s.position.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0);
                ((at * pixels).floor() / pixels) as f32
            }
            _ => 0.0,
        });
        ui.set_elapsed(ss(if s.track.is_some() {
            fmt_duration(s.position)
        } else {
            String::new()
        }));
        ui.set_remaining(ss(match s.duration {
            Some(d) => format!("-{}", fmt_duration(d.saturating_sub(s.position))),
            None => String::new(),
        }));
        ui.set_shuffle(s.shuffle);
        ui.set_repeat(match s.repeat {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => 2,
        });
        ui.set_volume(s.volume as f32);
        self.sync_own_volume(ui);
        let s = &self.snap;
        ui.set_volume_locked(s.volume_locked);
        ui.set_muted(s.muted);
        ui.set_output_label(ss(s.output.clone().unwrap_or_default()));
        ui.set_guest_name(ss(self.home().guest_name().unwrap_or_default()));
        // Several at once have a button of their own.
        let one = s
            .cast
            .as_ref()
            .filter(|t| !patina_core::output_on::is_group(t));
        ui.set_casting(one.is_some());
        ui.set_cast_name(ss(one.map(|t| self.b.cast_name(t)).unwrap_or_default()));
        ui.set_resample_label(ss(s
            .resample
            .map(patina_core::browse::settings::resample_badge)
            .unwrap_or_default()));
        let podcast = s
            .track
            .as_ref()
            .is_some_and(|t| t.kind == MediaKind::Podcast);
        ui.set_speed_tempo(s.podcast_tempo as f32);
        ui.set_speed_trim(s.podcast_trim);
        ui.set_speed_label(ss(if podcast {
            let mut l = format!("{:.1}x", s.podcast_tempo);
            if s.podcast_trim {
                l.push_str(" trim");
            }
            l
        } else {
            String::new()
        }));
        let (line, warn) = if let Some(r) = &s.reconnect {
            let secs = r.at.saturating_duration_since(Instant::now()).as_secs();
            (
                format!(
                    "Connection lost, retrying in {secs} s (attempt {})",
                    r.attempt
                ),
                true,
            )
        } else if s.buffering {
            ("Buffering".to_string(), true)
        } else {
            (String::new(), false)
        };
        ui.set_status_line(ss(line));
        ui.set_status_warn(warn);
    }
}
