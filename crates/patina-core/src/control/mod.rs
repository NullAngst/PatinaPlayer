//! Remote control over the local network: PatinaPlayer on a phone (or
//! another computer) driving this one, all of it. Its library, its queue
//! and its settings show in the other one's own window or terminal, and
//! everything done there is done here.
//!
//! The player being controlled runs a [`Server`]: a small HTTP server
//! speaking JSON, off until you turn it on, and only for whoever gives
//! its code. It announces itself with mDNS (`_patinaplayer._tcp`), so the
//! other side can list it without typing an address. The other side is a
//! [`Client`], and a [`link::Link`] keeps one going while a front end
//! shows the player at the other end.
//!
//! - `GET /api/hello`: who's there, and which [`API`] it speaks.
//! - `POST /api/pair`: agree on a key, by way of the code.
//! - `POST /api/sealed`: any of the rest, encrypted, and so is its answer.
//!
//! What goes inside that, as "METHOD /path", a line break and the body:
//!
//! - `POST /api/cmd`: do one thing. The body is a [`Cmd`]:
//!   `{"cmd":"next"}`. With a [`Sync`] under `sync`, the answer is a
//!   [`Reply`]: what it gave back, and what's new since.
//! - `POST /api/state`: just what's new. The body is a [`Sync`].
//! - `GET /api/art`: a cover or an artist's picture, by `kind`, `path` and
//!   `size`. `POST /api/art` saves one.
//! - `GET /api/scope`: the sound going out, for a visualizer.
//! - `GET /api/stream`: the sound itself, while this player plays on the
//!   one controlling it ([`crate::cast::controller`]).
//! - `POST /api/hello`: who's controlling it. The body is a [`Hello`].
//! - `POST /api/bye`: it's done.
//! - `POST /api/play` and what's under it: another player's sound, to play
//!   here ([`play_here`]).
//!
//! The last is the other way round: whoever does that has the music, and
//! this device is only where it comes out. A device can take either, or
//! both, each with a switch of its own.
//!
//! What the messages mean to the app is in [`crate::browse::far`].
//!
//! The code itself never crosses the network, and nothing but who's there
//! goes unencrypted: see [`sealed`].

mod client;
mod door;
mod envelope;
mod in_step;
pub mod link;
pub mod name;
mod pace;
mod pictures;
pub mod play_here;
pub mod play_there;
mod sealed;
mod server;
pub(crate) mod speaker;
pub mod wire;

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use self::client::{Client, Found, discover, named};
pub use self::play_here::Receiver;
pub use self::play_there::PlayThere;
pub use self::server::{App, Ask, Control, Server, Waker};
pub use crate::browse::far::{Cmd, Reply, Sync};

/// The version of the commands and answers. It goes up whenever one
/// changes shape, and controlling a whole app takes the same one at both
/// ends: two that don't match say so, rather than half work. 1, which
/// didn't say, had only play, pause and the like. 3 is encrypted. 4 can
/// play on the controller. 5 has names people choose. 6 says how it looks,
/// 8 with everything in Appearance. 9 has players remembered. 10 lists who
/// controls it, and long lists come as only what changed in them. 11 has
/// the layouts. 12 has devices to play on.
pub const API: u32 = 12;

/// What PatinaPlayer calls itself in a [`Hello`].
const APP: &str = "PatinaPlayer";
const SERVICE: &str = "_patinaplayer._tcp.local.";
/// What the server says to the wrong code.
pub const WRONG_CODE: &str = "wrong code";
/// What a player says that's controlling another one itself. Nobody
/// controls it meanwhile: two that controlled each other would go round in
/// circles, and so would a longer ring.
pub const BUSY: &str = "it's in remote control mode itself";
/// Players that may control this one at once.
pub const MAX_CONTROLLERS: usize = 5;
/// What it says to one more.
pub const FULL: &str = "five devices control it already";
/// What a device says that only plays what others send it.
pub const PLAY_ONLY: &str = "it only plays what others send it: pick it under Play on";
/// And to one it was made to end it with, from its Settings.
pub const SHOWN_OUT: &str = "it was ended over there";
/// How a player that didn't answer is told from one that said no.
pub(crate) const UNREACHED: &str = "can't reach";
/// The most a player takes from someone who hasn't shown they have its
/// code, or the other way round: half a key, or the message that shows it.
const STRANGER_MAX: usize = 1024;
/// How long a connection stays open with nothing asked.
const IDLE: Duration = Duration::from_secs(20);

