//! The desktop around the window: MPRIS2 for media keys and the panel's
//! media widget, and the tray icon (a StatusNotifierItem, which is what
//! Plasma's system tray and most others show).
//!
//! Both run on threads of their own. What they need from the window comes
//! back as [`Action`]s, which the bridge applies on the UI thread.
//!
//! Android has neither: its media session and notification live in the
//! app's Java service, fed from `crates/patina-android`. There, this is a
//! stand-in that does nothing. Any other system brings its own through
//! `set_maker`.

#[cfg(target_os = "android")]
pub use stand_in::Desktop;

#[cfg(all(unix, not(target_os = "android")))]
pub use linux::Desktop;

#[cfg(not(unix))]
pub use elsewhere::{Desktop, Parts, set_maker};

/// What the desktop asked the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Show the window and bring it forward.
    Show,
    /// The tray icon was clicked: show it if hidden, hide it if showing.
    Toggle,
    Quit,
}

#[cfg(target_os = "android")]
mod stand_in {
    use super::Action;
    use patina_core::browse::far::Heard;

    pub struct Desktop;

    impl Desktop {
        pub fn start(_heard: Heard, _tray: bool) -> Self {
            Desktop
        }
        pub fn has_tray(&self) -> bool {
            false
        }
        pub fn set_tray(&mut self, _on: bool) {}
        pub fn tick(&mut self, _heard: Heard) -> Vec<Action> {
            Vec::new()
        }
    }
}

/// A system without D-Bus: its own program brings the tray and the media
/// keys.
#[cfg(not(unix))]
mod elsewhere {
    use super::Action;
    use patina_core::browse::far::Heard;
    use std::sync::OnceLock;

    /// What [`Desktop`] is made of there. Made and used on the UI thread.
    pub trait Parts {
        fn has_tray(&self) -> bool;
        fn set_tray(&mut self, on: bool);
        /// Publish the state of the player that's `heard`, and collect what
        /// was asked of the window.
        fn tick(&mut self, heard: Heard) -> Vec<Action>;
    }

    pub type Maker = fn(Heard, bool) -> Box<dyn Parts>;

    static MAKER: OnceLock<Maker> = OnceLock::new();

    /// Say how they're made, before the window starts.
    pub fn set_maker(m: Maker) {
        let _ = MAKER.set(m);
    }

    /// Nothing at all unless somebody brought them.
    pub struct Desktop(Option<Box<dyn Parts>>);

    impl Desktop {
        pub fn start(heard: Heard, tray: bool) -> Self {
            Desktop(MAKER.get().map(|make| make(heard, tray)))
        }
        pub fn has_tray(&self) -> bool {
            self.0.as_ref().is_some_and(|p| p.has_tray())
        }
        pub fn set_tray(&mut self, on: bool) {
            if let Some(p) = &mut self.0 {
                p.set_tray(on);
            }
        }
        pub fn tick(&mut self, heard: Heard) -> Vec<Action> {
            self.0.as_mut().map(|p| p.tick(heard)).unwrap_or_default()
        }
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod linux {
    use super::Action;
    use crate::tray_picture::TrayPictures;

    use crossbeam_channel::{Receiver, Sender, unbounded};
    use ksni::blocking::{Handle, TrayMethods};
    use patina_core::browse::far::Heard;
    use patina_core::mpris::{Abilities, Mpris, Request};
    use patina_core::{Command, PlayState};

    pub struct Desktop {
        mpris: Option<(Mpris, Receiver<Request>)>,
        tray: Option<Handle<Tray>>,
        /// The tray setting as last applied, so a failed start isn't retried
        /// every tick.
        tray_wanted: bool,
        tray_rx: Receiver<Action>,
        tray_tx: Sender<Action>,
        /// What the tray shows now, so it's only touched on a change.
        shown: (PlayState, String),
        heard: Heard,
    }

    impl Desktop {
        pub fn start(heard: Heard, tray: bool) -> Self {
            let mpris = match Mpris::start(heard.clone(), Abilities { raise: true }) {
                Ok(m) => Some(m),
                Err(e) => {
                    log::info!("no MPRIS (media keys, panel widget): {e}");
                    None
                }
            };
            let (tray_tx, tray_rx) = unbounded();
            let mut d = Self {
                mpris,
                tray: None,
                tray_wanted: tray,
                tray_rx,
                tray_tx,
                shown: (PlayState::Stopped, String::new()),
                heard,
            };
            if tray {
                d.start_tray();
            }
            d
        }

        fn start_tray(&mut self) {
            let t = Tray {
                heard: self.heard.clone(),
                actions: self.tray_tx.clone(),
                state: PlayState::Stopped,
                title: String::new(),
                icons: TrayPictures::new(),
            };
            // A Flatpak can't have the name on the bus that a tray icon
            // usually takes. The tray finds it without.
            let sandboxed = patina_core::desktop_id::flatpak().is_some();
            match t.disable_dbus_name(sandboxed).spawn() {
                Ok(h) => self.tray = Some(h),
                Err(e) => log::info!("no tray icon: {e}"),
            }
        }

        /// Whether the tray icon is up, so closing the window can hide to it.
        pub fn has_tray(&self) -> bool {
            self.tray.as_ref().is_some_and(|h| !h.is_closed())
        }

        /// Turn the tray icon on or off, from Settings.
        pub fn set_tray(&mut self, on: bool) {
            if on == self.tray_wanted {
                return;
            }
            self.tray_wanted = on;
            if on && self.tray.is_none() {
                self.start_tray();
                self.shown = (PlayState::Stopped, String::new());
            } else if !on && let Some(h) = self.tray.take() {
                h.shutdown().wait();
            }
        }

        /// Publish the state of the player that's `heard`, and collect what
        /// was asked of the window.
        pub fn tick(&mut self, heard: Heard) -> Vec<Action> {
            let mut out = Vec::new();
            if let Some((m, rx)) = &mut self.mpris {
                m.update(&heard);
                for r in rx.try_iter() {
                    out.push(match r {
                        Request::Raise => Action::Show,
                        Request::Quit => Action::Quit,
                    });
                }
            }
            out.extend(self.tray_rx.try_iter());
            let other = !self.heard.player.is(&heard.player);
            self.heard = heard;
            if let Some(h) = &self.tray {
                let snap = self.heard.player.snapshot();
                let title = match &snap.track {
                    Some(t) => match &t.artist {
                        Some(a) => format!("{} · {a}", t.display_title()),
                        None => t.display_title(),
                    },
                    None => String::new(),
                };
                let now = (snap.state, title);
                if other || now != self.shown {
                    self.shown = now.clone();
                    h.update(|t| {
                        t.heard = self.heard.clone();
                        t.state = now.0;
                        t.title = now.1;
                    });
                }
            }
            out
        }
    }

    /// The tray icon. Play, pause, next and back go straight to the player;
    /// showing the window and quitting go back to the UI thread.
    struct Tray {
        heard: Heard,
        actions: Sender<Action>,
        state: PlayState,
        title: String,
        icons: TrayPictures,
    }

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            "patinaplayer".into()
        }

