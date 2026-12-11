//! Settings, Files: where the app keeps things.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { info, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    let file = |label: &'static str, p: &PathBuf| Setting {
        disabled: None,
        key: Key::Info(label),
        label: label.into(),
        help: "",
        control: Control::Info(p.display().to_string()),
    };
    push("Files", file("Config file", &info.config_path));
    if !info.no_library {
        push("Files", file("Library index", &info.db_path));
        push("Files", file("Downloaded episodes", &info.offline_dir));
        push("Files", file("Song cache", &info.cache_dir));
        push("Files", file("Pinned songs", &info.pinned_dir));
    }
}
