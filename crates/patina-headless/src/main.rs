//! PatinaPlayer without a screen, made for Docker. What it's for is set
//! with environment variables ([`wanted`]): to play what other players
//! send here ([`receive`]), to be a whole player others control
//! ([`player`]), or both.

mod card_volume;
mod player;
mod receive;
mod sound_card;
mod wanted;

use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, Sender};

use patina_core::audio::output::exclusive::list_devices;
use patina_core::{Backend, OutputConfig, VERSION};
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

use wanted::{Mode, Wanted};

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("patinaplayer-headless {VERSION}");
        return ExitCode::SUCCESS;
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_target(false)
        .init();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    log::info!("PatinaPlayer {VERSION}, without a screen");
    let wanted = Wanted::read(|name| std::env::var(name).ok())?;
    let output = output(&wanted)?;
    let calls = Calls::with_signals().map_err(|e| format!("can't listen for signals: {e}"))?;
    match wanted.mode {
        Mode::Play => receive::run(&wanted, output, calls),
        Mode::Control | Mode::Both => player::run(&wanted, output, calls),
    }
}

/// The sound card asked for, or the first that looks like it has speakers
/// on it. The log lists all of them, to copy one from.
fn output(wanted: &Wanted) -> Result<OutputConfig, String> {
    let asked = wanted.sound_card.as_deref();
    if asked == Some("null") {
        log::warn!("PATINA_SOUND_CARD is null: this plays into nothing");
        return Ok(OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        });
    }
    let cards = list_devices();
    for c in &cards {
        log::info!("sound card: {}  ({})", c.id, c.name);
    }
    let device = sound_card::pick(asked, &cards)?;
    log::info!("playing on {device}");
    card_volume::look_after(&device, wanted.card_volume);
    Ok(OutputConfig {
        backend: Backend::Alsa,
        device: Some(device),
        ..Default::default()
    })
}

/// What the main loops wait for.
pub enum Call {
    /// Someone who controls this player asks something.
    Asked,
    /// Time to go: `docker stop`, or Ctrl+C.
    Stop,
}

pub struct Calls {
    pub tx: Sender<Call>,
    pub rx: Receiver<Call>,
}

impl Calls {
    fn with_signals() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let mut signals = Signals::new([SIGTERM, SIGINT])?;
        let stop = tx.clone();
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || {
                for _ in signals.forever() {
                    let _ = stop.send(Call::Stop);
                }
            })?;
        Ok(Self { tx, rx })
    }
}