        fn title(&self) -> String {
            "PatinaPlayer".into()
        }

        fn category(&self) -> ksni::Category {
            ksni::Category::ApplicationStatus
        }

        // A pixmap rather than a theme icon name: hosts prefer the name when
        // they have it, and the name can't show whether it's playing.
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            icons(&self.icons, self.state)
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            let what = match self.state {
                PlayState::Playing => "Playing",
                PlayState::Paused => "Paused",
                PlayState::Stopped => "Stopped",
            };
            ksni::ToolTip {
                title: "PatinaPlayer".into(),
                description: if self.title.is_empty() {
                    what.into()
                } else {
                    format!("{what}: {}", self.title)
                },
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.actions.send(Action::Toggle);
        }

        /// Middle click: play or pause, the way most players do it.
        fn secondary_activate(&mut self, _x: i32, _y: i32) {
            self.heard.player.send(Command::TogglePause);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            let item = |label: &str, f: fn(&mut Self)| -> ksni::MenuItem<Self> {
                StandardItem {
                    label: label.into(),
                    activate: Box::new(f),
                    ..Default::default()
                }
                .into()
            };
            let mut v = Vec::new();
            if !self.title.is_empty() {
                v.push(
                    StandardItem {
                        label: self.title.replace('_', "__"),
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                );
                v.push(ksni::MenuItem::Separator);
            }
            v.push(item(
                if self.state == PlayState::Playing {
                    "Pause"
                } else {
                    "Play"
                },
                |t| t.heard.player.send(Command::TogglePause),
            ));
            v.push(item("Next", |t| t.heard.player.send(Command::Next)));
            v.push(item("Back", |t| t.heard.player.send(Command::Back)));
            v.push(ksni::MenuItem::Separator);
            v.push(item("Show PatinaPlayer", |t| {
                let _ = t.actions.send(Action::Show);
            }));
            v.push(item("Quit", |t| {
                let _ = t.actions.send(Action::Quit);
            }));
            v
        }
    }

    /// The tray's pictures, as ksni takes them.
    fn icons(t: &TrayPictures, state: PlayState) -> Vec<ksni::Icon> {
        t.for_state(state).iter().map(argb).collect()
    }

    fn argb(img: &image::RgbaImage) -> ksni::Icon {
        let mut data = Vec::with_capacity(img.len());
        for p in img.pixels() {
            let [r, g, b, a] = p.0;
            data.extend_from_slice(&[a, r, g, b]);
        }
        ksni::Icon {
            width: img.width() as i32,
            height: img.height() as i32,
            data,
        }
    }
}
