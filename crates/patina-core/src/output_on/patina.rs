//! Another PatinaPlayer as one of the rooms: calling on it, and its sound,
//! by way of [`crate::control::play_there`].

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{Connected, Sync, limits};
use crate::cast::Target;
use crate::control::name::tidy;
use crate::control::play_there::{self, PlayThere, Step};
use crate::control::{Client, WRONG_CODE};
use crate::locks::LockExt;
use crate::player::Player;

/// Why there's no playing there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum No {
    WrongCode,
    /// It's from before 5.4.
    TooOld,
    Other(String),
}

/// Call on the PatinaPlayer at `addr`, as `me`.
pub fn connect(addr: &str, code: &str, me: &str) -> Result<Connected, No> {
    let other = |why: String| match why.as_str() {
        WRONG_CODE => No::WrongCode,
        _ => No::Other(why),
    };
    let client = Client::new(addr, code).map_err(other)?.called(me).to_play();
    let there = client.hello().map_err(other)?;
    if !there.play {
        return Err(match there.api {
            ..12 => No::TooOld,
            _ => No::Other("\"Let others play here\" is off there".into()),
        });
    }
    if !there.in_step {
        return Err(No::TooOld);
    }
    play_there::start(&client).map_err(other)?;
    Ok(Connected {
        client,
        name: tidy(&there.name),
    })
}

pub(super) struct Patina {
    way: PlayThere,
    step: Arc<Step>,
}

impl Patina {
    pub fn new(client: Client, player: &Player, t: Target, step: Arc<Step>) -> Self {
        let way = PlayThere::in_step(client, player, t, step.clone());
        Self { way, step }
    }

    /// Why it stopped, once it has.
    pub fn over(&self) -> Option<String> {
        self.way.over()
    }

    pub fn sync(&self) -> Sync {
        // What it said last is no news of how it is.
        if self.way.quiet_for() >= limits::QUIET {
            return Sync::Lost;
        }
        if self.step.guessed.load(Ordering::Relaxed) {
            return Sync::Unknown;
        }
        match *self.step.off.locked() {
            Some(us) if us.abs() <= limits::IN_SYNC_US => Sync::In(us),
            _ => Sync::CatchingUp,
        }
    }
}
