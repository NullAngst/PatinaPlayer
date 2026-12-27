//! Waiting for a thread that's told to stop, but not for ever: one that
//! talks to a server or a keyring can be stuck for minutes, and quitting
//! shouldn't be.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Long enough to send off what's waiting.
pub const NETWORK: Duration = Duration::from_secs(5);

/// Wait for `t` to finish, or leave it be after `at_most`.
pub fn within(t: JoinHandle<()>, at_most: Duration) {
    let until = Instant::now() + at_most;
    while !t.is_finished() {
        if Instant::now() >= until {
            let name = t.thread().name().unwrap_or("a thread").to_string();
            log::info!("{name} is still busy; not waiting for it");
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = t.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_thread_isnt_waited_for() {
        let (tx, rx) = crossbeam_channel::bounded::<()>(0);
        let t = std::thread::spawn(move || {
            let _ = rx.recv();
        });
        let start = Instant::now();
        within(t, Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(tx);
        // One that's done is.
        within(std::thread::spawn(|| ()), Duration::from_secs(5));
    }
}
