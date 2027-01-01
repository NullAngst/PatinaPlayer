//! PatinaPlayer for Windows. Everything the app does is in the shared core
//! and window; what's here is what Windows does differently, handed to them
//! before they start ([`start_with_windows`]).
//!
//! No other part of the repository has code for Windows in it, and this
//! folder has nothing else. `check_separate.sh` sees to that.

#![cfg(windows)]

pub mod console;
mod credential_manager;
mod desktop;
mod exclusive_output;
mod file_names;
mod file_numbers;
mod hidden_files;
mod media_keys;
mod metered;
mod output_devices;
mod playing_clock;
mod real_paths;
mod settings_rows;
mod shared_output;
pub mod software_drawing;
mod sound;
mod tray;
mod web_pages;

/// Tell the core and the window what Windows does its own way. First thing,
/// before either has done anything.
pub fn start_with_windows() {
    if let Err(e) = windows::core::init_mta() {
        // No sound, then, and no media keys; each says so itself.
        eprintln!("COM didn't start: {e}");
    }
    patina_core::system::set(patina_core::system::System {
        sound: Some(&sound::Wasapi),
        passwords: Some(credential_manager::store),
        metered: Some(metered::is_metered),
        hidden: Some(hidden_files::is_hidden),
        file_name: Some(file_names::allowed),
        plain_path: Some(real_paths::plain),
        file_numbers: Some(file_numbers::of),
        open_files_here: true,
        open_page: Some(web_pages::open),
        settings: Some(settings_rows::for_windows),
    });
    patina_core::control::name::set_phone_source(|| std::env::var("COMPUTERNAME").ok());
    patina_gui::desktop::set_maker(desktop::make);
}
