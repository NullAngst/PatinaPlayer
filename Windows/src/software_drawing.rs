//! Drawing the window without the graphics card. Over Remote Desktop and in
//! a virtual machine there's often no OpenGL that works, and the window
//! can't open with it. The app then starts itself once more, drawing on the
//! processor.

use patina_gui::run::NoWindow;

/// Which way to draw, as Slint reads it.
const HOW: &str = "SLINT_BACKEND";
const SOFTWARE: &str = "winit-software";

/// Start again if that's what was wrong. False if it wasn't, or if this was
/// the second try, or somebody chose how to draw.
pub fn start_again(e: &anyhow::Error) -> bool {
    if e.downcast_ref::<NoWindow>().is_none() || std::env::var_os(HOW).is_some() {
        return false;
    }
    log::warn!("the window didn't open, trying without the graphics card: {e:#}");
    let Ok(me) = std::env::current_exe() else {
        return false;
    };
    std::process::Command::new(me)
        .args(std::env::args_os().skip(1))
        .env(HOW, SOFTWARE)
        .spawn()
        .inspect_err(|e| log::error!("couldn't start again: {e}"))
        .is_ok()
}
