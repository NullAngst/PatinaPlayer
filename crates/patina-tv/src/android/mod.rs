//! The app on a TV: Android's events in, frames out, and what plays told
//! to the Java side (`android-tv/java`), which keeps it going with another
//! app in front.

mod java;
mod keys;
mod window;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use android_activity::{AndroidApp, MainEvent, PollEvent, WindowManagerFlags};
use patina_core::OutputConfig;
use slint::ComponentHandle;

use crate::TvWindow;
use crate::screen::{Screen, TICK};
use crate::tv::Tv;
use window::Window;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("PatinaPlayerTV"),
    );
    std::panic::set_hook(Box::new(|p| log::error!("{p}")));
    if let Err(e) = run(&app) {
        log::error!("can't start: {e}");
    }
}

fn run(app: &AndroidApp) -> Result<(), String> {
    let dir = app
        .internal_data_path()
        .ok_or("Android gave no app storage")?;
    let mut window = Window::new().map_err(|e| e.to_string())?;
    let ui = TvWindow::new().map_err(|e| e.to_string())?;
    let leave = Rc::new(Cell::new(false));
    let l = leave.clone();
    let tv = Tv::start(&java::name(), &dir, OutputConfig::default());
    let mut screen = Screen::new(ui.clone_strong(), tv, move || l.set(true));
    ui.show().map_err(|e| e.to_string())?;
    let presses = java::listen(app.create_waker());

    let mut ticked: Option<Instant> = None;
    let mut shown = None;
    let mut over = false;
    while !over {
        let wait = ticked.map(|t| TICK.saturating_sub(t.elapsed()));
        app.poll_events(Some(wait.unwrap_or_default()), |e| match e {
            PollEvent::Main(MainEvent::InitWindow { .. }) => window.take(app.native_window()),
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => window.take(None),
            PollEvent::Main(MainEvent::RedrawNeeded { .. }) => window.draw_all(),
            PollEvent::Main(MainEvent::Destroy) => over = true,
            _ => {}
        });
        keys::pass_on(app, &window, &screen);
        for p in presses.try_iter() {
            screen.press(p);
        }
        if ticked.is_none_or(|t| t.elapsed() >= TICK) {
            ticked = Some(Instant::now());
            let now = screen.tick();
            if now != shown {
                // No screensaver over a song's cover. With nothing on, the
                // TV does as it always does.
                let on = WindowManagerFlags::KEEP_SCREEN_ON;
                let none = WindowManagerFlags::empty();
                if now.as_ref().is_some_and(|s| s.playing) {
                    app.set_window_flags(on, none);
                } else {
                    app.set_window_flags(none, on);
                }
                java::show(now.as_ref());
                shown = now;
            }
        }
        if leave.take() {
            java::leave(shown.is_some());
        }
        slint::platform::update_timers_and_animations();
        window.draw();
    }
    screen.close();
    java::show(None);
    Ok(())
}
