#!/usr/bin/env bash
# Build one of the two Android apps, in target/apk/:
#   phone  PatinaPlayer-<version>-arm64.apk, the whole player
#   tv     PatinaPlayer-<version>-AndroidTV.apk, the screen for a TV that
#          others play on, for 64-bit and 32-bit boxes in one file
#
# No Gradle. The pieces are few enough to put together by hand: the Rust
# library (the whole app) built with the NDK, the few Java classes beside
# it compiled and dexed, the manifest and icons linked by aapt2, then
# zipalign and apksigner.
#
# Usage: packaging/build-apk.sh [phone|tv]
#
# Needs: the Android SDK with build-tools and a platform (ANDROID_HOME),
# the NDK (ANDROID_NDK_ROOT, or ANDROID_NDK_LATEST_HOME as on GitHub's
# runners), a JDK 17 or newer, rustup's aarch64-linux-android target (for
# the TV armv7-linux-androideabi too), and whatever build-ffmpeg-android.sh
# needs.
#
# Environment:
#   VERSION              version name, like v0.3.0 or 0.3.0 (default: the
#                        workspace version from Cargo.toml)
#   SKIP_FFMPEG=1        reuse target/ffmpeg-android (for the TV,
#                        target/ffmpeg-tv-*) if it's already built
#   ANDROID_API          the lowest Android the app runs on, as an API
#                        level (default 28, Android 9)
#   Signing, all four or none:
#   ANDROID_KEYSTORE           path to the release keystore
#   ANDROID_KEYSTORE_PASSWORD  the keystore's password
#   ANDROID_KEY_ALIAS          the key's alias in it
#   ANDROID_KEY_PASSWORD       the key's password (often the same)
#   Without them the APK is signed with a debug key kept in
#   target/android-debug.keystore. It installs fine, but an APK signed
#   with a different key can't update it later.
#   REQUIRE_RELEASE_KEY=1  fail instead of falling back to the debug key
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API="${ANDROID_API:-28}"
OUT="$ROOT/target/apk"

die() { printf '%s\n' "error: $*" >&2; exit 1; }

APP="${1:-phone}"
case "$APP" in
    phone)
        CRATE=patina-android
        SOURCE="$ROOT/android"
        ABIS=(arm64-v8a)
        KIND=arm64
        ;;
    tv)
        CRATE=patina-tv
        SOURCE="$ROOT/android-tv"
        ABIS=(arm64-v8a armeabi-v7a)
        KIND=AndroidTV
        ;;
    *) die "which app? phone or tv, not $APP" ;;
esac
LIB="lib${CRATE//-/_}.so"
WORK="$ROOT/target/apk-build-$APP"

# ----- Find the SDK and NDK -----

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "$SDK" ] || [ ! -d "$SDK" ]; then
    die "no Android SDK. Set ANDROID_HOME to the SDK's folder."
fi

# The newest folder of the ones matching a glob, by version number.
# sort -V isn't POSIX, but GNU, BSD and BusyBox sort all have it.
newest() {
    local d
    for d in "$@"; do
        if [ -d "$d" ]; then
            printf '%s\n' "${d%/}"
        fi
    done | sort -V | tail -n1
}
NDK="${ANDROID_NDK_ROOT:-${ANDROID_NDK_LATEST_HOME:-${ANDROID_NDK_HOME:-}}}"
if [ -z "$NDK" ] && [ -d "$SDK/ndk" ]; then
    NDK="$(newest "$SDK"/ndk/*/)"
fi
if [ -z "$NDK" ] || [ ! -d "$NDK/toolchains/llvm/prebuilt" ]; then
    die "no NDK. Set ANDROID_NDK_ROOT, or install one with sdkmanager \"ndk;<version>\"."
fi
NDK="${NDK%/}"
export ANDROID_NDK_ROOT="$NDK"

