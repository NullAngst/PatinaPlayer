#!/usr/bin/env bash
# See that an image runs: it says its version, starts each way it can,
# answers on its port, and stops when asked. Without a sound card.
#
# Usage: docker/smoke-test.sh IMAGE [VERSION]
set -euo pipefail

IMAGE="${1:?which image?}"
VERSION="${2:-}"
PORT=7399
NAME="patinaplayer-smoke-$$"

die() { printf 'error: %s\n' "$*" >&2; exit 1; }
for c in docker curl; do
    command -v "$c" >/dev/null || die "$c isn't installed"
done
trap 'docker rm -f "$NAME" >/dev/null 2>&1 || true' EXIT

said="$(docker run --rm "$IMAGE" patinaplayer-headless --version)"
printf '%s\n' "$said"
if [ -n "$VERSION" ] && [ "$said" != "patinaplayer-headless $VERSION" ]; then
    die "it should say $VERSION"
fi

for mode in play control both; do
    docker run -d --name "$NAME" -p "127.0.0.1:$PORT:7373" \
        -e CONTROL_PLAY="$mode" -e PATINA_KEY=smoke-test -e PATINA_SOUND_CARD=null \
        "$IMAGE" >/dev/null
    hello=
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        if hello="$(curl -fsS "http://127.0.0.1:$PORT/api/hello" 2>/dev/null)"; then
            break
        fi
        sleep 1
    done
    docker logs "$NAME" 2>&1
    [ -n "$hello" ] || die "$mode: nothing answers on its port"
    printf '%s: %s\n' "$mode" "$hello"
    docker stop -t 8 "$NAME" >/dev/null
    code="$(docker inspect -f '{{.State.ExitCode}}' "$NAME")"
    [ "$code" = 0 ] || die "$mode: it didn't stop by itself (exit code $code)"
    docker rm "$NAME" >/dev/null
done
printf 'All three work.\n'
