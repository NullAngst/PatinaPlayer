//! Changing the file from the app: one value, a list, a section, with
//! comments and layout outside what changes left as they were.

use std::io::Write;

use super::*;
use crate::atomic_write::{Access, write_with};

/// Load the config file as an editable document, let `f` change it, and
/// write it back if `f` says it changed something. Comments and layout
/// outside what `f` touches stay as they were.
pub(super) fn edit(
    path: &Path,
    f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<bool, String>,
) -> Result<bool, ConfigError> {
    let text = if path.exists() {
        std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?
    } else {
        default_text()
    };
    let mut doc: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    let changed = f(&mut doc).map_err(|msg| ConfigError::Parse {
        path: path.to_path_buf(),
        msg,
    })?;
    if changed {
        // With a remote control code in it, it's nobody else's to read: a
        // code opens the whole app, here or on the other device.
        let remote = doc.get("remote");
        let code = |k| remote?.get(k)?.as_str();
        let players = remote.and_then(|r| r.get("player")?.as_array_of_tables());
        let theirs = players
            .into_iter()
            .flatten()
            .map(|p| p.get("code")?.as_str());
        let mut codes = theirs.chain(["code", "control_code"].map(code)).flatten();
        let access = if codes.any(|c| !c.is_empty()) {
            Access::Private
        } else {
            Access::Keep
        };
        let text = doc.to_string();
        write_with(path, access, |f| f.write_all(text.as_bytes())).map_err(|source| {
            ConfigError::Io {
                path: path.to_path_buf(),
                source,
            }
        })?;
    }
    Ok(changed)
}

pub(super) fn table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    name: &str,
) -> Result<&'a mut toml_edit::Table, String> {
    let t = doc.entry(name).or_insert(toml_edit::table());
    // An implicit table (only sub-tables, like [[radio.station]]) is fine.
    t.as_table_mut()
        .ok_or_else(|| format!("[{name}] is not a table"))
}

/// Write the EQ: the `[eq]` table, rewritten whole. The EQ view changes it
/// often (every drag), so the app owns this table; everything else in the
/// file stays as you wrote it.
pub fn set_eq(path: &Path, eq: &crate::eq::EqConfig) -> Result<bool, ConfigError> {
    let text = toml::to_string(eq).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let fresh: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    edit(path, move |doc| {
        let mut t = fresh.as_table().clone();
        t.set_implicit(false);
        // Where [eq] already is, or at the end of the file the first time.
        let pos = doc
            .get("eq")
            .and_then(|i| i.as_table())
            .and_then(|t| t.position())
            .unwrap_or(1 << 20);
        t.set_position(Some(pos));
        if let Some(d) = t.get_mut("devices").and_then(|i| i.as_table_mut()) {
            d.set_position(Some(pos));
        }
        let before = doc.to_string();
        let mut item = toml_edit::Item::Table(t);
        if let Some(tab) = item.as_table_mut() {
            tab.decor_mut().set_prefix(
                "\n# The EQ, as the EQ view leaves it. The app rewrites this table;\n# presets live in presets/eq/ next to this file.\n",
            );
        }
        doc.insert("eq", item);
        Ok(doc.to_string() != before)
    })
}

/// Write the amp stack: the `[amp]` table, rewritten whole, the same way
/// as the EQ's.
pub fn set_amp(path: &Path, amp: &crate::amp::AmpConfig) -> Result<bool, ConfigError> {
    let text = toml::to_string(amp).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let fresh: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    edit(path, move |doc| {
        let mut t = fresh.as_table().clone();
        t.set_implicit(false);
        let pos = doc
            .get("amp")
            .and_then(|i| i.as_table())
            .and_then(|t| t.position())
            .unwrap_or(1 << 20);
        t.set_position(Some(pos));
        for key in ["devices", "units"] {
            match t.get_mut(key) {
                Some(toml_edit::Item::Table(d)) => d.set_position(Some(pos)),
                Some(toml_edit::Item::ArrayOfTables(a)) => {
                    for d in a.iter_mut() {
                        d.set_position(Some(pos));
                    }
                }
                _ => {}
            }
        }
        let before = doc.to_string();
        let mut item = toml_edit::Item::Table(t);
        if let Some(tab) = item.as_table_mut() {
            tab.decor_mut().set_prefix(
                "\n# The amp stack, as the Amp view leaves it. The app rewrites this\n# table; presets live in presets/amp/ next to this file.\n",
            );
        }
        doc.insert("amp", item);
        Ok(doc.to_string() != before)
    })
}

/// Who scrobbles one server's songs: `[lastfm.servers] name = "mode"`.
pub fn set_scrobble_mode(
    path: &Path,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    set_mode_in(path, "lastfm", server, mode)
}

/// Who tells ListenBrainz: `[listenbrainz.servers] name = "mode"`.
pub fn set_listenbrainz_mode(
    path: &Path,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    set_mode_in(path, "listenbrainz", server, mode)
}

pub(super) fn set_mode_in(
    path: &Path,
    section: &'static str,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let lf = table(doc, section)?;
        let servers = lf
            .entry("servers")
            .or_insert(toml_edit::table())
            .as_table_mut()
            .ok_or("the servers table there is not a table")?;
        let old = servers
            .get(server)
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if old.as_deref() == Some(mode.as_str()) {
            return Ok(false);
        }
        servers.insert(server, toml_edit::value(mode.as_str()));
        Ok(true)
    })
}

