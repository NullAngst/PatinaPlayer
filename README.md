# PatinaPlayer

PatinaPlayer is a music player for Linux and Android, for people who have their own music and want one good place to play all of it. There's an experimental version for Windows too.

![PatinaPlayer: a copper cassette behind green waves](assets/banner.svg)

![PatinaPlayer in its Library layout: the player on the left, a grid of albums beside it](assets/screenshots/library.webp)

Maybe your music is a folder of FLACs. Maybe it's a Navidrome box in the closet, or a Plex server, or some of each. PatinaPlayer puts it all in one library and plays it from your desktop, your phone or a terminal. It's free and open source. There's no account to make, there are no ads, and it doesn't collect anything about you.

[Get it](#getting-it) · [Three layouts](#three-layouts) · [What it can do](#what-it-can-do) · [How it works, in detail](#the-technical-part) · [Limitations](#limitations)

## Why this one

**All of your music is in one library.** Folders and servers show up side by side in the same views, and the same search finds everything. An album you have in two places shows once. If a server goes down, the songs you kept offline still play.

**It takes sound seriously.** Songs that run into each other on the record run into each other here, with no gap. If you have a good DAC, turn on bit-perfect and it gets your files untouched. When that can't be done, the app tells you why instead of quietly converting them.

**It's also fun.** There's a rack of old gear to play through, with a tube preamp and a tape deck in it. There are visualizers and a Mini Player that fits whatever size you drag it to. And there's a pink theme with hearts on the sliders, because why not.

**It remembers what you listened to.** Every play and rating is kept, and you can look back at any month: how long you listened, what you played most, what was new to you. Sort your folders, rename everything, and all of that follows the files.

**It's the whole player on every device.** The phone app has the same views, playlists, EQ and themes as the desktop. The terminal app does nearly all of it from the keyboard. Any of them can run any other one, so your phone can be the remote for the computer by the stereo.

**It plays wherever your speakers are.** Send the music on your computer or phone to your TV, to a server in the closet with the stereo plugged into it, or to any other device that has PatinaPlayer. You pick it from the button under the volume bar.

**It leaves you alone.** Delete something by mistake and you press Undo, instead of answering "Are you sure?" every time. Lyrics show when you ask for them. It stays quick, too: with 85,000 songs in the library, a search takes less than a tenth of a second.

What it isn't: it doesn't play from Spotify or any other streaming service, and there's no version for Mac or iPhone.

## Three layouts

It's the same player with the same music in three different shapes. You pick one in Settings, under Appearance, and it changes right away.

**Library** is the one up top, and what you start with. The song playing has the left side: its cover, its waveform and all of the buttons. Your music is beside it, and what's up next and the lyrics are tabs over it. The colors come from the cover.

**Record Wall** is your covers, edge to edge, with nothing in between. Tap an album and it opens right there on the wall in its own color. The buttons are big enough to hit from an arm away, so put it on a tablet on the kitchen wall, or on a TV.

![The Record Wall layout: covers edge to edge, with the player floating over them](assets/screenshots/record-wall.webp)

![An album open on the Record Wall, in the color of its cover](assets/screenshots/record-wall-album.webp)

**Classic** is how PatinaPlayer looked before version 5: a sidebar with every view in it, and the player along the bottom. If that's what you're used to, it's all still where it was.

![The Classic layout, with the sidebar, a grid of albums and the player along the bottom](assets/screenshots/classic.webp)

From any of them, Ctrl+M opens the Mini Player, which fits whatever size you drag it to.

![The Mini Player, with the cover, the song's waveform and its lyrics](assets/screenshots/mini-player.webp)

It has a second look, Minimal, for when all of that is too much: one color from the cover, and big buttons. Pick it in Settings, Appearance, Mini Player.

![The Minimal Mini Player with three covers, each in its own color](assets/screenshots/mini-minimal.webp)

## What it can do

- Play about anything: FLAC, MP3, AAC, Opus, ALAC, Vorbis, WAV, APE, WavPack and whatever else FFmpeg reads.
- Bring in your [servers](#servers): Navidrome and other Subsonic servers, Ampache, Plex and DLNA.
- Make [playlists that fill themselves](#smart-playlists), like "4 stars and up, not played in six months".
- Make [mixes](#mixes) from an artist, a song or a genre, out of the music you have.
- Play [internet radio and podcasts](#radio-and-podcasts), and pick a podcast up where you left off.
- Keep any song, album or playlist [offline](#servers-on-a-slow-line) from a server.
- Show [lyrics](#now-playing-lyrics-and-the-mini-player) that follow the song.
- Fix [tags and covers](#covers-pictures-and-tags) for a song or a whole album.
- Shape the sound with an [EQ, volume leveling and old hardware](#the-sound-chain).
- Play on [your TV, a server, or another PatinaPlayer](#play-on-a-device).
- Play on [several of them at once](#output-on), in sync, with this device still one of them.
- Play on [Chromecasts, network speakers and Snapcast rooms](#other-devices).
- Be a [remote control](#remote-control) for the player on another device.
- Work with [Android Auto](#on-android), media keys and your desktop's media controls.
- Send your plays to [Last.fm and ListenBrainz](#lastfm-and-listenbrainz), if you want that.
- Put music on an old [iPod](#ipod).

![The three layouts at phone size: Library, Record Wall and Classic](assets/screenshots/phone.webp)

## Getting it

Everything is on the [Releases](https://github.com/NullAngst/PatinaPlayer/releases/latest) page. On Linux, take the Flatpak if you want updates to come on their own, or the AppImage if you want one file and nothing to install. On a phone, take the APK. On Windows, take the EXE. For a TV or a server there's a small version that plays what your computer or phone sends it.

### The Flatpak

It has both apps and updates with the rest of your Flatpaks. The programs in it are the AppImage's.

1. Install it: `flatpak install https://nullangst.github.io/PatinaPlayer/PatinaPlayer.flatpakref`. It asks to add Flathub if you don't have it, since the runtime comes from there.
2. Run it from your app menu, or with `flatpak run io.github.nullangst.PatinaPlayer`.
3. For the terminal app: `flatpak run --command=patinaplayer-tui io.github.nullangst.PatinaPlayer`
4. `flatpak update` brings the next version, or Discover, GNOME Software, or whichever you use.

If you'd rather add the remote first: `flatpak remote-add patinaplayer https://nullangst.github.io/PatinaPlayer/PatinaPlayer.flatpakrepo`, then `flatpak install patinaplayer io.github.nullangst.PatinaPlayer`. The `.flatpak` file on each release is the same app in one file, if you'd rather download it by hand.

It keeps its settings and library in `~/.var/app/io.github.nullangst.PatinaPlayer/`, apart from the AppImage's. To bring yours over, do this before you start it the first time, with the other one closed:

```
mkdir -p ~/.var/app/io.github.nullangst.PatinaPlayer/config ~/.var/app/io.github.nullangst.PatinaPlayer/data
cp -R ~/.config/patinaplayer ~/.var/app/io.github.nullangst.PatinaPlayer/config/
cp -R ~/.local/share/patinaplayer ~/.var/app/io.github.nullangst.PatinaPlayer/data/
```

It can read and change your files, since your music can be anywhere and the tag editor writes to it. iPod sync doesn't work in it.

### The AppImage

Download `PatinaPlayer-<version>-x86_64.AppImage` from Releases.

1. Make it executable: `chmod +x PatinaPlayer-*-x86_64.AppImage`
2. Run it: `./PatinaPlayer-*-x86_64.AppImage`
3. For the terminal app, run it with `--tui`, or symlink it as `patinaplayer-tui` somewhere on your PATH, like `ln -s ~/Applications/PatinaPlayer-5.4.0-x86_64.AppImage ~/.local/bin/patinaplayer-tui`.
4. For a menu entry, turn on Settings, Desktop, "In the app menu". It follows the AppImage you last started, so a new version takes over once you've run it. On Wayland it's also what gives the window its own icon: without a menu entry Plasma shows a yellow W there. Gear Lever or AppImageLauncher work too, or whichever AppImage manager you like: the desktop file and icon are inside, and they can update it from the `.zsync` file on the release.

IT NEEDS GLIBC 2.39 OR NEWER, since it's built on Ubuntu 24.04. Kubuntu 24.04, Fedora 40, Debian 13 and later are fine. Older systems get a glibc error and nothing else.

FFmpeg is built into it, audio only, so your distro's FFmpeg doesn't matter. PipeWire, ALSA, GnuTLS, OpenGL, fontconfig and glibc come from your system. So do libgpod and the `ffmpeg` command, which only the iPod sync needs.

### The APK

Download `PatinaPlayer-<version>-arm64.apk` from Releases on your phone. The one with AndroidTV in its name is [for a TV](#the-tv-app).

1. Open it. Android asks to let your browser (or file manager) install apps; allow it for that one app.
2. Open PatinaPlayer and allow music and notifications when asked.

It's arm64 only, which covers every phone from the last several years.

### The TV app

It turns a TV, or a box plugged into one, into something your computer or phone can play on. The cover and the song fill the screen while it plays. It has no library of its own.

![The TV app: waiting, with its PIN in big numbers, and playing, with the cover and the song](assets/screenshots/tv.webp)

You need Android TV or Google TV on Android 9 or later. It works on 32-bit boxes, like the Onn and Chromecast ones, and on 64-bit ones.

1. On the TV, install Downloader from the Play Store, since the TV's own browser is no help here.
2. Let Downloader install apps: Settings, Privacy or Apps, Security & restrictions, Unknown sources. Where that is depends on the TV.
3. In Downloader, type `github.com/NullAngst/PatinaPlayer/releases/latest`, pick `PatinaPlayer-<version>-AndroidTV.apk` and install it.
4. Open PatinaPlayer on the TV. It shows a PIN.
5. On your computer or phone, press the remote button, pick **Play on a device**, then the TV, and type the PIN. It's remembered from then on.

Change the PIN to one you like with **Change the PIN**: up and down change a number, left and right go to the next, and OK saves it. You can do that while nothing plays there. While something plays, up or down on the TV's remote shows the PIN again. Keep the app open on the TV when you want to start playing on it. OK pauses, left and right skip, and Back leaves with the music still playing.

### In Docker

For a server with speakers plugged into it. You set a key in the compose file, and play on the server from your computer or phone with that key. It can also be a whole player with your library on it, which you control from the app.

The image is `ghcr.io/nullangst/patinaplayer`. [docker/README.md](docker/README.md) has the steps for Portainer, Fleetling and plain Docker, and [docker/compose.yaml](docker/compose.yaml) is the file to paste.

### FreeBSD

Download `PatinaPlayer-<version>-freebsd-amd64.tar.gz` from Releases.

1. Install what it needs: `pkg install pipewire alsa-lib gnutls fontconfig freetype2 libxkbcommon wayland libX11 libXcursor libXrandr libXi mesa-libs`
2. Unpack it: `tar -xzf PatinaPlayer-*-freebsd-amd64.tar.gz`
3. Go in and copy it into place: `cp -R bin share /usr/local/` as root, or `cp -R bin share ~/.local/` for just you, with `~/.local/bin` on your PATH.
4. Run `patinaplayer`, or `patinaplayer-tui` for the terminal app.

FFmpeg is built in, as in the AppImage. Sound goes through PipeWire when it's running, and through alsa-lib otherwise, which plays to OSS on FreeBSD. The tray icon needs a desktop with StatusNotifierItem (Plasma, or a panel plugin for it). This build is made in a FreeBSD VM on every release; I don't run FreeBSD myself, so tell me if something's off.

### Windows (experimental)

Download `PatinaPlayer-<version>-windows-x86_64.exe` from Releases. It's for 64-bit Windows 10 and 11, and it's the desktop app in one file, with nothing to install.

THIS ONE IS EXPERIMENTAL. It's tested automatically on GitHub's Windows machines, but nobody has used it on a real Windows PC yet. If something's off, [tell me](https://github.com/NullAngst/PatinaPlayer/issues), and attach a log: `PatinaPlayer-<version>-windows-x86_64.exe --log log.txt` writes one.

1. Put it in a folder of your own, like `C:\Apps\PatinaPlayer`, and open it.
2. Windows says "Windows protected your PC", since the EXE isn't signed. Click More info, then Run anyway. If it doesn't give you Run anyway, right-click the file, open Properties, check Unblock and click OK.
3. For an update, put the new EXE in place of the old one.

Your settings are in `%APPDATA%\patinaplayer`, and the library, downloads and cache are in `%LOCALAPPDATA%\patinaplayer`. Deleting those two and the EXE removes all of it. Passwords for your servers are in Credential Manager, under Generic Credentials, as "PatinaPlayer: ...".

It doesn't have the iPod sync or the terminal app. If you have your own certificate authority, add it to Windows' trusted ones, since radio streams only go by those. Everything else here goes for it too, where Linux isn't named.

To build it yourself, see [Windows/README.md](Windows/README.md) for this one and [Releases_Readme.md](Releases_Readme.md) for the rest.

## First run

Both apps work the same here. They share the config and the library, though you'd only run one at a time.

1. Run it once: `patinaplayer` (or `patinaplayer-tui`). That writes `~/.config/patinaplayer/config.toml`, with your Music folder (`xdg-user-dir MUSIC`) already in it if your system has one. On Windows, open the EXE instead, and that file is `%APPDATA%\patinaplayer\config.toml`.
2. To add another folder, open the All sources button beside the search, choose Add music, then A folder. On the Record Wall, that button is in the list of places, behind the big button at the bottom left. The scan starts right away. In the terminal app, or if you'd rather type the path, it's in Settings, under Library.

From the command line, if you'd rather: `patinaplayer --add-folder /mnt/storage/music` adds one and exits, and `--remove-folder` takes one out.

Servers are added from the same place. In the Classic layout and the terminal app they have pages in the sidebar instead, under Sources: Plex, Subsonic & Ampache, DLNA and Icecast. What you do there is the same.

To add a Plex server:

1. Open the All sources button and choose Add music.
2. Choose Plex. A code shows up.
3. On any device, go to plex.tv/link, sign in to Plex, and enter the code. The desktop app has a button that opens the page.
4. Pick the server. One server on the account is added straight away. The first sync starts, with its progress in the All sources list.
5. For Plex Pass features (sonic mixes, lyrics, loudness), open the server's page from its "…" in that list, and turn on its Plex Pass features row.

To add a Subsonic or Ampache server:

1. Open the All sources button and choose Add music.
2. Choose Navidrome or Ampache. It's for any other Subsonic server too.
3. Give it a name, its address (whichever address you open its web page at, like `https://music.example.com`), your user name and your password. For an OpenSubsonic API key, leave the user name empty and put the key in the password box.
4. Connect. If the login works it's saved and the first sync starts, with progress under its name.

To add a DLNA server:

1. Make sure it's on and on the same network as you.
2. Open the All sources button, choose Add music, then DLNA. It listens for about three seconds.
3. Pick the server from the list. It's added under its own name and the sync starts.

If nothing answers, a firewall dropping incoming UDP is the usual cause, since the answers come back to a random port. Let replies from the server's address in through ufw, or whichever firewall you run.

To add an Icecast server: choose Icecast under Add music, and give it the address, like `radio.example.com:8000`. It needs Icecast 2.4 or newer, which has the status page the streams are read from.

To play files without the library: `patinaplayer song.flac ~/Downloads/SomeAlbum`. They go straight into the queue.

## A closer look

What's in it, view by view. If you just want to play music, skip this. You'll find your way around without it.

### Browsing and searching

- **Views** for Folders, Artists, Albums, Songs, Genres, Playlists, Radio, Podcasts, the Queue and Downloads. Artists can be a grid of pictures or a list, by album artist or track artist. Albums sort by name, artist, year, recently added, recently played, most played, rating or at random. Songs sort on any of seven columns.
- **Search** looks at everything at once, and every word has to match somewhere, so `nirv blea` finds Bleach. Accents and capitals don't matter (`bjork` finds Björk), and songs with your words in the title come first. Your last eight searches drop down under the empty box. They're kept in `recent-searches.txt` in the app's data folder, and Clear empties them.
- **Play, Shuffle, Add to queue and Add to playlist** sit at the top of every library view, and they take the whole view. Shuffle on a folder of three hundred albums plays all of them in random order.
- **Favorites**: star a folder, album or artist and it sits with your other views (in the sidebar, or behind the "…" at the top of the Library layout), so you don't have to look for it.
- **Ratings**, 1 to 5 stars, on songs and albums.
- **A letter scrubber** runs down the right edge of long lists in A to Z order. Press or drag on it and the list jumps to that letter. It works out which column the list is sorted by, and stays away when the list isn't alphabetical.
- **Going back** puts you where you'd scrolled to. Opening a view from the list of views starts at the top.
- **Refresh** looks again: your folders get checked, and the source you've picked (or all of them) syncs. On Podcasts it fetches the feeds. Where there's no button for it, it's in the "…" menu.
- **Lists drop columns that say nothing.** A playlist of one artist's songs has no artist column, and the artist goes under its title instead. An empty page says what fills it.
- A view opened for the first time shows placeholder rows while it's read, and covers shimmer until they're there, so a big library never looks stuck.

### Menus, picking and moving

- **Right-click** a song anywhere for its menu. Go to album and Go to artist are under Go to, and the cover choices under Cover art, so the menu stays short.
- **On a touch screen**, a long press opens a sheet from the bottom: the song at the top, big buttons for Play, Play next, Queue and Playlist, the stars, and the rest as rows a thumb can hit. The app goes by your last press. A finger gets the sheet and bigger rows, a mouse gets the menu, so a touchscreen laptop gets the right one each time.
- **Undo** instead of "Are you sure?". Deleting a playlist, a smart playlist, a saved mix or a station, clearing the queue, or taking songs out of a list happens at once, and the note about it has an Undo button for 10 seconds (Ctrl+Z works too). Only the last one can be put back. A playlist on a server still asks first, since the server deletes it for good. A mix that was kept offline comes back without its offline copies.
- **Pick several rows** and act on them together: play, queue, add to a playlist, keep offline, send to an iPod, or take out. Ctrl-click and Shift-click on the desktop, Space in the terminal app, and on a phone long press, Select, then tap the others. A bar at the bottom counts them, with Pick none and Invert.
- **Drag songs** by the grip at the right of each row to reorder the queue or a playlist. On a touch screen, tap the grip to lift the song and tap where it should go.
- Hover any icon button for what it does. A row of buttons that doesn't fit has an arrow at its edge for the rest.

### Now Playing, lyrics and the Mini Player

- **Now Playing** is a page of its own in the Classic layout and the terminal app: at the top of the sidebar, or a tap on the cover (Ctrl+N in the terminal app). In Library the player is always there, so it doesn't need one, and on the Record Wall a tap on the cover opens the Mini Player. It has the big cover, the song, its format, whether it's bit-perfect, the output it's going to and every stage of the sound chain that's touching it, with the lyrics beside it. It's a page like the others, so Back takes you to where you were. On a phone it's the Mini Player with bigger buttons.
- **The Mini Player** is the button at the end of the row under the player, or Ctrl+M. Your library goes away, and the player gets the whole window, with what's played, what's next and the lyrics in tabs. It fits whatever size you make it:
  - Wide, it's two halves, the player and the list. The list button beside Exit hides the list and centers the player.
  - Narrow and tall, it's one column with the list under the player. Shorter, the list goes and the cover shrinks with the window.
  - A strip, down to 260 by 104, is just the cover, the song, its buttons and a line for how far it is.
  - In Classic, a window under 600 wide goes to it by itself while Now Playing is open, and back when it's wide again.
  - To keep it above other windows on Plasma, right-click its title bar: More Actions, Keep Above Others. On Wayland an app can't ask for that itself.
- **Its Minimal look** (Settings, Appearance, Mini Player) has the cover, the song, a plain seek bar and big buttons, all in one color from the cover. The round button beside the title puts the lyrics where the cover is, and the list button at the bottom does that with the queue; press it again for the cover. Rating, the album and the artist are behind the three dots. Where there's no room for a volume bar, it's behind the speaker. A phone always has it there, next to the volume keys it already has. It's black in the OLED theme, light in the light ones and pink in the Kawaii ones. A device keeps its own choice while it controls another player.
- **The waveform** in the Mini Player is the song's own shape, and you seek on it. It's worked out once per song, for the one playing and the next three, in well under a second each on a desktop, and kept. A server song gets one once it's downloaded. Radio never does, and Minimal has none.
- **Lyrics** come from the song's tags, an `.lrc` file next to it, its server, then LRCLIB if you've turned that on. Synced ones follow the song, with the line playing in the middle, larger, and the others dimmed (Settings, Lyrics turns that off). They're only looked up while the panel is open.
- **Lyrics, Info and the Queue** share one panel at the right in Classic. Open more than one and they become tabs, so they never squeeze the list between them. In Library they're the Up next and Lyrics tabs, and the Record Wall has a button for each. Up next has the song playing on top and what follows it, and Classic's Queue has the whole queue, played songs too.

### What you've listened to

![The By month page: time listened, plays, the busiest day and the top songs](assets/screenshots/by-month.webp)

- **By month**: each month and year you listened in. Open one for how long you listened (and how that compares with the one before), the plays, how many songs you heard for the first time, the busiest day, and the top ten songs, albums and artists.
- **Recently played**: every song you've heard, newest first, under Today, Yesterday, the weekday or the date.
- **Most listened, Top albums and Top artists**, from your play counts. A song counts once you've heard half of it or four minutes, whichever comes first.

It's all worked out on your device, from its own history. Clear the history and By month is empty too.

### Covers, pictures and tags

- **Edit tags**: right-click a song or an album (`T` in the terminal app) and change its title, artist, album, year, genre and the rest. For an album it's what its songs have in common, and a field that differs between them is left alone unless you type in it. It changes the files themselves. Each is written to a copy and read back before it takes the old one's place. It works on local files, not on a server's songs. On Android it only works on another player you're controlling, since Android keeps apps from writing to most music files.
- **Covers**: right-click an album, a folder, a song or the big cover for Find cover art or Cover from an image file. Find looks the album up on iTunes, Deezer and MusicBrainz and shows what it finds. The artist, album and year at the top are yours to change, for when the tags are wrong or too long (a "Deluxe Edition" the stores don't call it). Covers from that year come first. The picture is saved as `album_art.jpg` (or `.png`) in the album's folder, where other players find it too, and it wins over art inside the files. For a server album, or a folder the app can't write to, it's kept in the app's own folder.
- **Artist pictures** come from the artist's folder (`artist.jpg`, `band.jpg`, `photo.jpg`, or `folder.jpg` in the folder above the albums) or from your server. Without one, an artist gets the cover of their album you've played the most, and so does a folder. The server isn't asked about a missing one again for a week.
- **Find artist picture**, in an artist's menu, looks the name up on Deezer (iTunes and MusicBrainz have none), and Artist picture from an image file takes your own. It's saved as `artist.jpg` in the artist's folder, or in the app's own folder when there isn't one it can write to.
- **View info** shows everything known about a song or an album where the lyrics go: every field, the plays, the format in full, the file and where it is, ReplayGain, and every tag in the file as it is right now. Opened from Now Playing, it moves on with the queue. Click a line to copy its value.

### How it looks

- **Layout**: [Library, Record Wall or Classic](#three-layouts). In a window that's narrow, the Library's player goes along the bottom and opens when you tap it, and the Record Wall goes down to three covers across.
- **Color from the cover**: Library takes its colors from the cover that's playing, and an album on the Record Wall opens in its own. They're darkened or lightened as far as it takes to keep the text easy to read. A black and white cover keeps the theme's colors, and the Kawaii themes stay pink whatever you play.

![The same view in the Light, OLED, Kawaii Light and Kawaii Dark themes](assets/screenshots/themes.webp)

- **Themes**: Runout (dark verdigris and copper, the default), Light, Dark, OLED (true black), and Kawaii Light and Kawaii Dark (pastel, rounded, with Japanese section names). The terminal app follows the theme too.
- **Cover backdrop**: the playing cover, blurred. Library always has it. In Classic it's off until you turn it on, behind Now Playing or behind everything. You set how strong it is. Text that would get hard to read gets a veil behind it, as much as it needs and no more. On OLED it lights pixels that would otherwise be off.
- **Cover accent**: the play button and the bars take a strong color from the playing cover. That's for Classic, where it's off by default.
- **Visualizer**: click the big cover to step through bars, mirrored bars, an oscilloscope, a ring, and back to just the cover. It draws what's really going out, after the EQ and the rest of the chain.
- **Minimal UX** takes the technical readouts off the player. Everything still works, it just isn't shown.
- Fonts are bundled, so it looks the same everywhere.

All of these are in Settings, Appearance.

### Playlists in and out

- Import M3U, M3U8 and PLS files from Playlists (Import, or `<` in the terminal app). Each entry matches your library by its path, then by its last folders and file name, so a playlist made on another computer with the music somewhere else still lines up. Entries that match nothing are kept as missing songs if they're local paths, so they turn up when the files do. Web addresses are left out, and the import says how many of each there were.
- Export a playlist, a smart playlist, a mix, the queue or any list of songs as M3U8 (Export, or `>`). It goes to a `Playlists` folder in your first library folder unless you say otherwise. Local songs go out as full paths. Server songs go out as their `server://` paths, which only PatinaPlayer reads.
- On Android, Import opens the system's file picker and Export the system's save dialog, so a playlist comes from or goes to Downloads, a cloud drive or a USB stick, not the app's private folder.

### Mixes

- Genre mix: mark one or more genres and play every song on the albums tagged with all of them, shuffled.
- Artist mix and track mix: the artist or song plus similar ones, endless, topped up as the queue runs low.
- Who's similar comes from your server first, then Last.fm (with an API key), then your own genre tags, which works with local folders and no key at all. Only songs you have get played.
- Save a mix you like. It remembers who was similar, so it plays the same way later without the server or Last.fm.

### Radio and podcasts

- **Internet radio**: any stream FFmpeg can decode, Icecast and SHOUTcast included. `.pls`, `.m3u` and `.m3u8` links resolve on their own, HLS goes straight to FFmpeg, and a dropped stream reconnects, waiting a little longer each time. Test a station and it tells you what the URL turned out to be.
- **Podcasts**: subscribe by feed URL, pick up where you left off, 0.5x to 3x speed with the pitch kept, silence trimming, and downloads for offline. While an episode plays, the speed chip on the player steps through 1x, 1.2x, 1.5x and 2x on a click, and right-click (or a long press) opens all the speeds and Skip silence. On a phone the chip sits on Now Playing beside the format.
- **A picture for each station**: right-click one in Radio, or press and hold it on a phone, then Station picture, From an image file. While it plays you can do the same on the big cover. It shows wherever covers do: Now Playing, Radio, the queue, the terminal app, your desktop's and phone's media controls, and the other device when you play on one. A logo that isn't square is filled out instead of cut off, and one without a background gets a light or dark one, whichever it can be read on. Remove takes it away. It works for stations from your servers too, and the picture stays in PatinaPlayer's own folder.
- Stations from a snapserver (`snapcast://` addresses) show a SNAPCAST badge in Radio, so they're told apart from the rest.

### On Android

It's the same app as on the desktop, for arm64 phones and tablets on Android 9 or later. Your Music folder is in the library from the first start, and you add more with Android's folder picker.

- **It plays in the background** with the screen off, with the notification, lock screen controls and Bluetooth buttons. It pauses when headphones come out or a call comes in. When the sound moves to another device on its own (a Bluetooth headset connects or goes away), the song pauses where it was, and Play carries on from there.
- **Gestures**: swipe up on the bar at the bottom to open the player, and down anywhere on it to close it. Swipe the cover left or right for the next or previous song. There's a light buzz on a long press, on picking rows and on each letter of the scrubber, following Android's own touch feedback setting.
- **Android Auto** works with the app closed on the phone. Connecting the car starts the player with your last queue where you left it, and opening the app later carries on with the same player.
  - The car shows what's playing with next, previous and play/pause, plus a heart and a shuffle button. Its queue screen shows what's coming up, and tapping a song plays it.
  - Its tabs are Home (Shuffle everything, Favorites, Recently played, Recently added, Mixes), Artists, Albums, Playlists (smart playlists included) and Folders. A long list comes as one folder per letter. A car with room for only four tabs gets Home at the top of Playlists.
  - "Play Nirvana on PatinaPlayer" plays an artist, album or songs that match.
- **The Drive screen** comes up when the phone goes into car mode, which Android Auto turns on and so do driving modes built on it: the cover, the song in big type, huge buttons, and the heart, shuffle and volume under them. Swipe anywhere left or right to skip. Full app goes back to the whole app until driving ends, and a Drive button in the corner brings the Drive screen back. Turn it off with Minimal UX while driving in Settings, Appearance.
- **A home screen widget** in the app's theme, laid out for the size you make it, from two cells by one up to the whole screen:
  - Wider than tall, it's the cover with the song and the buttons beside it.
  - Taller than wide, it's one column, with the cover as big as fits.
  - Taller than the cover can fill, the next four songs go under it. Tap one to play it.
  - Small, it leaves things out so the buttons fit. The very smallest is the cover, play and next.
  - The line for how far the song is moves every five seconds while something plays and the screen is on.
- **The System theme** (Android 12 and later) follows your wallpaper's Material You colors and the phone's light or dark mode.
- **The volume** is the phone's media volume: the volume buttons, the app's slider and a player controlling the phone all move the same thing. On Now Playing, the volume button opens a tall slider that's easier to hit with a thumb.
- **Bit-perfect** to a USB DAC on Android 14 and later, where the phone's maker offers it.
- **Back** closes what's open first (a dialog, the sidebar, a panel, Now Playing), then goes up a level. At the top, it leaves the app with the music playing. In Classic, a swipe in from the left edge pulls the sidebar out there instead. Telling the edges apart needs Android 14. On 13 both do what the right one does.
- **In a window**: on a tablet with desktop or windowed mode, the app starts right under the window's own bar, so the top of it stays in view.
- **A mouse works too**, USB, Bluetooth or a tablet's touchpad: the wheel scrolls, right-click opens the menu, and a drag drags.
- **Back up the library** (Settings, Library) saves your play counts, ratings, playlists, smart playlists, listening history and podcast positions to Downloads, Drive or wherever you pick. Passwords and tokens aren't in it.
- Settings leaves out what doesn't apply on a phone: the Desktop, iPod and Files groups, Sample format and Dither (AAudio always takes float), and Hold on metered connections (that comes from NetworkManager, which Android doesn't have).

### The desktop

- **Media keys**, Plasma's and GNOME's media controls and `playerctl` all work, with the cover (it speaks MPRIS2).
- **A tray icon.** Closing the window hides it there and the music keeps going, unless you'd rather close meant quit.
- **Any window size.** It steps down from a wide desktop to phone size without cutting anything off. Classic's sidebar shows names when there's room and folds to icons when there isn't. The button at the bottom of it, or Settings, Appearance, keeps it expanded or folded, separately for landscape and portrait.
- **Settings has a search.** With Settings open, the search box finds settings by words in their name, their help line or their group (`gapless`, `podcast speed`, `cache size`).
- **Sidebar groups fold** in Classic: click Sources or Play on to hide or show what's under it. Once there's a library folder or a server set up, both start folded, since you don't need them every day.
- **Wayland or X11**: Settings, Desktop, Display server. Automatic uses Wayland when the desktop has it. X11 goes through XWayland on a Wayland desktop. It takes effect the next time the app starts. Starting it with `WAYLAND_DISPLAY=` in front does the same once.
- The visualizer moves at about 60 frames a second whatever `buffer_ms` is, since it works out which samples are being heard at each frame.

### The terminal app

![The terminal app, with an album open, the cover and the queue](assets/screenshots/terminal.webp)

- Every view, the EQ, the amp stack, Settings and the rest, from the keyboard, with mouse support.
- `:` opens a command palette: type a few letters of what you want (`eq`, `sleep`, `cast`, `undo`) and Enter runs it. Each line shows its key, so it doubles as a way to learn them.
- `/` in Settings finds a setting by words, as in the window.
- Cover art with kitty graphics, sixel or iTerm2 images where the terminal supports them, and half blocks everywhere else.
- Keeps playing when you detach tmux or screen.

## The technical part

From here on it's the details: how the sound is handled, how each server works, and what happens when something goes wrong.

### Playback

- Anything FFmpeg decodes: FLAC, ALAC, WAV, AIFF, APE, WavPack, MP3, AAC, Opus, Vorbis and the rest.
- Gapless, sample-exact. The tests prove FLAC joins match the source and MP3 padding gets trimmed.
- Crossfade from 0 to 12 seconds, never between songs that follow on from each other on an album, so live albums and DJ mixes stay gapless.
- Sample rate set to Match (each album at its own rate) or a fixed rate, with three resampler qualities. Songs on one album that change rate are resampled to keep the join gapless.
- PipeWire output with ALSA fallback on the desktop, AAudio on Android. Pick the output from the player and the song carries on from where it was.
- Clearing the queue takes away what's coming up. The song playing finishes, then nothing plays.
- Sleep timer: the moon by the player's other buttons (`Z` in the terminal app). Pick 15 minutes to an hour and a half, the end of this song, or type your own: minutes (`45`), a length (`1h30`), or a time of day (`23:30`, `11:30pm`). The volume comes down over the last 30 seconds, then it pauses, and the volume is back for the next play. It runs in the player itself, so it keeps going with the window closed or the phone's screen off. Bit-perfect gets no fade, since that would change the samples; it just pauses. The timer lasts until it runs out or you turn it off, and isn't kept when the app closes.

### The sound chain

![The EQ, with a curve set on its ten bands](assets/screenshots/eq.webp)

In order, after decoding: leveling, the amp stack, the EQ, the channel tools, volume, then the limiter.

- **Volume leveling**, the ReplayGain 2 way, to -18 LUFS by default. Smart mode uses the album gain while an album plays in order and the track gain on shuffle and in mixes. Gains come from the server, then the file's tags, then the app's own EBU R128 measurement, made once per song and kept. Radio and podcasts get a live normalizer instead.
- **Amp stack**: a rack of old hardware you chain in any order. Tube preamp, tube power amp, output transformer, tape deck, phono stage, console channel, bus compressor, exciter and bass enhancer, each with its own knobs, oversampled 4x by default. Off by default and subtle at its defaults. They're character effects built from how each kind of hardware behaves, not models of branded units.
- **EQ**: graphic (10, 15 or 31 bands) or parametric (up to 20 bands of peak, shelf, pass and notch filters). Imports AutoEq and Equalizer APO files. Presets, built-in and your own. Each output device can keep its own EQ, and on PipeWire it switches with the default output, mid-song.
- **Channel tools**: mono, stereo width, crossfeed for headphones (bs2b style) and balance.
- **True-peak limiter**, last in the chain, at -1 dBTP by default, so EQ boosts and leveling never clip. Below the ceiling it doesn't touch a sample.
- **Bit-perfect**, off by default. Local files and original server files go straight to the DAC, opened exclusively, at the file's own rate and depth, with nothing in between. On a PipeWire desktop it asks PipeWire to let go of the card first. If the DAC can't take the file as it is, it says why and plays through the normal output instead. It never resamples quietly. Auto mode turns it on only when nothing else would change the sound.

Everything in the chain glides when you change it, so nothing clicks or zippers.

### Your folders

- **Local folders**, indexed into one SQLite database, so browsing is instant and works offline. Tags come from lofty (ID3v2, Vorbis comments, MP4, APE), with FFmpeg as the fallback. A rescan only reads new or changed files, and the folders are watched while the app runs, so an album you copy in shows up a couple of seconds later.
- **Moved files keep what's known about them.** Move or rename a file or a folder, in any program, and its plays, rating, playlist entries and history go with it. It works when the app was closed at the time, too.
- **Folders to leave out**: right-click a folder for Leave out of the library, or list them in Settings, Library, with `;` between. `Podcasts` is any folder called that, `*demo*` any with demo in its name, `Classical/Rehearsals` one inside the other, and `~/Music/Samples` just that one. Nothing is deleted, and the plays and ratings are back if you take it off the list.

### Servers

- **Subsonic servers** (Navidrome, Gonic, Airsonic, LMS and anything else that speaks the API) and **Ampache**, as many as you like. The app logs in and works out which kind it is, so there's nothing to pick. The server's library is copied into the local index, so its songs sit in every view next to your local music and browsing never waits on the network.
- **Plex Media Server**, through the API Plex documents at developer.plex.tv. Sign in with a code at plex.tv/link and pick your server, or add one by its address and a token. See [Plex](#plex) below.
- **DLNA servers** (MiniDLNA, Gerbera, Jellyfin, Plex, Serviio, Twonky, most NAS boxes). Find DLNA servers asks the network who's there. No address to type, no login.
- **Icecast servers**: give it the address, and every live stream on it plays like a radio station, listed on its page and in Radio, and read again every five minutes so streams that start or stop come and go.
- **Snapcast streams**, listened to here: the Snapcast page lists the snapserver's streams, and Listen here plays one on this device as a station. See [Other devices](#other-devices).
- They're all in the list the All sources button opens, with how each one is doing. "…" beside one syncs it, edits it, removes it or opens its page. Classic and the terminal app have a page for each kind in the sidebar under Sources instead (Plex, Subsonic & Ampache, DLNA, Icecast). Snapcast is where music goes, not where it comes from, so its page sits under Play on. Settings keeps the rest.
- **One source or all of them.** The same list (at the top of the sidebar in Classic) picks what Artists, Albums, Songs, Genres, Folders, search, smart playlists and mixes show: All sources, Local, or one server. The queue and your playlists always show everything. With All sources, an album more than one source has shows once, from the first source in Settings, Library, Source order (local first, then Plex, then the rest, unless you change it). When that source can't be reached, the album shows from the next one that has it. Mixes keep every copy and play whichever can play. Android Auto shows the same source. In the terminal app `B` steps through them and the status bar says which.
- Server playlists, play queues (Subsonic), radio stations and podcasts come across too. Changes to a server playlist go back to the server.
- Ratings sync both ways with Subsonic, Ampache and Plex; starred albums and artists with Subsonic and Ampache.
- Passwords live in the desktop keyring (KWallet, GNOME Keyring) through the Secret Service API, never in the config file. With no keyring (a TTY, SSH, a phone) they go in a file only you can read, and the app says so.
- **Your own certificate authority.** A server behind HTTPS with a certificate from a homelab CA (step-ca, or one you made) works once Settings, Connections, Extra trusted certificate points at the CA's PEM file. It's trusted on top of what the system trusts, for servers and for streams, from the next start. On Android, Trust certificates installed on this phone does the same with the certificates you added in Android's settings (Security, Encryption & credentials, Install a certificate), which apps don't trust unless they choose to.

### Servers on a slow line

- Every server song plays through a cache. Prefetch downloads what's coming up in the queue (by size, 1 GB by default, or by song count), the cache keeps what you've played (10 GB by default), and Keep offline pins songs, albums, artists, playlists or server folders until you unpin them.
- A song that isn't on disk yet plays from its download as it comes in. If playback catches up with the download, it waits for a few seconds of the song to build up, or for enough that the rest plays through without another stop, instead of stuttering through every scrap that arrives.
- Downloads resume where they stopped. Background downloads hold on a metered connection (through NetworkManager).
- A server that stops answering goes grey instead of vanishing. Pinned and cached songs keep playing.
- Songs come as the original file by default. A server can be switched to Opus or MP3 at 96 to 320 kbps, for streaming or for what's kept.

### Plex

Plex is a server kind like the others: its music libraries are copied into the index, and its songs sit in every view next to your own.

- **Signing in.** On the Plex page, Sign in shows a four-character code. Enter it at plex.tv/link on any device, signed in to Plex there. The app never sees your Plex password. It then lists the servers on your account (your own and ones shared with you) to add. Following Plex's docs, the app makes its own Ed25519 key, sends the public half with the code, and gets a Plex JWT back. That token lasts 7 days, and the app swaps it for a new one a day before it runs out, signing with the key. Plex allows that even after it has run out, so being away for a month is fine. The key and tokens live in the keyring. Add by hand takes a server address and a classic X-Plex-Token instead, without plex.tv.
- **Finding the server.** plex.tv lists every address the server has. The app tries the one that worked last, then the local ones, then the internet ones, then Plex's relay, and keeps the first that answers as that server.
- **Playing.** Songs stream as the original file, so bit-perfect and gapless work as with local files. Set a server's streaming to a conversion and Plex's own transcoder makes it: Opus at 96 to 256 kbps, the codec Plex's own players get, or MP3 320 for older gear. The cache downloads it and keeps it like any other. Plex sometimes fails at a download with HTTP 500, either way round: the original file or a conversion. The app asks once more, a second later. If Plex fails again, it asks for the song the other way: a conversion that won't come is downloaded as the original (bigger, but it plays), and an original that won't come is downloaded converted (Opus 256 kbps, or the cache's own conversion if one's set), so it plays rather than getting skipped. Either way it's kept under the name of what it is. The log says which songs, with Plex's own reason for a failed conversion when it gives one. A 500 doesn't count as the server being gone, since Plex answered; only a server that doesn't answer at all goes offline.
- **When a server is away.** Songs on a server that isn't connected aren't marked as broken. Three of them in a row stop playback with one message, rather than skipping through the rest of the queue; they play again once the server's back.
- **When a song won't play,** the note says why the download failed (the server's answer, or the connection dropping) rather than the decoder's "I/O error".
- **Ratings** go both ways (Plex counts out of ten, so a star is two).
- **Plays and Now Playing.** While a song plays, the app tells Plex where it is every ten seconds and whenever it pauses, resumes or stops, the way Plex's own players do. That puts PatinaPlayer on Plex's dashboard, and Plex counts the play once the song gets near its end, so "most played" and history in Plex stay right.
- **Playlists** come across, and changes to yours go back. One that won't load is skipped, the rest still come across, and the note says which and why.
- **Staying connected.** The app checks the server every 30 seconds. A missed check is asked again on a fresh connection before the server shows as offline, and a call that drops halfway is tried once more, so a phone moving between Wi-Fi and mobile data doesn't knock it offline. Plex's smart playlists come across too, read-only, and are read again every half hour since their songs change on their own.
- **Plex Pass features**, a switch per server, off by default: mixes from Plex's sonic analysis (songs that sound alike, rather than Last.fm's or genre tags' idea of alike), lyrics from Plex, and loudness from Plex's analysis, so leveling doesn't have to measure every song. They need Plex Pass on the server's owner's account; the row says when the server doesn't have it. With the switch off, or no Plex Pass, mixes, lyrics and leveling work the way they do for every other server.

### Play on a device

Your music, out of another device's speakers. This player keeps the queue and does the work, and the other one only plays what it's sent. It can be the TV app, the Docker version, or PatinaPlayer on any other computer or phone.

1. On the device with the speakers, turn on **Let others play here**: it's in Settings under Remote control, and behind the remote button. It shows a code. The TV app and the Docker version have it on already.
2. On the one with the music, press the remote button and pick **Play on a device**. The button is under the volume bar in Library and the Mini Player, and in the bottom bar in Classic. In the Record Wall it's Other devices, in the list of places. In the terminal app, press Ctrl+T.
3. Pick the device and type its code or PIN. If it isn't on the list, enter its address.

Now your music plays there. Pick This device in the same list to bring it back.

- A few seconds of sound are kept ready on the other device, so Wi-Fi can drop out for a moment without you hearing it. A pause, a skip and the volume are still heard almost at once. A change to the EQ takes those few seconds to get there.
- What the other device was playing itself pauses, and one device at a time can play on it. Playing something there, or **Stop ... playing here** behind its remote button, takes it back: your music pauses, and is on your own speakers again.
- The code is the one for remote control too. Letting others play here doesn't let them control it: that's a switch of its own. With both switches on, the one code opens both.
- The x beside a device in the list forgets it, along with its code (`x` in the terminal app). Undo brings it back for ten seconds. It's gone from Output On too, since both show the same list.
- The sound goes over encrypted, after your EQ, amp stack and leveling, as 16-bit 48 kHz stereo. For bit-perfect, play on the device itself or [control it](#remote-control).

**Play on a device or control a device?** Play on a device is for the music that's here. Control a device is for the music that's over there: you see its library, and it keeps playing when you close your app.

### Output On

The same music in several rooms at once, in sync. The device you're at can be one of them, so your PC keeps playing while the movie room and the bedroom join in.

1. Make sure every device runs PatinaPlayer 5.4 or newer and has Let others play here on, as in [Play on a device](#play-on-a-device). That goes for the TV app and the Docker version too.
2. Press the Output On button, beside the one for Play on. In Record Wall it's in Other devices, and in the terminal app it's Ctrl+G.
3. Check the devices you want. A new one asks for its code or PIN once. If one isn't on the list, press Add by address.
4. Turn the switch on.

Now they all play the same thing, and each row says how that device is doing. You can check and uncheck devices while the music plays, and the others don't stop for it.

- **In sync** means that a PatinaPlayer is within a few milliseconds of where it should be. Each one times its own sound card, and speeds up or slows down by no more than 0.05% to stay there, since no two sound cards run at quite the same speed.
- **A speaker can still be late by itself.** A TV, a soundbar or a Bluetooth speaker adds a delay that no app can see. Press Test clicks, stand between two rooms, and move the delay behind the three dots until you hear one click. It's remembered for each device.
- **The volume** beside each device is how loud it is next to the others. The player's own volume moves all of them.
- **Pause, skip and seek** work from every room, for every room.
- **Chromecasts, DLNA speakers and Snapcast** can join, but they say Approximate. They don't tell anybody exactly when their sound comes out, so they're fine in another room and will echo in the same one. Set their delay by ear with Test clicks.
- **Up to five devices** at once, this one included. Settings, under Output, takes it from 2 to 10. It costs little processor: with ten devices, the one sending used 8% of one 2.1 GHz core, and each of the others under 2%. It's the network that counts, at about 1.5 Mbit/s for each device, so use a cable or good Wi-Fi if you go high.
- **The x** takes a device off the list, here and in Play on. It asks for its code again if you add it back.
- One EQ, amp stack and leveling goes for all of them, and the sound is 16-bit 48 kHz stereo, so it isn't bit-perfect while Output On is on.

**Play on a device or Output On?** Play on a device moves the music to one other device, and this one goes quiet. Output On plays it on everything that's checked.

### Other devices

- **Play on** another device: the cast button on the player, or the last entry in the output picker (Ctrl+T in the terminal app, which then shows where it's playing in the status bar). Besides [other PatinaPlayers](#play-on-a-device), it lists Chromecasts, DLNA renderers (network speakers, AV receivers, TVs, Kodi) and Snapcast servers found on the network, and while another player is controlling this one, that player too. The sound still comes from this app's player, after the EQ, the amp stack and leveling, so the queue, gapless and crossfades all carry on. Chromecasts and DLNA renderers fetch it from the app as a live 48 kHz WAV stream; a snapserver gets it over TCP. Pick This device to come back.
- For Snapcast, nothing has to change on the snapserver. When you pick it, PatinaPlayer asks the snapserver over its control API (port 1705, or 1780) for a TCP source on port 4953 and adds one called "Patina" if there isn't one, then checks it can connect, and says what's wrong if it can't. Then turn rooms on from the Snapcast page (below), or set them to the Patina stream in Snapweb or the Snapcast app. A source added that way lasts until the snapserver restarts, and PatinaPlayer adds it again the next time. To keep it for good, put `source = tcp://0.0.0.0:4953?name=Patina&mode=server` in the `[stream]` section of the `snapserver.conf` the snapserver actually reads (in Docker, the one mounted into the container), and publish port 4953 if it runs in Docker. A snapserver that doesn't announce itself goes in by address, from the same list or the Snapcast page.
- **Listening to Snapcast**: the Snapcast page also lists the snapserver's streams (all but Patina's own). Listen here plays one on this device and puts it in Radio as a station, `snapcast://host:1704/<stream>`, to come back to. PatinaPlayer connects as one more snapclient and plays what the server sends: FLAC, Ogg, PCM or Opus. It doesn't keep in step with the rooms the way a real snapclient does, so it runs about a buffer's length (a second, by default) ahead of them, and Snapweb's volume for it does nothing; the app's own volume does. It shows in Snapweb as "<your machine> (PatinaPlayer)" and never in PatinaPlayer's own room list, so it can't end up playing itself. Playing to a snapserver and listening to it at once would loop the sound, so Listen here stops playing to that one first. Icecast is the other way round from Snapcast: an Icecast server is something you listen to, so it's under Sources.
- **Snapcast rooms**: the Snapcast page lists the snapclients the snapserver knows. Turn one on and PatinaPlayer plays in that room, with nothing else changing: a room that shares a Snapcast group with others is moved into a group of its own first, so the others keep what they were playing. Turning it off puts it back on the stream it had. If the snapserver has no stream but Patina's, PatinaPlayer adds a silent one called "Patina-idle" (a TCP source on port 4954 that nothing sends to) and parks the room there, so its own volume and mute stay as they were. Like the Patina stream, it lasts until the snapserver restarts. Each room has its own volume there too. Turning the first room on starts playing on that snapserver if PatinaPlayer isn't already. It all goes through the snapserver's control API (`Group.SetClients`, `Group.SetStream`, `Client.SetVolume`).

### Remote control

Run the whole app on another device from here: its library, playlists, radio, queue, EQ and settings. It takes on that player's Appearance settings, at this window's own size. A phone, a desktop window and a terminal can each control any of the others.

- To start, turn on Remote control in Settings, Remote control on the player to be controlled. On the other device, pick Control a device in the same place (Ctrl+R in the terminal app), choose the player or type its address, and enter the code the first one shows. Players are remembered with their code until you take them off the list with the x beside them. Both need the same version of remote control, and it says so if one has to be updated.
- Control player on startup picks a remembered player to control as soon as the app starts. If it doesn't answer within 12 seconds, or you tap or press a key, the app stays on this device.
- It comes up in the other device's theme and in your own layout and Mini Player, so a tablet on the wall stays a Record Wall while it runs the computer by the stereo.
- While it lasts, the player says which device it's on, and so do most pages. **Stop controlling**, in the list of places, brings back this device's own. In Classic it's **Exit remote control** at the bottom of the sidebar, and Ctrl+X in the terminal app.
- What this device was playing goes on meanwhile, unless Pause when controlling another player is on or you play the other one here. Each of the two has its own volume slider.
- **This device's own sound**, behind the remote button (the last row of Ctrl+T in the terminal app, outputs only), is where this device's own music goes while you control another: one of its outputs, or a device to play on. Everything else in the window is the other player's.
- To play the other one here, open Play on and pick This device. When you exit, the sound goes back there. Stream to the controlling device, on the player to be controlled, does this every time. If the network goes away for longer than about 15 seconds, the sound goes back too, and returns to this device when it's in touch again within two minutes.
- Up to five devices can control a player at once. They all show the same thing, and Play on lists each of them; the sound goes to one at a time, from the start to the first that connected.
- Whoever controls this player is listed in Settings, Remote control, each with a Disconnect button, and a note says so when someone starts to. Disconnect ends that one's remote control and leaves the others alone. It can come back with the code; New code shuts out whoever had the old one.
- Player name is what a player is called on other devices.

### Last.fm and ListenBrainz

- Link your Last.fm account from Settings. Now Playing, scrobbles by Last.fm's rules, and love (the heart) that's kept in the library and sent to Last.fm.
- ListenBrainz runs alongside it, or on its own. Paste your user token from listenbrainz.org/settings into Settings, ListenBrainz. It's checked, and kept in your keyring. Listens and Now Playing go out by the same rules as Last.fm scrobbles. A self-hosted ListenBrainz, or anything else with the same API (Maloja, Koito), works by setting its address.
- Scrobbles and listens made offline wait in the library and go out later with their original times.
- For each server you choose who scrobbles, separately for Last.fm and ListenBrainz: the app, the server, or both. Navidrome and others pass plays on themselves, so picking the right one keeps plays from counting twice.

### iPod

Plug in a classic iPod, a mini, or an older nano and it shows up with your other views (in the sidebar, under Sources, in Classic) once your desktop mounts it. The iPod view lists the playlists and albums on it, with how much space is left.

- Send to iPod (right-click, or Ctrl+P in the terminal app) takes the selection, the picked rows, or the whole view. A playlist, smart playlist or mix arrives as a playlist of the same name on the iPod. Send Favorites puts everything you've starred on it.
- Songs the iPod can't play (FLAC, Opus, Vorbis, anything above 48 kHz or 16 bits) are converted on the way. Settings, iPod picks what to: Apple Lossless at 16 bits (the default, with lossy songs going to AAC), AAC 256 kbps, or MP3 320 kbps. MP3, AAC and ALAC it can play go across untouched. Covers go too.
- Songs already on it (same artist, album, title and track) aren't sent twice.
- Take a playlist or an album off it, and eject it when you're done, from the same view.

It needs libgpod installed, which is what Rhythmbox and gtkpod use (`libgpod4` on Debian and Ubuntu, `libgpod` on Fedora, Arch and openSUSE), and the `ffmpeg` command for converting. Without libgpod the iPod view says so and nothing else changes. The Flatpak can't reach libgpod, so use the AppImage for an iPod.

### Smart playlists

A smart playlist is a saved search that keeps itself up to date. Make one from Playlists with New smart playlist (`S` in the terminal app).

In the window it opens as rows, like iTunes: Match all or any of the rules, then a row per rule with a field, a condition and a value, and − and + to take a row out or add one under it. … adds a group under a row: a "Match any of" (or all) line with rules of its own, set in under it, so one playlist can say "4 stars and up, and any of these three genres". That's brackets in the text, and goes one level deep. Rating rows take stars, ranges take two numbers, Last played and the dates take "in the last 6 months" or a date. Under the rows, Limit to N songs, minutes, hours, MB or GB, and the order they're picked or sorted by (random, highest rating, most recently played, and so on). The count of matching songs updates as you change anything. Edit as text switches to the rules as text, for what rows can't say (a group inside a group, "not" in front of brackets, the leave-out box), and Edit as rules goes back when they fit. Drop-down lists that run longer than the screen scroll, and stay clear of a phone's system bars. The terminal app uses the text.

Every library starts with three by rating: One Star, Mid Tier (2 and 3 stars) and Best Rated (4 and 5 stars). Change or delete them like any other.

To take one to another device, right-click it (long press on a phone) for Export rules, or `}` in the terminal app. That writes its name and rules to a small `.smart.toml` file, which Import in Playlists (`<` in the terminal app) reads on the other device. The songs come from that device's library, so the same rules can match different songs there. A name that's taken gets a number after it, and rules the other device can't read are left out with a note saying which and why. The file is plain text, one `[[smart]]` table each with `name`, `rules` and `exclude`, so it's easy to edit by hand.

As text:

```
rating >= 4 and genre is "blues rock" and played > 180d sort by random limit 100
```

A second box takes songs back out: anything its rules are true for is left out, whatever the first box says. It's often easier than fitting a `not` into the first box. For 60s pop without The Beatles:

```
Songs where:            year = 1960-1969 and genre = pop
Leave out songs where:  artist = "the beatles" or artist = beatles
```

The check under the boxes says how many songs match and how many the second box left out, so a leave-out rule that misses (a misspelled artist) shows as `0 left out`. In the terminal app the second box comes after the first, when you press Enter. Sort and limit go in the first box.

- Fields: `title`, `artist`, `albumartist`, `album`, `genre`, `composer`, `grouping`, `category`, `comment`, `year`, `bpm`, `rating`, `albumrating`, `plays`, `played`, `added`, `modified`, `length`, `track`, `disc`, `format`, `rate`, `bits`, `bitrate` (kbps), `channels`, `size` (MB), `lossless`, `folder`, `source`.
- BPM, composer, grouping, category (the iTunes and podcast one) and comment come from the files' tags. After updating from a version without them, the first scan reads every file's tags again to fill them in, which on a big library takes about as long as the first scan did. Server songs don't have them.
- Text: `is` (or `=`), `isnt` (or `!=`), `contains`, `starts`, `ends`, and `~` for contains. Case doesn't matter. Quote anything with a space in it.
- Numbers: `=`, `!=`, `<`, `<=`, `>`, `>=`, and ranges like `year = 1960-1969` (or just `year 1960-1969`).
- Times are ages: `played > 180d` is not played in six months (or never), `added < 2w` is added in the last two weeks. `h`, `d`, `w`, `mo` and `y` all work, and so do dates like `added > 2024-06`.
- Lengths as `4:30` or `5m`, sample rates as `44.1k`.
- `and`, `or`, `not` and parentheses. Two rules side by side mean `and`.
- A song without a tag is never caught by a rule about that tag, either way: `artist isnt "the beatles"`, `not (artist is "the beatles")` and the leave-out box all keep songs with no artist at all.
- Shortcuts: `played never`, `lossless`, `lossy`, `unrated`.
- At the end, `sort by <field> [asc|desc]` (or `sort by random`) and `limit N`, where N is songs unless it says otherwise: `limit 90 minutes`, `limit 2 hours`, `limit 700 mb`, `limit 4 gb`. A time or size limit takes songs in the playlist's order until the next one wouldn't fit.

The rules look a bit like SQL, but what you type never becomes part of a database statement. The app reads the rules into its own list of conditions first, then builds the query from fixed pieces: field names, operators and sort orders come from lists in the code, and every value you type goes to SQLite as a bound parameter, so it's only ever compared against, never run. `%` and `_` in a value match those characters literally. Anything outside the language is turned away with a message, before the database sees it. Rules are capped at 4000 characters, 200 conditions and 32 levels of nesting, far past anything you'd type, so a pasted wall of text gets a message instead of hanging the app.

## Keys

These are the terminal app's keys. The desktop app uses the same ones, except there's no Tab focus switching, `Delete` removes from the queue or the open playlist, `Ctrl+F` also searches, `Alt+Left` and `Alt+Right` go back and forward, Ctrl-click and Shift-click (or Shift+Up and Shift+Down) pick rows, Space always pauses, and the per-view letter commands live in the right-click menu and the buttons at the top of each view. `?` lists them in either app.

HEADS UP IF YOU'VE USED THE TERMINAL APP BEFORE: Space in a list now picks the row instead of pausing. `c` pauses from anywhere, and so does Ctrl+Space or Space in the sidebar.

| Key | Action |
|---|---|
| c, Ctrl+Space | Play / pause (Space too, outside a list) |
| Space | In a list: pick the row and move down |
| U | Pick every row in the view |
| Esc | Drop the picks, or back up a level when nothing's picked |
| Enter | With rows picked, play just those |
| n / b | Next / back (back restarts the song if you're more than 3 seconds in) |
| Left / Right | Seek 5 s, Shift for 30 s |
| + / -, m | Volume, mute |
| s, r | Shuffle, cycle repeat |
| 1 to 9, 0 | Folders, Artists, Albums, Songs, Genres, Playlists, Radio, Podcasts, Queue, Downloads |
| Tab | Switch between the sidebar and the list |
| / | Search |
| Enter | Open, or play the list from the selected song |
| Backspace | Back up a level |
| v / V | Play the whole view in order / shuffled |
| e | Add the whole view to the queue |
| P | Add the whole view to a playlist |
| a / A | Add to the queue / play next |
| i / I | Go to the selected song's album / artist (in the Queue too) |
| p | Add to a playlist (the picked rows, if any) |
| T | Edit the tags of the selected song or album |
| H | Recently played |
| Ctrl+N | Now Playing |
| Ctrl+M | The Mini Player, and back (desktop app) |
| Ctrl+P | Send the selection, the picked rows or the whole view to the iPod |
| < / > | Import a playlist file or a smart playlist file / export the selection or view as M3U8 |
| } | Export the selected or open smart playlist's rules, to import elsewhere |
| Ctrl+T | Play on a device: another PatinaPlayer, a TV, a Chromecast, a DLNA renderer, a Snapcast server, or the player controlling this one |
| Ctrl+G | Output On: play on several devices at once. Space checks one, `o` turns it on or off, `-` and `+` are its volume, `h` and `l` its delay, `c` the test clicks and `x` forgets it |
| Ctrl+R / Ctrl+X | Control a device: another player, whose app takes over this screen / exit remote control |
| Ctrl+Z | Undo: put back what was just deleted or taken out (for 10 seconds) |
| : | Command palette: find any command by name and run it |
| o / O | Sort Albums or Songs / reverse Songs |
| B | Browse the next source: All sources, Local, each server |
| t | Artists: album or track artist. Genres: albums or songs |
| f / F | Keep the selection / the whole view offline, or stop |
| X | Mix from the selection: an artist, album, song, or the marked genres |
| M | Genres: mark a genre for a mix. Queue: save the mix playing |
| q | Queue panel |
| l | Love the song playing |
| `*` | Star the selected folder, album or artist |
| y / Y | Rate the selected song or album / the song playing |
| [ / ], z | Podcast speed down / up, silence trimming |
| Z | Sleep timer: a length (45, 1h30), a time (23:30) or end; empty turns it off |
| . | Jump to the playing song in Queue |
| Ctrl+E, Ctrl+A | The EQ, the amp stack |
| Ctrl+O | Pick the output device |
| Ctrl+L | Lyrics for the song playing |
| F5 | Check folders for changes and refresh podcast feeds |
| Ctrl+Q | Quit |

In Radio: `N` new station, `E` edit, `T` test, `D` delete, `J`/`K` move. In Podcasts: `N` subscribe, `D` unsubscribe; in a show, `w` downloads, `x` deletes the download, `P` marks played. In the Queue: `d` remove (the picked songs, if any), `J`/`K` move, `S` save to a playlist (the picked songs, if any), `L` load the queue saved on your server, `C` clear. `D` and `C` don't ask; Ctrl+Z puts it back. In Playlists: `N` new, `S` new smart playlist, `R` rename, `D` delete, `E` edit a smart playlist's rules. In Recently played: the Clear the history row at the top empties it. In the iPod view: `d` take a playlist or album off, `E` eject. In Downloads: `w` pauses or resumes, `x` cancels or unpins, `W` pauses everything, `C` clears the cache. In Settings and the EQ: Enter flips, cycles or edits, `h`/`l` step a value down or up. `/` in Settings finds a setting. On the Sources pages the same, plus `E` renames or edits a server and `d` removes it; Sign in shows the Plex code in the message line, and adds your own server once it's entered (sign in again for another on the same account).

TUI cover art picks a protocol by asking the terminal. To force one: `patinaplayer-tui --art kitty` (or `sixel`, `iterm2`, `blocks`, `off`). Konsole supports kitty images. Inside tmux, auto usually falls back to blocks.

## Config

Everything is in `~/.config/patinaplayer/config.toml`, and every option can be changed from Settings in either app. Settings is folded into groups (Library, Appearance, Playback and the rest), all closed when it opens; tap or press Enter on one to open it, and Open all or Fold all at the top does the lot. An open group's settings sit indented under its name, on a panel in the idle-selection color, so you can tell where one group ends and the next begins. Settings writes straight back to the file and keeps your comments. A typo in a key name is an error, not a silent default, so you find out right away.

```toml
[library]
folders = ["~/Music", "/mnt/storage/music"]
watch = true             # pick up changes while running
leave_out = []           # folders to keep out, like ["Podcasts", "*demo*", "~/Music/Samples"]
scope = "all"            # what browsing shows: "all", "local" or "server:Name"
source_order = "local, plex"  # with all shown, who an album shared by sources comes from

[output]
backend = "auto"         # auto, pipewire, alsa or null
device = ""              # ALSA device or PipeWire node; empty is the default
buffer_ms = 200          # 50 to 1000
bit_perfect = "off"      # off, on or auto
bit_perfect_device = ""  # like "hw:CARD=DAC,DEV=0"; empty is the first card
rate = "match"           # or a rate in Hz, like 48000, to resample everything to
resampler = "balanced"   # fast, balanced or best
format = "auto"          # ALSA only: auto, f32, s32, s24 or s16
dither = true            # TPDF dither on 16 and 24-bit ALSA output
crossfade_ms = 0         # 0 to 12000

[appearance]
layout = "library"       # library, record-wall or classic
mini_player = "normal"   # normal or minimal: how the Mini Player looks
theme = "runout"         # runout, system, light, dark, oled, kawaii-light or kawaii-dark
sidebar_landscape = "auto"   # auto, expanded or folded
sidebar_portrait = "auto"
backdrop = "off"         # Classic: off, now-playing or everywhere: the playing cover, blurred
backdrop_strength = 60   # 10 to 100 percent
cover_accent = false     # Classic: color the transport from the playing cover
minimal = false          # leave the technical readouts off the bar and Now Playing
minimal_driving = true   # Android: Minimal UX on its own in car mode
visualizer = "off"       # off, bars, mirror, scope or ring; clicking the cover steps through
# sidebar_folded = ["Sources", "Play on"]   # sidebar groups kept folded; set by clicking them

[playback]
volume = 80              # starting volume, 0 to 100 (not on Android)
fade_ms = 100            # fades on pause, seek and skip; 0 turns them off

[leveling]
mode = "smart"           # off, track, album or smart
target_lufs = -18        # -23 to -10; higher is louder
fallback_db = -6         # -12 to 0, for songs not measured yet
clip_guard = true        # keep the gain under the song's peak
live_music = false       # the live normalizer for unmeasured music
live_radio = true        # the live normalizer for radio and podcasts

[limiter]
on = true
ceiling_db = -1.0        # -6 to 0 dBTP

[channel]
on = false               # mono, width, crossfeed and balance
mono = false
width = 100              # percent: 0 is mono, 200 the widest
crossfeed = "off"        # off, light, medium or strong
balance = 0              # -100 (left only) to 100 (right only)

[lyrics]
online = false           # ask LRCLIB when nothing local or on the server has them
center = true            # synced lyrics keep the playing line in the middle

[desktop]
tray = true
close_to_tray = true     # closing the window hides it there and keeps playing
menu_entry = false       # an entry in the app menu for the AppImage you last started
display = "auto"         # auto (Wayland when there is one) or x11; read at start

[cast]
snapcast = ""            # a snapserver that doesn't announce itself: "host" or "host:port"
# [[cast.player]]        # the devices this one has played on, for Play on and Output On; the app keeps this list
# name = "Living room TV"
# addr = "192.168.1.6:7373"
# code = "12345678"
# kind = "patina"        # patina, chromecast, dlna or snapcast
# checked = true         # one of Output On's devices
# volume = 100           # next to the others, 0 to 100
# delay_ms = 0           # above 0 it plays later than the others, below 0 sooner

[output_on]
max_devices = 5          # how many play at once at most, this one included: 2 to 10
here = true              # this device is one of them
here_volume = 100
here_delay_ms = 0

[remote]
enabled = false          # let other players on the network control this one
play_here = false        # let them play their music on this one
name = ""                # what it's called on other devices; empty for the device's own name
port = 7373
code = ""                # made up when you first turn it on
stream_to_controller = false    # play on the device that controls this one
pause_when_controlling = false  # pause its own music while it controls another
control_on_start = ""    # control this one when the app starts: the address of a player below
# [[remote.player]]      # the players this one has controlled; the app keeps this list
# name = "Living room"
# addr = "192.168.1.5:7373"
# code = "12345678"

[network]
ca_file = ""             # a PEM file of your own CA, trusted on top of the system's
trust_phone_certs = false  # Android: also trust certificates installed on the phone

[podcasts]
feeds = ["https://example.com/feed.xml"]
speed = 1.0              # 0.5 to 3, podcasts only
trim_silence = false

[cache]
size_mb = 10240          # cached and prefetched songs; 0 turns the cache off
prefetch = "size"        # size or tracks
prefetch_mb = 1024       # how far ahead, by size; can't be more than size_mb
prefetch_tracks = 20     # how far ahead, by songs
pause_on_metered = true  # hold background downloads on a metered connection
format = "raw"           # raw (the original), opus or mp3
bitrate = 192            # kbps, for opus and mp3

[mixes]
genre_match = "album"    # album (the album's tags) or track (each song's own)

[lastfm]
api_key = ""             # your own key; empty uses the built-in one, if the build has it
api_secret = ""
user = ""                # the account linked; Settings fills it in
scrobble = true
scrobble_radio = false   # from stream titles, once one's been on a minute
love_stars = false       # love also stars the song on its server

[lastfm.servers]         # who scrobbles each server's songs: app, server or both
Home = "server"

[listenbrainz]
scrobble = true          # the token itself is in your keyring, set from Settings
user = ""                # the account the token belongs to; Settings fills it in
url = ""                 # another server with the same API; empty is api.listenbrainz.org

[listenbrainz.servers]   # app, server or both, like [lastfm.servers]
Home = "app"

[ipod]
target = "alac"          # what songs it can't play become: alac, aac or mp3

[[radio.station]]
name = "Some Station"
url = "https://example.com/listen.pls"

[[server]]
name = "Home"            # shown with your other sources
url = "https://music.example.com"
user = "me"
kind = "subsonic"        # subsonic, ampache, plex, dlna or icecast; adding one sets it
stream = "raw"           # raw (the original file), opus or mp3
bitrate = 192            # kbps, for opus and mp3
# plex_pass = false      # a Plex server's Plex Pass features; udn is its machine id
```

The app writes the `[eq]` and `[amp]` tables itself, along with which device gets which preset. The EQ and Amp views are the easier way in. Command line flags (`--backend`, `--device`, `--buffer-ms`, `--volume`, `--fade-ms`) override the file for one run.

Where everything else goes:

| What | Where |
|---|---|
| Settings | `~/.config/patinaplayer/config.toml` |
| EQ and amp stack presets | `~/.config/patinaplayer/presets/eq/` and `presets/amp/` |
| Library index, playlists, smart playlists, play counts, listening history, ratings, podcast positions, loudness, waiting scrobbles and listens | `~/.local/share/patinaplayer/library.db` (Settings, Library, Back up the library saves a copy; on the desktop it goes to Downloads, under a dated name) |
| Songs kept offline, downloaded episodes | `~/.local/share/patinaplayer/offline/` |
| Cached and prefetched songs | `~/.cache/patinaplayer/tracks/` |
| Cover art at the sizes the app draws | `~/.cache/patinaplayer/art/` |
| Artist pictures, and which artists have none | `~/.cache/patinaplayer/artists/` |
| Server passwords, the Last.fm session, the ListenBrainz token | your keyring, or `~/.config/patinaplayer/secrets.toml` (only you can read it) when there's no keyring |

To restore a backup on the desktop, quit the app and copy it over `library.db`. On Android the app's folder is private to it, so a backup can't be put back from outside the app; there's no restore button yet.

The index and the offline songs live in `~/.local/share` on purpose, since cleaners like BleachBit wipe `~/.cache`, and nobody should lose their playlists or a pinned library to that. The two caches are safe to wipe. They refill as you play.

On Android all of it lives in the app's private storage.

## Limitations

- Bit-perfect needs the DAC to take the file's own format; nothing is converted to make it fit. Going between songs of different formats reopens the card, so there's a short gap. Same-format songs stay gapless.
- With the sample rate on Match, the output reopens between albums at different rates, a short gap on purpose. Set a fixed rate if you'd rather never have it.
- The amp stack costs CPU: about 4% of one core for a typical preset at 4x oversampling, roughly double at 8x.
- The source picker hides albums by artist and album name. Two copies named differently (a deluxe edition on one server, the plain one locally) both show.
- A song streaming as a conversion (Opus or MP3) has no known size until it's done, so a seek past what's downloaded waits for the download to get there. The original file seeks straight away.
- One download runs at a time, so the most urgent one gets the whole line. A big pinned library on a slow line takes a while.
- DLNA sources are songs only: DLNA has no playlists, queues, ratings or stars to reach, and no way to tell the server about plays. Finding DLNA servers needs multicast, so one on another subnet or behind a VPN has to go in the config by its description address.
- Navidrome makes its folder tree up from tags (Artist/Album/01 - Title.flac) unless its `Subsonic.DefaultReportRealPath` option is on. Navidrome has no podcasts, and Ampache has no saved play queue and no lyrics call.
- Mixes match Last.fm's answers to your library by artist and title as tagged, apart from case. "The Beatles" and "Beatles" don't match.
- A tag edit on the server that leaves an album's song count, length and dates alone isn't seen by the regular sync. Sync now, on its Sources page, reads every album and catches it.
- Listening to a Snapcast stream plays it as it arrives, not at the time stamped on it, so it runs about a second ahead of the rooms, and that client's volume in Snapweb does nothing. Patina's listener is tested against a stand-in snapserver, not yet a real one.
- The Info page, finding cover art and artist pictures are the window's (desktop and Android). The terminal app has none of them.
- Plex is built from Plex's published API and tested against a stand-in that follows it, not yet against a real Plex Media Server. Some developers report that a server token plex.tv hands out for a Plex JWT gets refused by their server; the app then tries the account's token, and if that's refused too, Add by hand with a classic token works. Plex has no favorites, so stars don't sync with it, and no saved play queue. Plex's podcasts and its Live TV aren't music libraries and don't come across.
- A Plex conversion comes as HLS segments (the only way Plex's docs offer it), joined into one file as it downloads, so like any conversion it seeks only as far as what's downloaded.
- Icecast needs 2.4 or newer for its JSON status page. A stream that needs a password to listen won't play.
- On Linux, metered connections are only detected through NetworkManager.
- inotify needs one watch per folder, so a very large library can run past `fs.inotify.max_user_watches`. The app says so if it does, and raising the limit with `sysctl` fixes it.
- On Android, a library backup can be saved but not restored from the app yet.
- On Android, folders are added by path, so a folder from a cloud app's storage provider can't go in. Add that music through a server instead. Bit-perfect depends on the phone's maker offering it.
- Covers are found by the album's tags, so an album tagged wrong turns up wrong covers or none. Fix the tags, or use an image file. Android Auto has been tried in one car so far, and its queue screen not yet in a car. The heart and shuffle icons come from Android Auto itself on newer versions; an older version draws the app's own.
- The home screen widget's buttons control the player while the app is running. After the phone restarts, or Android stops the app, they open it instead, since there's no player to tell until it starts. With the System theme, the widget picks up a new wallpaper or a switch between light and dark mode the next time the app runs, since only the app can work out the colors.
- A file that moved to another disk is known by its size, length and tags. If another program changed its tags before the next scan, it counts as a new song.
- The iPod sync covers what libgpod covers: iPod classic, the older nanos (up to the 5th generation), minis, and shuffles up to the 2nd generation. The 6th and 7th generation nanos and the iPod touch don't work. It's desktop only. Play counts and ratings made on the iPod don't come back.
- In the terminal app, smart playlists are typed rules, not a form of drop-downs. The dialog checks them as you type and the examples are one click away, but it's still a small language to learn. The window's rows go one group deep; anything deeper is text there too.
- Playing on a Chromecast or a DLNA renderer runs a few seconds behind: they buffer before they play, so pause, skip and the volume take that long to be heard, and the position shown runs ahead of what you hear. Snapcast is as late as its own buffer, a second by default. Another PatinaPlayer, one controlling this one included, hears a pause, a skip and the volume within half a second or so, but the EQ up to four seconds later. The app's player keeps time, so a song that ends here moves on there too. A Chromecast shows "PatinaPlayer" rather than the song. Some DLNA renderers don't play a live WAV stream at all.
- The TV app and the Docker version are new in 5.1.0. The TV app has run on a computer, not yet on a real TV box, and the Docker version hasn't been tried with a real sound card yet.
- Playing on another PatinaPlayer sends 16-bit 48 kHz stereo, whatever the file is, so it's never bit-perfect.
- Output On has been measured with two players on one computer through PipeWire, where they stayed within 0.1 ms of what was set. It hasn't been measured across a real house yet, or on ALSA and Android sound cards, Chromecasts, DLNA speakers and Snapcast.
- With Output On, a Chromecast or a DLNA speaker is muted for the second or two it takes to line up. If the app is killed right then, it can stay muted until you turn it back up.
- With remote control on, whoever has the code can do anything the app can, deleting playlists and removing folders included. Give it only to people you'd let do that, and make a new one in Settings if it gets out. Everything between the two players is encrypted, and saved server passwords are never sent. A controller gets the pictures of your music, and no other files unless it adds a folder. The code sits in `config.toml` as written, which only you can read. Finding players and devices needs multicast (mDNS, SSDP), like finding DLNA servers.
- The Windows version is experimental. Its sound, library and passwords are tested on GitHub's Windows machines and through a virtual sound card, and nobody has used it on a real PC yet. Bit-perfect, Output On, the media panel and a real DAC being unplugged are the parts I'd trust least. Nobody has heard bit-perfect there at all.
- Crossfeed is a simple bs2b-style crossfeed, not a measured head model. Width, balance and crossfeed only touch stereo; anything with more channels passes through untouched.

## When it crashes

A crash writes what happened, with a backtrace, to `crash.txt` in the app's data folder (`~/.local/share/patinaplayer`, `%LOCALAPPDATA%\patinaplayer` on Windows, or the app's own storage on Android). The next start says so, and moves it to `last-crash.txt`, which is the file to attach to a bug report. The log has it too. Since a crash on one of the app's threads no longer takes the window down with it, the app may carry on: restarting it is still the safe thing to do.

## More

- [CHANGELOG.md](CHANGELOG.md): what changed in each update, and why.
- [Releases_Readme.md](Releases_Readme.md): building it yourself, how the code is laid out, and making a release.
- [maintenance.md](maintenance.md): what to check every couple of months.

## License

GPL-3.0-or-later. See `LICENSE`.

The bundled fonts (Inter, Noto Serif, JetBrains Mono, M PLUS Rounded 1c, Zen Maru Gothic) are under the SIL Open Font License, in `crates/patina-gui/ui/fonts/`.
