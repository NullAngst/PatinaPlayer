//! The Windows program: the shared desktop app, after telling it what
//! Windows does differently.

// No console behind the window. `console` writes to the one it was started
// from, if there is one.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use patina_windows::{console, software_drawing, start_with_windows};
    use std::process::ExitCode;

    console::attach();
    start_with_windows();
    match patina_gui::run::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if software_drawing::start_again(&e) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("{e:#}");
            eprintln!("Error: {e:?}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This is PatinaPlayer's Windows program. On this system, run patinaplayer.");
    std::process::exit(1);
}
