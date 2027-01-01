#!/usr/bin/env bash
# Fails if code for Windows turns up outside this folder. The shared code
# may say what's Unix and what isn't, and the rest goes through the slots
# in crates/patina-core/src/system.rs.
#
#   bash Windows/check_separate.sh
set -euo pipefail
shopt -s inherit_errexit

HERE="$(cd -- "$(dirname -- "$0")" && pwd)" || exit 1
cd -- "$HERE/.." || exit 1

# Windows by name in Rust, and the crates only Windows/Cargo.toml has.
code='cfg(_attr)?\(.*windows|target_(os|family) *= *"windows"|cfg!\(.*windows|std::os::windows'
crates='windows|windows-sys|windows-core|winapi|winresource|wasapi|tray-icon|souvlaki|keyring|file-id|open'

bad=0
if found="$(grep -rnE --include='*.rs' -- "$code" crates)"; then
    printf 'Code for Windows outside Windows/:\n%s\n\n' "$found" >&2
    bad=1
fi
if found="$(grep -rnE --include=Cargo.toml -- "^($crates) *[=.]|cfg\(windows\)" Cargo.toml crates)"; then
    printf 'Crates for Windows outside Windows/Cargo.toml:\n%s\n\n' "$found" >&2
    bad=1
fi
[ "$bad" -eq 0 ] || exit 1
printf 'Everything for Windows is in Windows/.\n'
