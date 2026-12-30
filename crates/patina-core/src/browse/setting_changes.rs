//! What changing a setting does: the config file written, the part of
//! the app it touches told.

use super::*;

impl Browser {
    /// Apply a change from the Settings view: write it to config.toml
    /// (comments kept) and put it into effect now where that's possible.
    pub fn change_setting(&mut self, key: &Key, change: Change) {
        far!(
            self,
            ChangeSetting {
                key: key.clone(),
                change
            }
        );
        if key.is_eq() {
            return self.change_eq(key, change);
        }
        if key.is_amp() {
            return self.change_amp(key, change);
        }
        let Some(row) = self.settings_row(key) else {
            return;
        };
        if let Some(why) = row.disabled {
            return self.note(why);
        }
        if *key == Key::MeasureLibrary {
            return self.toggle_measure_library();
        }
        if *key == Key::LastFmLink {
            return self.lastfm_link();
        }
        // Buttons on the Sources pages.
        match key {
            Key::BackupLibrary => return self.backup_library(None),
            Key::SnapRefresh => return self.refresh_snap_rooms(),
            Key::SnapListen(id) => {
                let id = id.clone();
                return self.snap_listen(&id);
            }
            Key::PlexSignIn => return self.plex_sign_in(),
            Key::ShowOut(id) => return self.show_out(id),
            Key::EndGuest => return self.end_guest(),
            _ => {}
        }
        let Some(new) = settings::stepped(&row.control, &change) else {
            return;
        };
        let path = self.config_path.clone();
        let res: Result<(), String> = (|| {
            let w = |r: Result<bool, config::ConfigError>| r.map(|_| ()).map_err(|e| e.to_string());
            match (key, &new) {
                (Key::Watch, Control::Toggle(on)) => {
                    w(config::set_value(&path, "library", "watch", *on))?;
                    self.config.library.watch = *on;
                    self.apply_folders();
                }
                (Key::LeaveOut, Control::Text { value, .. }) => {
                    let lines = crate::library::left_out::parse(value);
                    self.set_left_out(lines).map_err(|e| e.to_string())?;
                }
                (Key::Scope, Control::Choice { options, index }) => {
                    let pick = crate::library::scope::Pick::from_config(&options[*index].0);
                    self.set_scope(pick);
                }
                (Key::SourceOrder, Control::Text { value, .. }) => {
                    let order = crate::library::scope::parse_order(value);
                    let order = if order.is_empty() {
                        crate::library::scope::default_order()
                    } else {
                        order
                    };
                    w(config::set_value(
                        &path,
                        "library",
                        "source_order",
                        order.join(", "),
                    ))?;
                    self.config.library.source_order = order;
                    self.scope_changed();
                }
                (Key::Theme, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "appearance", "theme", v.as_str()))?;
                    self.config.appearance.theme = v.parse().unwrap_or_default();
                }
                (Key::Visualizer, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(
                        &path,
                        "appearance",
                        "visualizer",
                        v.as_str(),
                    ))?;
                    self.config.appearance.visualizer = v.parse().unwrap_or_default();
                }
                (Key::MinimalDriving, Control::Toggle(on)) => {
                    w(config::set_value(
                        &path,
                        "appearance",
                        "minimal_driving",
                        *on,
                    ))?;
                    self.config.appearance.minimal_driving = *on;
                }
                (Key::MinimalUi, Control::Toggle(on)) => {
                    w(config::set_value(&path, "appearance", "minimal", *on))?;
                    self.config.appearance.minimal = *on;
                }
                (Key::Layout, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "appearance", "layout", v.as_str()))?;
                    self.config.appearance.layout = v.parse().unwrap_or_default();
                }
                (k, Control::Choice { options, index }) if *k == MINI_PLAYER => {
                    let v = &options[*index].0;
                    let v = v.as_str();
                    w(config::set_value(&path, "appearance", "mini_player", v))?;
                    self.config.appearance.mini_player = v.parse().unwrap_or_default();
                }
                (k, Control::Number { value, .. }) if *k == MOST_ROOMS => {
                    w(self.set_most_rooms(*value as usize))?;
                }
                (Key::CoverAccent, Control::Toggle(on)) => {
                    w(config::set_value(&path, "appearance", "cover_accent", *on))?;
                    self.config.appearance.cover_accent = *on;
                }
                (Key::Backdrop, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(
                        &path,
                        "appearance",
                        "backdrop",
                        v.as_str(),
                    ))?;
                    self.config.appearance.backdrop = v.parse().unwrap_or_default();
                }
                (Key::BackdropStrength, Control::Number { value, .. }) => {
                    w(config::set_value(
                        &path,
                        "appearance",
                        "backdrop_strength",
                        *value,
                    ))?;
                    self.config.appearance.backdrop_strength = (*value).clamp(10, 100) as u8;
                }
                (
                    Key::SidebarLandscape | Key::SidebarPortrait,
                    Control::Choice { options, index },
                ) => {
                    let mode: config::SidebarMode = options[*index].0.parse().unwrap_or_default();
                    self.save_sidebar(*key == Key::SidebarLandscape, mode)?;
                }
                (Key::ServerExtras(name), Control::Toggle(on)) => {
                    let mut list = self.config.servers.clone();
                    if let Some(sc) = list.iter_mut().find(|s| &s.name == name) {
                        sc.extras = *on;
                    }
                    w(config::set_servers(&path, &list))?;
                    self.config.servers = list;
                    // The server reconnects with them on or off.
                    if let Some(r) = &self.remote {
                        r.set_servers(self.config.servers.clone());
                    }
                }
                (Key::SnapClient(id), Control::Toggle(on)) => self.set_snap_room(id, *on),
                (Key::SnapVolume(id), Control::Number { value, .. }) => {
                    self.set_snap_volume(id, *value)
                }
                (Key::ServerStream(name), Control::Choice { options, index }) => {
                    let (stream, kbps) = settings::parse_stream(&options[*index].0);
                    let mut list = self.config.servers.clone();
                    if let Some(sc) = list.iter_mut().find(|s| &s.name == name) {
                        sc.stream = stream;
                        if let Some(k) = kbps {
                            sc.bitrate = k;
                        }
                    }
                    w(config::set_servers(&path, &list))?;
                    self.config.servers = list;
                    if let Some(r) = &self.remote {
                        r.set_servers(self.config.servers.clone());
                    }
                }
                (Key::StartVolume, Control::Number { value, .. }) => {
                    w(config::set_value(&path, "playback", "volume", *value))?;
                    self.config.playback.volume = *value as u8;
                }
                (Key::FadeMs, Control::Number { value, .. }) => {
                    w(config::set_value(&path, "playback", "fade_ms", *value))?;
                    self.config.playback.fade_ms = *value as u32;
                    self.player.send(Command::SetFadeMs(*value as u32));
                }
                (Key::Backend, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "output", "backend", v.as_str()))?;
                    self.config.output.backend = v.parse().unwrap_or_default();
                    self.refresh_outputs();
                    self.drop_foreign_device().map_err(|e| e.to_string())?;
                    self.apply_output();
                }
                (Key::Device, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "output", "device", v.as_str()))?;
                    self.config.output.device = (!v.is_empty()).then(|| v.clone());
                    self.apply_output();
                }
                (Key::OutRate, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    match v.parse::<i64>() {
                        Ok(r) => w(config::set_value(&path, "output", "rate", r))?,
                        Err(_) => w(config::set_value(&path, "output", "rate", "match"))?,
                    }
                    self.config.output.rate = v.parse().unwrap_or(0);
                    self.apply_output_format();
                }
                (Key::Resampler, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "output", "resampler", v.as_str()))?;
                    self.config.output.resampler = v.parse().unwrap_or_default();
                    self.apply_output_format();
                }
                (Key::OutFormat, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "output", "format", v.as_str()))?;
                    self.config.output.format = v.parse().unwrap_or_default();
                    self.apply_output_format();
                }
                (Key::Dither, Control::Toggle(on)) => {
                    w(config::set_value(&path, "output", "dither", *on))?;
                    self.config.output.dither = *on;
                    self.apply_output_format();
                }
                (Key::Crossfade, Control::Number { value, .. }) => {
                    let ms = (*value * 100) as u32;
                    w(config::set_value(
                        &path,
                        "output",
                        "crossfade_ms",
                        ms as i64,
                    ))?;
                    self.config.output.crossfade_ms = ms;
                    self.player.send(Command::SetCrossfade(ms));
                }
                (Key::BufferMs, Control::Number { value, .. }) => {
                    w(config::set_value(&path, "output", "buffer_ms", *value))?;
                    self.config.output.buffer_ms = *value as u32;
                    self.apply_output();
                }
                (Key::BitPerfect, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(
                        &path,
                        "output",
                        "bit_perfect",
                        v.as_str(),
                    ))?;
                    self.config.output.bit_perfect = v.parse().unwrap_or_default();
                    self.apply_bit_perfect();
                }
                (Key::BitPerfectDevice, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(
                        &path,
                        "output",
                        "bit_perfect_device",
                        v.as_str(),
                    ))?;
                    self.config.output.bit_perfect_device = (!v.is_empty()).then(|| v.clone());
                    self.apply_bit_perfect();
                }
                (Key::LyricsOnline, Control::Toggle(on)) => {
                    w(config::set_value(&path, "lyrics", "online", *on))?;
                    self.config.lyrics.online = *on;
                }
                (Key::LyricsCenter, Control::Toggle(on)) => {
                    w(config::set_value(&path, "lyrics", "center", *on))?;
                    self.config.lyrics.center = *on;
                }
                (Key::PodcastSpeed, Control::Number { value, scale, .. }) => {
                    let t = *value as f64 / *scale as f64;
                    self.set_podcast_playback(t, self.podcast_trim);
                }
                (Key::PodcastTrim, Control::Toggle(on)) => {
                    self.set_podcast_playback(self.podcast_tempo, *on);
                }
                (Key::GenreMatch, _) => self.change_mix_setting(key, &new)?,
                (
                    Key::LastFmKey
                    | Key::LastFmSecret
                    | Key::Scrobble
                    | Key::ScrobbleRadio
                    | Key::LoveStars
                    | Key::ServerScrobble(_)
                    | Key::ServerListenBrainz(_)
                    | Key::LbToken
                    | Key::LbUrl
                    | Key::LbScrobble,
                    _,
                ) => self.change_lastfm_setting(key, &new)?,
                (Key::IpodFormat, _) => self.change_ipod_setting(&new)?,
                (Key::CastSnapcast, _) => self.change_cast_setting(&new)?,
                (
                    Key::RemoteEnabled
                    | Key::PlayHere
                    | Key::PlayerName
                    | Key::ControlOnStart
                    | Key::RemoteStream
                    | Key::RemotePause,
                    _,
                ) => self.change_remote_setting(key, &new)?,
                (Key::CaFile | Key::TrustPhoneCerts, _) => {
                    self.change_connection_setting(key, &new)?
                }
                (Key::Limiter | Key::LimiterCeiling, _) => self.change_limiter(key, &new)?,
                (
                    Key::ChannelOn
                    | Key::ChannelMono
                    | Key::ChannelWidth
                    | Key::ChannelCrossfeed
                    | Key::ChannelBalance,
                    _,
                ) => self.change_channel(key, &new)?,
                (Key::Tray, Control::Toggle(on)) => {
                    w(config::set_value(&path, "desktop", "tray", *on))?;
                    self.config.desktop.tray = *on;
                }
                (Key::CloseToTray, Control::Toggle(on)) => {
                    w(config::set_value(&path, "desktop", "close_to_tray", *on))?;
                    self.config.desktop.close_to_tray = *on;
                }
                (Key::MenuEntry, Control::Toggle(on)) => {
                    if *on {
                        crate::menu_entry::add()
                    } else {
                        crate::menu_entry::remove()
                    }
                    .map_err(|e| format!("The app menu: {e}"))?;
                    w(config::set_value(&path, "desktop", "menu_entry", *on))?;
                    self.config.desktop.menu_entry = *on;
                }
                (Key::Display, Control::Choice { options, index }) => {
                    let v = &options[*index].0;
                    w(config::set_value(&path, "desktop", "display", v.as_str()))?;
                    self.config.desktop.x11 = v == "x11";
                    self.note("The window opens this way from the next time the app starts");
                }
                (
                    Key::LevelMode
                    | Key::LevelTarget
                    | Key::LevelFallback
                    | Key::ClipGuard
                    | Key::LiveMusic
                    | Key::LiveRadio,
                    _,
                ) => self.change_level_setting(key, &new)?,
                (
                    Key::CacheSize
                    | Key::Prefetch
                    | Key::PrefetchAmount
                    | Key::PauseMetered
                    | Key::CacheFormat,
                    _,
                ) => self.change_cache_setting(key, &new)?,
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = res {
            self.error(format!("couldn't save the setting: {e}"));
        }
        self.sync_settings();
    }
}
