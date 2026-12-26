#!/usr/bin/env bash
# Build PatinaPlayer-<version>-x86_64.flatpak, and with a signing key the
# repository that installed copies update from.
#
# It packs the two programs build-appimage.sh made, so run that first. The
# files land in target/flatpak:
#
#   PatinaPlayer-<version>-x86_64.flatpak   to install by hand
#   site/                                   with a key: what goes on the web,
#                                           the repository and the files that
#                                           add it to someone's Flatpak
#
# Usage: packaging/build-flatpak.sh
# Environment:
#   VERSION               version in the file name (default: git describe)
#   BIN_DIR               where the programs are (default:
#                         target/appimage-build/release)
#   FLATPAK_GPG_KEY_FILE  the secret key to sign with, as gpg exports it
#   FLATPAK_SITE_URL      where site/ will be, without a slash at the end.
#                         Needed with a key.
set -euo pipefail
export LC_ALL=C

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP=io.github.nullangst.PatinaPlayer
BRANCH=stable
FLATHUB=https://dl.flathub.org/repo/flathub.flatpakrepo
OUT="$ROOT/target/flatpak"
STAGE="$OUT/stage"
BIN_DIR="${BIN_DIR:-$ROOT/target/appimage-build/release}"
KEY="${FLATPAK_GPG_KEY_FILE:-}"

die() { printf 'error: %s\n' "$*" >&2; exit 1; }

needed=(flatpak flatpak-builder sed grep)
if [ -n "$KEY" ]; then
    needed+=(gpg base64)
fi
missing=()
for c in "${needed[@]}"; do
    command -v "$c" >/dev/null 2>&1 || missing+=("$c")
done
[ "${#missing[@]}" -eq 0 ] || die "these are needed and missing: ${missing[*]}"
[ -z "$KEY" ] || [ -n "${FLATPAK_SITE_URL:-}" ] || die "FLATPAK_SITE_URL isn't set"

VERSION="${VERSION:-$(git -C "$ROOT" describe --tags --always)}"
# Tags are V4.4.0 or v4.4.0; the version itself has no letter.
VERSION="${VERSION#[vV]}"

# 1. The files that go in, in one folder for the manifest.
rm -rf -- "$OUT"
mkdir -p "$STAGE/icons/hicolor/scalable/apps" "$OUT/site"
for b in patinaplayer patinaplayer-tui; do
    [ -x "$BIN_DIR/$b" ] || die "no $b in $BIN_DIR. Run packaging/build-appimage.sh first."
    cp -- "$BIN_DIR/$b" "$STAGE/"
done
for f in "$ROOT"/assets/icons/*/patinaplayer.png; do
    size="$(basename "$(dirname "$f")")"
    mkdir -p "$STAGE/icons/hicolor/$size/apps"
    cp -- "$f" "$STAGE/icons/hicolor/$size/apps/"
done
cp -- "$ROOT/assets/patinaplayer.svg" "$STAGE/icons/hicolor/scalable/apps/"
# In a Flatpak the window goes by the app's id (see desktop_id.rs).
sed "s/^StartupWMClass=.*/StartupWMClass=$APP/" "$ROOT/assets/patinaplayer.desktop" \
    > "$STAGE/patinaplayer.desktop"
sed -e "s/@VERSION@/$VERSION/" -e "s/@DATE@/$(date -u +%Y-%m-%d)/" \
    "$ROOT/packaging/flatpak/$APP.metainfo.xml" > "$STAGE/$APP.metainfo.xml"

# 2. The key, in a keyring of its own that goes away again.
sign=()
if [ -n "$KEY" ]; then
    GNUPGHOME="$(mktemp -d "${TMPDIR:-/tmp}/patina-gpg.XXXXXX")"
    export GNUPGHOME
    trap 'gpgconf --kill all >/dev/null 2>&1 || true; rm -rf -- "$GNUPGHOME"' EXIT
    gpg --batch --quiet --import "$KEY"
    key_id="$(gpg --batch --with-colons --list-secret-keys | sed -n 's/^fpr:*\([0-9A-F]*\):.*/\1/p' | head -n1)"
    [ -n "$key_id" ] || die "there's no secret key in $KEY"
    gpg --batch --export "$key_id" > "$OUT/key.gpg"
    sign=(--gpg-sign="$key_id" --gpg-homedir="$GNUPGHOME")
fi

# 3. Build. The runtime it needs comes from Flathub the first time.
if ! flatpak remotes --user --columns=name | grep -qx flathub; then
    flatpak remote-add --user flathub "$FLATHUB"
fi
flatpak-builder --user --install-deps-from=flathub --force-clean --disable-rofiles-fuse \
    --state-dir="$OUT/state" --default-branch="$BRANCH" --repo="$OUT/site/repo" \
    "${sign[@]}" "$OUT/build" "$ROOT/packaging/flatpak/$APP.yml"

# 4. The file to install by hand. It knows where its updates are, when
#    there's a signed repository to get them from.
bundle=(--runtime-repo="$FLATHUB")
if [ -n "$KEY" ]; then
    bundle+=(--repo-url="$FLATPAK_SITE_URL/repo" --gpg-keys="$OUT/key.gpg" "${sign[@]}")
fi
flatpak build-bundle "${bundle[@]}" "$OUT/site/repo" \
    "$OUT/PatinaPlayer-$VERSION-x86_64.flatpak" "$APP" "$BRANCH"

if [ -z "$KEY" ]; then
    # Flatpak doesn't let people update a whole system from a repository
    # that isn't signed, so there's none without a key.
    rm -rf -- "$OUT/site"
    printf '%s\n' "No signing key, so no repository: the .flatpak won't update itself."
    exit 0
fi

# 5. What goes on the web.
flatpak build-update-repo --title=PatinaPlayer --default-branch="$BRANCH" \
    --generate-static-deltas "${sign[@]}" "$OUT/site/repo"
gpg_key="$(base64 < "$OUT/key.gpg" | tr -d '\n')"
cat > "$OUT/site/PatinaPlayer.flatpakrepo" <<REPO
[Flatpak Repo]
Title=PatinaPlayer
Url=$FLATPAK_SITE_URL/repo/
Homepage=https://github.com/NullAngst/PatinaPlayer
Comment=PatinaPlayer releases
DefaultBranch=$BRANCH
GPGKey=$gpg_key
REPO
cat > "$OUT/site/PatinaPlayer.flatpakref" <<REF
[Flatpak Ref]
Title=PatinaPlayer
Name=$APP
Branch=$BRANCH
Url=$FLATPAK_SITE_URL/repo/
SuggestRemoteName=patinaplayer
Homepage=https://github.com/NullAngst/PatinaPlayer
IsRuntime=false
RuntimeRepo=$FLATHUB
GPGKey=$gpg_key
REF
cat > "$OUT/site/index.html" <<HTML
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>PatinaPlayer for Flatpak</title>
<style>body{font:16px/1.5 sans-serif;max-width:44em;margin:3em auto;padding:0 1em}pre{overflow-x:auto}</style>
<h1>PatinaPlayer for Flatpak</h1>
<p>This installs it, and flatpak update keeps it current:</p>
<pre>flatpak install $FLATPAK_SITE_URL/PatinaPlayer.flatpakref</pre>
<p><a href="https://github.com/NullAngst/PatinaPlayer">PatinaPlayer on GitHub</a></p>
</html>
HTML
ls -l "$OUT" "$OUT/site"
