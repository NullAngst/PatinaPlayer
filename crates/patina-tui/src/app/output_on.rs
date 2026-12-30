//! Output On: the list of devices that play together.

use patina_core::browse::output_on::RoomRow;
use patina_core::cast::Target;

use super::*;

/// A row of the list.
#[derive(Debug, Clone)]
pub enum RoomsRow {
    Room(Box<RoomRow>),
    /// Still looking: not a choice.
    Looking,
    /// Type the address of a PatinaPlayer that lets others play on it.
    Address,
}

impl RoomsRow {
    fn addr(&self) -> Option<Option<&str>> {
        match self {
            RoomsRow::Room(r) => Some(r.addr()),
            _ => None,
        }
    }

    /// What the list says: whether it's checked, its name, and how it is.
    pub fn text(&self) -> String {
        let r = match self {
            RoomsRow::Room(r) => r,
            RoomsRow::Looking => return "Looking for devices…".into(),
            RoomsRow::Address => return "A PatinaPlayer, by address…".into(),
        };
        let mut out = format!("[{}] {}", if r.checked { 'x' } else { ' ' }, r.name);
        let says = r.says();
        if !says.is_empty() {
            out.push_str(&format!(" · {says}"));
        }
        if r.checked && r.volume != 100 {
            out.push_str(&format!(" · {}%", r.volume));
        }
        if r.delay_ms != 0 {
            out.push_str(&format!(" · {:+} ms", r.delay_ms));
        }
        out
    }
}

impl App {
    pub(super) fn open_rooms(&mut self) {
        if !self.b.output_on().can {
            return self
                .b
                .note("That player needs PatinaPlayer 5.4 for Output On");
        }
        self.b.look_for_cast_targets();
        self.show_rooms(0);
    }

    fn show_rooms(&mut self, selected: usize) {
        self.modal = Modal::Rooms {
            rows: self.room_rows(),
            selected,
            shown: self.b.cast_generation,
        };
    }

    fn room_rows(&self) -> Vec<RoomsRow> {
        let rooms = self.b.output_on().rooms.into_iter();
        let mut rows: Vec<RoomsRow> = rooms.map(|r| RoomsRow::Room(Box::new(r))).collect();
        if self.b.cast_looking() {
            rows.push(RoomsRow::Looking);
        }
        rows.push(RoomsRow::Address);
        rows
    }

    /// Every tick: how the rooms are doing, and what the search found.
    pub(super) fn rooms_tick(&mut self) {
        let generation = self.b.cast_generation;
        if !matches!(&self.modal, Modal::Rooms { shown, .. } if *shown != generation) {
            return;
        }
        let new = self.room_rows();
        if let Modal::Rooms {
            rows,
            selected,
            shown,
        } = &mut self.modal
        {
            // On the same device still, wherever that is in the list now.
            let was = rows.get(*selected).and_then(RoomsRow::addr);
            let same = was.and_then(|w| new.iter().position(|r| r.addr() == Some(w)));
            *selected = same.unwrap_or((*selected).min(new.len() - 1));
            *rows = new;
            *shown = generation;
        }
    }

