//! Settings, Output On: how many devices play at once.

use super::*;
use crate::output_on::limits::{DEVICES_MAX, DEVICES_MIN};

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    v.push((
        Some("Output On"),
        Setting {
            disabled: None,
            key: MOST_ROOMS,
            label: "Most devices at once".into(),
            help: "How many devices Output On plays on together, this one included. More of them cost network, about 1.5 Mbit/s each, and hardly any processor.",
            control: Control::Number {
                value: c.cfg.output_on.max_devices as i64,
                min: DEVICES_MIN as i64,
                max: DEVICES_MAX as i64,
                step: 1,
                scale: 1,
                unit: " devices",
            },
        },
    ));
}
