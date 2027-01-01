# Building and releasing PatinaPlayer

How to build PatinaPlayer yourself, how the code is laid out, and how a release is made. If you only want to use it, [README.md](README.md) has the downloads.

## Building from source

### Prerequisites

- Rust, latest stable. I use rustup, so in my case that's `rustup update stable`.
- FFmpeg 5.1 or newer, with dev headers
- PipeWire, libspa and ALSA dev headers
- clang and pkg-config, since the FFmpeg and PipeWire bindings are generated at build time
- For the desktop app: xkbcommon, Wayland, fontconfig, freetype, the X11 cursor, randr and input libraries, and OpenGL headers
- For the tests: the `ffmpeg` command itself, since they make their own audio files
- Optional, for the iPod sync and its test: libgpod (`libgpod4` on Ubuntu). It's loaded when an iPod turns up, so the build doesn't need it.

SQLite is built into the binary, so there's nothing to install for it.

On Kubuntu, or anything based on Ubuntu 24.04:

```
sudo apt install pkg-config clang libavcodec-dev libavformat-dev libavutil-dev libswresample-dev libavfilter-dev libavdevice-dev libpipewire-0.3-dev libspa-0.2-dev libasound2-dev \
  libxkbcommon-dev libwayland-dev libfontconfig1-dev libfreetype-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev
```

If you only want the terminal app, skip the second line and build with `-p patina-tui`.

On another distro the names differ but the list is the same. Fedora calls them `ffmpeg-free-devel` (or `ffmpeg-devel` from RPM Fusion), `pipewire-devel` and `alsa-lib-devel`, for example. You'll have to check yours.

### Steps

1. Clone it and go in: `git clone https://github.com/NullAngst/PatinaPlayer && cd PatinaPlayer`
2. Build both apps: `cargo build --release`. The first build takes a while, since Slint compiles a lot.
3. Copy them onto your PATH: `cp target/release/patinaplayer target/release/patinaplayer-tui ~/.local/bin/`, since that's where user binaries usually live.
4. For a menu entry, copy `assets/patinaplayer.desktop` to `~/.local/share/applications/` and `assets/patinaplayer.svg` to `~/.local/share/icons/hicolor/scalable/apps/`, since that's where the desktop file looks for its icon. KEEP THE DESKTOP FILE NAMED `patinaplayer.desktop`: on Wayland, the taskbar finds the icon by matching that name to the name the window gives.
5. Optionally, run the tests: `cargo test --workspace`

### The AppImage, locally

`bash packaging/build-appimage.sh`. It needs everything in [Prerequisites](#prerequisites) plus `nasm`, `libgnutls28-dev` and `zlib1g-dev` (or whichever names your distro uses), since it builds its own FFmpeg. The result lands in `target/appimage/`.

### The Flatpak, locally

`bash packaging/build-flatpak.sh`, after `build-appimage.sh`, since it packs the programs that one built. It needs `flatpak`, `flatpak-builder`, `elfutils` and librsvg's image loader (`librsvg2-common` on Ubuntu), and fetches the runtime from Flathub the first time. The result lands in `target/flatpak/`. Without a signing key it makes just the `.flatpak` file; the script's header lists the variables.

### FreeBSD, locally

`bash packaging/build-freebsd.sh`, on FreeBSD. It needs `pkg install rust git gmake pkgconf nasm gnutls llvm pipewire alsa-lib libxkbcommon wayland fontconfig freetype2 libX11 libXcursor libXrandr libXi mesa-libs curl bash` (or rustup for Rust). It builds the static FFmpeg with gmake, then both apps, and packs `target/freebsd/PatinaPlayer-<version>-freebsd-<arch>.tar.gz`.

FreeBSD's libutil has a `pw_init()` of its own, so FreeBSD's PipeWire renames PipeWire's `pw_init` and `pw_deinit` to `pipewire_init` and `pipewire_deinit`, with `pw_init` left as a macro. The `pipewire-sys` bindings come out without `pw_init`, and the `pipewire` crate stops with "cannot find function `pw_init` in crate `pw_sys`". `packaging/patch-pipewire-freebsd.sh` fixes that for the build, the same way the Slint patch works for the APK: it fetches `pipewire-sys` at the version `Cargo.lock` has, checks it against the lockfile, applies `packaging/pipewire-sys-freebsd.patch` (bindgen picks up the real names, and on FreeBSD only they're given their usual ones), and hands it to cargo with `--config` for that one build. Linux builds never see it. Once `pipewire-sys` takes a fix of its own, the script notices and builds without it.

