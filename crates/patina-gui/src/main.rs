//! PatinaPlayer desktop app. The window is Slint; everything behind it
//! (library, queue, playback, radio, podcasts) is the same core the TUI
//! runs on, through the shared Browser.

fn main() -> anyhow::Result<()> {
    patina_gui::run::run()
}
