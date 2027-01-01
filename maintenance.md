# Maintenance

What to check every couple of months to keep PatinaPlayer building and working. Most of it is running things and looking at the result. Set aside an hour.

Last checked: not yet. Put the date here, as YYYY.MM.DD, each time you've been through the list.

## 1. CI still goes green

1. Go to Actions and open the latest CI run on `main`.
2. If it's older than a month, click Run workflow on `main` to get a fresh one, since CI pulls the newest crates every run (`cargo update`) and a new release of something can break it without a single commit from you.
3. If Clippy fails on something new, that's usually a lint added in the latest Rust. Fix what it says. They're almost always one-line changes.
4. If the build fails in a dependency, look at its changelog for the version `cargo update` just pulled. Slint, `jni`, `rusqlite`, `reqwest` and `ffmpeg-next` are the ones that have broken things before with a new minor version.

## 2. Run the tests locally

1. `cargo update`
2. `cargo test --workspace`
3. `cargo clippy --workspace --all-targets -- -D warnings`

THE TESTS NEED A FEW GIGABYTES FREE FOR THE BUILD DIRECTORY. With debug info the test binaries add up fast; if you're short on space, `CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace` builds them a lot smaller.

## 2.5. Smart playlists stay injection-proof

`cargo test -p patina-core --test picking cannot_inject` throws SQL injection payloads and random rule strings at the smart playlist code. If you or anyone changes `crates/patina-core/src/library/smart/sql.rs` (or the rest of `library/smart`), run it. The rule for that file: a value from the user only ever reaches SQL through `self.arg(...)`, which makes it a bound `?N` parameter. NEVER PUT A USER'S VALUE INTO THE SQL TEXT WITH `format!`. The only things `format!` may put into that SQL are the fixed strings in the code and numbers the code produced itself.

## 3. The Servers workflow

Actions, Servers, Run workflow. It runs the clients against real Navidrome, Gonic, Ampache, MiniDLNA and Gerbera containers, pulled at their latest. A failure here usually means one of those servers changed its API or its container's setup. The log says which. The container setup is what changes most: Gonic wanting a new folder mounted (it quits at start and the test then can't connect), or Ampache's image changing how it installs itself. For those, check `docker logs` in the job's Server logs step, then the image's own README (sentriz/gonic, ampache/ampache-docker) for what it wants now. Ampache installs from the `DB_*`, `MYSQL_*` and `AMPACHE_ADMIN_*` variables on its first start.

## 4. The release workflow

You don't need to release to check it. The parts that drift are the actions it uses:

- The builds themselves are in `.github/workflows/build.yml`, a reusable workflow. `appimage.yml` (Release) and `test-build.yml` (Test build) only call it, so a change to a build goes in `build.yml` once. Before a release, run Test build on the branch: it's the same builds with nothing published.
- `actions/checkout`, `actions/cache`, `actions/upload-artifact`, `actions/download-artifact`, `actions/setup-java`, `actions/attest`, `vmactions/freebsd-vm` and `Swatinem/rust-cache` are all on major-version tags, so they get fixes on their own. When GitHub announces a new major (a deprecation warning shows on the run's summary page), bump the number in `.github/workflows/*.yml`.
- The APK attestation needs `id-token: write` and `attestations: write` on the publish job. If GitHub changes what it asks for, the Attest the APK step says so.
- The Docker image goes on ghcr.io with the workflow's own token, so there's no secret for it. If the run warns that the package is private, see "Making a release" in [Releases_Readme.md](Releases_Readme.md).
- Check the release key secrets are still there (Settings, Secrets and variables, Actions): `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`, and `FLATPAK_GPG_KEY_BASE64` for the Flatpak. KEEP A COPY OF THE KEYSTORE OUTSIDE GITHUB. Lose it and every phone has to uninstall to get the next version. The same goes for the Flatpak's key: lose it and nobody's copy updates until they add the remote again.

## 4.5. The Flatpak

1. Install it from the web, the way the README says, on a computer that doesn't have it: `flatpak install https://nullangst.github.io/PatinaPlayer/PatinaPlayer.flatpakref`. Good: it installs, and the window opens and plays a song. "Can't load uri" or a 404 means GitHub Pages is off or the `gh-pages` branch is gone: see "Making a release" in [Releases_Readme.md](Releases_Readme.md).
2. On a computer that had the version before: `flatpak update`. Good: `flatpak info io.github.nullangst.PatinaPlayer` says the new version. If it says nothing to do, look at the last Release run's "flatpak-repo" job. It leaves the repository alone when the tag isn't the latest release, and says so.
3. Check the runtime is still supported: `flatpak remote-info flathub org.freedesktop.Platform//26.08`. Good: no "end-of-life" line. There's a new one every August and each lasts about two years. To move, change `runtime-version` in `packaging/flatpak/io.github.nullangst.PatinaPlayer.yml` and run Test build. Its smoke test starts both apps in the new one, and names the library if one is missing.
4. In the Flatpak, check the tray icon, media keys, and that a server's password is still there after a restart. Those go through the `--talk-name` and `--own-name` lines in the same file.

## 5. The Android side

The Java code is built without Gradle by `packaging/build-apk.sh`, against the newest SDK platform and NDK on the runner.

1. Install the latest APK from a release on your phone and open it.
2. Long press the home screen, add the PatinaPlayer widget, play something, and check the cover, title and buttons follow it, and that the line at the bottom moves every few seconds. Stretch it to a few shapes, wide, tall, small and one row: the layout should change as you go, with nothing cut off. All three buttons are there every time, except in the very smallest, which has no Back. Which layout goes with which size is the table in `WidgetFit.java`, 16 at most since Android takes no more, and each has to fit at its own size. The layouts (`android/res/layout/widget_*.xml`) scale themselves in between. "Problem loading widget" means a view or a setter Android doesn't let widgets use: `NowPlayingWidget.java` only calls ones marked `@RemotableViewMethod` in Android's source.
3. In the car, or in the Android Auto desktop head unit (`desktop-head-unit` from the SDK's extras), browse each tab (Home, Artists, Albums, Playlists, Folders) and play something from each. Tap the heart and shuffle buttons beside the transport and check the app agrees, and that they show a heart and the shuffle arrows (not a blank square or circle). Albums, a letter and Recently added should show covers. If the buttons go blank after an Android Auto update, check the `ICON_` numbers in `PlaybackService.java` against `CommandButton.java` in androidx/media; if covers go missing, `adb logcat` while browsing shows any error from `ArtProvider`.
3.25. Play an album from the car, then open the car's queue screen (the list icon on Now Playing). It should list what's coming up with covers, the playing song marked, and tapping one should play it. The queue goes over in `Media::report_queue` (`crates/patina-android/src/lib.rs`) and `PlaybackService.queue`.
3.5. Close the app (swipe it away), then connect the car or start the head unit. It should browse and play without the app being opened. Then open the app on the phone: the same song keeps playing, with no restart. If the car says "Open PatinaPlayer on the phone" instead, the player couldn't start without the window; `adb logcat -s PatinaPlayer` says why.
4. The target SDK is whatever platform is newest on the runner (`TARGET_SDK` in `packaging/build-apk.sh`), so it moves up on its own. When it does, a new Android version's rules can change how background playback or notifications behave. If something stops working after a runner update, that's the first place to look.

## 5.5. Cover search and big libraries

1. Right-click an album, Find cover art. If one of iTunes, Deezer or MusicBrainz stops answering, its results just go missing: the parsers are `parse_itunes`, `parse_deezer` and `parse_musicbrainz` in `crates/patina-core/src/cover.rs`, each with a test of the answer's shape. Compare against a real answer (open the URL the code builds in a browser) and fix the field names there.
2. MusicBrainz asks for a User-Agent naming the app and a contact. It's in `http()` in the same file; keep the URL in it current.
3. Speed on a big library: `cargo run --release -p patina-core --example bigbench` makes a made-up 85,000 song library and times every view's query, then the long lists again over remote control. Run it before and after anything that touches `library/mod.rs` or the queries in `browse/model.rs`. Nothing there should take more than a quarter of a second on a desktop.

## 5.6. Other devices and the remote control

1. Play on a Chromecast: cast button, pick it, and check the song comes out of it within a few seconds and that pause and skip follow. If it stops connecting after a Chromecast update, check `rust_cast` for a new version (it speaks Google's protocol) and the steps in `crates/patina-core/src/cast/chromecast.rs`.
2. Play on a DLNA renderer (gmrender-resurrect or Kodi will do, on any Linux box). `crates/patina-core/src/cast/dlna.rs` sends SetAVTransportURI, then Play. A renderer that refuses the stream usually says why in its SOAP fault; the app shows it.
2.5. Control a phone from the desktop and move the remote volume: the phone's media volume and the slider in its app should move with it, and the phone's volume buttons should move the desktop's slider. `cargo test -p patina-core --test device_volume` checks the player's side with a made-up phone. Android's is `crates/patina-android/src/media_volume.rs`.
3. Play on Snapcast: a snapserver with `source = tcp://0.0.0.0:4953?name=Patina&mode=server`. `cargo test -p patina-core --test cast` already checks the PCM that goes out, with a stand-in snapserver.
4. Remote control: turn it on in Settings on the desktop, then from a phone, Settings, Remote control, Control a device. The desktop should be listed by its player name (Settings, Remote control, or else its hostname), and its whole app should come up on the phone, in the desktop's theme, with "remote" in orange under PatinaPlayer. Open an album, play it, change a setting, then Exit remote control at the bottom of the sidebar. Try it the other way round and with the terminal app on one end. `cargo test -p patina-core --test control` drives a real player through the client, and checks that New code and a restart on the same port work. It also listens in between the two: nothing said can be read, sent again or changed, and guessing the code runs out. Four more run a whole app through a controller's stand-in for it: `--test control_app` (its views and commands), `control_sound` (playing it on the controller), `control_players` (finding, remembering and disconnecting) and `control_limits` (what a controller can't do). They share `tests/far_host`.
   - While it's going on, Settings, Remote control on the desktop should list the phone. Disconnect there should put the phone back in its own app, with a note that says why.
   - Anything in a command can be sent as anything its type holds. **A number or a place in a list that a command brings gets checked where it's used** (`get_mut`, `clamp`), and a file it writes goes through `typed_new` in `far/calls.rs`, so the code opens this app and not the rest of the device. `no_command_brings_it_down` sends every command there is with odd values, and `a_controller_writes_no_other_files` tries the files: add yours there. **Pictures go through `control/pictures.rs`**, which only reads and saves them for music on a server, in a library folder or in the queue. Nothing else hands a controller a file.
   - How it works is at the top of `crates/patina-core/src/browse/far/mod.rs`. The short version: a front end calls methods on `Browser`, and on a controller each of them sends itself across as a command. **A new `Browser` method that a front end calls needs a line in `far/calls.rs` and a `far!` (it does something) or `far_look!` (it asks something) at its top**, or it will act on the controller's empty stand-in and seem to do nothing. A new public field a front end reads goes in `Main` in `far/mod.rs`.
   - Commands and answers are matched by name, so adding one doesn't break an older player. Changing what an existing one carries does: raise `API` in `control/mod.rs` then, and the older one is told to update.
5. `mdns-sd` and `rust_cast` move fast. When updating either, run the two tests above and steps 1 and 4 by hand, since mDNS needs a real network.

## 5.7. Looks

1. In the Classic layout, turn on the cover backdrop, Everywhere, and play an album with a near-white cover on a dark theme, then one with a near-black cover on Light. Muted text (the search placeholder, artist names in lists) should stay readable on both. The veil is `wash_veil` in `crates/patina-gui/src/bridge/cover_color.rs`; its thresholds are the two numbers to nudge.
2. Click the cover on Now Playing through every visualizer style while a song plays, then pause: the bars should fall away. A Slint update that changes how `Path` takes its `commands` would show up here first. Then set `buffer_ms` to 500 (Settings, Output) and watch it again: it should move as smoothly as at 50. If it jumps a few times a second, the renderer's blocks aren't being spread out: check `Scope::clock` and `Analyzer::heard` (`crates/patina-core/src/audio/scope.rs`, `visual.rs`), and that `scope::LEN` still holds two of the biggest blocks.
3. Turn on Minimal UX and check the bottom bar and Now Playing have no badges, format or sound chain, and that the output button still opens the device list.

## 5.8. Smart playlist editor and Snapcast setup

1. Open each of the three rating playlists in the editor: they should open as rows, not text. Add a row of each kind (stars, a range, "in the last", a date, lossless) and save; reopening it should show the same rows. `cargo test -p patina-core form` covers the round trip. Then add a group with "…", put two rules in it, switch to text and back: the text should have the group in brackets and come back as the same rows. Open the field list on a phone: it should scroll to Source and stay clear of the navigation bar. That list is `Pick` in `fields.slint`, a `PopupWindow` of our own; Slint's `Menu` doesn't scroll, so don't go back to it for long lists.
2. After a Snapcast update, check `crates/patina-core/src/cast/snapcast.rs` still matches its JSON-RPC: `Server.GetStatus` (streams under `server.streams`, each with `uri.scheme`, `uri.host`, `uri.query`) and `Stream.AddStream` with `streamUri`. The control API's doc is `doc/json_rpc_api/control.md` in the Snapcast repo. If Snapcast ever requires authentication for AddStream, the note will say it wouldn't add a source; the fix is then the line in `snapserver.conf`.

## 5.8.5. Station pictures

1. Give a station a wide logo, and one with a transparent background, then play it. The whole logo should show, and be readable.
2. Replace it while the station plays. The big cover and your desktop's media controls should both change within a few seconds.
3. `cargo test -p patina-core --test station_art` checks that a picture stays with its station when you edit or delete it, and that a controller can set one. How a logo is made square is in `crates/patina-core/src/station_art.rs`.

## 5.9. Plex, Icecast and Snapcast rooms

1. Plex's API docs live at developer.plex.tv/pms. Every couple of months, open its "API versioning" table. When a new version is listed, read what it changed against `crates/patina-core/src/remote/plex.rs`: the calls used are `/identity`, `/`, `/library/sections/all`, `/library/sections/{id}/all` (types 8 and 9), `/library/metadata/{id}/children`, `/library/metadata/{ids}`, `/library/metadata/{id}/nearest`, `/library/metadata/{id}/similar`, `/library/parts/...`, `/library/streams/{id}`, `/photo/:/transcode`, `/music/:/transcode/universal/start` (Opus in Matroska over HTTP) and `start.m3u8` (MP3 over HLS), `PUT /:/rate`, `POST /:/timeline` and `/playlists`. If nothing in them changed, raise `API_VERSION` in that file to the new version. The community OpenAPI spec (github.com/LukeHagar/plex-api-spec) is a quicker way to diff.
2. Check "Authenticating with Plex" on the same page still describes the PIN with a `jwk`, the `deviceJWT` poll, `/auth/nonce` and `/auth/token` returning `auth_token`. That flow is `crates/patina-core/src/remote/plex_tv.rs`. If Plex ever retires classic tokens, Add by hand stops working and the README should say so.
3. Watch the Plex forum thread "Question on https://clients.plex.tv/api/v2/resources and JWT authentication". If Plex answers it, the fallback to the account token in `Plex::connect` may be droppable, or may need replacing.
4. Sign in with a real Plex account, add a server, play a song through and check it shows on Plex's dashboard while it plays and its play count went up after. Rate a song and check Plex shows it.
5. Icecast: add any public Icecast 2.4+ server and check its mounts show. If Icecast changes `status-json.xsl`, `crates/patina-core/src/remote/icecast.rs` is where it's read.
6. Snapcast rooms use `Server.GetStatus`, `Group.SetClients`, `Group.SetStream` and `Client.SetVolume` from the control API doc in the Snapcast repo. Turn a room on that shares a group with another, check only it moves to the Patina stream, then turn it off and check it goes back. Then try it on a snapserver whose only stream is Patina's: turning a room off should add "Patina-idle" and move the room there, not fail.
7. Android: on a phone with Android 14 or later, open an album and swipe in from the left edge (it should go back to the artist), then at the top swipe from the left (the sidebar should open) and from the right (the app should go to the background, music playing).
8. Android, after a Slint update: start the app cold and look at the top and bottom. The header should start right under the status bar and the bottom bar end right over the navigation bar, with no extra band. The app reads the bars twice, from Slint (`safe-area-insets`) and from `WindowBars.java`, and uses the bigger; `sync_insets` in `bridge/chrome.rs` turns Android's pixels into window units at the window's current scale. If there's a band, check the scale isn't still 1.0 when the bars arrive. Then, on a tablet with desktop or windowed mode, put the app in a window: its header should start right under the window's own bar, and move back up when the app fills the screen again. Slint doesn't see that bar, so it comes from `WindowBars.java` alone.
9. Android, with Settings, Appearance, Cover backdrop set to everywhere: open Lyrics over a long list. No list rows should show through the panel, and the backdrop in it should line up with the one around it. That's `PanelGround` in `cover.slint`. Pick a few songs: the list should run under the selection bar to the bottom, and the last song scroll up clear of it. Delete a playlist: the note should show its text with Undo at its right, go away on a tap, and go away when you open another page.

## 5.10. The Drive screen, folded Settings and the library backup

1. With Android Auto connected (or car mode on through a driving mode), check the Drive screen shows, swiping skips, the buttons work, Full app leaves it and the Drive button brings it back, and that it goes away when car mode ends. Rotate the phone to check the landscape layout. The screen is `DriveView` in `crates/patina-gui/ui/drive.slint`.
2. Open Settings: every group should start folded. If a new group was added, it folds like the rest without anything to change; `cargo test -p patina-core --test browse settings_groups` checks it. Open one: its rows should be indented and sit on one panel in the theme's `sel-idle` color, rounded under the last row, with hover and selection showing on it. Check it in Runout and Light, where the colors are closest. The panel is drawn in `ListRow` in `list_row.slint`; which rows get it is `Row.nest`, set in `bridge/rows.rs`.
3. Back up the library on the phone to Downloads, and on the desktop. Open the copy with `sqlite3 copy.db "PRAGMA integrity_check"`; it should say ok. Android's save dialog is `Picker.save` in `android/java/dev/patina/player/Picker.java`.
4. On Android, Settings should have no Desktop, iPod or Files group, and no Sample format, Dither or Hold on metered connections. The list is `DESKTOP_GROUPS` and `DESKTOP_KEYS` in `crates/patina-core/src/browse/settings.rs`; a new setting that does nothing on a phone goes there. `cargo test -p patina-core --lib android_leaves_out` checks it. If Android metered detection is ever added (ConnectivityManager), take `PauseMetered` off the list.

## 5.11. Source scope, Opus from Plex and staying connected

1. Pick a server in the source picker (the All sources button, or the top of the sidebar in Classic) and check Artists, Albums, Songs, Genres, Folders and search show only its music, then Local, then All sources. With a local album and the same album on Plex, All sources should show it once, from whichever is first in Settings, Library, Source order. `cargo test -p patina-core --lib library::scope` and `cargo test -p patina-core --test browse source_scope` check this. The filter is two temporary views, `s_tracks` and `s_albums`, in `crates/patina-core/src/library/scope.rs`. A new browsing query in `library/mod.rs` should read `self.tracks_t()` and `self.albums_t()`, not the plain tables, or it ignores the picker.
2. Android Auto: with a server picked on the phone, the car's lists should show only that server.
3. Set a Plex server to Opus 128 and play a song. If it won't play, the note now gives the download's error. Plex picks a client profile by X-Plex-Platform; if Plex adds or renames profiles and conversions stop, that's where to look. Plex has said it never picks MP3 by itself, so the MP3 choice relies on `X-Plex-Client-Profile-Extra`.
4. Plex songs as the original file are looked up with `/library/metadata/{id}?checkFiles=1` before each download (`Plex::part_key`). If Plex drops the `exists` and `accessible` attributes, nothing breaks, the app just stops naming files Plex can't open. A song that fails with HTTP 500 and no such note: check the Plex Media Server log on the server for "Error opening file".
5. A conversion Plex fails on (5xx before any data) is asked for again once, then downloaded as the original (`download_song` in `crates/patina-core/src/cache/service.rs`). The log line "couldn't convert song" carries Plex's reason from `/music/:/transcode/universal/decision` (`Plex::stream_trouble`). If those show up for many songs, the reasons say whether it's Plex's profiles (look at `transcode_query` in `plex.rs`) or the files. `cargo test -p patina-core --test cache conversion` checks the retry and the fallback against the stand-in server, and `cargo test -p patina-core --test cache an_original` the other way round (an original Plex fails on comes converted).
6. Plex's HTTP 500 and 501 are `RemoteError::Server` (Plex answered, and failed), and 502 to 504 stay `RemoteError::Http` (a proxy whose Plex isn't answering). Only `Http` takes a server offline. That mapping is in `send` in `plex.rs`; `cargo test -p patina-core --test plex failing_at_a_request` checks it. If a reverse proxy in front of Plex ever answers 500 for "backend down", it would need adding to the `Http` side.
7. `cargo test -p patina-core --test player away` checks that three songs in a row on a server that isn't connected stop playback with one message (`MAX_AWAY_IN_A_ROW` in `audio/feeder.rs`).
8. Leave the app open on a phone for ten minutes, moving between Wi-Fi and mobile data. The Plex page shouldn't show it offline. If it does, the reason it shows is the place to start; the ping is in `RemoteService::ping`, the retry in `Plex::call`, and the idle timeout in `remote/http.rs`.

## 5.12. Slint's Android mouse patch

Slint's Android backend panics on a mouse wheel (`MotionAction::Scroll => todo!()` in `androidwindowadapter.rs` of the `i-slint-backend-android-activity` crate) and takes a mouse click as a finger press on top of the button press. `packaging/patch-slint-android.sh` patches it for every APK build with `packaging/slint-android-mouse.patch`, at whatever version `Cargo.lock` has. Nothing to do while the build log says "Patched i-slint-backend-android-activity <version> for mice".

1. When a Slint release comes out, open its changelog and the crate's `androidwindowadapter.rs` (on docs.rs, "Source", or in `~/.cargo/registry/src/` after `cargo fetch --target aarch64-linux-android`). Search for `MotionAction::Scroll`.
2. Still `todo!()`, and the build says the patch no longer applies: redo it. Download the new version (`curl -LO https://static.crates.io/crates/i-slint-backend-android-activity/i-slint-backend-android-activity-<version>.crate`, then `tar xzf` it), copy `androidwindowadapter.rs` to `a/` and `b/`, make the same two changes in `b/` (the `mouse` arms at the top of `match motion_event.action()`, and the `Scroll` arm), and write the patch with `diff -U2 a/androidwindowadapter.rs b/androidwindowadapter.rs > packaging/slint-android-mouse.patch`. Then take the dates off the first two lines of the patch.
3. Slint handles scroll itself now (the build warns that it's going on without the patch): install that APK on a phone with a mouse, scroll a list with the wheel and right-click a song. If both work, delete `packaging/slint-android-mouse.patch` and `packaging/patch-slint-android.sh`, and the block that calls it in `packaging/build-apk.sh`. If right-click presses a row as well as opening its menu, keep the `mouse` part of the patch and drop the `Scroll` hunk.
4. Either way, check a mouse on a phone after a Slint update: wheel scrolling in a list and in Settings, right-click on a song (menu, nothing else), left click plays, a drag with the button held scrolls the list.
5. On a tablet with a taskbar, open the sleep timer's menu: it should end above the taskbar. If it doesn't, the heights in `menu-top` in `crates/patina-gui/ui/theme.slint` aren't those of Slint's own menus any more (`widgets/fluent/menu.slint` in the `i-slint-compiler` crate).

## 5.13. Snapcast listening, Info, artist pictures, smart playlist files

1. Snapcast listening is `crates/patina-core/src/snapclient.rs`: Snapcast's binary protocol (`doc/binary_protocol.md` in the Snapcast repo). `cargo test -p patina-core --lib snapclient` checks it against a stand-in snapserver. After a Snapcast release, check that doc for a new `SnapStreamProtocolVersion` or changed message layouts (the 26-byte base header, Hello, Codec Header, Wire Chunk, Time). On a real snapserver, Listen here on each codec it offers (`codec = flac`, `ogg`, `opus`, `pcm` in `snapserver.conf`) and check it plays and that the stream named is the one heard. Picking the stream is `listen_route` in `cast/snapcast.rs` (`Group.SetClients`, `Group.SetStream`).
2. If a listener is ever left in Snapweb's client list on its own, that's just the snapserver remembering it; delete it there. Its id is in `snapclient-id` in the app's data folder.
3. Find artist picture asks Deezer's `api.deezer.com/search/artist`. If pictures stop coming, open that URL with `?q=Nirvana` in a browser and compare with `artist_art::parse_deezer`. Deezer's placeholder for an artist without a picture has `/artist//` in its address, and is left out.
4. Info on a song, an album and Now Playing: check the file's own tags section shows for a local FLAC and an MP3. Tag names come from lofty's `ItemKey`; a lofty update that renames them changes the labels only.
5. Export a smart playlist's rules on one device and import the file on another. The format is `crates/patina-core/src/library/smart_io.rs`; `cargo test -p patina-core --lib smart_io` round-trips it. If the smart playlist language ever changes in a way old rules don't read, the import lists them as left out rather than failing the rest.
6. On Android, Import in Playlists should open the system's file picker and Export (a playlist, the queue, a smart playlist's rules) its save dialog. That's `Picker.start` with `PICK_DOCUMENT` and `Picker.save` in `android/java/dev/patina/player/Picker.java`. The save dialog's file type comes from the extension through Android's `MimeTypeMap`, so the name is kept as given; if a provider ever adds `.m3u` after `.m3u8`, that's where to look.

## 5.14. The touch sheet, panel tabs, undo and the palette

1. The touch sheet's rows are built in Rust (`row_sheet` in `crates/patina-gui/src/bridge/sheet.rs`), and the desktop menu is in Slint (the `ContextMenuArea` blocks in `ui/list_row.slint` and `ui/album_tile.slint`, and `QueueMenu` in `ui/queue.slint`, which the queue panel and the Mini Player's lists share). They have to offer the same things. When a menu item is added or changed in one, do it in the other, with the same action name, since both end up in the same `act` handler. Quick check: long press a song, an album, an artist, a folder, a playlist, a smart playlist, a station and a queue row with a finger, then right-click the same with a mouse, and compare.
2. Touch or mouse comes from `Ui.saw(e)` at the top of every `pointer-event` handler in `crates/patina-gui/ui/`, which reads `touch-finger-id` (0 is a mouse). A new `TouchArea` with a `pointer-event` handler needs that line too. After a Slint update, check `touch-finger-id` is still in `PointerEvent` (`cargo check -p patina-gui` fails if it's gone) and that a mouse on Android still reads as a mouse.
3. Undo lives in `crates/patina-core/src/browse/undo.rs`. Something new that deletes or takes things out should call `offer_undo` with a way back, not add a confirm. Anything that can't be put back (a server deleting for good, removing a server, clearing the cache) keeps its confirm. `cargo test -p patina-core --test browse --test picking` covers a station, a smart playlist, a playlist and songs taken out of one.
4. The terminal app's palette is `crates/patina-tui/src/palette.rs`. A new key binding should get a line there too, or the palette falls behind the keys. `cargo test -p patina-tui palette` checks the matching.
5. Settings search matches the label, the help line and the group name (`model.rs`, the `filter` words). A setting nobody can find usually needs a better help line.
6. Sidebar folding: with a fresh config and a library folder set, Sources and Play on should start folded; click them open, restart, and they should stay open.

## 5.15. Phone controls, lists and the scrubber

1. Android volume: with a song playing, press the phone's volume buttons. The slider on Now Playing should follow within a quarter of a second, and moving the slider should move the phone's own volume panel's level. The app's own volume should stay at 100% (`volume` in the session). It's `system_volume` in `platform.rs` and `set_volume` in `bridge/volume.rs`, and `musicVolume`, `setMusicVolume` in `Native.java`. Casting and bit-perfect keep the app's own volume, on purpose.
2. Haptics: long press a row, pick rows, drag on the scrubber. Each should buzz lightly, and nothing at all with Android's touch feedback turned off (the buzz goes through `View.performHapticFeedback`, which follows that setting). If a newer Android drops one of the `HapticFeedbackConstants`, change it in `Native.haptic`.
3. Bluetooth: play a song, connect and disconnect a Bluetooth headset. The song should pause where it was each time, and Play should carry on from there. That's `output_lost` in `crates/patina-core/src/player.rs`; `cargo test -p patina-core --test player a_lost_output` checks it with a failing output.
4. The letter scrubber shows on Artists, Albums and Songs with more than 40 rows, sorted A to Z. Sort Albums by year: it should go away. It reads the column the list is sorted by from the rows themselves (`scrub_index` in `bridge/scrubber.rs`), assuming SQLite's NOCASE order: digits and marks first, then a to z, then everything past ASCII. If the library ever sorts by another collation (one that ignores "The", say), `scrub_bucket` has to follow it.
5. Glyphs: Android has no fallback fonts for Slint, so a character none of the bundled fonts has comes out as an empty box there, though the desktop finds it in a system font. After adding one to a `.slint` file, check it's in the fonts the text uses (`pip install fonttools`, then `TTFont(path).getBestCmap()` has its code point), or draw it as an icon path, as the row glyphs for Hearted songs and smart playlists are now.
5.5. Fast scrolling: on a phone, flick a long list quickly, several short flicks in a row, from the middle and from the top. Each flick should move the list. Nothing may wrap the list in a SwipeGestureHandler (`app.slint`): an enabled one holds every touch back for about 100 ms to decide whether it is a swipe, and a flick shorter than that never reaches the list. That is why there is no pull to refresh. If a Slint release adds overscroll to Flickable, pull to refresh can come back on top of that.
6. Going back to a view should land where it was scrolled to (`scroll_mem` in `bridge/view.rs`, keyed by the level). After a Slint update, check the ListView still takes `content-y` set from code when its rows have just changed.
7. Synced lyrics, centered: the playing line should sit in the middle of the panel and the view slide smoothly from line to line. The panel and the Mini Player's Lyrics tab find the line by its `y` (`mid` in `lyrics.slint`); if a Slint update stops `changed y` firing for a line in a layout, the lyrics stop scrolling.

## 5.16. The FreeBSD build

1. On each release, check the FreeBSD job's log. Its prepare and run steps print each command before running it and stop at the first that fails, so when the job is red, open "Run 'prepare' in VM" (then "Run 'run' in VM") and the last `+` line above the error is the one that failed. The first lines of prepare give the FreeBSD version, the VM's free disk and its memory; a build that dies partway with no clear error is usually one of those running out. `vmactions/freebsd-vm@v1` runs whichever FreeBSD release it defaults to, so a new FreeBSD comes in by itself. If a package was renamed (`pkg install` fails), fix its name in `.github/workflows/build.yml`, in `packaging/build-freebsd.sh` and in the README.
2. The `pipewire-sys` patch: the log says "Patched pipewire-sys <version> for FreeBSD". If it says the patch no longer applies, redo it: download the crate (`curl -LO https://static.crates.io/crates/pipewire-sys/pipewire-sys-<version>.crate`, then `tar xzf` it), copy `build.rs` and `src/lib.rs` to `a/` and `b/`, make the same two changes in `b/` (allowlist `pipewire_init` and `pipewire_deinit` in `build.rs`, and the `#[cfg(target_os = "freebsd")] pub use` aliasing them to `pw_init` and `pw_deinit` in `lib.rs`), and write the patch with `diff -U2`, both files into `packaging/pipewire-sys-freebsd.patch`, with the dates taken off the `---` and `+++` lines.
3. If the log says pipewire-sys handles FreeBSD itself, the fix went upstream: delete `packaging/pipewire-sys-freebsd.patch`, `packaging/patch-pipewire-freebsd.sh` and the block in `build-freebsd.sh` that calls it, and the paragraph about it in Releases_Readme.md. The same goes if FreeBSD's PipeWire port stops renaming `pw_init` (check `multimedia/pipewire/files/` in the ports tree for the `patch-src_pipewire_pipewire_init` file).
4. Every couple of months, see whether anything else in the build has gone Linux-only: `cargo check` in the FreeBSD job fails first. The usual suspects are new dependencies with `/proc` or `inotify` assumptions.

## 5.17. Version, crash reports, certificates and the network servers

1. After a release, run `./PatinaPlayer-*.AppImage --version`. It should say the release's tag without its letter (`patinaplayer 5.4.0` for `v5.4.0`). The Release run's smoke test checks this too, so a red smoke test there usually means `PATINA_VERSION` stopped reaching `crates/patina-core/build.rs`.
2. Crash reports: put any text in `~/.local/share/patinaplayer/crash.txt` and start the app. It should say it crashed last time, and move the file to `last-crash.txt`.
3. Extra trusted certificate: point Settings, Connections at a CA's PEM file (`step certificate create` or `openssl req -x509` makes one) and check a server whose certificate it signed connects, and that a radio stream from it plays. If streams stop working while servers don't, look at `SYSTEM_BUNDLES` in `crates/patina-core/src/net.rs`: a distribution may have moved its CA bundle file.
4. Android Auto still lists the library. Only the apps named in `BROWSERS` in `android/java/dev/patina/player/PlaybackService.java` (and the system) may browse it. If Google renames Android Auto's package, or a new car or assistant app should see the library, add its package name there.
5. `cargo test -p patina-core --lib -- http_server control` covers the limits on the remote control and cast servers (header size, slow clients, connection cap).

## 5.18. The Mini Player and waveforms

1. Open it (Ctrl+M) and drag the window from big to as small as it goes: two halves, one column with the list, the player alone, then the strip. Nothing should be cut off or lie over something else on the way. The sizes it switches at are the `property` lines at the top of `MiniPlayer` in `crates/patina-gui/ui/mini_player.slint`. Do it once after a Slint update, since it's all layout.
2. Leave it from the strip: the window should grow to 360 by 420, the least the rest of the app fits in (`LEAST` in `crates/patina-gui/src/bridge/mini.rs`, and `min-width` and `min-height` in `app.slint`, which have to agree).
3. Play an album with the Mini Player open. The seek bar should turn into a waveform within a second or two, and the next songs' should be there as they start. `cargo test -p patina-core --test waveforms` checks they're made for the song and the next three, kept, and sent to a controller. If they stop coming, look at `line_up` in `crates/patina-core/src/level/service.rs`.
4. They're in the `waveforms` table in `library.db`, 256 bytes a song. Emptying that table is safe: they're made again as songs play.
5. The Minimal look (Settings, Appearance, Mini Player) is `crates/patina-gui/ui/mini_minimal.slint`, and what it shares with the Normal one is in `mini_parts.slint`. Do step 1 with it too, once with a mouse and once on a phone. It goes from the cover on the left to the cover on top, and then to the strip; the sizes are `flat-across` and `flat-least` in `mini_player.slint`.
6. Its colors are made in `bridge/mini_colors.rs` from one hue of the cover. `cargo test -p patina-gui mini_colors` checks that the text, the icons and the buttons read on every hue, in the dark, black and light themes. If a cover comes out in a color it doesn't have, look at `hue_of` in `bridge/cover_color.rs`.
7. A right-click menu that opens but does nothing: the row has to open it, since it says first what the menu is about (`menu-opened`). That's why the `ContextMenuArea`s in `list_row.slint`, `album_tile.slint` and `queue.slint` have `enabled: false`. After a Slint update, right-click a song, an album and a song in the queue, and pick Play.

## 5.19. The three layouts

1. In Settings, Appearance, step Layout through Library, Record Wall and Classic with a song playing. Each should come up right away, on the page you were on, with nothing left over from the one before. The choice is `Layout` in `crates/patina-core/src/config/appearance.rs`, and `look` in `app.slint` is where the window reads it.
2. In each layout, drag the window from big to 360 by 420. Library's player goes to the bottom once the window is narrow, and the Record Wall goes down to three covers across. Nothing should be cut off or lie over something else. Do it once after a Slint update.
3. Do the same with the Light and Kawaii themes. All three layouts have to work in all of the themes.
4. The colors that come from a cover are made in `bridge/cover_palette.rs` (Library) and `bridge/wall_colors.rs` (an album on the wall). Text has to stay readable on every cover: `cargo test -p patina-gui wall_colors` checks the contrast on a range of colors. If a cover of yours comes out hard to read, add its color to that test first.
5. Scroll the Record Wall quickly on a big library, on the slowest device you have. It only makes the covers near the screen, at the size they're shown (`bridge/wall.rs`). If it stutters or memory keeps growing, look at `wall_range` there.
6. A new view or button has to be reachable in all three. Views come from the same list everywhere: the sidebar shows it in Classic, and `bridge/places.rs` sorts it into the words at the top, the "…" menu and the wall's list of places. A new kind of server also needs a line in `source_menu.slint` under Add music and in `source_add` in `bridge/source_menu.rs`.

## 5.20. Play on a device

1. Turn on Let others play here on one computer (Settings, Remote control). On another, press the remote button under the volume bar, Play on a device, pick it and type the code. Its speakers should play within a second, the song and cover should show on a TV, and pause should be heard almost at once.
2. While that's going on, press Stop ... playing here on the one with the speakers. The other should say so and pause, with the sound back on its own speakers.
3. Play something on the one with the speakers first, then play on it from the other. Its own song should pause and stay where it was. It lets go of the sound card for that (`Command::LetGo` in `crates/patina-core/src/player.rs`).
4. `cargo test -p patina-core --test play_on_device` does all of it with stand-ins for the speakers. It also checks that a device that only lets others play can't be controlled.
4.5. On a bad network: `cargo test -p patina-core --test control_bad_network` puts a network between two players that stops, loses its connections or both, with the sound coming out at the controller. By hand, control a computer from a phone, play it on the phone, and walk out of Wi-Fi range and back within ten seconds. The music should go on by itself, on the phone. Then turn its screen off for ten minutes: it should still play. The times that have to agree are `LOST` in `control/link.rs` (how long a controller tries) and `GONE` in `control/door.rs` (how long the player waits for it, which has to be longer). How much sound is kept ready is at the top of `control/speaker.rs`.
5. While controlling another player, the remote button has This device's own sound. Pick another output there: the one being controlled should keep its own.

## 5.20.5. Output On

1. Check this computer and one other device, turn it on, and stand where you hear both. Press Test clicks: you should hear one click a second, not two. If it's two, move that device's delay until it's one.
2. Leave music playing for ten minutes. Both should still say In sync, and the clicks should still be one. If they drift apart, the correction is in `crates/patina-core/src/control/in_step.rs`, and all of its numbers are in `crates/patina-core/src/output_on/limits.rs`.
3. Pull the plug on one of them. The other should play on without a gap, and the one that's gone should say so and join again when it's back.
4. `cargo test -p patina-core --test output_on` plays on several whole players at once, over real connections.
5. `cargo test -p patina-core --test output_on pipewire -- --ignored --nocapture` records two of them through PipeWire and prints how far apart they were. It should be within 2 ms of what was set. It needs a PipeWire with a sink called `speakers`, which `ci.yml` shows how to make.
6. When each device's sound comes out is asked of PipeWire (`pw_stream_get_time_n`), ALSA (`snd_pcm_status`) and Android (AAudio's timestamps), in `crates/patina-core/src/audio/output/`. After an update to `pipewire`, `alsa` or `ndk`, do steps 1 and 2 on that system.
7. The bending of the speed is `rubato`'s, in `crates/patina-core/src/dsp/bend.rs`. `cargo test -p patina-core --lib bend` checks it after an update.
8. Add a Chromecast. It should say Approximate, and be muted for a second or two before it joins. Where it is comes from `rust_cast`, in `crates/patina-core/src/cast/ear.rs`.

## 5.21. The TV app

1. Install it on a TV box, open it, and play on it from a phone. The cover should fill the left side, and the TV's remote should pause and skip.
2. Change the PIN with the arrows and OK. The phone should have to type the new one.
3. Press Back while it plays: the music goes on, and it's in the TV's own list of what's playing. Press Home and put the TV to sleep, and see whether it goes on after ten minutes. TV makers differ in how hard they stop apps; `adb logcat -s PatinaPlayerTV` says what happened.
4. It's drawn by Slint's software renderer, since Skia has no ready-made build for 32-bit Android. If the picture stutters on a slow box, look at what `crates/patina-tv/src/screen.rs` redraws. The big blurred cover is made once per song.
5. `TARGET_SDK` is held at 36 in `packaging/build-apk.sh`. From 37 on, Android asks for a permission before an app may talk to the local network, and neither app asks for it yet. Add that before raising it.
6. Only the part of the picture that changed is copied to the TV's screen (`crates/patina-tv/src/android/window.rs`). If old numbers or bits of a song's name stay behind after a Slint update, look there first.
7. To look at the screen without a TV: `cargo run -p patina-tv --bin patina-tv-preview`.

## 5.22. The Docker image

1. Pull `latest` on a server and look at its log: it lists the sound cards and says which one it plays on. Play on it, then restart the container and play again.
2. The base is Debian 13 (`trixie`) in `docker/Dockerfile`. When it's old stable, move both `FROM` lines to the next one and run Test build, which starts the image in all three modes (`docker/smoke-test.sh`).
3. Run it with `CONTROL_PLAY: both`, control it and press New code in its Settings. Restart the container: the new code should still work, until `PATINA_KEY` is set to something else.
4. `CONTROL_PLAY: control` needs the same remote control version as the app. If the app says one of them has to be updated, pull the image again.

## 5.23. The Windows EXE

1. Actions, Windows CI: open the latest run on `main`. Good: every job is green. It runs on every push, and pulls the newest crates like the others.
2. In its "Sound" job, read what the tests printed. They play through a virtual sound card (VB-CABLE, from `LABSN/sound-ci-helpers`) and record it. Good: "off by" a few frames at most, and no gaps, for the one through Windows' mixer. A gap with no "ran dry" in the log is GitHub's machine stalling. The bit-perfect one always loses about 8,000 frames, since the cable keeps the last of what it's given. That job doesn't fail the run when the driver itself won't install, and says so with a warning. If it warns for months, nothing checks the sound any more, so look for another driver.
3. `Windows/ffmpeg_revocation.patch`: the build stops with "doesn't fit this FFmpeg any more" if FFmpeg has changed that code. Look at `tls_open` in `libavformat/tls_schannel.c` on the new branch. When FFmpeg verifies a server, it has to set `SCH_CRED_IGNORE_NO_REVOCATION_CHECK` and `SCH_CRED_IGNORE_REVOCATION_OFFLINE` too. Write the patch again with `git diff`, or delete it and the line in `Windows/build_ffmpeg.sh` if FFmpeg does that itself by now.
4. If the Rust bindings stop compiling after an FFmpeg update, with errors about `D3D11` or `DXVA2`, there's a new Direct3D header. Add it to the list at the end of `Windows/build_ffmpeg.sh`.
5. If the build says the EXE asks for a DLL that may not be there, look at the name. One that comes with Windows 10 goes in `Windows/windows_dlls.txt`. Anything like `libgcc` or `libwinpthread` means the compiler's own libraries stopped being linked in, and has to be fixed in `Windows/windows_env.sh`.
6. If every test and the EXE crash on Windows with nothing printed ("Segmentation fault" in the log), MinGW doesn't fit Rust's newest Windows libraries any more. That's how Ubuntu 24.04's version 11 failed with Rust 1.101. Move both Windows workflows to the newest Ubuntu runner.
7. Start the newest EXE on a Windows PC, or ask somebody who has one. Good: it opens, plays, shows up in the volume panel with its cover, and the tray icon works. Once the list in `Windows/README.md` has been gone through on a real PC, take "experimental" out of the README.

## 6. ListenBrainz and Last.fm

1. In Settings, check the ListenBrainz row still shows your user name. If it says the token is refused, make a new one at listenbrainz.org/settings and paste it in.
2. Play a song past half way, then look at your ListenBrainz and Last.fm profiles for it.
3. ListenBrainz's API docs are at listenbrainz.readthedocs.io. The app uses three calls: `validate-token`, and `submit-listens` with `single`, `import` and `playing_now`. If those get a new version, `crates/patina-core/src/listenbrainz.rs` is the only file that talks to them.

## 7. libgpod and the iPod sync

libgpod hasn't had a release since 0.8.3 in 2013, so its structs don't move. The app reads a few fields at fixed offsets (`crates/patina-core/src/ipod/gpod.rs`). If a distro ever ships a new libgpod, check them:

1. Install the headers: `sudo apt install libgpod-dev`, or whichever name your distro uses.
2. Save this as `offsets.c`:

```c
#include <stdio.h>
#include <stddef.h>
#include <gpod/itdb.h>
#define T(f) printf("%-12s %zu\n", #f, offsetof(Itdb_Track, f))
int main(void) {
    T(title); T(ipod_path); T(album); T(artist); T(genre); T(filetype);
    T(composer); T(albumartist); T(size); T(tracklen); T(cd_nr); T(cds);
    T(track_nr); T(tracks); T(bitrate); T(samplerate); T(year);
    T(time_added); T(mediatype);
    printf("%-12s %zu\n", "db.tracks", offsetof(Itdb_iTunesDB, tracks));
    printf("%-12s %zu\n", "db.playlists", offsetof(Itdb_iTunesDB, playlists));
    printf("%-12s %zu\n", "pl.name", offsetof(Itdb_Playlist, name));
    printf("%-12s %zu\n", "pl.members", offsetof(Itdb_Playlist, members));
    return 0;
}
```

3. Build and run it: `cc offsets.c $(pkg-config --cflags libgpod-1.0) -o offsets && ./offsets`
4. Compare the numbers with the `track` and `db` tables at the top of `gpod.rs`. They should be identical. If one differs, change it there and run `cargo test -p patina-core --test picking`.

The iPod test in `tests/picking.rs` builds a fake iPod in a folder, sends songs to it (one converted from FLAC), and reads them back. CI installs `libgpod4` so it runs there. Without libgpod it skips itself and passes, so check the log says it ran.

With a real iPod, every few months is enough: plug it in, send an album, eject, and play it on the iPod.

## 7.5. The icon

The SVGs in `assets/` are the source of every icon; the PNGs are rendered from them. After changing an SVG, run `bash packaging/make-icons.sh` and commit the PNGs it writes. It needs `rsvg-convert`. Then run `bash Windows/make_icon.sh`, which makes the EXE's icon from those and needs `icotool`. `assets/banner.svg` is the wide one, for the README and the TV's row of apps.

Once in a while, after a release:

1. Check the AppImage still has its icon: `./PatinaPlayer-*.AppImage --appimage-extract .DirIcon` and open `squashfs-root/.DirIcon`. It should be the 256 px PNG. The build fails if it's missing, but a linuxdeploy update could change what it puts there.
2. Start the AppImage with Settings, Desktop, "In the app menu" on, and look at the title bar, the taskbar and the Alt+Tab switcher. A generic icon there means the window's name no longer matches the desktop file: check `slint::set_xdg_app_id` in `crates/patina-gui/src/run.rs` is still called before the window is shown, and that it matches `StartupWMClass` in `assets/patinaplayer.desktop`.
2.5. Turn "In the app menu" off: `~/.local/share/applications/patinaplayer.desktop` and `~/.local/share/icons/hicolor/scalable/apps/patinaplayer.svg` should be gone. `cargo test -p patina-core --lib menu_entry` checks both ways, and that one you put there yourself is left alone.
3. On the phone, the launcher icon should fill the launcher's shape, and turn one colour with themed icons on.

## 8. Things that age on their own

- The bundled fonts in `crates/patina-gui/ui/fonts/`. Check Inter and JetBrains Mono for new releases once a year. They're drop-in replacements.
- The AppImage's minimum glibc follows the runner. When `ubuntu-24.04` is retired, move the workflows to the next LTS and update the glibc line in the README.
- `spake2`, which the remote control pairs with, still uses `curve25519-dalek` 4. RUSTSEC-2026-0620 is about that, but only in a build with nightly Rust, on a processor with AVX-512. Ours are built with stable. When `spake2` 0.5 is out, move to it.
- `CHANGELOG.md`: add an entry for every update, in the format its first lines link to. An update that isn't a release gets no version.
- The screenshots in `assets/screenshots/`. After a change to how the app looks, compare them with the app and take new ones of what's different, at twice the size, as WebP. There's one of each layout, and the rest are in Library. The artists and covers in them are made up, so they can be shown anywhere. Don't use your own library for them.