/// Who's there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub app: String,
    pub name: String,
    #[serde(default)]
    pub api: u32,
    /// A controller's own, the same for as long as it controls the player,
    /// to tell two with the same name apart.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// It's here to play its own music there, not to control the player.
    /// Said by the player: others may do that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub play: bool,
    /// Others can have it play in step with more devices
    /// ([`crate::output_on`]). One from before 5.4 doesn't say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_step: bool,
}

impl Hello {
    /// This player, said to another one.
    fn from(name: &str, id: &str) -> Self {
        Self {
            app: APP.into(),
            name: name.into(),
            api: API,
            id: id.into(),
            play: false,
            in_step: false,
        }
    }
}

/// Both ends of `POST /api/pair`: half a key each, as hex, and with the
/// answer, what to call the pairing from then on.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Pair {
    share: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    session: String,
}

/// A command as it's sent: on its own, or with what the controller has
/// already, for the answer to say what's new.
#[derive(Debug, Serialize, Deserialize)]
struct Order {
    #[serde(flatten)]
    cmd: Cmd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sync: Option<Sync>,
    /// How long the controller waits for the answer, in milliseconds. It
    /// has told the person that nothing came of it by then, so it isn't
    /// done any more after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    within: Option<u64>,
}

/// Which picture to fetch: a song's, a folder's or an artist's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Picture {
    Track(PathBuf),
    Dir(PathBuf),
    Artist(String),
}

/// How many digits a new code has.
pub const CODE_DIGITS: usize = 8;

/// A fresh code. Codes saved before (six digits) still work.
pub fn new_code() -> String {
    crate::random::digits(CODE_DIGITS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands from before the whole app could be controlled mean
    /// what they did.
    #[test]
    fn commands_are_what_they_were() {
        use crate::Command;
        for (said, does) in [
            (r#"{"cmd":"toggle"}"#, Command::TogglePause),
            (r#"{"cmd":"next"}"#, Command::Next),
            (r#"{"cmd":"prev"}"#, Command::Back),
            (
                r#"{"cmd":"seek","ms":61000}"#,
                Command::Seek(Duration::from_secs(61)),
            ),
            (
                r#"{"cmd":"seek","ms":61000,"entry":7}"#,
                Command::SeekIn(7, Duration::from_secs(61)),
            ),
            (r#"{"cmd":"volume","value":0.5}"#, Command::SetVolume(0.5)),
            (r#"{"cmd":"volume","value":7}"#, Command::SetVolume(1.0)),
            (r#"{"cmd":"mute"}"#, Command::ToggleMute),
            (r#"{"cmd":"shuffle"}"#, Command::ToggleShuffle),
            (r#"{"cmd":"repeat"}"#, Command::CycleRepeat),
            (r#"{"cmd":"play_entry","id":7}"#, Command::PlayEntry(7)),
        ] {
            let c = serde_json::from_str::<Order>(said).unwrap();
            assert!(c.sync.is_none());
            let c = c.cmd.direct().unwrap();
            assert_eq!(format!("{c:?}"), format!("{does:?}"), "{said}");
        }
        // The heart is the app's to do.
        let c = serde_json::from_str::<Cmd>(r#"{"cmd":"love"}"#).unwrap();
        assert!(matches!(c, Cmd::Love {}) && c.direct().is_none());
    }

    #[test]
    fn a_command_reads_as_it_was_sent() {
        let o = Order {
            cmd: Cmd::SetSearch {
                q: "björk".to_string(),
            },
            sync: Some(Sync::default()),
            within: Some(3000),
        };
        let s = serde_json::to_string(&o).unwrap();
        assert!(s.starts_with(r#"{"cmd":"set_search","q":"björk""#), "{s}");
        let o: Order = serde_json::from_str(&s).unwrap();
        assert!(matches!(o.cmd, Cmd::SetSearch { q } if q == "björk"));
        assert!(o.sync.is_some() && o.within == Some(3000));
    }

    #[test]
    fn codes_are_eight_digits() {
        for _ in 0..20 {
            let c = new_code();
            assert_eq!(c.len(), CODE_DIGITS);
            assert!(c.chars().all(|c| c.is_ascii_digit()));
        }
    }
}