    pub(super) fn rooms_key(&mut self, k: KeyEvent, rows: Vec<RoomsRow>, at: usize) {
        let room = match rows.get(at) {
            Some(RoomsRow::Room(r)) => Some((**r).clone()),
            _ => None,
        };
        let mut at = at;
        match (k.code, room) {
            (KeyCode::Esc, _) => {
                // The clicks are for this list: they don't go on without it.
                self.b.set_test_clicks(false);
                return;
            }
            (KeyCode::Up | KeyCode::Char('k'), _) => at = at.saturating_sub(1),
            (KeyCode::Down | KeyCode::Char('j'), _) => at = (at + 1).min(rows.len() - 1),
            (KeyCode::Enter | KeyCode::Char(' '), Some(r)) => {
                if !r.checked
                    && r.needs_code
                    && let Some(Target { addr, name, .. }) = r.to
                {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::RoomCode { addr, name },
                        buf: String::new(),
                    };
                    return;
                }
                self.b.check_room(r.to, !r.checked);
            }
            (KeyCode::Enter, None) if matches!(rows.get(at), Some(RoomsRow::Address)) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::RoomAddr,
                    buf: String::new(),
                };
                return;
            }
            (KeyCode::Char('o'), _) => {
                let on = self.b.is_output_on();
                self.b.set_output_on(!on);
            }
            (KeyCode::Char('c'), _) => {
                let on = self.b.output_on().clicks;
                self.b.set_test_clicks(!on);
            }
            (KeyCode::Char('/'), _) => self.b.look_for_cast_targets(),
            (KeyCode::Char('x') | KeyCode::Delete, Some(r)) if r.known => {
                if let Some(t) = r.to {
                    self.b.forget_play_device(&t.addr);
                }
            }
            (KeyCode::Char(c @ ('-' | '+' | '=')), Some(r)) => {
                let step = if c == '-' { -5 } else { 5 };
                let volume = (i32::from(r.volume) + step).clamp(0, 100) as u8;
                self.b.tune_room(r.to, volume, r.delay_ms);
            }
            (KeyCode::Char(c @ ('h' | 'l' | 'H' | 'L')), Some(r)) => {
                let step = if c.is_uppercase() { 10 } else { 1 };
                let by = if c.eq_ignore_ascii_case(&'h') {
                    -step
                } else {
                    step
                };
                self.b.tune_room(r.to, r.volume, r.delay_ms + by);
            }
            _ => {}
        }
        self.show_rooms(at);
        // The list can have got shorter.
        if let Modal::Rooms { rows, selected, .. } = &mut self.modal {
            *selected = (*selected).min(rows.len() - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::controlling::tests::{browser, row, screen};
    use super::*;

    fn app() -> App {
        App::new(browser(false), ArtView::new(crate::art::Mode::Off))
    }

    fn whole(app: &mut App, w: u16, h: u16) -> String {
        let b = screen(app, w, h);
        (0..h).map(|y| row(&b, y, w) + "\n").collect()
    }

    fn press(app: &mut App, c: char) {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        app.rooms_tick();
    }

    fn picked(app: &App) -> RoomRow {
        match &app.modal {
            Modal::Rooms { rows, selected, .. } => match &rows[*selected] {
                RoomsRow::Room(r) => (**r).clone(),
                r => panic!("{r:?}"),
            },
            _ => panic!("the list is closed"),
        }
    }

    #[test]
    fn the_keys_check_tune_and_turn_it_on() {
        let mut app = app();
        app.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert!(picked(&app).checked, "this device is, to begin with");
        press(&mut app, '-');
        press(&mut app, 'l');
        press(&mut app, 'L');
        let r = picked(&app);
        assert_eq!((r.volume, r.delay_ms), (95, 11));
        press(&mut app, 'h');
        assert_eq!(picked(&app).delay_ms, 10);
        press(&mut app, 'o');
        assert!(app.b.is_output_on());
        let screen = whole(&mut app, 80, 24);
        assert!(screen.contains("Output On: on, 1 of 5"), "{screen}");
        assert!(
            screen.contains("95%") && screen.contains("+10 ms"),
            "{screen}"
        );
        press(&mut app, 'c');
        assert!(app.b.output_on().clicks);
        app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.b.is_output_on(), "closing the list doesn't end it");
        assert!(!app.b.output_on().clicks, "but it ends the clicks");
    }

    #[test]
    fn x_forgets_a_device_and_leaves_this_one() {
        let mut app = app();
        app.b.play_on_device("127.0.0.1:1", "1234", "Den");
        app.b.check_room_with_code("127.0.0.1:1", "1234", "Den");
        app.open_rooms();
        press(&mut app, 'x');
        assert_eq!(app.b.output_on().rooms.len(), 2, "this device stays");
        press(&mut app, 'j');
        assert_eq!(picked(&app).name, "Den");
        press(&mut app, 'x');
        assert_eq!(app.b.output_on().rooms.len(), 1);
        assert!(app.b.known_addrs().is_empty());
        // Up to the last row and past it, on a list that got shorter.
        for _ in 0..5 {
            press(&mut app, 'j');
        }
        assert!(whole(&mut app, 80, 24).contains("by address"));
    }
}
