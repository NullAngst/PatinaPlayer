//! The media keys, and the panel Windows shows with the volume: what's
//! playing, its cover, and buttons.
//!
//! Windows ties these to a window. The app's own can be hidden in the tray,
//! so they get one that's never shown, on a thread that looks after it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use patina_core::browse::far::Heard;
use patina_core::lastfm::split_stream_title;
use patina_core::locks::LockExt;
use patina_core::queue::EntryId;
use patina_core::{Command, PlayState, Snapshot, TrackInfo};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW,
    WINDOW_EX_STYLE, WM_APP, WM_QUIT, WS_OVERLAPPED,
};
use windows::core::w;

/// Seconds one press of fast forward or rewind moves.
const STEP: f64 = 10.0;
/// Pixels of the cover Windows gets.
const COVER: u32 = 512;
/// The panel moves its own position along, and wants to hear this often.
const TELL_AGAIN: Duration = Duration::from_secs(5);
/// Further off than this, somebody has moved it.
const JUMP: Duration = Duration::from_millis(1500);

/// The app's icon, for a song without a cover: with nothing at all, the
/// panel keeps the last song's.
const ICON: &[u8] = include_bytes!("../../assets/patinaplayer.png");

/// What the panel is told.
enum Tell {
    Song(Song),
    State(MediaPlayback),
}

#[derive(Clone, Default, PartialEq)]
struct Song {
    title: String,
    artist: String,
    album: String,
    length: Option<Duration>,
    cover: Option<PathBuf>,
}

pub struct MediaKeys {
    /// Whose keys they are.
    heard: Arc<Mutex<Heard>>,
    tell: Sender<Tell>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    shown: Song,
    state: PlayState,
    /// The position the panel was last told, and when.
    told: (Duration, Instant),
    /// Which song the cover was looked for.
    cover_for: Option<(EntryId, u64)>,
    cover: Option<PathBuf>,
    covers: (Sender<Found>, Receiver<Found>),
}

/// A cover that was looked for, and for which song.
type Found = ((EntryId, u64), Option<PathBuf>);

impl MediaKeys {
    /// None if Windows won't have it, with the reason in the log.
    pub fn start(heard: Heard) -> Option<Self> {
        let heard = Arc::new(Mutex::new(heard));
        let keys = heard.clone();
        let (tell, told) = unbounded();
        let (ready, is_ready) = bounded(1);
        let thread = std::thread::Builder::new()
            .name("patina-media-keys".into())
            .spawn(move || {
                let (window, controls) = match open(keys) {
                    Ok(v) => v,
                    Err(e) => {
                        log::info!("no media keys: {e}");
                        return;
                    }
                };
                // SAFETY: it only asks for a number.
                let _ = ready.send(unsafe { GetCurrentThreadId() });
                look_after(controls, &told);
                // SAFETY: made on this thread, and not used after this.
                let _ = unsafe { DestroyWindow(window) };
            })
            .inspect_err(|e| log::info!("no media keys: {e}"))
            .ok()?;
        let thread_id = is_ready.recv().ok()?;
        Some(Self {
            heard,
            tell,
            thread_id,
            thread: Some(thread),
            shown: Song::default(),
            state: PlayState::Stopped,
            told: (Duration::ZERO, Instant::now()),
            cover_for: None,
            cover: None,
            covers: unbounded(),
        })
    }

    /// Show what the player that's `heard` is playing. The keys go to it
    /// from here on.
    pub fn update(&mut self, heard: &Heard) {
        let was = std::mem::replace(&mut *self.heard.locked(), heard.clone());
        if !was.player.is(&heard.player) {
            // Its songs can have the same numbers.
            self.covers = unbounded();
            (self.cover_for, self.cover) = (None, None);
        }
        let snap = heard.player.snapshot();
        self.find_cover(heard, &snap);
        let mut song = song(&snap);
        if snap.track.is_some() {
            song.cover = self.cover.clone().or_else(icon);
        }
        let new_song = song != self.shown;
        if new_song {
            self.shown = song.clone();
            self.send(Tell::Song(song));
        }
        let (pos, at) = self.told;
        let playing = self.state == PlayState::Playing;
        let passed = if playing {
            at.elapsed()
        } else {
            Duration::ZERO
        };
        let jumped = snap.position.abs_diff(pos + passed) > JUMP;
        if new_song || jumped || snap.state != self.state || (playing && passed > TELL_AGAIN) {
            self.state = snap.state;
            self.told = (snap.position, Instant::now());
            let progress = (!snap.live).then_some(MediaPosition(snap.position));
            self.send(Tell::State(match snap.state {
                PlayState::Playing => MediaPlayback::Playing { progress },
                PlayState::Paused => MediaPlayback::Paused { progress },
                PlayState::Stopped => MediaPlayback::Stopped,
            }));
        }
    }

    /// Look for a new song's cover once, out of the way: it can take a
    /// while.
    fn find_cover(&mut self, heard: &Heard, snap: &Snapshot) {
        let path = snap.track.as_ref().and_then(TrackInfo::art_path);
        let want = snap
            .current
            .filter(|_| path.is_some())
            .map(|id| (id, patina_core::cover::changes()));
        if want != self.cover_for {
            self.cover_for = want;
            self.cover = None;
            if let (Some(want), Some(path)) = (want, path) {
                let (heard, found) = (heard.clone(), self.covers.0.clone());
                let look = move || {
                    let _ = found.send((want, heard.art_file(&path, COVER)));
                };
                let _ = std::thread::Builder::new()
                    .name("media-panel-art".into())
                    .spawn(look);
            }
        }
        while let Ok((song, cover)) = self.covers.1.try_recv() {
            if Some(song) == self.cover_for {
                self.cover = cover;
            }
        }
    }

