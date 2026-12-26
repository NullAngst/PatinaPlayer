//! The whole player, controlled from others: the library, the servers and
//! the queue are here, and the app on the other device shows them.

use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use patina_core::OutputConfig;
use patina_core::browse::{Browser, Note};
use patina_core::config::{self, Config, ConfigError};
use patina_core::session::{self, Options, Session};

use crate::wanted::{Mode, Wanted};
use crate::{Call, Calls};

/// How often the player looks after itself.
const TICK: Duration = Duration::from_millis(250);

pub fn run(wanted: &Wanted, output: OutputConfig, calls: Calls) -> Result<(), String> {
    let path = config::config_path();
    settle(&path, wanted).map_err(|e| e.to_string())?;
    let mut session = Session::open(Options {
        backend: Some(output.backend),
        device: output.device,
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    let b = &mut session.browser;
    let Some(port) = b.remote_port() else {
        return Err(say(b).unwrap_or_else(|| "others can't come in".into()));
    };
    log::info!(
        "\"{}\" is ready on port {port}. In PatinaPlayer: Control a device{}, this server's address, and its key",
        session.config.remote.player_name(),
        if wanted.mode == Mode::Both {
            ", or Play on a device"
        } else {
            ""
        }
    );
    b.set_waker(move || {
        let _ = calls.tx.send(Call::Asked);
    });

    let mut ticked = Instant::now();
    loop {
        match calls.rx.recv_timeout(TICK.saturating_sub(ticked.elapsed())) {
            Ok(Call::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Call::Asked) => {
                b.answer_controllers();
                if ticked.elapsed() < TICK {
                    continue;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        ticked = Instant::now();
        b.poll();
        say(b);
    }
    session::shutdown(&mut session.browser, session.fade_ms);
    Ok(())
}

/// Log what an app would show in passing. The last thing that went wrong
/// comes back.
fn say(b: &mut Browser) -> Option<String> {
    let mut wrong = None;
    for n in b.take_notes() {
        match n {
            Note::Info(n) => log::info!("{n}"),
            Note::Error(n) => {
                log::error!("{n}");
                wrong = Some(n);
            }
        }
    }
    wrong
}

/// Write what the environment says into the config, which is the player's
/// from then on: the rest of its settings are changed from the app that
/// controls it.
fn settle(path: &Path, wanted: &Wanted) -> Result<(), ConfigError> {
    if !path.exists() {
        Config::load_or_create()?;
    }
    let set = |key: &str, value: toml_edit::Value| config::set_value(path, "remote", key, value);
    set("enabled", true.into())?;
    set("play_here", (wanted.mode == Mode::Both).into())?;
    set("port", i64::from(wanted.port).into())?;
    if let Some(name) = &wanted.name {
        set("name", name.into())?;
    }
    let cfg = Config::load_from(path)?;
    match &wanted.key {
        Some(key) => {
            set("code", key.into())?;
        }
        None if cfg.remote.code.is_empty() => {
            let key = patina_core::control::new_code();
            set("code", key.as_str().into())?;
            log::warn!("PATINA_KEY isn't set, so this made one up, and keeps it: {key}");
        }
        None => {}
    }
    // Only the first time: which folders there are is up to the app then.
    let music = Path::new(&wanted.music);
    if cfg.library.folders.is_empty() && music.is_dir() {
        config::edit_library_folder(path, music, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_follows_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, config::default_text()).unwrap();
        let wanted = |set: &'static [(&str, &str)]| {
            let mut w = Wanted::read(|name| {
                let found = set.iter().find(|(n, _)| *n == name)?;
                Some(found.1.to_string())
            })
            .unwrap();
            w.music = dir.path().display().to_string();
            w
        };
        let both = wanted(&[("CONTROL_PLAY", "both"), ("PATINA_NAME", "Den")]);
        settle(&path, &both).unwrap();
        let first = Config::load_from(&path).unwrap();
        let r = &first.remote;
        assert!(r.enabled && r.play_here && !r.code.is_empty());
        assert_eq!(r.name, "Den");
        assert_eq!(first.library.folders.len(), 1);
        // A made up key stays, until there's one to use.
        settle(&path, &both).unwrap();
        assert_eq!(Config::load_from(&path).unwrap().remote.code, r.code);
        let control = wanted(&[("CONTROL_PLAY", "control"), ("PATINA_KEY", "surround")]);
        settle(&path, &control).unwrap();
        let r = Config::load_from(&path).unwrap().remote;
        assert!(r.enabled && !r.play_here);
        assert_eq!((r.code.as_str(), r.name.as_str()), ("surround", "Den"));
    }
}
