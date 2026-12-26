//! Play on: the list of devices, and picking one.

use super::*;

impl App {
    /// Where to play: this device, a Chromecast, a DLNA renderer or a
    /// Snapcast server found on the network, or a snapserver typed in.
    pub(super) fn open_cast(&mut self) {
        self.b.look_for_cast_targets();
        let current = match self.b.casting() {
            None => 0,
            Some(t) => self
                .cast_rows()
                .iter()
                .position(|r| matches!(r, CastRow::To(x) if *x == t))
                .unwrap_or(0),
        };
        self.modal = Modal::PickCast {
            rows: self.cast_rows(),
            selected: current,
            shown: self.b.cast_generation,
        };
    }

    pub(super) fn cast_rows(&self) -> Vec<CastRow> {
        let mut rows = vec![CastRow::Here];
        rows.extend(self.b.cast_targets().into_iter().map(CastRow::To));
        if self.b.cast_looking() {
            rows.push(CastRow::Looking);
        }
        rows.push(CastRow::Patina);
        rows.push(CastRow::Snapcast);
        if self.b.is_far() {
            rows.push(CastRow::OwnSound);
        }
        rows
    }

    /// The code of a device to play on.
    pub(super) fn ask_play_code(&mut self, addr: String, name: String) {
        self.modal = Modal::Input {
            purpose: InputPurpose::PlayCode { addr, name },
            buf: String::new(),
        };
    }

    /// The picker's rows follow the search as devices answer.
    pub(super) fn cast_tick(&mut self) {
        let generation = self.b.cast_generation;
        if let Modal::PickCast { shown, .. } = &self.modal
            && *shown != generation
        {
            let rows = self.cast_rows();
            if let Modal::PickCast {
                rows: r,
                selected,
                shown,
            } = &mut self.modal
            {
                // On the same device still, wherever that is in the list now.
                let was = match r.get(*selected) {
                    Some(CastRow::To(t)) => Some(t.clone()),
                    _ => None,
                };
                let same = rows
                    .iter()
                    .position(|r| matches!((r, &was), (CastRow::To(x), Some(t)) if x == t));
                *selected = same.unwrap_or((*selected).min(rows.len().saturating_sub(1)));
                *r = rows;
                *shown = generation;
            }
        }
    }

    pub(super) fn cast_pick(&mut self, row: Option<CastRow>) {
        match row {
            Some(CastRow::Here) => self.b.cast_to(None),
            Some(CastRow::To(t)) if self.b.needs_code(&t) => {
                self.ask_play_code(t.addr, t.name);
            }
            Some(CastRow::To(t)) => self.b.cast_to(Some(t)),
            Some(CastRow::Patina) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::PlayAddr,
                    buf: String::new(),
                }
            }
            Some(CastRow::OwnSound) => self.pick_own_device(),
            // Still looking: leave the list up.
            Some(CastRow::Looking) => self.open_cast(),
            Some(CastRow::Snapcast) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::CastSnapcast,
                    buf: self.b.config.cast.snapcast.clone().unwrap_or_default(),
                }
            }
            None => {}
        }
    }
}
