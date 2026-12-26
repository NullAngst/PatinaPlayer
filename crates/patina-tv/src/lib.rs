//! PatinaPlayer for a TV: something for the player on a phone or PC to
//! play on, with the cover and the song on the screen. It has no library
//! and no player of its own ([`patina_core::control::play_here`] does the
//! playing), and it's worked with the TV's remote.

mod address;
pub mod pin;
pub mod screen;
pub mod stage;
pub mod tv;

#[cfg(target_os = "android")]
mod android;

slint::include_modules!();
