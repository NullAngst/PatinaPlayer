#!/usr/bin/env bash
# Build the small, static, audio-only FFmpeg that's linked into the EXE, on
# Linux with MinGW. The same parts as packaging/build-ffmpeg.sh has for the
# AppImage, except that HTTPS goes through Schannel, which is Windows' own
# and trusts what Windows trusts.
#
# Usage: Windows/build_ffmpeg.sh [PREFIX]
#   PREFIX defaults to target/ffmpeg-windows. FFMPEG_SRC says where the
#   source goes (target/ffmpeg-windows-src), JOBS how many jobs to run.
set -euo pipefail
shopt -s inherit_errexit

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

TOOL=x86_64-w64-mingw32
missing=()
for c in git make nasm awk sed patch "$TOOL-gcc" "$TOOL-ar"; do
    command -v "$c" >/dev/null 2>&1 || missing+=("$c")
done
[ "${#missing[@]}" -eq 0 ] || die "missing commands: ${missing[*]}"

HERE="$(cd -- "$(dirname -- "$0")" && pwd)" || exit 1
ROOT="$(cd -- "$HERE/.." && pwd)" || exit 1
PREFIX="${1:-$ROOT/target/ffmpeg-windows}"
SRC="${FFMPEG_SRC:-$ROOT/target/ffmpeg-windows-src}"
JOBS="${JOBS:-$(getconf _NPROCESSORS_ONLN)}"

# The branch the Rust bindings in Cargo.lock are for, or else the newest.
branches="$(git ls-remote --heads https://github.com/FFmpeg/FFmpeg 'release/*' |
    sed 's#.*refs/heads/release/##' | sort -V)"
want="$(awk '/^name = "ffmpeg-sys-next"/ { getline; gsub(/[^0-9.]/, ""); print; exit }' \
    "$ROOT/Cargo.lock" | cut -d. -f1,2)"
if [ -n "$want" ] && grep -Fx -- "$want" <<<"$branches" >/dev/null; then
    branch="$want"
else
    branch="$(sed -n '$p' <<<"$branches")"
fi
[ -n "$branch" ] || die "found no FFmpeg release branch"
printf 'FFmpeg: release/%s for Windows -> %s\n' "$branch" "$PREFIX"

rm -rf -- "${SRC:?}"
git clone --quiet --depth 1 -b "release/$branch" https://github.com/FFmpeg/FFmpeg "$SRC"
cd -- "$SRC" || exit 1
patch -p1 <"$HERE/ffmpeg_revocation.patch" ||
    die "ffmpeg_revocation.patch doesn't fit this FFmpeg any more. See maintenance.md."

# Every audio decoder: the ones between "audio codecs" and "subtitles" in
# allcodecs.c.
decoders="$(awk '/\/\* audio codecs \*\//{a=1} /\/\* subtitles \*\//{a=0} a' libavcodec/allcodecs.c |
    sed -nE 's/.*ff_([a-z0-9_]+)_decoder;.*/\1/p' | sort -u)"
count="$(wc -l <<<"$decoders")"
if [ "$count" -lt 100 ]; then
    # The file changed shape. Better a bigger build than a missing codec.
    printf 'warning: found only %s audio decoders, enabling all decoders\n' "$count" >&2
    decoder_args=(--enable-decoders)
else
    printf 'Audio decoders: %s\n' "$count"
    decoder_args=(--enable-decoder="${decoders//$'\n'/,}")
fi

./configure \
    --prefix="$PREFIX" \
    --target-os=mingw32 --arch=x86_64 --cross-prefix="$TOOL-" \
    --pkg-config=false \
    --enable-static --disable-shared \
    --disable-programs --disable-doc --disable-debug \
    --disable-autodetect --enable-zlib --enable-schannel \
    --disable-avdevice --disable-swscale \
    --disable-everything \
    "${decoder_args[@]}" \
    --enable-demuxers --enable-parsers --enable-protocols \
    --enable-filter=abuffer,abuffersink,aformat,aresample,anull,atempo,silenceremove \
    --enable-swresample
make -j"$JOBS"
make install

# zlib next to it, where it's found first. MinGW's own folder has it as a
# DLL too, which would be picked there.
cp -- "$("$TOOL-gcc" -print-file-name=libz.a)" "$PREFIX/lib/"

# For video on the graphics card, which this build doesn't have. The Rust
# bindings read every header there is, and what they make of these doesn't
# compile.
rm -f -- "$PREFIX/include/libavutil/hwcontext_d3d11va.h" \
    "$PREFIX/include/libavutil/hwcontext_d3d12va.h" \
    "$PREFIX/include/libavutil/hwcontext_dxva2.h" \
    "$PREFIX/include/libavcodec/d3d11va.h" \
    "$PREFIX/include/libavcodec/dxva2.h"
printf 'FFmpeg for Windows installed in %s\n' "$PREFIX"
