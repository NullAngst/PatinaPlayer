//! Where this TV is on the network, for typing in when the app doesn't
//! find it by itself.

use std::net::{IpAddr, UdpSocket};

/// The address others on the network reach this device by. None while it
/// isn't connected.
pub fn own_address() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // Sends nothing: it only has the system say which way it would go.
    // The address is one kept for documentation.
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}
