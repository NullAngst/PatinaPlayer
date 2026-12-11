//! PatinaPlayer core. Owns all state (queue, playback, output) so the TUI
//! and GUI are thin frontends that send commands and draw snapshots.

pub mod amp;
pub mod art;
pub mod artist_art;
pub mod atomic_write;
pub mod audio;
pub mod browse;
pub mod cache;
pub mod cast;
pub mod config;
pub mod control;
pub mod cover;
pub mod crash;
pub mod dsp;
pub mod eq;
pub mod extra_certs;
pub mod http_server;
pub mod ipod;
pub mod lastfm;
pub mod level;
pub mod library;
pub mod listenbrainz;
pub mod locks;
pub mod lyrics;
pub mod mix;
pub mod mpris;
pub mod net;
pub mod player;
pub mod podcast;
pub mod queue;
pub mod radio;
pub mod random;
pub mod remote;
pub mod scrobble;
pub mod secrets;
pub mod session;
pub mod sleep;
pub mod snapclient;
pub mod track;
pub mod version;
pub mod visual;

pub use audio::output::{Backend, OutputConfig};
pub use player::{Command, Event, PlayState, Player, PlayerConfig, Snapshot};
pub use queue::Repeat;
pub use track::TrackInfo;
pub use version::VERSION;