    fn send(&self, t: Tell) {
        let _ = self.tell.send(t);
        self.wake(WM_APP);
    }

    fn wake(&self, message: u32) {
        // SAFETY: the thread is there until this is dropped, and a message
        // without a window goes no further than its loop.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, message, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for MediaKeys {
    fn drop(&mut self) {
        self.wake(WM_QUIT);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What to show for it. A radio station sends "Artist - Title", and is the
/// album then.
fn song(snap: &Snapshot) -> Song {
    let Some(t) = &snap.track else {
        return Song::default();
    };
    let mut s = Song {
        title: t.display_title(),
        artist: t.artist.clone().unwrap_or_default(),
        album: t.album.clone().unwrap_or_default(),
        length: snap.duration,
        cover: None,
    };
    if let Some(live) = snap.live_title.as_deref().filter(|l| !l.trim().is_empty()) {
        s.album = std::mem::take(&mut s.title);
        (s.artist, s.title) =
            split_stream_title(live).unwrap_or_else(|| (String::new(), live.trim().into()));
    }
    s
}

/// The window, and the controls that belong to it.
fn open(heard: Arc<Mutex<Heard>>) -> Result<(HWND, MediaControls), String> {
    // SAFETY: a kind of window Windows has itself, with nothing passed
    // along. It's never shown.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("PatinaPlayer media keys"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| e.to_string())?;
    let mut controls = MediaControls::new(PlatformConfig {
        display_name: "PatinaPlayer",
        dbus_name: "patinaplayer",
        hwnd: Some(window.0),
    })
    .map_err(|e| e.to_string())?;
    controls
        .attach(move |e| {
            let h = heard.locked().clone();
            if let Some(c) = command(&e) {
                h.player.send(c);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok((window, controls))
}

fn command(e: &MediaControlEvent) -> Option<Command> {
    Some(match e {
        MediaControlEvent::Play => Command::Play,
        MediaControlEvent::Pause => Command::Pause,
        MediaControlEvent::Toggle => Command::TogglePause,
        MediaControlEvent::Next => Command::Next,
        MediaControlEvent::Previous => Command::Back,
        MediaControlEvent::Stop => Command::Stop,
        MediaControlEvent::Seek(SeekDirection::Forward) => Command::SeekBy(STEP),
        MediaControlEvent::Seek(SeekDirection::Backward) => Command::SeekBy(-STEP),
        MediaControlEvent::SetPosition(p) => Command::Seek(p.0),
        _ => return None,
    })
}

/// Until it's told to quit.
fn look_after(mut controls: MediaControls, told: &Receiver<Tell>) {
    let mut m = MSG::default();
    // SAFETY: an ordinary message loop on the thread the window is of. Zero
    // is WM_QUIT, and below zero an error.
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&m) };
        // Only the newest of each: covers take a moment.
        let (mut song, mut state) = (None, None);
        for t in told.try_iter() {
            match t {
                Tell::Song(s) => song = Some(s),
                Tell::State(p) => state = Some(p),
            }
        }
        if let Some(s) = song {
            show(&mut controls, &s);
        }
        if let Some(p) = state
            && let Err(e) = controls.set_playback(p)
        {
            log::debug!("media panel: {e}");
        }
    }
}

fn show(controls: &mut MediaControls, s: &Song) {
    let cover = s.cover.as_deref().and_then(cover_url);
    let with = |cover_url| MediaMetadata {
        title: Some(&s.title),
        artist: Some(&s.artist),
        album: Some(&s.album),
        cover_url,
        duration: s.length,
    };
    if let Err(e) = controls.set_metadata(with(cover.as_deref())) {
        // Nothing is shown if the cover can't be read.
        log::debug!("media panel: {e}");
        if let Err(e) = controls.set_metadata(with(None)) {
            log::debug!("media panel, without the cover: {e}");
        }
    }
}

/// As souvlaki takes it: after the scheme comes the path the way Windows
/// writes it. What reads it refuses any other.
fn cover_url(p: &Path) -> Option<String> {
    let p = std::path::absolute(p).ok()?;
    Some(format!("file://{}", p.to_str()?.replace('/', "\\")))
}

/// The app's icon as a file, written the first time it's needed.
fn icon() -> Option<PathBuf> {
    let dir = patina_core::config::cache_dir();
    let p = dir.join("media-panel-icon.png");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() == ICON.len() as u64) {
        return Some(p);
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&p, ICON).ok()?;
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_named_the_way_windows_reads_it() {
        assert_eq!(
            cover_url(Path::new("C:/Users/me/a b/Cover.png")).as_deref(),
            Some(r"file://C:\Users\me\a b\Cover.png")
        );
    }

    #[test]
    fn a_station_is_the_album_of_what_it_plays() {
        let mut snap = Snapshot::default();
        assert!(song(&snap) == Song::default());
        snap.track = Some(TrackInfo {
            title: Some("Radio Paradise".into()),
            ..Default::default()
        });
        assert_eq!(song(&snap).title, "Radio Paradise");
        snap.live_title = Some("Miles Davis - So What".into());
        let s = song(&snap);
        assert_eq!(
            (s.title.as_str(), s.artist.as_str()),
            ("So What", "Miles Davis")
        );
        assert_eq!(s.album, "Radio Paradise");
    }
}
