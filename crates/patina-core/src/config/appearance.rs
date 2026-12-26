//! The [appearance] section: layout, theme, backdrop, visualizer, sidebar.

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppearanceConfig {
    /// How the window is laid out.
    pub layout: Layout,
    /// How the Mini Player looks. A player from before 5.3 that's
    /// controlled from here doesn't say.
    #[serde(default)]
    pub mini_player: MiniLook,
    pub theme: Theme,
    /// The GUI's sidebar with the window wider than it's tall.
    pub sidebar_landscape: SidebarMode,
    /// And taller than it's wide.
    pub sidebar_portrait: SidebarMode,
    /// A blurred wash of the playing song's cover behind the window.
    pub backdrop: Backdrop,
    /// How strong it is, 10 to 100 percent.
    pub backdrop_strength: u8,
    /// Color the transport and Now Playing with the cover's own color.
    pub cover_accent: bool,
    /// Leave the technical readouts out: the bottom bar's limiter, EQ,
    /// amp, gain and format badges, and Now Playing's format, output and
    /// sound chain.
    pub minimal: bool,
    /// What Now Playing draws over the cover.
    pub visualizer: Visualizer,
    /// Minimal UX on its own while the phone is in car mode (Android Auto
    /// or a driving mode).
    pub minimal_driving: bool,
    /// The sidebar's groups folded to their heading ("Sources", "Play
    /// on"), in the window. None until one is folded or opened: then the
    /// window folds them once the library has somewhere to play from.
    pub sidebar_folded: Option<Vec<String>>,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            mini_player: MiniLook::default(),
            theme: Theme::default(),
            sidebar_landscape: SidebarMode::default(),
            sidebar_portrait: SidebarMode::default(),
            backdrop: Backdrop::default(),
            backdrop_strength: BACKDROP_STRENGTH,
            cover_accent: false,
            minimal: false,
            visualizer: Visualizer::Off,
            minimal_driving: true,
            sidebar_folded: None,
        }
    }
}

/// How the window is laid out. The terminal app has its own way.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Layout {
    /// The player on the left, the library beside it.
    #[default]
    Library,
    /// Covers edge to edge, with the player floating over them.
    RecordWall,
    /// The sidebar and the bottom bar, as it was up to version 4.
    Classic,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Library, Layout::RecordWall, Layout::Classic];

    pub fn as_str(self) -> &'static str {
        match self {
            Layout::Library => "library",
            Layout::RecordWall => "record-wall",
            Layout::Classic => "classic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Layout::Library => "Library",
            Layout::RecordWall => "Record Wall",
            Layout::Classic => "Classic",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        match self {
            Layout::Classic => 0,
            Layout::Library => 1,
            Layout::RecordWall => 2,
        }
    }
}

impl std::str::FromStr for Layout {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Layout::ALL
            .into_iter()
            .find(|l| l.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| format!("unknown layout \"{s}\" (library, record-wall, classic)"))
    }
}

/// How the Mini Player looks, which is Now Playing on a phone too.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum MiniLook {
    /// The song's waveform, its album, format and stars, and the lists.
    #[default]
    Normal,
    /// One flat color from the cover, and a few big buttons.
    Minimal,
}

impl MiniLook {
    pub const ALL: [MiniLook; 2] = [MiniLook::Normal, MiniLook::Minimal];

    pub fn as_str(self) -> &'static str {
        match self {
            MiniLook::Normal => "normal",
            MiniLook::Minimal => "minimal",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MiniLook::Normal => "Normal",
            MiniLook::Minimal => "Minimal",
        }
    }
}

impl std::str::FromStr for MiniLook {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        MiniLook::ALL
            .into_iter()
            .find(|l| l.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| format!("unknown Mini Player \"{s}\" (normal, minimal)"))
    }
}

/// Where the GUI draws the blurred cover of the song playing, over the
/// theme's own colors.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Backdrop {
    #[default]
    Off,
    /// Behind Now Playing.
    NowPlaying,
    /// Behind the views too.
    Everywhere,
}

impl Backdrop {
    pub const ALL: [Backdrop; 3] = [Backdrop::Off, Backdrop::NowPlaying, Backdrop::Everywhere];

    pub fn as_str(self) -> &'static str {
        match self {
            Backdrop::Off => "off",
            Backdrop::NowPlaying => "now-playing",
            Backdrop::Everywhere => "everywhere",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backdrop::Off => "Off",
            Backdrop::NowPlaying => "Now Playing",
            Backdrop::Everywhere => "Everywhere",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        match self {
            Backdrop::Off => 0,
            Backdrop::NowPlaying => 1,
            Backdrop::Everywhere => 2,
        }
    }
}

impl std::str::FromStr for Backdrop {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim().replace('_', "-");
        Backdrop::ALL
            .into_iter()
            .find(|b| b.as_str().eq_ignore_ascii_case(&s))
            .ok_or_else(|| format!("unknown backdrop \"{s}\" (off, now-playing, everywhere)"))
    }
}

