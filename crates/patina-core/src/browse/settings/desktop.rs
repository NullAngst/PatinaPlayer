//! Settings, Desktop: the tray, the menu entry and the display server.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Desktop",
        Setting {
            disabled: None,
            key: Key::Tray,
            label: "Tray icon".into(),
            help: "An icon in the system tray: click it to show or hide the window, middle-click to play or pause, right-click for a menu. Desktop app only.",
            control: Control::Toggle(cfg.desktop.tray),
        },
    );
    push(
        "Desktop",
        Setting {
            disabled: (!cfg.desktop.tray).then_some("Needs the tray icon"),
            key: Key::CloseToTray,
            label: "Close to tray".into(),
            help: "Closing the window hides it to the tray and keeps playing. Off, closing quits. Ctrl+Q always quits.",
            control: Control::Toggle(cfg.desktop.close_to_tray),
        },
    );
    // Everything else gets its entry from whatever installed it.
    if crate::menu_entry::appimage().is_some() {
        push(
            "Desktop",
            Setting {
                disabled: None,
                key: Key::MenuEntry,
                label: "In the app menu".into(),
                help: "Adds this AppImage to your app menu, for your user only. It's also what gives the window its own icon on Wayland. It follows the AppImage you last started, so a new version takes over once you've run it. Off removes it again.",
                control: Control::Toggle(cfg.desktop.menu_entry),
            },
        );
    }
    push(
        "Desktop",
        Setting {
            disabled: None,
            key: Key::Display,
            label: "Display server".into(),
            help: "How the window reaches the screen. Automatic uses Wayland when the desktop has it, X11 otherwise. X11 goes through XWayland on a Wayland desktop, for when something works better there (a window position remembered, a screen recorder). Takes effect the next time the app starts.",
            control: Control::Choice {
                options: vec![
                    ("auto".into(), "Automatic (Wayland)".into()),
                    ("x11".into(), "X11".into()),
                ],
                index: usize::from(cfg.desktop.x11),
            },
        },
    );
}
