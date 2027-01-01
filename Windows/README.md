# PatinaPlayer for Windows

Everything that's only for Windows: the code, the build and the tests. This page is for building the EXE and working on it. If you only want to use it, [the main README](../README.md#windows-experimental) has the download.

It's experimental until somebody has gone through [the list at the end](#to-try-on-a-real-pc) on a real Windows PC.

## Building the EXE

It's built on Linux with MinGW, the way the releases are. On Windows itself, WSL with Ubuntu 26.04 works the same.

### Prerequisites

- Rust, latest stable, through rustup, since that's what gets the Windows target
- MinGW-w64's compiler for 64-bit Windows, and zlib for it. IT HAS TO BE NEWER THAN VERSION 11, which is what Ubuntu 24.04 has: an EXE made with that crashes on Windows before it starts. The releases are built with 13, from Ubuntu 26.04.
- nasm, clang, pkg-config, make, git and patch

On Ubuntu 26.04:

```
sudo apt install pkg-config clang nasm make git patch libz-mingw-w64-dev gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix
```

### Steps

1. Get the Windows target: `rustup target add x86_64-pc-windows-gnu`
2. Build it, from the top of the repository: `bash Windows/build_exe.sh`. The first time it builds FFmpeg too, which takes a few minutes. With `SKIP_FFMPEG=1` in front it uses the one that's there.
3. The EXE is in `target/windows/`. Copy it to a Windows PC and open it.

Now you have the same EXE a release has. Wine opens it too, which is a quick way to look at the window, but Wine isn't Windows, so it says nothing about media keys, passwords or bit-perfect. If its window doesn't open there, put `SLINT_BACKEND=winit-software` in front.

## What's here

| File | What it does |
| --- | --- |
| `src/lib.rs` | Fills the core's slots with everything below |
| `src/main.rs` | The program: fills the slots, then starts the shared window |
| `src/sound.rs` | Windows' sound for the core |
| `src/shared_output.rs` | Sound through Windows' mixer |
| `src/exclusive_output.rs` | Bit-perfect |
| `src/output_devices.rs` | The device list, and the default device changing |
| `src/playing_clock.rs` | When sound comes out, for Output On |
| `src/credential_manager.rs` | Saved passwords |
| `src/metered.rs` | Whether the connection is metered |
| `src/hidden_files.rs` | What Windows hides |
| `src/file_names.rs` | Names Windows won't have for a file |
| `src/file_numbers.rs` | Which file a file is, so a moved song keeps its plays |
| `src/real_paths.rs` | `\\?\C:\Music` turned into `C:\Music` |
| `src/web_pages.rs` | Opening a page in the browser |
| `src/desktop.rs` | Puts the next two together for the window |
| `src/tray.rs` | The tray icon and its menu |
| `src/media_keys.rs` | Media keys and the media panel |
| `src/console.rs` | Printing to the terminal it was started from |
| `src/software_drawing.rs` | Starting again without the graphics card |
| `src/settings_rows.rs` | Settings that are different here, or not there |
| `tests/` | The library on Windows' file system, and what comes out of a sound device |
| `build.rs`, `app.manifest` | Put the icon and the version in the EXE, and what Windows has to know before it starts it |
| `build_exe.sh`, `build_ffmpeg.sh` | The build |
| `windows_env.sh`, `windows_dlls.txt` | What the build needs set, and the DLLs the EXE may ask for |
| `ffmpeg_revocation.patch` | Lets FFmpeg reach a server whose revocation list it can't |
| `smoke_test.sh` | Starts the EXE on Windows and plays a song, before it can go on a release |
| `build_tests.sh`, `run_tests.sh` | The tests, built on Linux and run on Windows |
| `check_separate.sh` | Fails if code for Windows turns up outside this folder |
| `make_icon.sh` | Makes `patinaplayer.ico` from the PNGs in `assets/` |

Three things can't be in here. GitHub only runs workflows from `.github/workflows/`, so `windows.yml` (the EXE) and `windows_ci.yml` (the tests) are there, and `build.yml` calls the first one. And the root `Cargo.toml` has one line for this folder, so it gets the same version as the rest.

The core's side of it is `crates/patina-core/src/system.rs`. To add something Windows does differently, add a slot there, use it in the core without naming Windows, and fill it in `src/lib.rs`.

## The tests

1. Build FFmpeg: `bash Windows/build_ffmpeg.sh`
2. Build the tests: `bash Windows/build_tests.sh`. They land in `target/windows-tests/`, and they're big.
3. On Windows, in Git Bash, with the `ffmpeg` command on your PATH: `bash Windows/run_tests.sh target/windows-tests/core`, then the same with `windows`.
4. With a sound device you don't mind hearing a tone from: `bash Windows/run_tests.sh target/windows-tests/windows --ignored --test-threads 1 --nocapture`

CI does all four on every push, the last one through a virtual sound card.

## To try on a real PC

1. Play a folder of FLACs that run into each other, and change the default sound device in the middle of a song. There's no gap between songs, and the sound moves.
2. Unplug the DAC or the headphones it plays on. It pauses. Plug them back in and press Play, and it goes on from there.
3. Turn on bit-perfect with the sound card that's built in. It plays, or says why it can't. Then the same with a DAC, 16/44.1 and 24/96, if you have one: its display should show the right rate.
4. Hide the window in the tray and use the media keys. The panel that shows with the volume has the title and the cover.
5. Add a Plex or Navidrome server, restart the PC, and see that it still connects.
6. Play a radio station that's `https`, and a song from a server with a certificate from your own CA, once that CA is in Windows' trusted ones.
7. Control the PC from a phone and the phone from the PC, and open some folders on both.
8. Play on the PC and something else with Output On for ten minutes. They stay together.
9. Start it over Remote Desktop, and from a folder with a space and an accent in its name.
10. Add a folder on a network drive, change something in it, and press Refresh.

If something's wrong, a log (`--log log.txt`) and `%LOCALAPPDATA%\patinaplayer\last-crash.txt`, if it's there, are what's needed to fix it.
