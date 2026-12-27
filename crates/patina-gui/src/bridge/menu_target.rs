//! What the open menu is about. The list can move while it's open (a scan
//! adds an album, a song ends), so it goes by the row itself and not by
//! where it was.

use super::*;

/// What a right-click or touch menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MenuOn {
    /// A row of the open list: where it was, and its [`Item::key`].
    Row(usize, String),
    /// A line in the queue.
    Queue(patina_core::queue::EntryId),
}

impl State {
    pub(super) fn menu_on_row(&mut self, i: usize) {
        let item = self.b.level().and_then(|l| l.items.get(i));
        self.menu_on = item.map(|item| MenuOn::Row(i, item.key()));
    }

    pub(super) fn menu_on_queue(&mut self, i: usize) {
        let id = self.b.player.queue().at(i).map(|e| e.id);
        self.menu_on = id.map(MenuOn::Queue);
    }

    /// An entry picked in the menu. Nothing if what it was about is gone.
    pub(super) fn menu_act(&mut self, ui: &AppWindow, a: &str) {
        match self.menu_on.take() {
            Some(MenuOn::Row(was, key)) => {
                let at = self.b.level().and_then(|l| {
                    let same = |i: &usize| l.items.get(*i).is_some_and(|i| i.key() == key);
                    find_again(was, l.items.len(), same)
                });
                if let Some(i) = at {
                    self.select_row(ui, i);
                    self.row_act(ui, a);
                }
            }
            Some(MenuOn::Queue(id)) => {
                let at = self.b.player.queue().position(id);
                if let Some(i) = at {
                    self.queue_act(ui, i, a);
                }
            }
            None => {}
        }
        keys_back(ui);
    }
}

/// The one of `n` rows that's still the same, nearest to where it was: a
/// playlist can have a song twice.
fn find_again(was: usize, n: usize, same: impl Fn(&usize) -> bool) -> Option<usize> {
    (0..n).filter(same).min_by_key(|i| i.abs_diff(was))
}

/// The keyboard goes back to the window once the menu has closed. After a
/// submenu Slint gives it to the menu that was over it, which is gone too.
pub(super) fn keys_back(ui: &AppWindow) {
    let ui = ui.as_weak();
    slint::Timer::single_shot(Duration::ZERO, move || {
        // These have a field that takes it.
        const TYPED: [i32; 4] = [1, 6, 7, 8];
        if let Some(ui) = ui.upgrade()
            && !TYPED.contains(&ui.get_dialog())
        {
            ui.invoke_focus_root();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_found_where_it_went() {
        let now = ["new", "a", "b", "a"];
        let find = |was, key| find_again(was, now.len(), |i| now[*i] == key);
        assert_eq!(find(0, "a"), Some(1));
        assert_eq!(find(1, "b"), Some(2));
        assert_eq!(find(3, "a"), Some(3));
        assert_eq!(find(1, "gone"), None);
    }
}
