//! Output On: this player's music in several rooms at once, in step.
//!
//! The player makes the sound once, into its [`Outlet`], along with a
//! [`timeline`] that says when each frame is to be heard. Each room takes
//! it from there at its own pace, and sees to it that it's heard then:
//!
//! - [`here`]: this device.
//! - [`patina`]: another PatinaPlayer. It's told the times on its own
//!   clock, which [`clock`] keeps track of, and its side of it is
//!   `control/in_step.rs`.
//! - [`stream`]: a Chromecast, a DLNA renderer or a snapserver. Those play
//!   when they like, so they're only roughly in step.
//!
//! [`group`] holds them together. No room waits for another: one that's
//! gone, or slow, only costs itself.
//!
//! What a front end shows of it, and what's remembered, is in
//! [`crate::browse`].

mod clicks;
pub mod clock;
pub mod group;
mod here;
pub mod limits;
pub mod patina;
mod stream;
pub mod timeline;

use crate::cast::controller::GROUP;
use crate::cast::{Kind, Target};
use crate::control::Client;

pub use self::group::{Group, Room, RoomState, Spec};

/// A PatinaPlayer that said yes.
pub struct Connected {
    pub client: Client,
    pub name: String,
}

/// How well a room keeps up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sync {
    /// Off by this many microseconds, which is as good as none.
    In(i32),
    CatchingUp,
    /// It has stopped answering.
    Lost,
    /// Nobody can tell.
    Unknown,
}

/// All the rooms together, as what the player plays on.
pub fn target(devices: usize) -> Target {
    Target {
        kind: Kind::Patina,
        name: match devices {
            1 => "1 device".into(),
            n => format!("{n} devices"),
        },
        addr: GROUP.into(),
    }
}

/// `t` is all the rooms together, and not a device.
pub fn is_group(t: &Target) -> bool {
    t.addr == GROUP
}
