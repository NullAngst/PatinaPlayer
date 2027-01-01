//! The desktop app, from its command line to closing its window. Every
//! program that is the desktop app starts here, after telling the core what
//! its system does differently ([`patina_core::system`]).

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use patina_core::Backend;
use patina_core::session::{self, Options, Session};

use crate::{AppWindow, bridge};
use slint::ComponentHandle;

#[derive(Parser, Debug)]
#[command(name = "patinaplayer", version = patina_core::VERSION, about = "PatinaPlayer, desktop app")]
struct Args {
    /// Files or folders to play right now, without adding them to the
    /// library.
    paths: Vec<PathBuf>,

    /// Add a folder to the library in config.toml, then exit.
    #[arg(long, value_name = "DIR")]
    add_folder: Option<PathBuf>,

    /// Remove a folder from the library in config.toml, then exit.
    #[arg(long, value_name = "DIR")]
    remove_folder: Option<PathBuf>,

    /// Use this config file instead of ~/.config/patinaplayer/config.toml.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Don't open the library at all.
    #[arg(long)]
    no_library: bool,

    /// Output backend: auto, pipewire, alsa or null. Overrides the config.
    #[arg(long)]
    backend: Option<Backend>,

    /// ALSA device ("default", "hw:1,0") or PipeWire node name.
    #[arg(long)]
    device: Option<String>,

    /// Output buffer in milliseconds, 50 to 1000.
    #[arg(long, value_parser = clap::value_parser!(u32).range(50..=1000))]
    buffer_ms: Option<u32>,

    /// Starting volume, 0 to 100.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    volume: Option<u8>,

    /// Fade on pause, resume, seek and stop, in milliseconds. 0 is off.
    #[arg(long)]
    fade_ms: Option<u32>,

    /// Start with shuffle on.
    #[arg(long)]
    shuffle: bool,

    /// Write the log to this file instead of stderr, with more in it
    /// (info level, rather than warnings only).
    #[arg(long, value_name = "FILE")]
    log: Option<PathBuf>,
}

/// Settings, Desktop, Display server set to X11: hide the Wayland display
/// from winit, which then opens the window through X11 (XWayland on a
/// Wayland desktop). Done first thing, before any thread starts, since
/// changing the environment later isn't safe. A WAYLAND_DISPLAY set to
/// nothing on the command line does the same without the setting.
fn force_x11_if_asked(config: Option<&std::path::Path>) {
    let path = config
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(patina_core::config::config_path);
    let Ok(cfg) = patina_core::config::Config::load_from(&path) else {
        return;
    };
    if cfg.desktop.x11 && std::env::var_os("DISPLAY").is_some() {
        // SAFETY: nothing else runs yet: this is the first thing main does,
        // before the logger, the session or the window start threads.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
    }
}

/// What an error from [`run`] has in it when there was no window to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoWindow;

impl std::fmt::Display for NoWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the window closed with an error")
    }
}

/// Run the app until it's quit.
pub fn run() -> Result<()> {
    patina_core::crash::install();
    let args = Args::parse();
    force_x11_if_asked(args.config.as_deref());

    if args.add_folder.is_some() || args.remove_folder.is_some() {
        let lines = session::edit_folders(
            args.config.as_deref(),
            args.add_folder.as_deref(),
            args.remove_folder.as_deref(),
        )
        .map_err(anyhow::Error::msg)?;
        for l in lines {
            println!("{l}");
        }
        return Ok(());
    }

    let mut logger =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"));
    if let Some(path) = &args.log {
        let file = std::fs::File::create(path)
            .with_context(|| format!("can't write log to {}", path.display()))?;
        logger
            .filter_level(log::LevelFilter::Info)
            .target(env_logger::Target::Pipe(Box::new(file)));
    }
    logger.init();

    let session = Session::open(Options {
        config: args.config.clone(),
        no_library: args.no_library,
        backend: args.backend,
        device: args.device.clone(),
        buffer_ms: args.buffer_ms,
        volume: args.volume,
        fade_ms: args.fade_ms,
        shuffle: args.shuffle,
        paths: args.paths.clone(),
        ..Default::default()
    })?;
    let fade_ms = session.fade_ms;
    let playing_files = session.playing_files;

    let ui = AppWindow::new().context(NoWindow)?;
    // The name the window gives the desktop. On Wayland that's how Plasma
    // and GNOME find patinaplayer.desktop, and from it the icon, for the
    // taskbar and the window switcher; without it they show a generic
    // icon. Has to match the desktop file's name and its StartupWMClass,
    // and has to be set before the window is first shown.
    if let Err(e) = slint::set_xdg_app_id(patina_core::desktop_id::desktop_id()) {
        log::info!("couldn't set the app id: {e}");
    }
    // Closing the window either quits, or hides it to the tray while the
    // music keeps going. The bridge keeps this flag current.
    let hide_on_close = std::rc::Rc::new(std::cell::Cell::new(false));
    let bridge = bridge::install(&ui, session.browser, playing_files, hide_on_close.clone());
    ui.window().on_close_requested(move || {
        if !hide_on_close.get() {
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::HideWindow
    });
    ui.show().context(NoWindow)?;
    // Runs on with the window hidden in the tray, until something quits.
    slint::run_event_loop_until_quit().context(NoWindow)?;
    let _ = ui.hide();
    bridge.shutdown(fade_ms);
    Ok(())
}
