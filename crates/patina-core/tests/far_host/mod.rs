//! A whole app to control: a real browser with a library, a queue and
//! settings of its own, on a thread of its own, polled the way a front end
//! does. The remote control tests put a controller at the other end, over
//! HTTP on this machine.
//!
//! Needs the `ffmpeg` command on PATH to make the fixtures.
#![allow(dead_code)] // each test file uses a part of this

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use patina_core::browse::{Browser, Item, Note, Section, SettingsInfo, Startup};
use patina_core::cast::Kind;
use patina_core::config::{Config, LibraryConfig};
use patina_core::control::link::connect;
use patina_core::level::LevelService;
use patina_core::library::Library;
use patina_core::listenbrainz::{ListenBrainz, SECRET_NAME};
use patina_core::player::{DeviceVolume, Hooks};
use patina_core::scrobble::{LastFmSetup, ScrobbleService};
use patina_core::secrets::Secrets;
use patina_core::{Backend, Command, OutputConfig, PlayState, Player, PlayerConfig};

pub const CODE: &str = "24682468";
/// Saved for ListenBrainz, when its address is set.
pub const LB_TOKEN: &str = "listenbrainz-hush-3";

/// A tone for `secs` seconds.
pub fn make(path: &Path, secs: u32, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut cmd = Proc::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", &format!("sine=f=440:r=44100:d={secs}")]);
    for (k, v) in tags {
        cmd.arg("-metadata").arg(format!("{k}={v}"));
    }
    let st = cmd.arg(path).status().expect("ffmpeg must be installed");
    assert!(st.success(), "ffmpeg failed for {}", path.display());
}

pub type Job = Box<dyn FnOnce(&mut Browser) + Send>;

/// The controlled player.
pub struct Host {
    pub jobs: Sender<Job>,
    pub addr: String,
    pub root: PathBuf,
    pub config: PathBuf,
    _dir: tempfile::TempDir,
}

impl Host {
    pub fn start() -> Host {
        Self::with(|_| {})
    }

    pub fn with(change: impl FnOnce(&mut Config) + Send + 'static) -> Host {
        Self::run(change, false, Hooks::default())
    }

    /// One that listens to its songs ahead of time, for their loudness and
    /// their waveforms.
    pub fn listening() -> Host {
        Self::run(|_| {}, true, Hooks::default())
    }

    /// One whose volume is its device's, as on a phone.
    pub fn on_a_phone(device: Arc<dyn DeviceVolume>) -> Host {
        let hooks = Hooks {
            device_volume: Some(device),
            ..Default::default()
        };
        Self::run(|_| {}, false, hooks)
    }

    fn run(change: impl FnOnce(&mut Config) + Send + 'static, listens: bool, hooks: Hooks) -> Host {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let root = base.join("Music");
        for n in 1..=3 {
            make(
                &root.join(format!("Nirvana/Bleach/0{n}.flac")),
                20,
                &[
                    ("title", &format!("Bleach Song {n}")),
                    ("artist", "Nirvana"),
                    ("album_artist", "Nirvana"),
                    ("album", "Bleach"),
                    ("track", &n.to_string()),
                    ("genre", "Grunge"),
                ],
            );
        }
        make(
            &root.join("Other/Thing/01.flac"),
            20,
            &[
                ("title", "Other Thing"),
                ("artist", "Someone"),
                ("album", "Thing"),
                ("genre", "Folk"),
            ],
        );
        let config = base.join("config.toml");
        std::fs::write(&config, "# test config\n").unwrap();
        let (jobs, rx) = crossbeam_channel::unbounded::<Job>();
        let (folder, file) = (root.clone(), config.clone());
        // Not linked to anything: for its settings.
        let scrobble = ScrobbleService::start_with(
            &base.join("scrobbles.db"),
            LastFmSetup::default(),
            std::sync::Arc::new(Secrets::with(None, base.join("secrets.toml"))),
            "http://127.0.0.1:9/",
        )
        .ok();
        let db = base.join("library.db");
        std::thread::spawn(move || {
            let mut lib = Library::open(&db).unwrap();
            lib.index_folders(std::slice::from_ref(&folder)).unwrap();
            let mut config = Config {
                library: LibraryConfig {
                    folders: vec![folder],
                    watch: false,
                    ..Default::default()
                },
                ..Config::default()
            };
            config.remote.enabled = true;
            config.remote.port = 0;
            config.remote.code = CODE.into();
            change(&mut config);
            // With an address set, it's in use.
            let url = config.listenbrainz.url.clone();
            let listenbrainz = (!url.is_empty()).then(|| {
                let secrets = Arc::new(Secrets::with(None, file.with_file_name("lb.toml")));
                secrets.set(SECRET_NAME, "token", LB_TOKEN).unwrap();
                ListenBrainz::start(&db, &url, "user", secrets).unwrap()
            });
            let mut b = Browser::new(Startup {
                player: Player::spawn_with(
                    PlayerConfig {
                        output: OutputConfig {
                            backend: Backend::Null,
                            ..Default::default()
                        },
                        fade_ms: 0,
                        ..Default::default()
                    },
                    hooks,
                ),
                lib: Some(lib),
                service: None,
                pod: None,
                remote: None,
                cache: None,
                mixes: None,
                level: listens.then(|| LevelService::start(&db).unwrap()),
                scrobble,
                listenbrainz,
                config,
                settings_info: SettingsInfo {
                    config_path: file,
                    db_path: db,
                    ..Default::default()
                },
            });
            // Sees to a controller when it's called for, and to itself now
            // and then, as the window does.
            let (wake, woken) = crossbeam_channel::bounded(1);
            b.set_waker(move || {
                let _ = wake.try_send(());
            });
            loop {
                crossbeam_channel::select! {
                    recv(rx) -> job => match job {
                        Ok(job) => job(&mut b),
                        Err(_) => return,
                    },
                    recv(woken) -> _ => {}
                    default(Duration::from_millis(50)) => {}
                }
                b.poll();
            }
        });
        let mut h = Host {
            jobs,
            addr: String::new(),
            root,
            config,
            _dir: dir,
        };
        let port = h.on(|b| b.remote_port().expect("the server is up"));
        h.addr = format!("127.0.0.1:{port}");
        h
    }