# The newest build-tools and platform installed: no versions to bump.
BT="$(newest "$SDK"/build-tools/*/)"
[ -x "$BT/aapt2" ] || die "no build-tools in $SDK/build-tools. Install them with sdkmanager."
# Numbered platforms only: android-35, not android-35-ext14.
platforms=()
for d in "$SDK"/platforms/android-*/; do
    n="${d%/}"
    n="${n##*android-}"
    case "$n" in
        '' | *[!0-9]*) ;;
        *) platforms+=("$d") ;;
    esac
done
PLATFORM="$(newest "${platforms[@]}")"
[ -f "$PLATFORM/android.jar" ] || die "no platform in $SDK/platforms. Install one with sdkmanager."
ANDROID_JAR="$PLATFORM/android.jar"
TARGET_SDK="${PLATFORM##*android-}"
# From 37 on, an app has to ask before it may talk to anything on the local
# network, and these don't yet: servers, speakers and other players would
# all be out of reach.
if [ "$TARGET_SDK" -gt 36 ]; then
    TARGET_SDK=36
fi
[ "$TARGET_SDK" -ge 34 ] || die "platform android-$TARGET_SDK is too old; the app needs 34 or newer to build."

TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"

printf '%s\n' "SDK:         $SDK"
printf '%s\n' "NDK:         $NDK"
printf '%s\n' "Build tools: ${BT##*/}"
printf '%s\n' "Platform:    ${PLATFORM##*/}, for android-$TARGET_SDK (minimum android-$API)"

# ----- Version -----

VERSION="${VERSION:-$(awk -F'"' '/^\[workspace.package\]/{w=1} w && /^version/{print $2; exit}' "$ROOT/Cargo.toml")}"
# Tags are V4.4.0 or v4.4.0; the version itself has no letter.
VERSION="${VERSION#[vV]}"
# What the app itself reports (--version, User-Agent): see
# crates/patina-core/build.rs.
export PATINA_VERSION="$VERSION"
# Version code: 1.2.3 -> 1002003. Android only installs a higher one over
# a lower one, and this keeps them in step with the tags.
IFS=. read -r vmaj vmin vpat _ <<<"${VERSION%%-*}.0.0.0"
vmaj="${vmaj//[^0-9]/}"; vmin="${vmin//[^0-9]/}"; vpat="${vpat//[^0-9]/}"
VERSION_CODE=$(( ${vmaj:-0} * 1000000 + ${vmin:-0} * 1000 + ${vpat:-0} ))
[ "$VERSION_CODE" -gt 0 ] || VERSION_CODE=1
printf '%s\n' "Version:     $VERSION (code $VERSION_CODE)"

# ----- The Rust library, for each kind of processor -----

rm -rf "$WORK"
mkdir -p "$WORK/gen" "$WORK/classes" "$WORK/dex" "$OUT"

# bindgen (FFmpeg's bindings) and the C parts find the NDK's headers here.
export CARGO_NDK_SYSROOT_PATH="$TC/sysroot"
# pkg-config sees only the Android FFmpeg, and only for the Android build
# (build scripts for the build machine keep the system's).
export PKG_CONFIG_ALLOW_CROSS=1

CARGO_PATCH=()
if [ "$APP" = phone ]; then
    # Slint's Android backend, patched for mice (a wheel crashed it, and a
    # click counted as a finger too): see patch-slint-android.sh. Cargo takes
    # it as a [patch] for this build only. While it builds, Cargo.lock lists
    # the patched copy by its path, so the lockfile is put back afterwards.
    # The TV app doesn't use that backend.
    SLINT_DIR="$(bash "$ROOT/packaging/patch-slint-android.sh" "$ROOT/target/slint-android")"
    if [ -n "$SLINT_DIR" ]; then
        CARGO_PATCH=(--config "patch.crates-io.i-slint-backend-android-activity.path=\"$SLINT_DIR\"")
    fi
fi
LOCK_SAVED="$ROOT/target/Cargo.lock.before-apk"
cp -- "$ROOT/Cargo.lock" "$LOCK_SAVED"
trap 'cp -- "$LOCK_SAVED" "$ROOT/Cargo.lock"' EXIT

