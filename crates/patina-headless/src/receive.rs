//! Only something to play on: others send their sound here. No library, no
//! settings, nothing kept.

use std::sync::Arc;
use std::time::Duration;

use patina_core::OutputConfig;
use patina_core::control::{Receiver, Server, name::device_name, new_code};

use crate::wanted::Wanted;
use crate::{Call, Calls};

/// How often it looks who plays. The sound doesn't wait for this.
const LOOK: Duration = Duration::from_millis(500);

pub fn run(wanted: &Wanted, output: OutputConfig, calls: Calls) -> Result<(), String> {
    let name = wanted.name.as_deref().unwrap_or(device_name());
    let key = wanted.key.clone().unwrap_or_else(|| {
        let key = new_code();
        log::warn!(
            "PATINA_KEY isn't set, so this made one up: {key}. It's another one after each start"
        );
        key
    });
    let receiver = Arc::new(Receiver::new(output));
    let _server = Server::start(wanted.port, name, &key, None, Some(receiver.clone()))
        .map_err(|e| format!("can't listen on port {}: {e}", wanted.port))?;
    log::info!(
        "\"{name}\" is ready on port {}. In PatinaPlayer: Play on a device, this server's address, and its key",
        wanted.port
    );

    let mut before = None;
    while !matches!(calls.rx.recv_timeout(LOOK), Ok(Call::Stop)) {
        let now = receiver.playing().map(|p| {
            let song = [p.song.artist, p.song.title];
            (p.name, song.join(" - "))
        });
        if now != before {
            match &now {
                Some((who, song)) if song != " - " => log::info!("{who} plays {song}"),
                Some((who, _)) => log::info!("{who} plays here"),
                None => log::info!("nobody plays here now"),
            }
            before = now;
        }
    }
    receiver.show_out();
    Ok(())
}
