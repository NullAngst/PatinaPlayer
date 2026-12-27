//! The cover backdrop and the cover accent.

use super::*;

impl State {
    /// The playing song's cover, blurred, for the backdrop, made again
    /// when the song or its cover changes.
    pub(super) fn sync_backdrop(&mut self, ui: &AppWindow) {
        if self
            .driving
            .1
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.driving = (platform::driving(), Some(Instant::now()));
        }
        let look = &self.b.config.appearance;
        let drive = look.minimal_driving && self.driving.0;
        ui.set_minimal(look.minimal || drive);
        if ui.get_drive() != drive {
            ui.set_drive(drive);
            // Full app lasts until driving ends; the next drive starts on
            // the Drive screen again.
            ui.set_drive_hidden(false);
        }
        ui.set_backdrop(look.backdrop.index());
        ui.set_backdrop_strength(f32::from(look.backdrop_strength) / 100.0);
        let layout = look.layout;
        // The Library layout is always on the cover, and it and the Record
        // Wall take their colors from it. Not in the pastel themes: whoever
        // picked those wants the pink, whatever's playing.
        let room = layout == patina_core::config::Layout::Library;
        let own_look = layout == patina_core::config::Layout::Classic;
        let wall = layout == patina_core::config::Layout::RecordWall;
        let want_blur = !own_look || look.backdrop != patina_core::config::Backdrop::Off;
        let want_accent = if own_look {
            look.cover_accent
        } else {
            !look.theme.is_kawaii()
        };
        // The Minimal Mini Player is one color, over all of the window.
        let flat = look.mini_player == patina_core::config::MiniLook::Minimal;
        ui.set_mini_flat(flat);
        let flat = flat && ui.get_mini_view();
        let own = ui.global::<P>().get_own();
        let theirs = own.clone();
        let own = if wall { wall_colors::black(&own) } else { own };
        let bg = own.bg;
        // An album open on the wall turns the page its cover's color.
        let hero = ui.get_hero();
        let open = wall && hero.show && !ui.get_np_open();
        let poster = open.then(|| (self.level_key.clone(), hero.has_art));
        let flags = (
            want_blur,
            want_accent,
            bg.as_argb_encoded(),
            look.backdrop_strength,
            layout.index(),
            flat,
        );
        // An open album's page on the wall is in its own cover's color.
        let everywhere =
            !flat && (room || look.backdrop == patina_core::config::Backdrop::Everywhere && !open);
        ui.global::<P>()
            .set_wash(everywhere && ui.get_np_has_blur());
        let has = ui.get_np_has_art();
        let key = Some((self.playing_path(), has));
        if key == self.blur_key && flags == self.look_flags && poster == self.poster {
            return;
        }
        // The next song's cover isn't read yet: the last one's colors stay
        // until it is, or the whole window would flash the theme's between
        // every two songs.
        let loading = !has
            && self
                .playing_path()
                .is_some_and(|p| self.art.loading(&Req::Track(p), LARGE));
        if loading && self.blur_key.is_some() && flags == self.look_flags && poster == self.poster {
            return;
        }
        self.blur_key = key;
        self.look_flags = flags;
        self.poster = poster;
        let art = self.np_cover.clone().filter(|_| has);
        let img = art.as_ref().filter(|_| want_blur).and_then(blurred);
        let veil = img.as_ref().map_or(0.0, |i| {
            wash_veil(i, f32::from(look.backdrop_strength) / 100.0, bg, own.muted)
        });
        ui.global::<P>().set_wash_veil(veil);
        ui.set_np_has_blur(img.is_some());
        ui.set_np_blur(img.unwrap_or_default());
        ui.global::<P>()
            .set_wash(everywhere && ui.get_np_has_blur());
        let tint = ui.global::<Tint>();
        let theme = look.theme;
        match art
            .as_ref()
            .filter(|_| want_accent)
            .and_then(|a| accent_of(a, luminance(bg) < 0.5))
        {
            Some((c, on)) => {
                tint.set_c(c);
                tint.set_on_c(on);
                tint.set_on(true);
                // The pastel themes are their colors, and true black is
                // there to be black: only the accent changes on those.
                let greys = !theme.is_kawaii() && theme != Theme::Oled;
                ui.global::<P>()
                    .set_cover(cover_palette::from_cover(&own, c, on, greys && !wall));
                ui.global::<P>().set_from_cover(!own_look);
            }
            None => {
                tint.set_on(false);
                ui.global::<P>().set_cover(own.clone());
                ui.global::<P>().set_from_cover(wall);
            }
        }
        if wall {
            let ink = ui.global::<WallInk>();
            ink.set_ground(own.bg);
            ink.set_text(own.text);
            ink.set_muted(own.muted);
            ink.set_accent(tint.get_accent());
        }
        if open {
            let art = hero.has_art.then_some(&hero.art);
            let p = wall_colors::poster(&own, art);
            tint.set_on(false);
            ui.global::<P>().set_cover(p);
            ui.global::<P>().set_from_cover(true);
        }
        ui.global::<P>().set_one_color(flat);
        if flat {
            use mini_colors::Seed;
            // The pastel themes keep their pink here too.
            let seed = match &art {
                _ if theme.is_kawaii() => Seed::Strong(theirs.verdigris),
                Some(a) => hue_of(a).map_or(Seed::Faint(theirs.verdigris), Seed::Strong),
                None => Seed::Strong(theirs.verdigris),
            };
            let f = mini_colors::flat(&theirs, seed);
            tint.set_on(false);
            ui.global::<P>().set_cover(f.palette);
            ui.global::<P>().set_from_cover(true);
            let ink = ui.global::<MiniInk>();
            ink.set_play(f.play);
            ink.set_on_play(f.on_play);
        }
    }

    // ----- Choosing a cover -----
}
