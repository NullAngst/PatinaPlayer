//! Settings, Limiter.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Limiter",
        Setting {
            key: Key::Limiter,
            label: "True-peak limiter".into(),
            help: "Last in the chain, so EQ boosts and leveling never clip. Below the ceiling it leaves the sound alone, bit for bit.",
            control: Control::Toggle(cfg.limiter.on),
            disabled: None,
        },
    );
    push(
        "Limiter",
        Setting {
            key: Key::LimiterCeiling,
            label: "Ceiling".into(),
            help: "How high peaks may go, between samples included. -1 dBTP leaves room for DACs that clip a little early.",
            control: Control::Number {
                value: (cfg.limiter.ceiling_db * 10.0).round() as i64,
                min: -60,
                max: 0,
                step: 1,
                scale: 10,
                unit: " dBTP",
            },
            disabled: None,
        },
    );
}
