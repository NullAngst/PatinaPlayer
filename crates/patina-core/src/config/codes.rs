//! Remote control codes in the config. One opens the whole app, here or on
//! another device, so a file that has any is for you alone to read.

use super::*;

impl Config {
    fn has_codes(&self) -> bool {
        let controlled = self.remote.players.iter().map(|p| &p.code);
        let theirs = controlled.chain(self.cast.players.iter().map(|d| &d.code));
        theirs.chain([&self.remote.code]).any(|c| !c.is_empty())
    }
}

/// The same for the file as it's about to be written.
pub(super) fn has_codes(doc: &toml_edit::DocumentMut) -> bool {
    let remote = doc.get("remote");
    let code = |k| remote?.get(k)?.as_str();
    let players = |of| doc.get(of)?.get("player")?.as_array_of_tables();
    let theirs = ["remote", "cast"]
        .into_iter()
        .filter_map(players)
        .flatten()
        .map(|p| p.get("code")?.as_str());
    let mut codes = theirs.chain(["code", "control_code"].map(code)).flatten();
    codes.any(|c| !c.is_empty())
}

/// Close the file at `path` to everyone else if it has codes in it. It's
/// written that way since 4.5.0, but may have been here for longer, or been
/// edited by hand.
pub fn close_to_others(path: &Path, config: &Config) -> std::io::Result<()> {
    if !config.has_codes() {
        return Ok(());
    }
    only_mine(path)
}

#[cfg(unix)]
fn only_mine(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o700))
}

/// Without Unix's modes: the folder it's in is only yours already.
#[cfg(not(unix))]
fn only_mine(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