# Build the library for one ABI, and put it with what it needs in the APK.
build_library() {
    local abi="$1" target clang libs ffmpeg var so lib
    # Rust, clang and the sysroot each have their own name for 32-bit ARM.
    case "$abi" in
        arm64-v8a)
            target=aarch64-linux-android
            clang=aarch64-linux-android
            libs=aarch64-linux-android
            ;;
        armeabi-v7a)
            target=armv7-linux-androideabi
            clang=armv7a-linux-androideabi
            libs=arm-linux-androideabi
            ;;
    esac
    [ -x "$TC/bin/$clang$API-clang" ] ||
        die "$TC/bin/$clang$API-clang is missing. Is ANDROID_API ($API) supported by this NDK?"

    # The TV app decodes nothing. FFmpeg only has to be there to build the
    # core, and the linker leaves it out again, so an empty one will do.
    if [ "$APP" = tv ]; then
        ffmpeg="$ROOT/target/ffmpeg-tv-$abi"
    else
        ffmpeg="$ROOT/target/ffmpeg-android"
    fi
    if [ "${SKIP_FFMPEG:-}" != 1 ] || [ ! -f "$ffmpeg/lib/libavcodec.a" ]; then
        ANDROID_ABI="$abi" FFMPEG_EMPTY="$([ "$APP" = tv ] && printf 1)" \
            bash "$ROOT/packaging/build-ffmpeg-android.sh" "$ffmpeg"
    fi

    var="${target//-/_}"
    export "CC_$var=$TC/bin/$clang$API-clang"
    export "CXX_$var=$TC/bin/$clang$API-clang++"
    export "AR_$var=$TC/bin/llvm-ar"
    export "RANLIB_$var=$TC/bin/llvm-ranlib"
    export "BINDGEN_EXTRA_CLANG_ARGS_$var=--sysroot=$TC/sysroot --target=$clang$API"
    export "PKG_CONFIG_PATH_$var=$ffmpeg/lib/pkgconfig"
    export "PKG_CONFIG_LIBDIR_$var=$ffmpeg/lib/pkgconfig"
    var="$(printf '%s' "$var" | tr '[:lower:]' '[:upper:]')"
    export "CARGO_TARGET_${var}_LINKER=$TC/bin/$clang$API-clang"
    # 16 KB pages: Android 15 devices can use them, and Play asks for it.
    export "CARGO_TARGET_${var}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"

    cargo build --release --target "$target" -p "$CRATE" --lib \
        --features static-ffmpeg "${CARGO_PATCH[@]}"
    so="$ROOT/target/$target/release/$LIB"
    [ -f "$so" ] || die "the build made no $so"

    mkdir -p "$WORK/lib/$abi"
    "$TC/bin/llvm-strip" --strip-unneeded -o "$WORK/lib/$abi/$LIB" "$so"
    # Libraries the NDK ships that the app needs at run time (the C++
    # runtime, if anything links it shared). System libraries aren't copied.
    for lib in $("$TC/bin/llvm-readelf" -d "$so" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p'); do
        if [ -f "$TC/sysroot/usr/lib/$libs/$lib" ]; then
            printf '%s\n' "Bundling $lib ($abi)"
            cp "$TC/sysroot/usr/lib/$libs/$lib" "$WORK/lib/$abi/"
        fi
    done
}
for abi in "${ABIS[@]}"; do
    build_library "$abi"
done

# ----- The rest of the APK -----

RES="$SOURCE/res"
if [ "$APP" = tv ]; then
    # The same icon as the phone's, from there.
    RES="$WORK/res"
    cp -R "$SOURCE/res" "$RES"
    cp -R "$ROOT"/android/res/mipmap-* "$RES/"
    mkdir -p "$RES/drawable"
    cp "$ROOT/android/res/drawable/ic_launcher_background.xml" \
        "$ROOT/android/res/drawable/ic_stat_patina.xml" "$RES/drawable/"
fi

# Resources and manifest.
"$BT/aapt2" compile --dir "$RES" -o "$WORK/res.zip"
"$BT/aapt2" link -o "$WORK/base.apk" \
    -I "$ANDROID_JAR" \
    --manifest "$SOURCE/AndroidManifest.xml" \
    --min-sdk-version "$API" \
    --target-sdk-version "$TARGET_SDK" \
    --version-code "$VERSION_CODE" \
    --version-name "$VERSION" \
    --java "$WORK/gen" \
    "$WORK/res.zip"

