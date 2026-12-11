//! Settings, Output: backend, device, rate, format, bit-perfect.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        cfg,
        devices,
        outputs,
        ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    #[cfg(not(target_os = "android"))]
    let backends = [
        (Backend::Auto, "auto", "PipeWire, else ALSA"),
        (Backend::PipeWire, "pipewire", "PipeWire"),
        (Backend::Alsa, "alsa", "ALSA"),
        (Backend::Null, "null", "None (silent)"),
    ];
    // Android has one way out.
    #[cfg(target_os = "android")]
    let backends = [
        (Backend::Auto, "auto", "Android (AAudio)"),
        (Backend::Null, "null", "None (silent)"),
    ];
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Backend,
            label: "Output".into(),
            help: "Where sound goes when it isn't playing bit-perfect.",
            control: Control::Choice {
                options: backends
                    .iter()
                    .map(|(_, v, l)| (v.to_string(), l.to_string()))
                    .collect(),
                index: backends
                    .iter()
                    .position(|(b, _, _)| *b == cfg.output.backend)
                    .unwrap_or(0),
            },
        },
    );
    let (options, index) = device_options(outputs, cfg.output.device.as_deref());
    push(
        "Output",
        Setting {
            disabled: (cfg.output.backend == Backend::Null)
                .then_some("Output is set to none: there's no device to pick."),
            key: Key::Device,
            label: "Device".into(),
            help: "Where the sound goes. Also on the bottom bar: click the output there.",
            control: Control::Choice { options, index },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::BufferMs,
            label: "Buffer".into(),
            help: "Output latency. Raise it if you hear dropouts.",
            control: Control::Number {
                value: cfg.output.buffer_ms as i64,
                min: 50,
                max: 1000,
                step: 50,
                scale: 1,
                unit: " ms",
            },
        },
    );

    let mut rates: Vec<(String, String)> = vec![("match".into(), "Match the source".into())];
    rates.extend(RATES.iter().map(|r| (r.to_string(), khz(*r))));
    if cfg.output.rate != 0 && !RATES.contains(&cfg.output.rate) {
        rates.push((cfg.output.rate.to_string(), khz(cfg.output.rate)));
    }
    let index = rates
        .iter()
        .position(|(v, _)| v.parse::<u32>().unwrap_or(0) == cfg.output.rate)
        .unwrap_or(0);
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::OutRate,
            label: "Sample rate".into(),
            help: "Match plays each album at its own rate. A fixed rate resamples everything to it. Bit-perfect ignores this.",
            control: Control::Choice {
                options: rates,
                index,
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Resampler,
            label: "Resampler".into(),
            help: "Fast skips the anti-aliasing filter. Balanced is a short sinc filter. Best is a long one, run by FFT.",
            control: Control::Choice {
                options: Quality::ALL
                    .iter()
                    .map(|q| (q.as_str().to_string(), q.label().to_string()))
                    .collect(),
                index: Quality::ALL
                    .iter()
                    .position(|q| *q == cfg.output.resampler)
                    .unwrap_or(1),
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: (cfg.output.backend == Backend::PipeWire)
                .then_some("PipeWire takes float and picks the device's format itself."),
            key: Key::OutFormat,
            label: "Sample format".into(),
            help: "What ALSA is sent. Auto takes the best the device accepts. PipeWire always takes float.",
            control: Control::Choice {
                options: SampleFormat::ALL
                    .iter()
                    .map(|f| (f.as_str().to_string(), f.label().to_string()))
                    .collect(),
                index: SampleFormat::ALL
                    .iter()
                    .position(|f| *f == cfg.output.format)
                    .unwrap_or(0),
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Dither,
            label: "Dither".into(),
            help: "TPDF dither when ALSA gets 16 or 24-bit. Trades rounding distortion for a hiss far below hearing.",
            control: Control::Toggle(cfg.output.dither),
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Crossfade,
            label: "Crossfade".into(),
            help: "Fade each song into the next. Never between songs that follow on from each other on an album.",
            control: Control::Number {
                value: (cfg.output.crossfade_ms / 100) as i64,
                min: 0,
                max: 120,
                step: 5,
                scale: 10,
                unit: " s",
            },
        },
    );

    // Bit-perfect
    let modes = [
        (BitPerfect::Off, "Off"),
        (BitPerfect::On, "On, for local files"),
        (
            BitPerfect::Auto,
            "Auto, whenever nothing changes the sound (leveling off)",
        ),
    ];
    push(
        "Bit-perfect",
        Setting {
            disabled: None,
            key: Key::BitPerfect,
            label: "Bit-perfect".into(),
            help: if cfg!(target_os = "android") {
                "Local files go straight to a USB DAC, untouched. Needs Android 14 or later, and a DAC Android offers bit-perfect for."
            } else {
                "Local files go straight to the DAC, untouched. Takes the card for itself while playing."
            },
            control: Control::Choice {
                options: modes
                    .iter()
                    .map(|(m, l)| (m.as_str().to_string(), l.to_string()))
                    .collect(),
                index: modes
                    .iter()
                    .position(|(m, _)| *m == cfg.output.bit_perfect)
                    .unwrap_or(0),
            },
        },
    );
    let first = if cfg!(target_os = "android") {
        "First USB DAC"
    } else {
        "First sound card"
    };
    let mut opts: Vec<(String, String)> = vec![(String::new(), first.into())];
    opts.extend(devices.iter().map(|d| (d.id.clone(), d.name.clone())));
    if let Some(cur) = &cfg.output.bit_perfect_device
        && !devices.iter().any(|d| &d.id == cur)
    {
        opts.push((cur.clone(), format!("{cur} (not connected)")));
    }
    let index = cfg
        .output
        .bit_perfect_device
        .as_ref()
        .and_then(|cur| opts.iter().position(|o| &o.0 == cur))
        .unwrap_or(0);
    push(
        "Bit-perfect",
        Setting {
            disabled: None,
            key: Key::BitPerfectDevice,
            label: "Bit-perfect device".into(),
            help: if cfg!(target_os = "android") {
                "The USB DAC bit-perfect playback takes over."
            } else {
                "The sound card bit-perfect playback takes over."
            },
            control: Control::Choice {
                options: opts,
                index,
            },
        },
    );
}
