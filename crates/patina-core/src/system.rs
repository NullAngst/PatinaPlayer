//! What the app leaves to the system it runs on. Each part is a slot that
//! a platform's own program can fill before anything else starts. An empty
//! one means the way it's done here: PipeWire and ALSA, the desktop's
//! keyring, NetworkManager, `xdg-open`.
//!
//! Android has slots of its own, from before this: see
//! [`crate::control::name::set_phone_source`] and its neighbors.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::audio::output::exclusive::{HwDevice, Refused};
use crate::audio::output::{OutDevice, Output, OutputConfig, OutputError};
use crate::audio::render::Renderer;
use crate::audio::{Depth, SharedRef};
use crate::browse::settings::Setting;

/// Where the sound goes, on a system with its own way out.
pub trait Sound: Send + Sync {
    /// The shared output: other apps play beside this one.
    fn open(&self, cfg: &OutputConfig, r: Renderer) -> Result<Box<dyn Output>, OutputError>;
    /// What it can play to, without the system's default.
    fn devices(&self) -> Vec<OutDevice>;
    /// The bit-perfect output. What's refused hands the renderer back, with
    /// the reason.
    fn open_exclusive(
        &self,
        cfg: &OutputConfig,
        depth: Depth,
        r: Renderer,
        shared: SharedRef,
    ) -> Result<Box<dyn Output>, Refused>;
    /// What the bit-perfect output can take over.
    fn exclusive_devices(&self) -> Vec<HwDevice>;
}

/// Which file a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNumbers {
    pub disk: u64,
    /// Its number on that disk, whatever it's called.
    pub file: String,
}

/// A row of Settings, and the group it's in.
pub type SettingsRow = (Option<&'static str>, Setting);

/// The slots.
#[derive(Default)]
pub struct System {
    pub sound: Option<&'static dyn Sound>,
    /// Where passwords are kept.
    pub passwords: Option<fn() -> Box<dyn crate::secrets::Keyring>>,
    /// Whether the connection is metered.
    pub metered: Option<fn() -> bool>,
    /// Whether the system hides this file or folder, apart from a name that
    /// starts with a dot.
    pub hidden: Option<fn(&Path) -> bool>,
    /// A name for a new file, made one that the system takes.
    pub file_name: Option<fn(String) -> String>,
    /// What `std::fs::canonicalize` gave, as the system's people write it.
    pub plain_path: Option<fn(PathBuf) -> PathBuf>,
    pub file_numbers: Option<fn(&Path) -> Option<FileNumbers>>,
    /// FFmpeg opening a file keeps others from replacing it, so files are
    /// opened here and handed to it.
    pub open_files_here: bool,
    /// Open a web page. Only ever asked for http and https.
    pub open_page: Option<fn(&str) -> bool>,
    /// Settings as this system shows them.
    pub settings: Option<fn(Vec<SettingsRow>) -> Vec<SettingsRow>>,
}

static SYSTEM: OnceLock<System> = OnceLock::new();

/// Fill the slots. First thing in `main`; only the first call counts.
pub fn set(s: System) {
    let _ = SYSTEM.set(s);
}

/// The slots, all empty unless they were filled.
pub(crate) fn get() -> &'static System {
    SYSTEM.get_or_init(System::default)
}

/// A name for a new file here.
pub(crate) fn file_name(name: String) -> String {
    match get().file_name {
        Some(f) => f(name),
        None => name,
    }
}

/// `std::fs::canonicalize`, in the form paths have everywhere else.
pub(crate) fn canonicalize(p: &Path) -> std::io::Result<PathBuf> {
    let p = std::fs::canonicalize(p)?;
    Ok(match get().plain_path {
        Some(f) => f(p),
        None => p,
    })
}