# Java, then dex.
find "$SOURCE/java" "$WORK/gen" -name '*.java' > "$WORK/sources.txt"
javac --release 11 -nowarn -encoding UTF-8 \
    -cp "$ANDROID_JAR" -d "$WORK/classes" @"$WORK/sources.txt"
D8="$BT/d8"
[ -x "$D8" ] || die "no d8 in $BT"
classes=()
while IFS= read -r -d '' c; do
    classes+=("$c")
done < <(find "$WORK/classes" -name '*.class' -print0)
"$D8" --release --min-api "$API" --lib "$ANDROID_JAR" --output "$WORK/dex" "${classes[@]}"

# Put it together.
cp "$WORK/base.apk" "$WORK/unaligned.apk"
(cd "$WORK/dex" && zip -q -X "$WORK/unaligned.apk" classes*.dex)
(cd "$WORK" && zip -q -X -r "$WORK/unaligned.apk" lib)

# 16 KB alignment for the native library where zipalign knows how.
if "$BT/zipalign" -P 16 -f 4 "$WORK/unaligned.apk" "$WORK/aligned.apk" 2>/dev/null; then
    :
else
    "$BT/zipalign" -p -f 4 "$WORK/unaligned.apk" "$WORK/aligned.apk"
fi

# ----- Sign -----

APK="$OUT/PatinaPlayer-$VERSION-$KIND.apk"
rm -f "$APK"
if [ -n "${ANDROID_KEYSTORE:-}" ]; then
    [ -f "$ANDROID_KEYSTORE" ] || die "ANDROID_KEYSTORE points at $ANDROID_KEYSTORE, which isn't there"
    if [ -z "${ANDROID_KEYSTORE_PASSWORD:-}" ] || [ -z "${ANDROID_KEY_ALIAS:-}" ]; then
        die "ANDROID_KEYSTORE is set but ANDROID_KEYSTORE_PASSWORD or ANDROID_KEY_ALIAS isn't"
    fi
    export ANDROID_KEY_PASSWORD="${ANDROID_KEY_PASSWORD:-$ANDROID_KEYSTORE_PASSWORD}"
    printf '%s\n' "Signing with the release key ($ANDROID_KEY_ALIAS)"
    "$BT/apksigner" sign \
        --ks "$ANDROID_KEYSTORE" \
        --ks-key-alias "$ANDROID_KEY_ALIAS" \
        --ks-pass env:ANDROID_KEYSTORE_PASSWORD \
        --key-pass env:ANDROID_KEY_PASSWORD \
        --out "$APK" "$WORK/aligned.apk"
else
    [ "${REQUIRE_RELEASE_KEY:-}" != 1 ] ||
        die "no release key. Set ANDROID_KEYSTORE and friends (see the signing guide)."
    DEBUG_KS="$ROOT/target/android-debug.keystore"
    if [ ! -f "$DEBUG_KS" ]; then
        keytool -genkeypair -keystore "$DEBUG_KS" -storepass android -keypass android \
            -alias debug -keyalg RSA -keysize 4096 -validity 10000 \
            -dname "CN=PatinaPlayer debug" >/dev/null 2>&1
    fi
    printf '%s\n' "warning: no release key set, signing with the debug key in $DEBUG_KS" >&2
    "$BT/apksigner" sign \
        --ks "$DEBUG_KS" --ks-key-alias debug \
        --ks-pass pass:android --key-pass pass:android \
        --out "$APK" "$WORK/aligned.apk"
fi
rm -f "$APK.idsig"
# The fingerprint goes in the log, to check against your key's.
"$BT/apksigner" verify --print-certs "$APK" > "$WORK/certs.txt" || die "the signed APK doesn't verify"
grep -iE "certificate DN|SHA-256" "$WORK/certs.txt" || true

printf '\n'
printf '%s\n' "Built $APK ($(du -h "$APK" | cut -f1))"
