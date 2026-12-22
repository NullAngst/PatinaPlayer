//! The bottom bar: what's playing, the seek bar, and the volume.

use super::*;

impl State {
    pub(super) fn sync_playback(&mut self, ui: &AppWindow) {
        // Every tick: the stars follow the song, and synced lyrics the
        // position.
        ui.set_np_rating(self.b.playing_rating().map(i32::from).unwrap_or(-1));
        self.sync_lyrics(ui);
        self.follow_info(ui);
        if ui.get_np_open() {
            self.sync_now_playing(ui);
        }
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
                ui.set_np_has_art(art.is_some());
                ui.set_np_art(art.unwrap_or_default());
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
        let s = &self.snap;
        ui.set_position(match s.duration {
            Some(d) if !d.is_zero() => {
                (s.position.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0) as f32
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
        let shown = self.system_volume().unwrap_or(self.snap.volume as f32);
        let s = &self.snap;
        ui.set_volume(shown);
        ui.set_volume_locked(s.volume_locked);
        ui.set_muted(s.muted);
        ui.set_output_label(ss(s.output.clone().unwrap_or_default()));
        ui.set_casting(s.cast.is_some());
        ui.set_cast_name(ss(s
            .cast
            .as_ref()
            .map(|t| self.b.cast_name(t))
            .unwrap_or_default()));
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

    /// The system's media volume, where the app's volume is that one (a
    /// phone): read a few times a second, so the volume buttons show on
    /// the slider. None on the desktop, while casting or controlling
    /// another player (the slider is the other device's), and with
    /// bit-perfect's fixed volume.
    pub(super) fn system_volume(&mut self) -> Option<f32> {
        if self.snap.volume_locked || self.snap.cast.is_some() || self.b.is_far() {
            return None;
        }
        let now = Instant::now();
        if self
            .sys_volume_at
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(250))
        {
            self.sys_volume_at = Some(now);
            self.sys_volume = platform::system_volume();
        }
        let v = self.sys_volume?;
        // The app's own volume steps aside, at 100%. Its old setting goes
        // into the system's once, so nothing gets louder for it. Only once
        // the player has its output, so its volume is the saved one.
        if !self.sys_volume_moved && self.snap.output.is_some() {
            self.sys_volume_moved = true;
            if self.snap.volume < 0.999 {
                let moved = v * self.snap.volume as f32;
                platform::set_system_volume(moved);
                self.sys_volume = Some(moved);
                self.b.player.send(Command::SetVolume(1.0));
            }
        }
        Some(self.sys_volume.unwrap_or(v))
    }

    /// The volume the slider shows.
    pub(super) fn volume_now(&mut self) -> f64 {
        self.system_volume()
            .map(f64::from)
            .unwrap_or(self.snap.volume)
    }

    /// The slider moved (or + and -): the system's media volume on a
    /// phone, the app's own elsewhere.
    pub(super) fn set_volume(&mut self, v: f64) {
        if self.system_volume().is_some() {
            platform::set_system_volume(v as f32);
            self.sys_volume = Some(v as f32);
            self.sys_volume_at = Some(Instant::now());
            if self.snap.volume < 0.999 {
                self.sys_volume_moved = true;
                self.b.player.send(Command::SetVolume(1.0));
            }
        } else {
            self.b.player.send(Command::SetVolume(v));
        }
    }
}