A plain `cargo build` on FreeBSD needs the same `--config` line; the script prints the folder to point it at: `cargo build --release --config "patch.crates-io.pipewire-sys.path=\"$(bash packaging/patch-pipewire-freebsd.sh target/pipewire-freebsd)\""`

### The APKs, locally

`bash packaging/build-apk.sh` makes the phone's, and `bash packaging/build-apk.sh tv` the TV app's. They need the Android SDK with build-tools and a platform of 34 or newer (`ANDROID_HOME`), the NDK (`ANDROID_NDK_ROOT`), JDK 17 or newer, cmake, `curl` and `patch`, and `rustup target add aarch64-linux-android` (and `armv7-linux-androideabi` for the TV's, which has both in it since most TV boxes run only 32-bit apps). The script builds FFmpeg for Android first, then the Rust library, the Java side and the APK, without Gradle. The TV app decodes nothing itself, so its FFmpeg is an empty one. The result lands in `target/apk/`.

The TV app also runs in a window on Linux, which is the quick way to work on its screen: `cargo run -p patina-tv --bin patina-tv-preview`. The arrow keys, Enter and Escape are the remote. Add `-- null` for no sound.

### The Docker image, locally

`docker build -f docker/Dockerfile -t patinaplayer .` from the top of the repository, then `bash docker/smoke-test.sh patinaplayer`, which starts it in each of its three modes. Without Docker, `cargo run -p patina-headless` with the settings from [docker/README.md](docker/README.md) in front (`CONTROL_PLAY=play PATINA_KEY=... `) is the same program.

Slint's Android backend panics on a mouse wheel (scroll events hit a `todo!()` in it, as of Slint 1.19) and took a mouse click as a finger press on top of the button press. `packaging/patch-slint-android.sh` fixes that for the build: it downloads the backend at the version `Cargo.lock` has, checks it against the lockfile's checksum, applies `packaging/slint-android-mouse.patch`, and hands the patched copy to cargo with `--config` for that one build. Nothing is pinned and nothing is vendored in the repo, so it follows Slint as `cargo update` moves it. `Cargo.lock` is put back the way it was afterwards. If a Slint release changes that code so the patch no longer applies, the build stops and says so while the wheel still crashes, or warns and goes on without the patch once Slint handles it itself.

Without a release key in the environment it signs with a debug key kept in `target/android-debug.keystore`, which is fine for your own phone. The script's header lists the four signing variables.

### The Windows EXE, locally

`bash Windows/build_exe.sh`, on Linux. [Windows/README.md](Windows/README.md) has what it needs.

## How it's put together

It's two apps on one core: a desktop app (Slint) that's also the Android app, and a terminal app (ratatui). The desktop app is the Windows one as well. They share the config, the library and every view, so a fix to how something behaves lands in both. Two small ones use the same core for playing on another device: the TV app and the Docker version.

```
crates/
  patina-core/      everything that isn't drawing: audio, library, servers, cache, DSP, views
  patina-gui/       the desktop app (Slint), and the window the Android app shows
  patina-tui/       the terminal app (ratatui)
  patina-android/   the Android app's native library and its JNI glue
  patina-tv/        the TV app: its screen, its PIN and its JNI glue
  patina-headless/  the program in the Docker image, with no screen
Windows/            everything that's only for Windows: its code, its build and its tests
android/            manifest, icons and the Java side (permissions, media session, Android Auto, devices)
android-tv/         the same for the TV app
docker/             the Dockerfile, the compose file and how to run it
assets/             app icon (SVG sources and their PNGs) and desktop file
packaging/          AppImage, Flatpak, APK and FreeBSD builds, FFmpeg for each, and the patches they need
.github/workflows/  tests on every push, real servers in containers, releases when you run them on a tag
```

Nothing outside `Windows/` has code for Windows in it. The core has slots for what a system does its own way (`patina-core/src/system.rs`: sound, passwords, hidden files and a few more), and the Windows program fills them before it starts the same window. Everywhere else they're empty, and the core does what it always did. `Windows/check_separate.sh` fails in CI if that ever slips.

Each feature has a file of its own, named for what it does: the bridge between the window and the core is `patina-gui/src/bridge/` (the rows, the sidebar, the EQ panel, choosing a cover, the keyboard...), the window's Slint is split the same way in `patina-gui/ui/` (the three layouts share the pages, and `room_bar.slint`, `wall.slint`, `places_menu.slint` and `source_menu.slint` are what Library and Record Wall add), and Settings' rows are one file per group in `patina-core/src/browse/settings/`. To check or change a feature, read its file.

Output On is the folder `patina-core/src/output_on/`: a file each for the group, the clock the devices agree on, when each bit of sound is due, and one for each kind of device. `control/in_step.rs` is the other end, which keeps its own sound card to that. All the numbers are in `output_on/limits.rs`.

Play on a device is three files in the core: `control/play_there.rs` sends the sound, `control/play_here.rs` receives it, and `browse/play_here.rs` lets it have the sound card when this device was playing something itself. It uses the remote control's server, port and encryption, with a permission of its own.

The core owns all the state, and every view and what each action does lives in `patina-core/src/browse`, so both frontends only draw and take input. The library runs on its own thread with SQLite in WAL mode, so views read while a scan writes. The queue refers to entries by id, never by position, which is what lets you reorder while the decoder is already reading the next song.

Server songs sit in the same index as local files, under paths like `server://Home/Nirvana/Bleach/01 Blew.flac` that follow the server's folder layout. That's why every view, search and the folder tree work the same for both.

The tests generate their own audio with FFmpeg and run stand-in servers inside the test (Navidrome-like, Gonic-like, Ampache, Plex and plex.tv, DLNA, Icecast, Last.fm, LRCLIB, radio streams and feeds), so they need no internet. They check gapless joins sample for sample, bit-perfect output byte for byte through ALSA's file plugin, leveling, the EQ and limiter against exact figures, and the cache reading a song while it downloads. The servers workflow runs the same clients against real Navidrome, Gonic, Ampache, MiniDLNA and Gerbera containers.

To try it against a server without having one: `cargo run -p patina-core --example mock_server` starts a stand-in Navidrome and prints its address. Log in as `demo`, password `demo`.

To time indexing on your own collection: `cargo run --release -p patina-core --example scan -- ~/Music`. It uses a throwaway database, so your real index isn't touched.

## Making a release

The Release workflow builds the AppImage, the Flatpak, both APKs, the FreeBSD tarball, the Windows EXE and the Docker image from a tag, attaches the files to that tag's release and puts the image on ghcr.io. It only runs when you start it, never on a push.

1. Go to Releases on GitHub and click Draft a new release.
2. Under Choose a tag, type a new tag (like `v5.3.0`) and create it there, on `main`. A release moves the middle number up (5.0.0, 5.1.0 ... 5.9.0), and after 5.9.0 comes 6.0.0. The version the apps report (`--version`, Android's app info) comes from this tag, with the letter taken off.
3. The title is the version's header in [CHANGELOG.md](CHANGELOG.md) without the date or the link (`v5.3.0 - A Minimal Mini Player, and the whole app gone through`). The notes are everything under that header, plus every entry below it, headers included, down to the previous full release. For a test release (`rc5.4.0`), tick Set as a pre-release. Click Publish release.
3.5. If the version's header in `CHANGELOG.md` has no link yet, end it with ` - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v5.3.0)`, with your tag as the last part. If you ever delete a release from GitHub, take its link out and keep the entry.
4. Go to Actions and click the Release workflow.
5. Click Run workflow, pick that tag under "Use workflow from", and run it.
6. Wait. The first run takes about 15 minutes; later ones are faster, since FFmpeg and the Rust build are cached. The FreeBSD build runs in a VM and isn't cached, so it can take longer than the others. The AppImage, its `.zsync`, the Flatpak, both APKs, the FreeBSD tarball, the Windows EXE and the `Cargo.lock` the build used land on the release you made. Every build pulls the newest crates, so that lock file is the only record of what went in: to rebuild a release exactly, put it over `Cargo.lock` and skip the `cargo update` step. If one of them fails, the others still go up. The Windows EXE is built on Linux and then started on Windows, and it only goes up if it plays a song there. If the tag is your latest release, the Flatpak also goes to the `gh-pages` branch, where everyone's `flatpak update` finds it, and the Docker image gets the `latest` tag beside its version.

If it was run on a branch, or there's no release for the tag yet, it stops in the first few seconds and says which. Running it again on the same tag replaces the files on the release.

To try the builds before making a release, run the Test build workflow instead: Actions, Test build, Run workflow, on whichever branch. It runs the same builds with no release needed and publishes nothing; the files are on the run's page under Artifacts. Once it's green, make the release and its tag as above.

AFTER THE FIRST RELEASE WITH A DOCKER IMAGE, MAKE IT PUBLIC ONCE, or nobody else can pull it: your GitHub profile, Packages, patinaplayer, Package settings, Change visibility, Public. GitHub starts every new package private and has no way for the workflow to change that. The run warns about it until it's done.

THE APKS HAVE TO BE SIGNED WITH THE SAME KEY EVERY RELEASE, or Android refuses to install it over the old one and the app's data is lost to a reinstall. Put the keystore and its passwords in the repository's secrets once (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`). The TV app uses the same key. Until they're there, the APK builds fail on purpose and the AppImage still ships.

The Flatpak needs two things set up once:

1. Make a key to sign it with:

   ```
   export GNUPGHOME="$(mktemp -d)"
   gpg --batch --passphrase '' --quick-gen-key "PatinaPlayer Flatpak" rsa4096 sign never
   gpg --batch --export-secret-keys | base64 > patinaplayer-flatpak-key.b64
   ```

2. Put what's in `patinaplayer-flatpak-key.b64` in a repository secret called `FLATPAK_GPG_KEY_BASE64` (Settings, Secrets and variables, Actions). Keep a copy of the file somewhere safe, outside the repo. LOSE THE KEY AND NOBODY'S FLATPAK UPDATES ANYMORE: everyone has to remove the remote and add it again.
3. Run a release. It makes the `gh-pages` branch.
4. Turn on GitHub Pages: Settings, Pages, Deploy from a branch, `gh-pages`, `/ (root)`, Save. A minute later the install command in the [README](README.md#the-flatpak) works.

Until the key is there, the Flatpak build fails on purpose and the rest still ships.

Every APK on a release has a signed SLSA build provenance attestation: a record, signed through Sigstore, that this workflow built it from that commit. They're listed on the repository's Attestations page, under the Actions tab's sidebar. This works as is for a public repository; a private one needs GitHub Enterprise Cloud for it.

A Last.fm API key and secret can be built in from the `LASTFM_KEY` and `LASTFM_SECRET` secrets. Without them, scrobbling needs your own key in Settings (free from last.fm/api/account/create).
