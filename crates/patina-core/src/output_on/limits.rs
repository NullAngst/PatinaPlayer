//! Every number behind Output On, in one place.

use std::time::Duration;

/// Devices at once, this one included.
pub const DEVICES: usize = 5;
pub const DEVICES_MIN: usize = 2;
pub const DEVICES_MAX: usize = 10;

/// How far ahead of being heard the first sound after a start or a skip is
/// stamped: time for it to get everywhere.
pub const START: Duration = Duration::from_millis(700);
/// Going on after a pause. The sound is there already.
pub const RESUME: Duration = Duration::from_millis(300);
/// How far ahead a pause names the frame it stops on. More than an output
/// holds in step, or that one plays past it.
pub const STOP: Duration = Duration::from_millis(300);
/// Sound that's due sooner than this won't make it any more, so what comes
/// next gets new times.
pub const TOO_LATE: Duration = Duration::from_millis(100);
/// Where someone who joins in the middle begins.
pub const JOIN: Duration = Duration::from_millis(500);
/// How long the first sound waits for devices that are still connecting.
pub const GATHER: Duration = Duration::from_millis(2500);

/// Sound a device keeps ahead, and the most it goes up to when that ran
/// out.
pub const AHEAD: Duration = Duration::from_millis(2000);
pub const AHEAD_MAX: Duration = Duration::from_secs(4);

/// The output buffer asked for in step. What's in there can't be taken
/// back.
pub const OUTPUT_MS: u32 = 80;
/// Sound ready for the output beyond its own buffer.
pub const READY: Duration = Duration::from_millis(100);

/// Off by less than this is left alone.
pub const FINE_NS: i64 = 100_000;
/// Off by more than this isn't worth catching up with: it jumps.
pub const JUMP_NS: i64 = 5_000_000;
/// And by more than this, it doesn't wait to be sure.
pub const JUMP_NOW_NS: i64 = 60_000_000;
/// The most the speed changes to catch up. It moves the pitch by less than
/// a hundredth of a semitone.
pub const BEND: f64 = 0.0005;
/// At either end of a jump, so nothing clicks.
pub const FADE: Duration = Duration::from_millis(20);
/// Off by less than this is called in sync.
pub const IN_SYNC_US: i32 = 5_000;

/// One that hasn't answered for this long is being called again.
pub const QUIET: Duration = Duration::from_secs(3);

/// Clock checks: a few quickly, then now and then.
pub const CHECK_FIRST: u32 = 10;
pub const CHECK_SOON: Duration = Duration::from_millis(60);
pub const CHECK_EVERY: Duration = Duration::from_millis(1000);
/// How far apart two clocks may drift in a second.
pub const DRIFT_NS: i64 = 50_000;

/// A stamped time further off than this can only be a mistake.
pub const FARTHEST: Duration = Duration::from_secs(20);

/// How often a device that went away is tried again.
pub const AGAIN: Duration = Duration::from_secs(15);

/// The delay a person can set, either way: for PatinaPlayers, and for
/// devices that buffer as long as they like.
pub const DELAY_MS: i32 = 500;
pub const DELAY_STREAM_MS: i32 = 5000;

/// How long devices that take a stream are thought to keep it, until they
/// say how far they are.
pub const LAG_CHROMECAST: Duration = Duration::from_millis(3000);
pub const LAG_DLNA: Duration = Duration::from_millis(2500);
/// A snapserver plays this long after it got the sound, unless it's set
/// otherwise there.
pub const LAG_SNAPCAST: Duration = Duration::from_millis(1000);
/// The most sound a device can be fed ahead of the others.
pub const LAG_MAX: Duration = Duration::from_millis(6500);
