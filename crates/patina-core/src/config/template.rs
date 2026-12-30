//! The commented config.toml written on first start.

use super::*;

/// The file written on first run. Your music folder goes in if the
/// system knows where it is.
pub fn default_text() -> String {
    let folder = dirs::audio_dir()
        .filter(|d| d.is_dir())
        .map(|d| format!("\"{}\"", contract_tilde(&d)))
        .unwrap_or_default();
    format!(
        r#"# PatinaPlayer settings. Edit freely; comments are kept when the app
# changes something here itself.

[library]
# Local folders to index. Each one shows up as its own source.
folders = [{folder}]
# Folders inside those to leave out: by name ("Podcasts"), with * for any
# letters ("*demo*"), one inside another ("Classical/Rehearsals"), or one
# folder by its whole path ("~/Music/Old").
leave_out = []
# Pick up added, changed and removed files while the player runs.
watch = true
# What browsing shows: "all", "local", or one server as "server:Name".
scope = "all"
# With all sources shown, an album more than one has comes from the first
# of these: "local", a kind of server (plex, subsonic, ampache, dlna) or a
# server's name. Sources not listed follow.
source_order = "local, plex"

[output]
# auto tries PipeWire, then ALSA. Also: pipewire, alsa, null.
backend = "auto"
# ALSA device ("default", "hw:1,0") or PipeWire node name. Empty is the
# system default.
device = ""
# Output buffer in milliseconds, 50 to 1000.
buffer_ms = 200
# Bit-perfect playback of local files: off, on, or auto (whenever no EQ or
# leveling is changing the sound). It takes the sound card for itself while
# it plays, so other apps can't use it until you pause or turn this off.
bit_perfect = "off"
# Card for bit-perfect playback, like "hw:CARD=DAC,DEV=0". Empty is the
# first sound card. Settings lists the ones you have.
bit_perfect_device = ""
# Output sample rate: "match" plays each song at its own rate, or a number
# (48000) resamples everything to that rate.
rate = "match"
# Resampler quality: fast, balanced or best.
resampler = "balanced"
# Sample format for ALSA: auto, f32, s32, s24 or s16. PipeWire takes float
# and picks the device format itself.
format = "auto"
# TPDF dither on 16 and 24-bit output.
dither = true
# Crossfade between songs in milliseconds, 0 (off) to 12000. Never between
# songs that follow on from each other on the same album.
crossfade_ms = 0

[channel]
# Channel tools, after the EQ. Off until on = true.
on = false
# Sum to mono.
mono = false
# Stereo width in percent: 0 is mono, 100 untouched, 200 the widest.
width = 100
# Headphone crossfeed: off, light, medium or strong.
crossfeed = "off"
# Balance: -100 (left only) to 100 (right only).
balance = 0

[ipod]
# What songs an iPod can't play (FLAC, Opus, Vorbis, hi-res) are converted
# to on the way: alac (Apple Lossless at 16 bits; lossy ones go to AAC),
# aac (AAC 256 kbps) or mp3 (MP3 320 kbps). Needs the ffmpeg command.
target = "alac"

[cast]
# A Snapcast server to play on, "host" or "host:port". Its TCP source has
# to be on, in server mode, at the port given (4953 unless you changed it):
#   source = tcp://0.0.0.0:4953?name=Patina&mode=server
# Chromecasts, DLNA renderers and snapservers that announce themselves are
# found on their own; this is for one that doesn't.
snapcast = ""
# The devices this one has played on, the last one first, to pick again
# without their code. Play on and Output On share it. The app keeps this
# list: the x beside a device takes it out.
# [[cast.player]]
# name = "Living room TV"
# addr = "192.168.1.6:7373"
# code = "12345678"
# kind = "patina"      # patina, chromecast, dlna or snapcast
# checked = true       # one of the rooms of Output On
# volume = 100         # how loud it is there, next to the others
# delay_ms = 0         # above 0 it plays later than them, below 0 sooner

[output_on]
# Playing on several devices at once, in sync. The most at once, 2 to 10,
# this one included.
max_devices = 5
# This device plays too, that loud next to the others, and that much later
# (or sooner, below 0).
here = true
here_volume = 100
here_delay_ms = 0

[remote]
# Let PatinaPlayer on a phone or another computer on this network control
# this one, all of it. Off until you turn it on.
enabled = false
# Let PatinaPlayer on other devices play their own music on this one, with
# the same code. It's under "Play on" there.
play_here = false
# What this player is called on the other device, whichever controls the
# other. Empty for the device's own name, or its hostname.
name = ""
port = 7373
# The code the other player asks for, and what encrypts all they say to
# each other. Made up when you first turn this on.
code = ""
# When another player starts controlling this one, play on that one instead
# of here. "Play on" in the app changes it at any time.
stream_to_controller = false
# Pause this one's own music while it controls another player.
pause_when_controlling = false
# Control a device (another player) as soon as the app starts: the address of one of
# those below. Empty for none.
control_on_start = ""
# The players this one has controlled, the last one first, to pick again
# without their code. The app keeps this list.
# [[remote.player]]
# name = "Living room"
# addr = "192.168.1.5:7373"
# code = "12345678"

[network]
# A PEM file with your own certificate authority, for servers whose HTTPS
# certificate it signed (a homelab CA, step-ca). Trusted on top of the
# system's. Read at start.
ca_file = ""
# Android: also trust certificates installed in Android's settings.
trust_phone_certs = false

[desktop]
# The desktop app's icon in the system tray.
tray = true
# Closing the window hides it to the tray and keeps playing. Quit from the
# tray menu, or with Ctrl+Q.
close_to_tray = true
# Keep an entry for the AppImage in the app menu, with its icon. It follows
# the AppImage you last started.
menu_entry = false
# How the window reaches the screen: auto (Wayland when the desktop has it,
# X11 otherwise) or x11 (through XWayland on a Wayland desktop). Read when
# the app starts.
display = "auto"

[lyrics]
# Ask LRCLIB (lrclib.net) for lyrics the song, its folder and its server
# don't have. Nothing is looked up until you press Lyrics.
online = false
# Synced lyrics keep the playing line in the middle and dim the others.
# false shows them from a couple of lines before the playing one instead.
center = true

[appearance]
# How the window is laid out: library (the player on the left, your music
# beside it), record-wall (covers edge to edge, made for a tablet on a
# stand or a wall) or classic (the sidebar and the bottom bar, as before
# version 5). Settings switches between them too.
layout = "library"
# How the Mini Player looks: normal, or minimal (one flat color from the
# cover and a few big buttons). It's Now Playing in a small window and on a
# phone too. Window only, not the TUI.
mini_player = "normal"
# How the app looks: runout (dark verdigris and copper), light or dark
# (plain grey with a blue accent), oled (true black, for OLED screens),
# kawaii-light (pastel pink and cream) or kawaii-dark (pastel on lavender).
# The TUI follows it too. On Android, system follows the phone's own
# colors (Material You, Android 12 and later) and its light or dark mode.
theme = "runout"
# The Classic layout's sidebar, with the window wider than it's tall and taller than
# it's wide: auto (names when there's room, icons when not, a drawer on a
# phone), expanded (names), or folded (icons; a phone keeps them on screen).
# The button at the bottom of the sidebar sets the one in use.
sidebar_landscape = "auto"
sidebar_portrait = "auto"
# The playing song's cover, blurred, washed over the theme: off,
# now-playing (behind Now Playing) or everywhere (behind the views too).
# Its strength is 10 to 100 percent. The Library layout always shows it, and
# the Record Wall always has it behind Now Playing. Window only, not the TUI.
backdrop = "off"
backdrop_strength = 60
# Color the play button, seek bar and Now Playing's buttons with the
# playing cover's own color. Window only.
cover_accent = false
# Minimal: no limiter, EQ, amp, gain or format badges on the bottom bar
# (the output device becomes a button beside cast), and no format, output
# or sound chain on Now Playing. Window only.
minimal = false
# What Now Playing draws over the cover: off, bars, mirror, scope or ring.
# Clicking the cover steps through them. Window only.
visualizer = "off"
# Android: Minimal UX on its own while the phone is in car mode (Android
# Auto, or a driving mode that turns car mode on).
minimal_driving = true
# The sidebar's groups folded to their heading, in the window: clicking a
# heading folds or opens it, and that's kept here. Left out, Sources and
# Play on start folded once the library has somewhere to play from.
# sidebar_folded = ["Sources", "Play on"]

[playback]
# Starting volume, 0 to 100.
volume = 80
# Fade on pause, resume, seek and stop, in milliseconds. 0 turns it off.
fade_ms = 100

[leveling]
# Evens out loudness between songs. off, track (every song on its own),
# album (an album keeps its own dynamics), or smart: album while an album
# plays in order, track on shuffle, in a mix or in a mixed playlist.
mode = "smart"
# Loudness to aim for, -23 to -10 LUFS. -18 is the ReplayGain reference;
# higher is louder (and leaves less room before peaks need taming).
target_lufs = -18
# Gain for a song not measured yet, -12 to 0 dB. It's measured as it
# downloads or as it comes up in the queue, and right from then on.
fallback_db = -6
# Keep the gain low enough that the song's loudest peak can't clip.
clip_guard = true
# The live normalizer: follows the sound as it plays. Worse than a
# measured gain, so for music it's only for songs not measured yet, and
# off by default. For radio and podcasts it's all there is.
live_music = false
live_radio = true

[limiter]
# The true-peak limiter, last in the chain, so EQ boosts and leveling never
# clip. Below the ceiling it doesn't touch the sound at all.
on = true
# How high peaks may go, -6 to 0 dBTP. -1 leaves room for lossy encoders
# and cheap DACs that clip a little early.
ceiling_db = -1.0

[podcasts]
# Feed URLs. The Podcasts view adds to this list for you.
feeds = []
# Speed with pitch kept, 0.5 to 3. Applies to podcasts only.
speed = 1.0
# Cut long silences down. Applies to podcasts only.
trim_silence = false

[cache]
# Room for songs from your servers: recently played ones, so a replay
# doesn't hit the server, and prefetched ones. In MB; 0 turns it off, and
# songs then stream without being kept. Songs you pin for offline live
# apart from this and don't count.
size_mb = 10240
# Download ahead in the queue, by "size" (prefetch_mb) or by "tracks"
# (prefetch_tracks). 0 turns prefetch off. It counts against size_mb.
prefetch = "size"
prefetch_mb = 1024
prefetch_tracks = 20
# Hold prefetch and offline downloads on a metered connection (a phone
# hotspot, as NetworkManager sees it).
pause_on_metered = true
# Keep songs as the original file (raw), or as opus or mp3 the server
# converts to, at bitrate kbps, to save space. Converted songs can't play
# bit-perfect.
format = "raw"
bitrate = 192

[mixes]
# Genre mixes take songs from albums tagged with every genre you pick
# ("album"), or only songs tagged with them themselves ("track").
genre_match = "album"

[lastfm]
# Scrobbling, Now Playing and love. Link your account in Settings, Last.fm:
# it opens Last.fm's approval page, and the session key goes in your
# keyring, never here.
# Your own API key and its secret (free from last.fm/api/account/create).
# Builds from the project come with one; yours wins when set. Artist and
# track mixes use the key too, to ask who's similar.
api_key = ""
api_secret = ""
# The account linked. Settings fills this in.
user = ""
scrobble = true
# Scrobble radio from the station's song titles ("Artist - Title"). Off by
# default, since station metadata is often junk.
scrobble_radio = false
# Loving a server song also stars it on the server.
love_stars = false

# Per server, who tells Last.fm about its songs: app (the default), server
# (if the server scrobbles for you, like Navidrome with its Last.fm agent),
# or both, which counts every play twice if the server scrobbles too.
# [lastfm.servers]
# Home = "server"

[listenbrainz]
# Listens and Now Playing for ListenBrainz. Paste your user token (from
# listenbrainz.org/settings) in Settings, ListenBrainz: it's checked and
# kept in your keyring, never here.
scrobble = true
# The account the token belongs to. Settings fills this in.
user = ""
# Another server with the same API (a self-hosted ListenBrainz, Maloja,
# Koito). Empty is the public api.listenbrainz.org.
url = ""

# Per server, who tells ListenBrainz about its songs, the same way as
# [lastfm.servers]: app, server or both.
# [listenbrainz.servers]
# Home = "server"

# Music servers: Subsonic (Navidrome, Gonic and the like) or Ampache. Add
# them in Settings, which checks the login and keeps the password in your
# keyring, never in this file.
#
# [[server]]
# name = "Home"                      # shown in the sidebar
# url = "https://music.example.com"
# user = "me"
# kind = "subsonic"                  # subsonic or ampache; Settings finds out
# stream = "raw"                     # raw (the original file), opus or mp3
# bitrate = 192                      # kbps, for opus and mp3

# Your own radio stations, in the order they show in the Radio view.
# The Radio view can add and edit these too.
#
# [[radio.station]]
# name = "Some Station"
# url = "https://example.com/listen.pls"
"#
    )
}
