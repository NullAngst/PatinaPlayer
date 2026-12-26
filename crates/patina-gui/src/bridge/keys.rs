//! The keyboard.

use super::*;

impl State {
    pub(super) fn key(
        &mut self,
        ui: &AppWindow,
        text: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> bool {
        let is = |k: Key| text == key_str(k).as_str();
        let p = self.b.player.clone();
        if ctrl {
            match text {
                "q" | "Q" => {
                    let _ = slint::quit_event_loop();
                }
                "e" | "E" => self.go_to(ui, Section::Eq),
                "a" | "A" => self.go_to(ui, Section::Amp),
                "m" | "M" if ui.get_mini_view() => ui.invoke_mini_close(),
                "m" | "M" => ui.invoke_mini_open(),
                "o" | "O" => self.pick_device(ui),
                "z" | "Z" => {
                    ui.set_toast_undo(false);
                    self.b.undo();
                }
                "l" | "L" if ui.get_mini_view() => {
                    ui.set_mini_tab(if ui.get_mini_tab() == 2 { 1 } else { 2 });
                }
                "l" | "L" if !self.classic() => {
                    let open = self.b.lyrics().is_some();
                    self.go_tab(ui, if open { 0 } else { 2 });
                }
                "l" | "L" => {
                    if ui.get_lyrics_open() && ui.get_side_shown() != 0 {
                        ui.set_side_tab(0);
                    } else {
                        self.toggle_lyrics();
                    }
                }
                "f" | "F" => self.open_search(ui),
                _ => return false,
            }
            return true;
        }
        if alt {
            if is(Key::LeftArrow) {
                self.back(ui);
            } else if is(Key::RightArrow) {
                self.b.go_forward();
            } else {
                return false;
            }
            return true;
        }
        // Now Playing or the lyrics are the page on screen, or a menu is over
        // it: the rows behind aren't there to move through, open or change.
        let (lyrics, menu) = (
            ui.get_page_lyrics(),
            ui.get_menu() != 0 || ui.get_sheet_open(),
        );
        if (ui.get_np_open() || lyrics || menu) && self.is_for_rows(text) {
            if is(Key::Backspace) {
                if menu {
                    ui.set_adding(false);
                    ui.set_menu(0);
                    ui.set_sheet_open(false);
                } else if lyrics {
                    self.toggle_lyrics();
                } else {
                    self.back(ui);
                }
            }
            return true;
        }
        let queue = self.b.section == Section::Queue;
        if is(Key::Escape) {
            // Picked rows, or a lifted one, let go first.
            if self.lifted.take().is_some() || self.queue_lifted.take().is_some() {
                self.last_gen = u64::MAX;
                return true;
            }
            let had = if queue {
                self.b.clear_queue_marks()
            } else {
                self.b.clear_marks()
            };
            self.marking = false;
            self.queue_marking = false;
            self.marks_dirty = true;
            if !had && ui.get_wall_open() {
                // An album open on the wall closes, like anything else that
                // opened over the page.
                self.b.pop();
                return true;
            }
            return had;
        }
        if shift && (is(Key::UpArrow) || is(Key::DownArrow)) {
            // Shift and the arrows pick rows as the selection moves.
            let d = if is(Key::UpArrow) { -1 } else { 1 };
            if queue {
                let from = self.queue_sel;
                if self.b.queue_marks.is_empty() {
                    self.b.toggle_queue_mark(from);
                }
                self.move_sel(ui, d);
                self.b.mark_queue_range(self.queue_sel);
            } else if let Some(from) = self.selected_index() {
                if self.b.marked_count() == 0 {
                    self.b.toggle_mark(from);
                }
                self.move_sel(ui, d);
                if let Some(to) = self.selected_index() {
                    self.b.mark_range(to);
                }
                self.marks_dirty = true;
            }
            return true;
        }
        if is(Key::UpArrow) {
            self.move_sel(ui, -1);
        } else if is(Key::DownArrow) {
            self.move_sel(ui, 1);
        } else if is(Key::PageUp) {
            self.move_sel(ui, -12);
        } else if is(Key::PageDown) {
            self.move_sel(ui, 12);
        } else if is(Key::Home) {
            self.move_sel(ui, isize::MIN / 2);
        } else if is(Key::End) {
            self.move_sel(ui, isize::MAX / 2);
        } else if is(Key::Return) {
            if self.b.selected_setting().is_some() {
                self.setting_default(ui);
            } else {
                self.activate_in(ui);
            }
        } else if is(Key::Backspace) {
            self.b.pop();
        } else if is(Key::Back) {
            // Android's Back: a level up while there is one, then out of
            // the app without stopping the music, where the app says how.
            if ui.get_can_back() {
                self.b.pop();
            } else if self.back_from_left.get() && ui.get_drawer() && !ui.get_drawer_open() {
                // A swipe in from the left at the top pulls the sidebar out.
                ui.set_drawer_open(true);
            } else if self.b.is_far() {
                // Out of the other player's app first.
                self.exit_remote(ui);
            } else if let Some(out) = &self.back_out {
                out();
            } else {
                return false;
            }
        } else if is(Key::LeftArrow) {
            self.seeking = None;
            p.send(Command::SeekBy(if shift { -30.0 } else { -5.0 }));
        } else if is(Key::RightArrow) {
            self.seeking = None;
            p.send(Command::SeekBy(if shift { 30.0 } else { 5.0 }));
        } else if is(Key::Delete) {
            if matches!(
                self.b.selected_setting().map(|s| s.key),
                Some(SettingKey::Folder(_))
            ) {
                self.setting_act(ui, "remove");
            } else if queue {
                self.b.remove_queue_selection(self.queue_sel);
            } else if self.b.in_playlist().is_some() {
                self.b.edit_playlist(true, 0);
            } else {
                match self.b.selected_item() {
                    Some(Item::Job(j)) => self.b.cancel_job(&j),
                    Some(Item::Pinned(p)) => self.b.unpin(p.pin.id),
                    _ => return false,
                }
            }
        } else if is(Key::F5) {
            self.b.rescan();
        } else {
            match text {
                " " => p.send(Command::TogglePause),
                "n" => p.send(Command::Next),
                "b" => p.send(Command::Back),
                "+" | "=" => {
                    let v = self.snap.volume;
                    self.set_volume((v + 0.05).min(1.0));
                }
                "-" | "_" => {
                    let v = self.snap.volume;
                    self.set_volume((v - 0.05).max(0.0));
                }
                "m" => p.send(Command::ToggleMute),
                "s" => p.send(Command::ToggleShuffle),
                "r" => p.send(Command::CycleRepeat),
                "l" => self.b.toggle_love(),
                "q" if ui.get_mini_view() => ui.set_mini_tab(1),
                "q" => {
                    if ui.get_queue_panel() && ui.get_side_shown() != 2 {
                        ui.set_side_tab(2);
                    } else {
                        self.toggle_queue_panel(ui);
                    }
                }
                "/" => self.open_search(ui),
                "?" => {
                    self.dlg = Dlg::Help;
                    ui.set_dlg_title(ss("Keys"));
                    ui.set_dlg_message(ss(HELP));
                    ui.set_dialog(4);
                }
                "[" => self.b.nudge_tempo(-0.1),
                "]" => self.b.nudge_tempo(0.1),
                "z" => self.b.toggle_trim(),
                "v" if !queue => self.play_view(false),
                "V" if !queue => self.play_view(true),
                "X" if !queue => {
                    self.b.mix_selected();
                    self.follow = true;
                }
                "M" if queue => self.b.save_mix(),
                "M" => {
                    if let Some(Item::Genre(g)) = self.b.selected_item() {
                        self.b.toggle_genre_mark(&g);
                    }
                }
                "f" if !queue => self.b.toggle_pin_selected(),
                "F" if !queue => self.b.toggle_pin_view(),
                "a" if !queue => self.b.add_selected_to_queue(false),
                "A" if !queue => self.b.add_selected_to_queue(true),
                "p" => {
                    let paths = if queue {
                        self.b.queue_paths_at(self.queue_sel)
                    } else {
                        self.b.playlist_paths_for_selection()
                    };
                    self.open_pick(ui, "", paths);
                }
                c if c.len() == 1 && c.as_bytes()[0].is_ascii_digit() => {
                    let d = c.as_bytes()[0] - b'0';
                    let i = if d == 0 { 9 } else { (d - 1) as usize };
                    ui.set_np_open(false);
                    self.b.switch_soon(Section::NUMBERED[i]);
                }
                _ => return false,
            }
        }
        true
    }

    /// A key that works on the rows of the open view.
    fn is_for_rows(&self, text: &str) -> bool {
        let keys = [
            Key::UpArrow,
            Key::DownArrow,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::End,
            Key::Return,
            Key::Backspace,
            Key::Delete,
        ];
        let letters = ["v", "V", "X", "M", "f", "F", "a", "A", "p"];
        keys.iter().any(|k| text == key_str(*k).as_str()) || letters.contains(&text)
    }

    /// Back: off Now Playing to the page before it, or up a level.
    pub(super) fn back(&mut self, ui: &AppWindow) {
        if ui.get_np_open() {
            ui.set_np_open(false);
        } else {
            self.b.pop();
        }
    }

    /// Open a section, off Now Playing if that's what's open.
    pub(super) fn go_to(&mut self, ui: &AppWindow, s: Section) {
        ui.set_np_open(false);
        self.b.switch(s);
    }
}

pub(super) const HELP: &str = "Space        play / pause
n / b        next / back
Left Right   seek 5 s (Shift: 30 s)
+ / -  m     volume, mute
s  r         shuffle, cycle repeat
1 to 9, 0    Folders, Artists, Albums, Songs, Genres,
             Playlists, Radio, Podcasts, Queue, Downloads
/  Ctrl+F    search
Enter        open, or play from here
v / V        play this whole view in order / shuffled
Backspace    back a level (Alt+Left / Alt+Right: back, forward)
a / A        add to queue / play next
p            add to a playlist
f / F        keep the selection / this whole view offline, or stop
X            mix from the selection: artist, album, song or genres
M            mark a genre for a mix; in the Queue, save the mix
Delete       remove from the queue, the open playlist, or Settings;
             in Downloads: cancel a download or unpin
Enter        in Settings: flip, pick or edit the option
[ ]  z       podcast speed, silence trimming
q            queue panel
l            love the song playing
Ctrl+E       the EQ (o in it: on or bypassed)
Ctrl+A       the amp stack: drag a dial up or down to turn it
Ctrl+O       pick the output device (or click the output on the bottom bar)
Ctrl+L       lyrics for the song playing (looked up only when asked)
Ctrl+M       the Mini Player, and back
Right-click a song or album to rate it, a folder, album or artist to
             add it to Favorites; the album header and the bottom bar
             have stars too
Right-click an album, a folder or a cover to find cover art online,
             or to use an image file as the cover
F5           check folders and feeds for changes
Ctrl+Q       quit. Closing the window only hides it to the tray
             while there's a tray icon (Settings, Desktop)

Media keys and the desktop's media controls work through MPRIS.
Mono, width, crossfeed and balance are in Settings, Channel tools.
Right-click anything for everything else you can do with it.";

pub(super) fn key_str(k: Key) -> SharedString {
    k.into()
}
