//! What a panic leaves behind. Without this, a panic on one of the app's
//! threads went to a stderr nobody sees (a desktop launcher, an AppImage)
//! and the thread was simply gone. Now it goes to the log, and to
//! `crash.txt` in the data folder, with a backtrace; the next start says
//! where that file is, so a bug report can carry it.

use std::io::Write;
use std::path::PathBuf;

/// Where a crash is written while it happens.
fn crash_file() -> PathBuf {
    crate::config::data_dir().join("crash.txt")
}

/// Where the last run's crash is moved once the next start has seen it.
pub fn last_crash_file() -> PathBuf {
    crate::config::data_dir().join("last-crash.txt")
}

/// Send panics to the log and to the crash file, then on to the default
/// hook (stderr). Call first thing in `main`.
pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let trace = std::backtrace::Backtrace::force_capture();
        log::error!("panic on thread {name}: {info}");
        let report = format!(
            "PatinaPlayer {} crashed\nthread: {name}\n{info}\n\nbacktrace:\n{trace}\n\n",
            crate::version::VERSION,
        );
        // Appended: a second panic in the same run (another thread caught
        // in the first one's wake) shouldn't hide the first.
        let path = crash_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = f.write_all(report.as_bytes());
        }
        default(info);
    }));
}

/// If the last run crashed: its report, moved to [`last_crash_file`] so
/// it's mentioned once. Call once at start, before anything can panic.
pub fn take_last() -> Option<PathBuf> {
    let from = crash_file();
    if !from.exists() {
        return None;
    }
    let to = last_crash_file();
    match std::fs::rename(&from, &to) {
        Ok(()) => Some(to),
        Err(e) => {
            log::warn!("can't move {}: {e}", from.display());
            Some(from)
        }
    }
}
