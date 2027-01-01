#!/usr/bin/env bash
# Run what build_tests.sh built, on Windows, in Git Bash. Every one of them
# runs, and the ones that failed are listed at the end.
#
# Usage: Windows/run_tests.sh FOLDER [ARGUMENT...]
#   Runs every EXE in FOLDER with those arguments. The core's tests need the
#   ffmpeg command.
set -euo pipefail
shopt -s inherit_errexit

if [ "$#" -lt 1 ] || [ ! -d "$1" ]; then
    printf 'usage: %s FOLDER [ARGUMENT...]\n' "$0" >&2
    exit 1
fi
dir=$1
shift

count=0
failed=()
for t in "$dir"/*.exe; do
    [ -e "$t" ] || continue
    count=$((count + 1))
    name="$(basename -- "$t" .exe)"
    printf '\n== %s\n' "$name"
    "$t" "$@" || failed+=("$name")
done
if [ "$count" -eq 0 ]; then
    printf 'error: no tests in %s\n' "$dir" >&2
    exit 1
fi
if [ "${#failed[@]}" -gt 0 ]; then
    printf '\n%s of %s failed: %s\n' "${#failed[@]}" "$count" "${failed[*]}" >&2
    exit 1
fi
printf '\nAll %s passed.\n' "$count"