    /// Do something on the controlled player itself, as if at its screen.
    pub fn on<T: Send + 'static>(&self, f: impl FnOnce(&mut Browser) -> T + Send + 'static) -> T {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.jobs
            .send(Box::new(move |b| {
                let _ = tx.send(f(b));
            }))
            .unwrap();
        rx.recv_timeout(Duration::from_secs(20))
            .expect("the controlled player answers")
    }

    pub fn control(&self) -> Browser {
        Browser::controlling(connect(&self.addr, CODE, "tester").unwrap())
    }
}

/// Poll the controller until `f` holds.
pub fn until(b: &mut Browser, what: &str, mut f: impl FnMut(&mut Browser) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        b.poll();
        if f(b) {
            return;
        }
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn labels(b: &Browser) -> Vec<String> {
    let rows = b.level().map(|l| l.items.iter().map(Item::key).collect());
    rows.unwrap_or_default()
}

/// Open a section and wait for its rows.
pub fn open(b: &mut Browser, s: Section) {
    b.switch(s);
    until(b, "the section", |b| b.section == s && !b.loading());
}

pub fn pick(b: &mut Browser, f: impl Fn(&Item) -> bool) {
    let l = b.level_mut().expect("a level is open");
    l.selected = l.items.iter().position(f).expect("the row is there");
}

pub fn notes(b: &mut Browser) -> Vec<String> {
    let said = b.take_notes().into_iter();
    said.map(|n| match n {
        Note::Info(t) | Note::Error(t) => t,
    })
    .collect()
}

/// Queue the album on `h` and press play.
pub fn start_album(h: &Host) {
    let root = h.root.clone();
    h.on(move |b| {
        let song = |n| root.join(format!("Nirvana/Bleach/0{n}.flac"));
        b.player.send(Command::SetQueue {
            paths: (1..=3).map(song).collect(),
            start: 0,
        });
    });
}

/// The same, and wait for it to play.
pub fn play_album(h: &Host) {
    start_album(h);
    wait(h, "it to play", |b| {
        let s = b.player.snapshot();
        s.state == PlayState::Playing && s.position > Duration::ZERO
    });
}

/// Until `f` holds on the controlled player.
pub fn wait(h: &Host, what: &str, f: impl Fn(&Browser) -> bool + Copy + Send + 'static) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !h.on(move |b| f(b)) {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn state(h: &Host) -> PlayState {
    h.on(|b| b.player.snapshot().state)
}

/// The controllers in the list of devices to play on, as they're called
/// there.
pub fn controllers(b: &Browser) -> Vec<String> {
    let all = b.cast_targets().into_iter();
    all.filter(|t| t.kind == Kind::Controller)
        .map(|t| b.cast_label(&t))
        .collect()
}
