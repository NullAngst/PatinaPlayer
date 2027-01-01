//! Whether the connection is metered, the way Plasma and GNOME decide it:
//! NetworkManager's `Metered` property. A phone hotspot is the usual case.
//! A system without NetworkManager can say so itself ([`crate::system`]).

/// True when the system says the connection is (or is probably) metered.
/// False when it says otherwise, or when there's nothing to ask.
pub fn is_metered() -> bool {
    match crate::system::get().metered {
        Some(ask) => ask(),
        None => network_manager(),
    }
}

#[cfg(not(unix))]
fn network_manager() -> bool {
    false
}

#[cfg(unix)]
fn network_manager() -> bool {
    /// NetworkManager's NMMetered values.
    const YES: u32 = 1;
    const GUESS_YES: u32 = 3;
    match query() {
        Ok(v) => v == YES || v == GUESS_YES,
        Err(e) => {
            log::debug!("can't ask NetworkManager about metering: {e}");
            false
        }
    }
}

#[cfg(unix)]
fn query() -> zbus::Result<u32> {
    let conn = zbus::blocking::Connection::system()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
    )?;
    proxy.get_property::<u32>("Metered")
}
