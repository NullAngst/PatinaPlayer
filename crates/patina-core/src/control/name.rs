//! What this device is called, unless its player was given a name of its
//! own (`name` under `[remote]`).

use std::sync::OnceLock;

/// The most characters in a name. It has to fit in the announcement on the
/// network, and in a title: "Changing settings for ...".
const MAX: usize = 40;

/// Where a phone's name comes from: Java, on Android. Set by the Android
/// glue, and by any other system whose name for the device isn't its
/// hostname.
static PHONE_SOURCE: OnceLock<fn() -> Option<String>> = OnceLock::new();

/// The Android glue says where the phone's name comes from.
pub fn set_phone_source(f: fn() -> Option<String>) {
    let _ = PHONE_SOURCE.set(f);
}

/// This device's name: the one in its system settings, or its hostname.
/// Looked up once.
pub fn device_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let phone = PHONE_SOURCE.get().and_then(|f| f());
        phone
            .or_else(|| pretty(&std::fs::read_to_string("/etc/machine-info").ok()?))
            .map(|n| tidy(&n))
            .filter(|n| !n.is_empty())
            .or_else(|| told_apart(&hostname()?))
            .unwrap_or_else(|| {
                if cfg!(target_os = "android") {
                    "Android phone".into()
                } else {
                    "PatinaPlayer".into()
                }
            })
    })
}

#[cfg(unix)]
fn hostname() -> Option<String> {
    let name = rustix::system::uname();
    Some(name.nodename().to_string_lossy().into_owned())
}

/// Elsewhere it comes from [`set_phone_source`].
#[cfg(not(unix))]
fn hostname() -> Option<String> {
    None
}

/// A name as typed, made fit to show and to send: on one line, and not too
/// long.
pub fn tidy(name: &str) -> String {
    let words = name.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let cut: String = words.join(" ").chars().take(MAX).collect();
    cut.trim_end().to_string()
}

/// The name in a systemd machine-info file, which is what a desktop's
/// settings call the device name.
fn pretty(file: &str) -> Option<String> {
    let v = file
        .lines()
        .find_map(|l| l.trim().strip_prefix("PRETTY_HOSTNAME="))?;
    let quoted = |q| v.strip_prefix(q).and_then(|v| v.strip_suffix(q));
    Some(match (quoted('"'), quoted('\'')) {
        (Some(v), _) => v.replace('\\', ""),
        (_, Some(v)) => v.to_string(),
        _ => v.to_string(),
    })
}

/// A hostname, unless it's one that any computer has that wasn't given one.
fn told_apart(host: &str) -> Option<String> {
    let host = tidy(host);
    let first = host.split('.').next().unwrap_or_default();
    (!matches!(first, "" | "localhost" | "(none)")).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_fits_on_a_line() {
        assert_eq!(tidy("  Living \t room\n"), "Living room");
        assert_eq!(tidy(" \n "), "");
        assert_eq!(tidy("客厅 🎵"), "客厅 🎵");
        let long = tidy(&"ab ".repeat(40));
        assert!(
            long.chars().count() <= MAX && !long.ends_with(' '),
            "{long}"
        );
        // The longest there can be fits in what announces it.
        assert!("name=".len() + tidy(&"🎵".repeat(99)).len() <= 255);
    }

    #[test]
    fn the_device_name_is_read() {
        let file = "ICON_NAME=computer\nPRETTY_HOSTNAME=\"Sam's \\\"big\\\" PC\"\n";
        assert_eq!(pretty(file).as_deref(), Some("Sam's \"big\" PC"));
        assert_eq!(pretty("PRETTY_HOSTNAME=attic").as_deref(), Some("attic"));
        assert_eq!(pretty("CHASSIS=laptop\n"), None);
    }

    #[test]
    fn a_hostname_nobody_chose_is_no_name() {
        for no in ["", "localhost", "localhost.localdomain", "(none)"] {
            assert_eq!(told_apart(no), None, "{no}");
        }
        assert_eq!(told_apart("attic\n").as_deref(), Some("attic"));
        assert!(!device_name().is_empty());
    }
}