/// What Now Playing shows over its cover. Clicking the cover steps
/// through them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Visualizer {
    /// Just the cover.
    #[default]
    Off,
    /// Spectrum bars rising from the bottom.
    Bars,
    /// The same bars, mirrored about the middle.
    Mirror,
    /// The wave itself, like an oscilloscope.
    Scope,
    /// The spectrum as rays around a ring.
    Ring,
}

impl Visualizer {
    pub const ALL: [Visualizer; 5] = [
        Visualizer::Off,
        Visualizer::Bars,
        Visualizer::Mirror,
        Visualizer::Scope,
        Visualizer::Ring,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Visualizer::Off => "off",
            Visualizer::Bars => "bars",
            Visualizer::Mirror => "mirror",
            Visualizer::Scope => "scope",
            Visualizer::Ring => "ring",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Visualizer::Off => "Off (just the cover)",
            Visualizer::Bars => "Bars",
            Visualizer::Mirror => "Mirrored bars",
            Visualizer::Scope => "Oscilloscope",
            Visualizer::Ring => "Ring",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        Visualizer::ALL.iter().position(|v| *v == self).unwrap_or(0) as i32
    }

    /// The next one, as a click on the cover steps.
    pub fn next(self) -> Visualizer {
        Visualizer::ALL[(self.index() as usize + 1) % Visualizer::ALL.len()]
    }
}

impl std::str::FromStr for Visualizer {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim();
        Visualizer::ALL
            .into_iter()
            .find(|v| v.as_str().eq_ignore_ascii_case(s))
            .ok_or_else(|| format!("unknown visualizer \"{s}\" (off, bars, mirror, scope, ring)"))
    }
}

/// The backdrop's strength when none is set.
pub const BACKDROP_STRENGTH: u8 = 60;

/// How the GUI's sidebar shows.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum SidebarMode {
    /// By the window's width: names when there's room, icons when not,
    /// and a drawer behind the menu button on a phone.
    #[default]
    Auto,
    /// Names, whatever the width (a drawer on a phone).
    Expanded,
    /// Icons only, whatever the width. A phone keeps them on screen
    /// instead of in a drawer.
    Folded,
}

impl SidebarMode {
    pub const ALL: [SidebarMode; 3] = [
        SidebarMode::Auto,
        SidebarMode::Expanded,
        SidebarMode::Folded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SidebarMode::Auto => "auto",
            SidebarMode::Expanded => "expanded",
            SidebarMode::Folded => "folded",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SidebarMode::Auto => "By width",
            SidebarMode::Expanded => "Expanded",
            SidebarMode::Folded => "Folded to icons",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        match self {
            SidebarMode::Auto => 0,
            SidebarMode::Expanded => 1,
            SidebarMode::Folded => 2,
        }
    }
}

impl std::str::FromStr for SidebarMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        SidebarMode::ALL
            .into_iter()
            .find(|m| m.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| format!("unknown sidebar mode \"{s}\" (auto, expanded, folded)"))
    }
}

/// How both apps look. The TUI follows it as well as the GUI.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Theme {
    /// Dark verdigris and copper, Runout's palette.
    #[default]
    Runout,
    /// Pastel pink and cream, rounded, with Japanese labels.
    KawaiiLight,
    /// The same, on dreamy lavender.
    KawaiiDark,
    /// Plain light: white and grey, one blue accent.
    Light,
    /// Plain dark: charcoal grey, the same blue.
    Dark,
    /// True black, so an OLED screen switches those pixels off. Saves
    /// battery on phones and stops grey glow in a dark room.
    Oled,
    /// The system's own colors: Material You on Android 12 and later, in
    /// the phone's light or dark mode. Elsewhere (and on older Android),
    /// plain Dark.
    System,
}

impl Theme {
    pub const ALL: [Theme; 7] = [
        Theme::Runout,
        Theme::System,
        Theme::Light,
        Theme::Dark,
        Theme::Oled,
        Theme::KawaiiLight,
        Theme::KawaiiDark,
    ];

    /// As written in config.toml.
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Runout => "runout",
            Theme::KawaiiLight => "kawaii-light",
            Theme::KawaiiDark => "kawaii-dark",
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Oled => "oled",
            Theme::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Runout => "Runout",
            Theme::KawaiiLight => "Kawaii Light",
            Theme::KawaiiDark => "Kawaii Dark",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
            Theme::Oled => "OLED (true black)",
            Theme::System => "System (Material You)",
        }
    }

    /// The GUI's palette number.
    pub fn index(self) -> i32 {
        match self {
            Theme::Runout => 0,
            Theme::KawaiiLight => 1,
            Theme::KawaiiDark => 2,
            Theme::Light => 3,
            Theme::Dark => 4,
            Theme::Oled => 5,
            Theme::System => 6,
        }
    }

    pub fn is_kawaii(self) -> bool {
        matches!(self, Theme::KawaiiLight | Theme::KawaiiDark)
    }

    /// Dark text on a pale ground.
    pub fn is_light(self) -> bool {
        matches!(self, Theme::KawaiiLight | Theme::Light)
    }
}

impl std::str::FromStr for Theme {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Theme::ALL
            .into_iter()
            .find(|t| t.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| {
                format!(
                    "unknown theme \"{s}\" (runout, system, light, dark, oled, kawaii-light, kawaii-dark)"
                )
            })
    }
}
