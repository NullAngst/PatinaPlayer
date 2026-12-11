//! Rating a row or the song playing.

use super::*;

impl App {
    pub(super) fn rate(&mut self, item: Option<Box<Item>>, stars: u8) {
        match item {
            Some(i) => self.b.rate_item(&i, stars),
            None => self.b.rate_playing(stars),
        }
    }

    /// The rating picker, for the selected row or (None) the song playing.
    pub(super) fn pick_rate(&mut self, item: Option<Item>) {
        let (title, cur) = match &item {
            Some(i) => match Browser::item_rating(i) {
                Some(r) => ("Rate it. 0 to 5, or Enter".to_string(), r),
                None => return self.b.note("Only songs and albums take a rating"),
            },
            None => match self.b.playing_rating() {
                Some(r) => ("Rate the song playing. 0 to 5, or Enter".to_string(), r),
                None => return self.b.note("Only songs in the library take a rating"),
            },
        };
        self.modal = Modal::PickRate {
            title,
            item: item.map(Box::new),
            selected: cur as usize,
        };
    }
}
