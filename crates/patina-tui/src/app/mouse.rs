//! The mouse.

use super::*;

impl App {
    pub(super) fn mouse(&mut self, m: MouseEvent) {
        // What was there to click is off the screen.
        if self.crossing.is_some() {
            return;
        }
        let (x, y) = (m.column, m.row);
        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        let double = self.last_click.is_some_and(|(t, lx, ly)| {
            ly == y && lx.abs_diff(x) < 3 && t.elapsed() < Duration::from_millis(400)
        });
        // With a box or a page up, only the bar under it is there to click:
        // the wheel moves in the box, a right-click closes it, and the list
        // behind it hears nothing. Typing a search has no box.
        let boxed = !matches!(
            self.modal,
            Modal::None
                | Modal::Input {
                    purpose: InputPurpose::Search,
                    ..
                }
        );
        if boxed && !inside(self.seek_area) && !inside(self.volume_area) {
            let code = match m.kind {
                MouseEventKind::ScrollUp => KeyCode::Up,
                MouseEventKind::ScrollDown => KeyCode::Down,
                MouseEventKind::Down(MouseButton::Right) => KeyCode::Esc,
                _ => return,
            };
            return self.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
                if inside(self.seek_area) =>
            {
                if let Some(d) = self.snap.duration {
                    let frac = (x - self.seek_area.x) as f64 / self.seek_area.width.max(1) as f64;
                    self.b
                        .player
                        .send(Command::Seek(d.mul_f64(frac.clamp(0.0, 1.0))));
                }
            }
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
                if inside(self.volume_area) =>
            {
                let frac = (x - self.volume_area.x) as f64 / self.volume_area.width.max(1) as f64;
                self.b.player.send(Command::SetVolume(frac.clamp(0.0, 1.0)));
            }
            MouseEventKind::Down(MouseButton::Left) if inside(self.exit_area) => {
                self.exit_remote();
            }
            MouseEventKind::Down(MouseButton::Left) if inside(self.sidebar_area) => {
                let row = (y - self.sidebar_area.y) as usize + self.sidebar_offset;
                if let Some(e) = self.b.sidebar.get(row)
                    && matches!(
                        e,
                        SideEntry::Section(_)
                            | SideEntry::Source { .. }
                            | SideEntry::Mix { .. }
                            | SideEntry::Favorite { .. }
                    )
                {
                    self.on_exit = false;
                    self.b.activate_sidebar(row);
                    self.focus = Focus::Content;
                }
            }
            MouseEventKind::Down(MouseButton::Left) if inside(self.list_area) => {
                // Row 0 is the title, row 1 the column header.
                if y < self.list_area.y + 2 {
                    return;
                }
                let row = (y - self.list_area.y - 2) as usize;
                self.focus = Focus::Content;
                if self.b.section == Section::Queue {
                    let pos = self.queue_offset + row;
                    if pos < self.b.player.queue().len() {
                        self.queue_sel = pos;
                        self.follow = false;
                        if double {
                            self.activate();
                        }
                    }
                } else {
                    let pos = self.b.level().map(|l| l.offset + row).unwrap_or(0);
                    if self.b.select(pos) && double {
                        self.activate();
                    }
                }
                self.last_click = if double {
                    None
                } else {
                    Some((Instant::now(), x, y))
                };
            }
            MouseEventKind::Down(MouseButton::Right) if inside(self.list_area) => {
                self.b.pop();
            }
            MouseEventKind::ScrollUp if inside(self.volume_area) => self.nudge_volume(0.05),
            MouseEventKind::ScrollDown if inside(self.volume_area) => self.nudge_volume(-0.05),
            MouseEventKind::ScrollUp if inside(self.sidebar_area) => self.sidebar_step(-1),
            MouseEventKind::ScrollDown if inside(self.sidebar_area) => self.sidebar_step(1),
            MouseEventKind::ScrollUp => self.move_sel(-3),
            MouseEventKind::ScrollDown => self.move_sel(3),
            _ => {}
        }
    }
}
