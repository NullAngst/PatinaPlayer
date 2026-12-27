//! Telling a server that one of its songs played or was hearted. When it's
//! away, that waits in the library (`library/server_waiting.rs`) until the
//! next sync.

use std::path::PathBuf;

use super::{Client, RemoteError, RemoteRef, registry};
use crate::library::Library;
use crate::library::server_waiting::Told;

/// Nobody took it, so it's worth keeping.
fn unheard(e: &RemoteError) -> bool {
    matches!(
        e,
        RemoteError::Http(_) | RemoteError::NotConnected(_) | RemoteError::Auth
    )
}

fn send(c: &dyn Client, song: &str, told: Told) -> super::Result<()> {
    match told {
        Told::Played(at) => c.report_play(song, at, true),
        Told::Hearted(on) => c.star(song, on),
    }
}

/// Tell the song's server, in the background. `db` is where it waits if
/// that doesn't work.
pub fn tell(db: Option<PathBuf>, song: RemoteRef, told: Told) {
    std::thread::spawn(move || {
        let res = registry()
            .client(&song.server)
            .and_then(|c| send(c.as_ref(), &song.id, told));
        let Err(e) = res else { return };
        log::info!("couldn't tell {} about a song: {e}", song.server);
        if let Some(db) = db
            && unheard(&e)
            && let Err(e) =
                Library::open(&db).and_then(|lib| lib.wait_for_server(&song.server, &song.id, told))
        {
            log::warn!("couldn't keep it for later: {e}");
        }
    });
}

/// Tell a server that's back everything that waited for it.
pub(super) fn tell_what_waited(lib: &Library, server: &str, c: &dyn Client) {
    let waiting = lib.waiting_for_server(server).unwrap_or_else(|e| {
        log::warn!("what waits for {server}: {e}");
        Vec::new()
    });
    for w in waiting {
        if let Err(e) = send(c, &w.song, w.told) {
            log::info!("{server} didn't take what waited for it: {e}");
            if unheard(&e) {
                return;
            }
        }
        if let Err(e) = lib.server_heard(w.id) {
            log::warn!("what waits for {server}: {e}");
            return;
        }
    }
}
