#!/usr/bin/env bash
# Build PatinaPlayer-<version>-windows-x86_64.exe from this checkout, on
# Linux with MinGW. One file, with FFmpeg and everything else in it.
#
# Usage: Windows/build_exe.sh
# Environment:
#   VERSION         version in the file name (default: git describe)
#   SKIP_FFMPEG=1   reuse target/ffmpeg-windows if it's already built
set -euo pipefail
shopt -s inherit_errexit

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

missing=()
for c in git cargo pkg-config clang x86_64-w64-mingw32-gcc x86_64-w64-mingw32-objdump; do
    command -v "$c" >/dev/null 2>&1 || missing+=("$c")
done
[ "${#missing[@]}" -eq 0 ] || die "missing commands: ${missing[*]}"

# The code MinGW 11 starts a program with crashes on Windows when Rust's
# thread locals are in it. Wine doesn't mind, so it isn't noticed here.
mingw="$(x86_64-w64-mingw32-gcc -dM -E -include _mingw.h - </dev/null |
    sed -n 's/^#define __MINGW64_VERSION_MAJOR //p')"
[ "${mingw:-0}" -ge 12 ] ||
    die "MinGW-w64 ${mingw:-of an unknown version} is too old: the EXE would crash at start. Ubuntu 26.04 has 13."

HERE="$(cd -- "$(dirname -- "$0")" && pwd)" || exit 1
ROOT="$(cd -- "$HERE/.." && pwd)" || exit 1
cd -- "$ROOT" || exit 1

if [ -z "${VERSION:-}" ]; then
    VERSION="$(git describe --tags --always 2>/dev/null)" ||
        VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | sed -n 1p)"
fi
# Tags are V4.4.0 or v4.4.0; the version itself has no letter.
VERSION="${VERSION#[vV]}"
# What the app itself reports, and what the EXE's properties say.
export PATINA_VERSION="$VERSION"
OUT="$ROOT/target/windows"
EXE="$OUT/PatinaPlayer-$VERSION-windows-x86_64.exe"

# 1. FFmpeg.
if [ "${SKIP_FFMPEG:-}" != 1 ] || [ ! -f target/ffmpeg-windows/lib/libavcodec.a ]; then
    bash "$HERE/build_ffmpeg.sh"
fi

# 2. The EXE.
# shellcheck source-path=SCRIPTDIR source=windows_env.sh
. "$HERE/windows_env.sh"
cargo build --release --target "$WINDOWS_TARGET" \
    --target-dir "$ROOT/target/windows-build" \
    -p patina-windows --features static-ffmpeg
built="$ROOT/target/windows-build/$WINDOWS_TARGET/release/patinaplayer-windows.exe"

# 3. It may only ask for DLLs Windows comes with.
dlls="$(LC_ALL=C x86_64-w64-mingw32-objdump -p -- "$built" |
    sed -n 's/^[[:space:]]*DLL Name: //p' | tr '[:upper:]' '[:lower:]' | sort -u)"
[ -n "$dlls" ] || die "couldn't read which DLLs the EXE asks for"
other="$(grep -vxE -f "$HERE/windows_dlls.txt" <<<"$dlls" || true)"
[ -z "$other" ] || die "the EXE asks for DLLs that may not be there: ${other//$'\n'/ }"

mkdir -p -- "$OUT"
rm -f -- "$OUT"/PatinaPlayer-*.exe
cp -- "$built" "$EXE"
printf '%s\n' "$EXE"
ls -l -- "$OUT"
