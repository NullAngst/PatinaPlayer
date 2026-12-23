//! Remote control codes in the config. One opens the whole app, here or on
//! another device, so a file that has any is for you alone to read.

use std::os::unix::fs::PermissionsExt;

use super::*;

impl RemoteConfig {
    fn has_codes(&self) -> bool {
        let theirs = self.players.iter().map(|p| &p.code);
        theirs.chain([&self.code]).any(|c| !c.is_empty())
    }
}

/// The same for the file as it's about to be written.
pub(super) fn has_codes(doc: &toml_edit::DocumentMut) -> bool {
    let remote = doc.get("remote");
    let code = |k| remote?.get(k)?.as_str();
    let players = remote.and_then(|r| r.get("player")?.as_array_of_tables());
    let theirs = players
        .into_iter()
        .flatten()
        .map(|p| p.get("code")?.as_str());
    let mut codes = theirs.chain(["code", "control_code"].map(code)).flatten();
    codes.any(|c| !c.is_empty())
}

/// Close the file at `path` to everyone else if it has codes in it. It's
/// written that way since 4.5.0, but may have been here for longer, or been
/// edited by hand.
pub fn close_to_others(path: &Path, remote: &RemoteConfig) -> std::io::Result<()> {
    if !remote.has_codes() {
        return Ok(());
    }
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o700))
}
