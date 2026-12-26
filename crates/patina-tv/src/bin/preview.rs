//! The TV's screen in a window, to work on it without a TV. It takes
//! connections like the TV does. The arrow keys, Enter and Escape are the
//! remote.
//!
//!     cargo run -p patina-tv --bin patina-tv-preview [null]
//!
//! With "null" it plays into nothing.

use std::cell::RefCell;
use std::rc::Rc;

use patina_core::{Backend, OutputConfig};
use patina_tv::TvWindow;
use patina_tv::screen::{Screen, TICK};
use patina_tv::tv::Tv;
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let dir = std::env::temp_dir().join("patina-tv-preview");
    std::fs::create_dir_all(&dir).expect("a folder for the PIN");
    let null = std::env::args().any(|a| a == "null");
    let output = OutputConfig {
        backend: if null { Backend::Null } else { Backend::Auto },
        ..Default::default()
    };
    let ui = TvWindow::new()?;
    let leave = || {
        let _ = slint::quit_event_loop();
    };
    let tv = Tv::start("Living room TV", &dir, output);
    let screen = Rc::new(RefCell::new(Screen::new(ui.clone_strong(), tv, leave)));
    let timer = slint::Timer::default();
    let s = screen.clone();
    timer.start(slint::TimerMode::Repeated, TICK, move || {
        s.borrow_mut().tick();
    });
    ui.run()?;
    screen.borrow().close();
    Ok(())
}
