#!/usr/bin/env bash
# Make patinaplayer.ico, the EXE's icon, from the PNGs in assets/. Run it
# after packaging/make-icons.sh has changed those, and commit the result.
#
#   bash Windows/make_icon.sh
#
# Needs icotool (icoutils).
set -euo pipefail
shopt -s inherit_errexit

if ! command -v icotool >/dev/null 2>&1; then
    printf 'Missing: icotool (icoutils)\n' >&2
    exit 1
fi

HERE="$(cd -- "$(dirname -- "$0")" && pwd)" || exit 1
ASSETS="$HERE/../assets"

args=()
for s in 16 24 32 48 64; do
    args+=("$ASSETS/icons/${s}x${s}/patinaplayer.png")
done
# The big one goes in as the PNG it is.
icotool -c -o "$HERE/patinaplayer.ico" "${args[@]}" --raw="$ASSETS/patinaplayer.png"
printf 'Windows/patinaplayer.ico\n'
