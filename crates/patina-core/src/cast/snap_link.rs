//! The connection to a snapserver's TCP source. A thread of its own makes
//! it, since a snapserver that's off takes seconds to say so and the
//! player has other things to do, and makes it again when the snapserver
//! restarts. The music waits while there's none.

use crate::locks::LockExt;
use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Target, snapcast};

/// How long a snapserver that went away has to come back: long enough for
/// a restart.
const COME_BACK: Duration = Duration::from_secs(15);
/// Between two tries at that.
const AGAIN: Duration = Duration::from_millis(500);

pub(super) struct Link {
    sock: Mutex<Option<TcpStream>>,
    /// Told when the connection breaks, or is over.
    broke: Condvar,
    stop: Arc<AtomicBool>,
}

impl Link {
    /// Connect to `target`, and stay connected until `stop`. What goes
    /// wrong for good ends up in `error`.
    pub(super) fn start(
        target: &Target,
        stop: Arc<AtomicBool>,
        error: Arc<Mutex<Option<String>>>,
    ) -> std::io::Result<(Arc<Link>, JoinHandle<()>)> {
        let link = Arc::new(Link {
            sock: Mutex::new(None),
            broke: Condvar::new(),
            stop,
        });
        let (l, t) = (link.clone(), target.clone());
        let thread = std::thread::Builder::new()
            .name("patina-cast-snap".into())
            .spawn(move || {
                if let Err(e) = l.keep(&t)
                    && !l.stop.load(Ordering::Relaxed)
                {
                    log::warn!("cast: {e}");
                    *error.locked() = Some(e);
                }
            })?;
        Ok((link, thread))
    }

    /// Connected right now.
    pub(super) fn up(&self) -> bool {
        self.sock.locked().is_some()
    }

    pub(super) fn send(&self, pcm: &[u8]) {
        let mut g = self.sock.locked();
        if let Some(s) = g.as_mut()
            && let Err(e) = s.write_all(pcm)
        {
            log::info!("cast: the snapserver went away ({e}), connecting again");
            *g = None;
            self.broke.notify_all();
        }
    }

    /// Once `stop` is set.
    pub(super) fn close(&self) {
        if let Some(s) = self.sock.locked().take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        self.broke.notify_all();
    }

    fn keep(&self, t: &Target) -> Result<(), String> {
        self.put(connect(t)?);
        while self.wait_until_broken() {
            let give_up = Instant::now() + COME_BACK;
            loop {
                match connect(t) {
                    Ok(s) => break self.put(s),
                    Err(e) if Instant::now() >= give_up => {
                        return Err(format!("{}: the snapserver went away ({e})", t.name));
                    }
                    Err(_) if self.stop.load(Ordering::Relaxed) => return Ok(()),
                    Err(_) => std::thread::sleep(AGAIN),
                }
            }
            log::info!("cast: connected to {} again", t.name);
        }
        Ok(())
    }

    fn put(&self, s: TcpStream) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = s.set_nodelay(true);
        let mut g = self.sock.locked();
        // Under the lock, so it can't slip in after a close.
        if !self.stop.load(Ordering::Relaxed) {
            *g = Some(s);
        }
    }

    /// False when it's over.
    fn wait_until_broken(&self) -> bool {
        let g = self.sock.locked();
        let g = self
            .broke
            .wait_while(g, |s| s.is_some() && !self.stop.load(Ordering::Relaxed))
            .unwrap_or_else(PoisonError::into_inner);
        drop(g);
        !self.stop.load(Ordering::Relaxed)
    }
}

/// One connection to its TCP source, which is added over the control API
/// if it isn't in snapserver.conf. One added like that is gone after a
/// restart, so it's looked for every time.
fn connect(t: &Target) -> Result<TcpStream, String> {
    let ready = snapcast::ensure_source(t);
    snapcast::open(t).map_err(|e| match &ready {
        snapcast::Ready::NoControl(why) => format!(
            "can't reach the snapserver at {} ({e}); its control API didn't answer either ({why})",
            t.addr
        ),
        _ => format!(
            "the snapserver at {} won't take the connection ({e})",
            t.addr
        ),
    })
}