/// Replace the station list with `stations`, in order.
pub fn set_stations(path: &Path, stations: &[Station]) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let radio = table(doc, "radio")?;
        radio.set_implicit(true);
        let mut arr = toml_edit::ArrayOfTables::new();
        for s in stations {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(s.name.clone()));
            t.insert("url", toml_edit::value(s.url.clone()));
            arr.push(t);
        }
        if arr.is_empty() {
            radio.remove("station");
        } else {
            radio.insert("station", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

/// Replace the players this one has controlled, and the one of them it
/// controls from the start.
pub fn set_players(path: &Path, remote: &RemoteConfig) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let t = table(doc, "remote")?;
        // From when it was only the last one.
        for old in ["control", "control_code", "control_name"] {
            t.remove(old);
        }
        let start = remote.control_on_start.as_deref().unwrap_or_default();
        t.insert("control_on_start", toml_edit::value(start));
        let mut arr = toml_edit::ArrayOfTables::new();
        for p in &remote.players {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(&p.name));
            t.insert("addr", toml_edit::value(&p.addr));
            t.insert("code", toml_edit::value(&p.code));
            arr.push(t);
        }
        if arr.is_empty() {
            t.remove("player");
        } else {
            t.insert("player", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

/// Replace the server list with `servers`, in order.
pub fn set_servers(path: &Path, servers: &[ServerConfig]) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let mut arr = toml_edit::ArrayOfTables::new();
        for s in servers {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(s.name.clone()));
            t.insert("url", toml_edit::value(s.url.clone()));
            t.insert("kind", toml_edit::value(s.kind.as_str()));
            if s.kind.logs_in() {
                t.insert("user", toml_edit::value(s.user.clone()));
            }
            if s.kind.transcodes() {
                t.insert("stream", toml_edit::value(s.stream.as_str()));
                t.insert("bitrate", toml_edit::value(i64::from(s.bitrate)));
            }
            if !s.udn.is_empty() {
                t.insert("udn", toml_edit::value(s.udn.clone()));
            }
            if s.kind == ServerKind::Plex {
                t.insert("plex_pass", toml_edit::value(s.extras));
            }
            arr.push(t);
        }
        if arr.is_empty() {
            doc.remove("server");
        } else {
            doc.insert("server", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

/// Add or remove a podcast feed URL.
pub fn edit_podcast_feed(path: &Path, url: &str, add: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let pods = table(doc, "podcasts")?;
        let arr = pods
            .entry("feeds")
            .or_insert(toml_edit::value(toml_edit::Array::new()))
            .as_array_mut()
            .ok_or("podcasts.feeds is not a list")?;
        let has = arr.iter().any(|v| v.as_str() == Some(url));
        if add && !has {
            arr.push(url);
            Ok(true)
        } else if !add && has {
            arr.retain(|v| v.as_str() != Some(url));
            Ok(true)
        } else {
            Ok(false)
        }
    })
}

/// Save podcast speed and silence trimming.
pub fn set_podcast_playback(path: &Path, speed: f64, trim: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let pods = table(doc, "podcasts")?;
        let speed = (speed * 100.0).round() / 100.0;
        pods.insert("speed", toml_edit::value(speed));
        pods.insert("trim_silence", toml_edit::value(trim));
        Ok(true)
    })
}

/// Set one value, like `output.buffer_ms = 300`, keeping the rest of the
/// file as it was.
pub fn set_value(
    path: &Path,
    section: &str,
    key: &str,
    value: impl Into<toml_edit::Value>,
) -> Result<bool, ConfigError> {
    let value = value.into();
    edit(path, |doc| {
        let t = table(doc, section)?;
        let bare = |v: &toml_edit::Value| {
            let mut v = v.clone();
            v.decor_mut().clear();
            v.to_string()
        };
        let same = t
            .get(key)
            .and_then(|i| i.as_value())
            .is_some_and(|v| bare(v) == bare(&value));
        if same {
            return Ok(false);
        }
        // Keep a trailing comment on the line if there was one.
        let suffix = t
            .get(key)
            .and_then(|i| i.as_value())
            .and_then(|v| v.decor().suffix().cloned());
        let mut v = value;
        if let Some(sfx) = suffix {
            v.decor_mut().set_suffix(sfx);
        }
        t.insert(key, toml_edit::Item::Value(v));
        Ok(true)
    })
}

/// Add or remove a library folder in the config file, keeping the rest of
/// the file as you wrote it. Returns false if nothing needed changing.
pub fn edit_library_folder(path: &Path, folder: &Path, add: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| edit_folders(doc, folder, add))
}

pub(super) fn edit_folders(
    doc: &mut toml_edit::DocumentMut,
    folder: &Path,
    add: bool,
) -> Result<bool, String> {
    let lib = table(doc, "library")?;
    let arr = lib
        .entry("folders")
        .or_insert(toml_edit::value(toml_edit::Array::new()))
        .as_array_mut()
        .ok_or("library.folders is not a list")?;
    let same = |v: &toml_edit::Value| v.as_str().is_some_and(|s| expand_tilde(s) == folder);
    if add {
        if arr.iter().any(same) {
            return Ok(false);
        }
        arr.push(contract_tilde(folder));
        Ok(true)
    } else {
        let before = arr.len();
        arr.retain(|v| !same(v));
        Ok(arr.len() != before)
    }
}
