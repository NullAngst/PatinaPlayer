# shellcheck shell=bash
# What a build for Windows on Linux needs in its environment. Sourced by
# build_exe.sh and by windows_ci.yml, from any folder:
#
#   . Windows/windows_env.sh
#
# FFmpeg has to be in target/ffmpeg-windows already (build_ffmpeg.sh).

WINDOWS_TARGET=x86_64-pc-windows-gnu
_ffmpeg="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)/target/ffmpeg-windows"
# Where MinGW keeps its headers and libraries.
_mingw="$(x86_64-w64-mingw32-gcc -print-file-name=libkernel32.a)"
_mingw="$(cd -- "$(dirname -- "$_mingw")/.." && pwd)"

# This FFmpeg, and never the one Linux has.
export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_LIBDIR="$_ffmpeg/lib/pkgconfig"
export PKG_CONFIG_PATH="$_ffmpeg/lib/pkgconfig"
# Clang reads the headers for the bindings, and would take Linux' own.
export BINDGEN_EXTRA_CLANG_ARGS="--target=x86_64-w64-mingw32 --sysroot=$_mingw -I$_mingw/include"
# The compiler's own libraries go in the EXE, so it asks for none of their
# DLLs.
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C target-feature=+crt-static"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export WINDOWS_TARGET
unset _ffmpeg _mingw
