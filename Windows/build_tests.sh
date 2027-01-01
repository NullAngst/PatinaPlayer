#!/usr/bin/env bash
# Build the tests for Windows on Linux: the core's own, and the ones in this
# folder. They land in target/windows-tests/, for run_tests.sh on Windows.
#
# Usage: Windows/build_tests.sh
#   FFmpeg has to be in target/ffmpeg-windows already (build_ffmpeg.sh).
set -euo pipefail
shopt -s inherit_errexit

missing=()
for c in cargo jq pkg-config x86_64-w64-mingw32-gcc; do
    command -v "$c" >/dev/null 2>&1 || missing+=("$c")
done
if [ "${#missing[@]}" -gt 0 ]; then
    printf 'error: missing commands: %s\n' "${missing[*]}" >&2
    exit 1
fi

HERE="$(cd -- "$(dirname -- "$0")" && pwd)" || exit 1
ROOT="$(cd -- "$HERE/.." && pwd)" || exit 1
cd -- "$ROOT" || exit 1
OUT="$ROOT/target/windows-tests"

# shellcheck source-path=SCRIPTDIR source=windows_env.sh
. "$HERE/windows_env.sh"
# There's some fifty of them, with FFmpeg in each.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=true

rm -rf -- "${OUT:?}"
build() { # package features out
    local list file
    mkdir -p -- "$OUT/$3"
    list="$(cargo test --no-run --target "$WINDOWS_TARGET" \
        --target-dir "$ROOT/target/windows-build" \
        -p "$1" --no-default-features --features "$2" \
        --message-format=json-render-diagnostics |
        jq -r 'select(.profile.test == true) | .executable // empty')"
    while IFS= read -r file; do
        # The same file twice where that works: they're a hundred megabytes
        # each.
        ln -- "$file" "$OUT/$3/" 2>/dev/null || cp -- "$file" "$OUT/$3/"
    done <<<"$list"
}
build patina-core static-ffmpeg core
build patina-windows static-ffmpeg windows
du -sh -- "$OUT"
