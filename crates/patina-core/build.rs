//! Works out the version the app reports, as PATINA_VERSION for
//! `crate::version`: the release tag the build scripts pass in, else
//! `git describe` for a build from a checkout, else Cargo.toml's version.
//! A leading v or V comes off either way, so tag V4.4.0 reports 4.4.0.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PATINA_VERSION");
    let given = std::env::var("PATINA_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let version = given
        .or_else(git_describe)
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    let version = version.trim().trim_start_matches(['v', 'V']);
    println!("cargo:rustc-env=PATINA_VERSION={version}");
}

fn git_describe() -> Option<String> {
    let dir = std::env::var("CARGO_MANIFEST_DIR").ok()?;
    let out = Command::new("git")
        .args(["describe", "--tags", "--always"])
        .current_dir(&dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v = String::from_utf8(out.stdout).ok()?.trim().to_string();
    watch_git(Path::new(&dir));
    (!v.is_empty()).then_some(v)
}

/// Build again when the commit or the tags change, so a local build's
/// version stays current. Only files that exist: Cargo rebuilds every
/// time for a watched file that doesn't.
fn watch_git(dir: &Path) {
    let Some(git) = Command::new("git")
        .args(["rev-parse", "--absolute-git-dir"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| PathBuf::from(s.trim()))
    else {
        return;
    };
    let mut watch = vec![
        git.join("HEAD"),
        git.join("packed-refs"),
        git.join("refs/tags"),
    ];
    if let Ok(head) = std::fs::read_to_string(git.join("HEAD"))
        && let Some(r) = head.trim().strip_prefix("ref: ")
    {
        watch.push(git.join(r));
    }
    for p in watch.iter().filter(|p| p.exists()) {
        println!("cargo:rerun-if-changed={}", p.display());
    }
}
