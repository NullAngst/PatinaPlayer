#!/usr/bin/env bash
# Start the EXE and see that it works: it says the version it was built
# for, opens its window, and reads and plays a song. For Git Bash on
# Windows, which GitHub's runners have.
#
# Usage: Windows/smoke_test.sh EXE VERSION
set -euo pipefail
shopt -s inherit_errexit

die() {
    printf '::error::%s\n' "$*" >&2
    exit 1
}

# What Windows wrote down about a program that crashed: which part of it, and
# where. It takes a moment to get there.
what_windows_says() {
    sleep 5
    powershell -NoProfile -Command "Get-WinEvent -MaxEvents 3 -ErrorAction \
        SilentlyContinue -FilterHashtable @{LogName='Application'; Level=1,2} | \
        Format-List TimeCreated, ProviderName, Message" >&2 || true
}

[ "$#" -eq 2 ] || die "usage: $0 EXE VERSION"
exe=$1
want=$2
[ -f "$exe" ] || die "no $exe"

if ! out="$("$exe" --version)"; then
    what_windows_says
    die "it doesn't start"
fi
printf '%s\n' "$out"
case "$out" in
*" $want") ;;
*) die "it reports \"$out\", expected version $want" ;;
esac

# A config of its own, so what's on this computer isn't touched.
dir="$(mktemp -d "${TMPDIR:-/tmp}/patina_smoke.XXXXXX")"
pid=""
cleanup() {
    [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf -- "${dir:?}"
}
trap cleanup EXIT

# Five seconds of a 500 Hz tone: a WAV's header for 40,000 samples of 8 bits
# at 8 kHz, then eight up and eight down, over and over.
song="$dir/Tone é.wav"
{
    printf 'RIFF\144\234\000\000WAVEfmt \020\000\000\000\001\000\001\000'
    printf '\100\037\000\000\100\037\000\000\001\000\010\000data\100\234\000\000'
    i=0
    while [ "$i" -lt 2500 ]; do
        printf '\300\300\300\300\300\300\300\300\100\100\100\100\100\100\100\100'
        i=$((i + 1))
    done
} >"$song"

log="$dir/log.txt"
printf '' >"$dir/config.toml"
"$exe" --config "$dir/config.toml" --backend null --log "$log" "$song" &
pid=$!
sleep 20
printf 'The log after 20 seconds:\n'
cat -- "$log" || die "it wrote no log"

# Both: the song can be read while the window fails to open.
grep -F 'measured' -- "$log" >/dev/null || die "it didn't read the song"
if ! kill -0 "$pid" 2>/dev/null; then
    what_windows_says
    die "it's not running any more"
fi
printf 'It starts, and plays.\n'
