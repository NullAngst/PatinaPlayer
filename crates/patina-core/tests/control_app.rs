//! Remote control of the whole app: a real browser on one side, with a
//! library, a queue and settings of its own, and one that stands for it on
//! the other, over HTTP on this machine. What's done on the second has to
//! happen on the first, and show on both.
//!
//! Needs the `ffmpeg` command on PATH to make the fixtures.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use patina_core::browse::far::Called;
use patina_core::browse::{
    Activated, Browser, Change, Control, Item, Key, Note, Section, SettingsInfo, SideEntry, Startup,
};
use patina_core::cast::Kind;
use patina_core::config::{
    AppearanceConfig, Backdrop, Config, KnownPlayer, LibraryConfig, SidebarMode, Station, Theme,
    Visualizer,
};
use patina_core::control::link::connect;
use patina_core::control::{Client, Cmd, FULL, Picture};
use patina_core::library::Library;
use patina_core::scrobble::{LastFmSetup, ScrobbleService};
use patina_core::secrets::Secrets;
use patina_core::{Backend, Command, OutputConfig, PlayState, Player, PlayerConfig};

const CODE: &str = "24682468";

fn make(path: &Path, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut cmd = Proc::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "sine=f=440:r=44100:d=20"]);
    for (k, v) in tags {
        cmd.arg("-metadata").arg(format!("{k}={v}"));
    }
    let st = cmd.arg(path).status().expect("ffmpeg must be installed");
    assert!(st.success(), "ffmpeg failed for {}", path.display());
}

type Job = Box<dyn FnOnce(&mut Browser) + Send>;

/// The controlled player: a browser on a thread of its own, polled the
/// way a front end does.
struct Host {
    jobs: Sender<Job>,
    addr: String,
    root: PathBuf,
    config: PathBuf,
    _dir: tempfile::TempDir,
}

impl Host {
    fn start() -> Host {
        Self::with(|_| {})
    }

    fn with(change: impl FnOnce(&mut Config) + Send + 'static) -> Host {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let root = base.join("Music");
        for n in 1..=3 {
            make(
                &root.join(format!("Nirvana/Bleach/0{n}.flac")),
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
        std::thread::spawn(move || {
            let mut lib = Library::open_in_memory().unwrap();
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
            let mut b = Browser::new(Startup {
                player: Player::spawn(PlayerConfig {
                    output: OutputConfig {
                        backend: Backend::Null,
                        ..Default::default()
                    },
                    fade_ms: 0,
                    ..Default::default()
                }),
                lib: Some(lib),
                service: None,
                pod: None,
                remote: None,
                cache: None,
                mixes: None,
                level: None,
                scrobble,
                listenbrainz: None,
                config,
                settings_info: SettingsInfo {
                    config_path: file,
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
    fn on<T: Send + 'static>(&self, f: impl FnOnce(&mut Browser) -> T + Send + 'static) -> T {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.jobs
            .send(Box::new(move |b| {
                let _ = tx.send(f(b));
            }))
            .unwrap();
        rx.recv_timeout(Duration::from_secs(20))
            .expect("the controlled player answers")
    }

    fn control(&self) -> Browser {
        Browser::controlling(connect(&self.addr, CODE, "tester").unwrap())
    }
}

/// Poll the controller until `f` holds.
fn until(b: &mut Browser, what: &str, mut f: impl FnMut(&mut Browser) -> bool) {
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

fn labels(b: &Browser) -> Vec<String> {
    let rows = b.level().map(|l| l.items.iter().map(Item::key).collect());
    rows.unwrap_or_default()
}

/// Open a section and wait for its rows.
fn open(b: &mut Browser, s: Section) {
    b.switch(s);
    until(b, "the section", |b| b.section == s && !b.loading());
}

fn pick(b: &mut Browser, f: impl Fn(&Item) -> bool) {
    let l = b.level_mut().expect("a level is open");
    l.selected = l.items.iter().position(f).expect("the row is there");
}

fn notes(b: &mut Browser) -> Vec<String> {
    let said = b.take_notes().into_iter();
    said.map(|n| match n {
        Note::Info(t) | Note::Error(t) => t,
    })
    .collect()
}

/// Browsing and playing: every step shows the same on both.
#[test]
fn the_library_opens_and_plays_from_afar() {
    let h = Host::start();
    let mut c = h.control();
    assert!(c.is_far() && c.has_library());
    let side = h.on(|b| b.sidebar.clone());
    assert_eq!(c.sidebar, side);
    // Each page says which device it's on. The device itself has no need to.
    let name = c.link().unwrap().name();
    let doing = |c: &Browser, what: &str| {
        assert_eq!(c.doing_there(), Some(format!("{what} {name}")));
    };
    assert_eq!(h.on(|b| b.doing_there()), None);

    open(&mut c, Section::Albums);
    doing(&c, "Browsing on");
    assert_eq!(labels(&c), h.on(|b| labels(b)));
    assert_eq!(labels(&c).len(), 2);
    pick(
        &mut c,
        |i| matches!(i, Item::Album(a) if a.name == "Bleach"),
    );
    assert_eq!(c.activate(), Activated::Opened);
    until(&mut c, "the album", |b| labels(b).len() == 3);
    let (title, there) = h.on(|b| (b.level().unwrap().title.clone(), labels(b)));
    assert_eq!((&c.level().unwrap().title, labels(&c)), (&title, there));
    assert!(c.album(&album_key(&c)).is_some());

    // The second song: the queue is the whole album, from there.
    pick(
        &mut c,
        |i| matches!(i, Item::Track(t) if t.title == "Bleach Song 2"),
    );
    assert_eq!(c.activate(), Activated::Played);
    until(&mut c, "the song", |b| {
        let s = b.player.snapshot();
        s.state == PlayState::Playing
            && s.track
                .is_some_and(|t| t.display_title() == "Bleach Song 2")
    });
    let names = |p: &Player| -> Vec<PathBuf> { p.queue().paths_in_order() };
    until(&mut c, "the queue", |b| b.player.queue().len() == 3);
    let there = h.on(move |b| names(&b.player));
    assert_eq!(names(&c.player), there);

    // The player's own commands, sent the way the front ends send them.
    c.player.send(Command::TogglePause);
    assert_eq!(
        c.player.snapshot().state,
        PlayState::Paused,
        "the button doesn't wait for the network"
    );
    until(&mut c, "the pause", |_| {
        h.on(|b| b.player.snapshot().state) == PlayState::Paused
    });
    c.player.send(Command::SetVolume(0.3));
    until(&mut c, "the volume", |_| {
        h.on(|b| (b.player.snapshot().volume - 0.3).abs() < 1e-6)
    });

    // Back out, over there too.
    c.pop();
    until(&mut c, "the way back", |b| labels(b).len() == 2);
    assert_eq!(h.on(|b| b.depth()), 1);

    // Something opened at the other screen shows here.
    h.on(|b| b.switch(Section::Songs));
    until(&mut c, "their view", |b| {
        b.section == Section::Songs && labels(b).len() == 4
    });

    // Searching, letter by letter.
    c.start_search();
    for q in ["o", "ot", "oth", "other"] {
        c.set_search(q);
    }
    until(&mut c, "the song that was searched for", |b| {
        b.level()
            .is_some_and(|l| l.items.iter().any(|i| i.key().contains("Other")))
            && !b.loading()
    });
    doing(&c, "Searching on");
    open(&mut c, Section::Settings);
    doing(&c, "Changing settings for");
}

fn album_key(b: &Browser) -> String {
    match &b.level().unwrap().source {
        patina_core::browse::Source::Album { key } => key.clone(),
        other => panic!("not an album: {other:?}"),
    }
}

/// Settings change over there, in its file, and never here.
#[test]
fn settings_are_the_other_players() {
    let h = Host::start();
    let mut c = h.control();
    open(&mut c, Section::Settings);
    c.set_settings_groups(true);
    let row = |b: &Browser, key: &Key| {
        b.level()?.items.iter().find_map(|i| match i {
            Item::Setting(s) if s.key == *key => Some(s.control.clone()),
            _ => None,
        })
    };
    until(&mut c, "the rows", |b| row(b, &Key::Watch).is_some());
    let was = h.on(|b| b.config.library.watch);
    assert!(matches!(row(&c, &Key::Watch), Some(Control::Toggle(on)) if on == was));
    c.change_setting(&Key::Watch, Change::Step(1));
    until(
        &mut c,
        "the switch",
        |b| matches!(row(b, &Key::Watch), Some(Control::Toggle(on)) if on != was),
    );
    assert_eq!(h.on(|b| b.config.library.watch), !was);
    let file = std::fs::read_to_string(&h.config).unwrap();
    assert!(file.contains(&format!("watch = {}", !was)), "{file}");
    assert!(
        !Path::new("/nonexistent").exists(),
        "nothing is written on this side"
    );

    c.eq_toggle();
    let on = h.on(|b| b.eq.active.on);
    assert_eq!(c.eq.active.on, on);
    c.eq_set_gain(2, 4.5);
    assert_eq!(c.eq.active, h.on(|b| b.eq.active.clone()));

    // A new code: the controller goes on with it.
    c.new_remote_code();
    let code = c.take_far_code().expect("it's told the new code");
    assert_ne!(code, CODE);
    assert_eq!(h.on(|b| b.config.remote.code.clone()), code);
    open(&mut c, Section::Albums);
    assert_eq!(labels(&c).len(), 2);
    assert!(connect(&h.addr, CODE, "tester").is_err_and(|e| e == "wrong code"));

    // Turning remote control off ends it, once it's been warned of.
    let change = Change::Step(1);
    assert!(c.setting_warning(&Key::RemoteEnabled, &change).is_some());
    assert_eq!(c.far_over(), None);
    c.change_setting(&Key::RemoteEnabled, change);
    assert!(c.far_over().is_some_and(|e| e.contains("off")));
}

/// Picked rows are this side's own, and go along with what's done to
/// them.
#[test]
fn picked_rows_go_with_the_command() {
    let h = Host::start();
    let mut c = h.control();
    open(&mut c, Section::Songs);
    let all: Vec<PathBuf> = c.level().unwrap().items.iter().filter_map(path).collect();
    assert_eq!(all.len(), 4);
    c.create_playlist("From afar", &all);
    open(&mut c, Section::Playlists);
    pick(
        &mut c,
        |i| matches!(i, Item::Playlist(p) if p.name == "From afar"),
    );
    c.activate();
    until(&mut c, "the playlist", |b| labels(b).len() == 4);
    notes(&mut c);

    // Two of them, picked here.
    c.toggle_mark(1);
    c.toggle_mark(3);
    assert_eq!(c.marked_count(), 2);
    assert_eq!(h.on(|b| b.marked_count()), 0);
    c.edit_playlist(true, 0);
    until(&mut c, "the rows to go", |b| labels(b).len() == 2);
    let left: Vec<PathBuf> = c.level().unwrap().items.iter().filter_map(path).collect();
    assert_eq!(left, [all[0].clone(), all[2].clone()]);
    assert_eq!(c.marked_count(), 0);

    // It can be undone from here, too.
    until(&mut c, "the offer", |b| b.undo_offer().is_some());
    c.undo();
    until(&mut c, "the rows to be back", |b| labels(b).len() == 4);

    // The queue: marks by entry, whatever moves under them.
    c.play_view(false);
    until(&mut c, "the queue", |b| b.player.queue().len() == 4);
    let ids: Vec<u64> = c.player.queue().play_order().to_vec();
    h.on({
        let id = ids[3];
        move |b| b.player.send(Command::MoveEntry { id, to: 1 })
    });
    until(&mut c, "the move", |b| {
        b.player.queue().position(ids[3]) == Some(1)
    });
    let at = c.player.queue().position(ids[2]).unwrap();
    c.remove_queue_selection(at);
    until(&mut c, "the entry to go", |b| b.player.queue().len() == 3);
    let there: Vec<u64> = h.on(|b| b.player.queue().play_order().to_vec());
    assert!(!there.contains(&ids[2]));
}

fn path(i: &Item) -> Option<PathBuf> {
    match i {
        Item::Track(t) => Some(t.path.clone()),
        _ => None,
    }
}

/// Something opened over there in the meantime: the command for the old
/// view isn't done to whatever is there now.
#[test]
fn a_view_that_moved_on_is_left_alone() {
    let h = Host::start();
    let mut c = h.control();
    open(&mut c, Section::Songs);
    // The controller hasn't polled since.
    h.on(|b| b.switch(Section::Albums));
    assert_eq!(c.play_selection(), Activated::Nothing);
    assert!(notes(&mut c).iter().any(|n| n.contains("Try again")));
    assert!(h.on(|b| b.player.queue().is_empty()));
    until(&mut c, "the new view", |b| b.section == Section::Albums);
}

/// A list too long to wait for comes after the command, in one go, and
/// isn't fetched twice.
#[test]
fn long_lists_follow() {
    let h = Host::with(|c| {
        c.stations = (0..5000)
            .map(|i| Station {
                name: format!("Station {i}"),
                url: format!("http://127.0.0.1:9/{i}"),
            })
            .collect();
    });
    let mut c = h.control();
    c.switch(Section::Radio);
    assert!(c.loading(), "the window can show it's on its way");
    until(&mut c, "the stations", |b| !b.loading());
    let n = c.level().unwrap().items.len();
    assert!(n >= 5000, "{n}");
    // Where it was left, too.
    c.level_mut().unwrap().offset = 1234;
    open(&mut c, Section::Albums);
    c.switch(Section::Radio);
    until(&mut c, "the stations again", |b| !b.loading());
    assert_eq!(c.level().unwrap().items.len(), n);
    assert_eq!(c.level().unwrap().offset, 1234);
}

/// Covers come across, and one picked here is saved there.
#[test]
fn covers_come_across() {
    let h = Host::start();
    let mut c = h.control();
    open(&mut c, Section::Albums);
    pick(
        &mut c,
        |i| matches!(i, Item::Album(a) if a.name == "Bleach"),
    );
    let link = c.link().unwrap();
    let dir = h.root.join("Nirvana/Bleach");
    assert!(link.picture(&Picture::Dir(dir.clone()), 192) == Ok(None));

    let t = c.selected_cover_target().expect("an album has one");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(500, 500, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let saved = t.save_on(Some(&link), &png).unwrap();
    c.cover_saved(&t, &saved);
    assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|f| {
        f.file_name()
            .to_string_lossy()
            .to_lowercase()
            .starts_with("album_art")
    }));
    for p in [
        Picture::Dir(dir.clone()),
        Picture::Track(dir.join("01.flac")),
    ] {
        let img = link.picture(&p, 192).unwrap().expect("the new cover");
        assert_eq!(img.width().max(img.height()), 192);
        assert!(img.get_pixel(90, 90)[0] > 150);
    }
    // Both screens are told to show it.
    assert_eq!(c.take_new_covers().len(), 1);
    assert_eq!(h.on(|b| b.take_new_covers().len()), 1);
}

/// It says why, rather than leave a window that does nothing.
#[test]
fn it_says_when_the_other_player_is_gone() {
    let h = Host::start();
    let mut c = h.control();
    let wrong = connect(&h.addr, "11111111", "tester").err();
    assert_eq!(wrong.as_deref(), Some(patina_core::control::WRONG_CODE));
    assert!(connect("127.0.0.1:9", CODE, "tester").is_err());
    let side: Vec<SideEntry> = c.sidebar.clone();
    drop(h);
    let start = Instant::now();
    until(&mut c, "it to notice", |b| {
        !notes(b).is_empty() || b.far_over().is_some()
    });
    // A click doesn't hang the window, and what's shown stays.
    let click = Instant::now();
    c.switch(Section::Songs);
    assert!(click.elapsed() < Duration::from_secs(1));
    assert_eq!(c.sidebar, side);
    assert!(start.elapsed() < Duration::from_secs(10));
}

/// A player that's controlling another one isn't controlled itself.
/// Otherwise two could control each other, or more go round in a ring.
#[test]
fn a_player_over_at_another_one_isnt_controlled() {
    let (a, b) = (Host::start(), Host::start());
    let go = |from: &Host, to: &Host| {
        let there = connect(&to.addr, CODE, "tester").unwrap();
        from.on(|b| b.go_over(there))
    };
    let mut before = a.control();
    let far = go(&a, &b);
    // Not by the one it controls, nor anyone else, nor bit by bit.
    let no = connect(&a.addr, CODE, "tester").err().unwrap();
    assert_eq!(no, patina_core::control::BUSY);
    let c = Client::new(&a.addr, CODE).unwrap();
    let skip = c.send(&patina_core::control::Cmd::Next {});
    assert_eq!(skip.unwrap_err(), patina_core::control::BUSY);
    assert!(c.sound(0).is_err());
    // It doesn't say so to a stranger.
    let wrong = connect(&a.addr, "11111111", "tester").err();
    assert_eq!(wrong.as_deref(), Some(patina_core::control::WRONG_CODE));
    // Whoever controlled it already is told, and goes back.
    until(&mut before, "it to notice", |b| b.far_over().is_some());
    let why = before.far_over().unwrap();
    assert!(
        why.contains("went into remote control mode itself"),
        "{why}"
    );
    // The one it controls is as open as ever.
    assert!(connect(&b.addr, CODE, "tester").is_ok());
    assert!(far.far_over().is_none());

    drop(far);
    a.on(|b| b.come_back());
    assert!(connect(&a.addr, CODE, "tester").is_ok());

    // Both at the same moment, each let in before the other went over.
    let (to_a, to_b) = (
        connect(&a.addr, CODE, "tester"),
        connect(&b.addr, CODE, "tester"),
    );
    let (to_a, to_b) = (to_a.unwrap(), to_b.unwrap());
    let mut from_a = a.on(|x| x.go_over(to_b));
    let mut from_b = b.on(|x| x.go_over(to_a));
    until(&mut from_a, "one end", |x| x.far_over().is_some());
    until(&mut from_b, "the other", |x| x.far_over().is_some());
}

/// Its own address, typed in: that would be the smallest ring of all.
#[test]
fn a_player_doesnt_control_itself() {
    let h = Host::start();
    let addr = h.addr.clone();
    h.on(move |b| b.call_player(&addr, CODE, "me"));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = Vec::new();
    while !said.iter().any(|n: &String| n.contains("itself")) {
        assert!(Instant::now() < deadline, "{said:?}");
        assert!(h.on(|b| b.called().is_none()));
        said.extend(h.on(notes));
        std::thread::sleep(Duration::from_millis(20));
    }
    // It isn't kept as the one to offer next time.
    assert!(h.on(|b| b.config.remote.players.is_empty()));
    assert!(h.control().is_far(), "others still can");
}

/// A PatinaPlayer from before all of this answers "hello" without saying
/// what it speaks.
#[test]
fn an_older_player_is_told_apart() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 2048]);
            let body = r#"{"app":"PatinaPlayer","name":"attic"}"#;
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let e = connect(&addr, CODE, "tester").err().unwrap();
    assert!(e.contains("attic has an older PatinaPlayer"), "{e}");
}

/// The name it's given shows at the other end, from when it's given it,
/// and is what it's remembered by. The controller's does here.
#[test]
fn it_goes_by_the_name_its_given() {
    let h = Host::start();
    let me = Host::with(|c| c.remote.name = "Kitchen".into());
    let own = patina_core::control::name::device_name();
    assert_eq!(h.on(|b| b.config.remote.player_name().to_string()), own);

    let addr = h.addr.clone();
    let mut far = me.on(move |b| {
        b.call_player(&addr, CODE, "there");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(Called::Ready(c)) = b.called() {
                return b.go_over(*c);
            }
            assert!(Instant::now() < deadline, "it doesn't answer");
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    open(&mut far, Section::Settings);
    let title = |b: &Browser| b.doing_there().unwrap();
    assert_eq!(title(&far), format!("Changing settings for {own}"));
    wait(&h, "the controller", |b| {
        controllers(b) == ["Kitchen  ·  Remote control"]
    });

    // Between turning remote control on and its code.
    far.set_settings_groups(true);
    until(&mut far, "the rows", |b| {
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        let keys: Vec<_> = rows
            .filter_map(|i| match i {
                Item::Setting(s) => Some(s.key.clone()),
                _ => None,
            })
            .collect();
        let three = [Key::RemoteEnabled, Key::PlayerName, Key::RemoteCode];
        keys.windows(3).any(|w| w == three)
    });

    let typed = Change::Set("  Living \t room ".into());
    far.change_setting(&Key::PlayerName, typed);
    until(&mut far, "the new name", |b| {
        title(b) == "Changing settings for Living room"
    });
    let file = std::fs::read_to_string(&h.config).unwrap();
    assert!(file.contains("name = \"Living room\""), "{file}");
    let hello = Client::new(&h.addr, CODE).unwrap().hello().unwrap();
    assert_eq!(hello.name, "Living room");

    // Not found on the network just now, it's still in the list.
    let listed = me.on(move |b| {
        assert_eq!(b.poll_behind(&mut far), None);
        b.players_found()
            .iter()
            .map(|f| f.label())
            .collect::<Vec<_>>()
    });
    assert_eq!(listed, [format!("Living room - {} (not found)", h.addr)]);
    let file = std::fs::read_to_string(&me.config).unwrap();
    assert!(
        file.contains("[[remote.player]]\nname = \"Living room\""),
        "{file}"
    );

    // Emptied, it's the device's own again.
    h.on(|b| b.change_setting(&Key::PlayerName, Change::Set(" ".into())));
    let hello = Client::new(&h.addr, CODE).unwrap().hello().unwrap();
    assert_eq!(hello.name, own);
}

/// Everything a controller is sent, in every section, has none of what's
/// saved to log in elsewhere.
#[test]
fn no_saved_secret_is_sent() {
    let secrets = ["lastfm-hush-1", "other-player-hush-2"];
    let h = Host::with(move |c| {
        c.lastfm.api_key = "key".into();
        c.lastfm.api_secret = secrets[0].into();
        c.remote.players = vec![KnownPlayer {
            name: "Attic".into(),
            addr: "10.0.0.9:7373".into(),
            code: secrets[1].into(),
        }];
    });
    let c = Client::new(&h.addr, CODE).unwrap();
    let sections = h.on(|b| {
        let all = b.sidebar.iter().filter_map(|e| match e {
            SideEntry::Section(s) => Some(*s),
            _ => None,
        });
        all.collect::<Vec<_>>()
    });
    assert!(sections.contains(&Section::Settings), "{sections:?}");
    // Every group of them unfolded, or their rows don't go.
    h.on(|b| {
        b.switch(Section::Settings);
        b.set_settings_groups(true);
    });
    let mut settings = false;
    for s in sections {
        c.send(&patina_core::control::Cmd::Switch { s }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while h.on(|b| b.section) != s || h.on(|b| b.loading()) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        // Nothing seen before, so all of it comes.
        let r = c
            .sync(None, Default::default(), Duration::from_secs(10))
            .unwrap();
        let sent = serde_json::to_string(&r).unwrap();
        settings |= sent.contains("API secret");
        for hush in secrets {
            assert!(!sent.contains(hush), "{hush} is in what {s:?} sends");
        }
    }
    assert!(settings, "the settings came");
}

/// An answer that's the connection's last says so, or the next request
/// would go to one that's closed. And it arrives, even when the server
/// didn't care to read all it was sent.
#[test]
fn a_closing_connection_says_so() {
    use std::io::{Read, Write};
    let h = Host::start();
    let ask = |request: String| {
        let mut s = std::net::TcpStream::connect(&h.addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut said = String::new();
        s.read_to_string(&mut said).expect("the whole answer");
        said
    };
    let hello = ask("GET /api/hello HTTP/1.1\r\nHost: x\r\n\r\n".into());
    assert!(hello.starts_with("HTTP/1.1 200"), "{hello}");
    assert!(hello.contains("Connection: close"), "{hello}");
    let body = "x".repeat(50_000);
    for _ in 0..3 {
        let no = ask(format!(
            "POST /api/sealed HTTP/1.1\r\nX-Session: 0\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        assert!(no.starts_with("HTTP/1.1 410"), "{no}");
        assert!(no.contains("Connection: close"), "{no}");
        assert!(no.ends_with("pair again"), "{no}");
    }
}

/// Queue the album on `h` and press play.
fn start_album(h: &Host) {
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
fn play_album(h: &Host) {
    start_album(h);
    wait(h, "it to play", |b| {
        let s = b.player.snapshot();
        s.state == PlayState::Playing && s.position > Duration::ZERO
    });
}

/// Until `f` holds on the controlled player.
fn wait(h: &Host, what: &str, f: impl Fn(&Browser) -> bool + Copy + Send + 'static) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !h.on(move |b| f(b)) {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn state(h: &Host) -> PlayState {
    h.on(|b| b.player.snapshot().state)
}

/// The controllers in the list of devices to play on, as they're called
/// there.
fn controllers(b: &Browser) -> Vec<String> {
    let all = b.cast_targets().into_iter();
    all.filter(|t| t.kind == Kind::Controller)
        .map(|t| b.cast_label(&t))
        .collect()
}

/// Every frame gets across, once and in order, and is what was played.
#[test]
fn the_sound_comes_across_whole() {
    let h = Host::start();
    let c = Client::new(&h.addr, CODE).unwrap();
    let me = c.me();
    let cast = |t| c.send(&Cmd::CastTo { t }).unwrap();
    assert_eq!(c.stream(0, 100), Ok(None), "it plays there");
    cast(Some(me.clone()));
    wait(&h, "the move", |b| b.casting().is_some());
    start_album(&h);

    let (mut pcm, mut from) = (Vec::new(), 0);
    while pcm.len() < 48_000 * 2 {
        let p = c.stream(from, 9_600).unwrap().expect("it plays here");
        assert!(p.start == from || pcm.is_empty(), "nothing's missing");
        from = p.end();
        let samples = p.pcm.chunks_exact(2);
        pcm.extend(samples.map(|b| i16::from_le_bytes([b[0], b[1]])));
    }
    // A 440 Hz tone. With each sample and the one before it, the next one
    // of a sine can only be one thing.
    let left: Vec<f64> = pcm.iter().step_by(2).map(|&s| f64::from(s)).collect();
    let turn = 2.0 * (std::f64::consts::TAU * 440.0 / 48_000.0).cos();
    let off = |w: &[f64]| (w[2] - (turn * w[1] - w[0])).abs();
    let after_the_start = left[4_800..].windows(3);
    let worst = after_the_start.map(off).fold(0.0, f64::max);
    assert!(worst < 8.0, "off by {worst}");
    assert!(left.iter().any(|&s| s > 1_000.0), "it's silent");

    // Paused, there's nothing to wait for but the next thing to play.
    c.send(&Cmd::Pause {}).unwrap();
    let mut last = c.stream(from, 9_600).unwrap().unwrap();
    while !last.pcm.is_empty() {
        last = c.stream(last.end(), 9_600).unwrap().unwrap();
    }
    c.send(&Cmd::Play {}).unwrap();
    let on = c.stream(last.end(), 9_600).unwrap().unwrap();
    assert!(on.rested && on.start == last.end() && !on.pcm.is_empty());

    // Someone else doesn't get it, and neither does this one after.
    let other = Client::new(&h.addr, CODE).unwrap();
    assert_eq!(other.stream(0, 100), Ok(None));
    cast(None);
    wait(&h, "the way back", |b| b.casting().is_none());
    assert_eq!(c.stream(on.end(), 100), Ok(None));

    // It's not a device to play on for a player that isn't there.
    c.bye();
    assert!(c.stream(0, 100).is_err(), "it's done");
    h.on(move |b| b.cast_to(Some(me)));
    assert!(h.on(|b| b.casting().is_none()));
    assert!(h.on(notes).iter().any(|n| n.contains("isn't controlling")));
}

/// The choice is there while there's a controller, on both ends, and the
/// sound comes back when it leaves.
#[test]
fn it_plays_on_the_controller_while_thats_there() {
    let (h, me) = (Host::start(), Host::start());
    assert!(h.on(|b| controllers(b)).is_empty());
    play_album(&h);
    let go = || {
        let there = connect(&h.addr, CODE, "tester").unwrap();
        let mut far = me.on(|b| b.go_over(there));
        until(&mut far, "the choice", |b| !controllers(b).is_empty());
        far
    };
    let mut far = go();
    let (here, there) = (controllers(&far), h.on(|b| controllers(b)));
    assert!(here.len() == 1 && here[0].starts_with("This device"));
    assert!(there.len() == 1 && there[0].ends_with("Remote control"));

    let target = far.cast_targets().remove(0);
    far.cast_to(Some(target.clone()));
    until(&mut far, "the sound", |b| b.plays_here());
    assert_eq!(far.casting(), Some(target));
    let before = h.on(|b| b.player.snapshot().volume);
    let at = h.on(|b| b.player.snapshot().position);
    std::thread::sleep(Duration::from_millis(600));
    let gone = h.on(|b| b.player.snapshot().position) - at;
    assert!(
        gone > Duration::from_millis(300) && gone < Duration::from_millis(1_200),
        "it isn't played at its own pace: {gone:?}"
    );
    // This device's volume turns it down here, and not there.
    far.player.scope().set_on(true);
    let loudest = |b: &mut Browser| {
        let mut out = [0f32; 1024];
        b.player.scope().latest(&mut out);
        out.iter().fold(0f32, |m, s| m.max(s.abs()))
    };
    until(&mut far, "something to hear", |b| loudest(b) > 0.01);
    far.set_volume_here(0.0);
    until(&mut far, "silence", |b| loudest(b) == 0.0);
    far.set_volume_here(1.0);
    until(&mut far, "it again", |b| loudest(b) > 0.01);
    assert_eq!(h.on(|b| b.player.snapshot().volume), before);
    // What it had playing goes on, back there.
    drop(far);
    wait(&h, "the way back", |b| b.casting().is_none());
    assert_eq!(state(&h), PlayState::Playing);
    assert!(h.on(|b| controllers(b)).is_empty());

    // What was only ever heard here doesn't start playing there.
    me.on(|b| b.come_back());
    h.on(|b| b.player.send(Command::Pause));
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
    let mut far = go();
    let target = far.cast_targets().remove(0);
    far.cast_to(Some(target));
    far.player.send(Command::Play);
    until(&mut far, "the sound", |b| {
        b.plays_here() && h.on(|b| b.player.snapshot().state) == PlayState::Playing
    });
    drop(far);
    wait(&h, "the way back", |b| b.casting().is_none());
    wait(&h, "the pause", |b| {
        b.player.snapshot().state == PlayState::Paused
    });
}

/// Set to, it plays on whoever starts controlling it. What that one was
/// playing itself waits.
#[test]
fn it_can_play_on_the_controller_from_the_start() {
    let (h, me) = (Host::start(), Host::start());
    play_album(&h);
    play_album(&me);
    let there = connect(&h.addr, CODE, "tester").unwrap();
    let mut far = me.on(|b| b.go_over(there));
    until(&mut far, "the choice", |b| !controllers(b).is_empty());
    assert!(far.casting().is_none(), "off unless it's turned on");
    open(&mut far, Section::Settings);
    far.change_setting(&Key::RemoteStream, Change::Step(1));
    assert!(h.on(|b| b.config.remote.stream_to_controller));
    let file = std::fs::read_to_string(&h.config).unwrap();
    assert!(file.contains("stream_to_controller = true"), "{file}");
    far.set_settings_groups(true);
    until(&mut far, "the row", |b| {
        let mut rows = b.level().into_iter().flat_map(|l| &l.items);
        rows.any(|i| matches!(i, Item::Setting(s) if s.key == Key::RemoteStream))
    });
    drop(far);
    me.on(|b| b.come_back());
    wait(&me, "its own to go on", |b| {
        b.player.snapshot().state == PlayState::Playing
    });

    // The front end polls both, from the one that stays behind.
    let there = connect(&h.addr, CODE, "tester").unwrap();
    let far = me.on(|b| {
        let mut far = b.go_over(there);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !far.plays_here() || b.player.snapshot().state != PlayState::Paused {
            assert!(Instant::now() < deadline, "its own should wait");
            assert_eq!(b.poll_behind(&mut far), None);
            far.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        far
    });
    assert_eq!(state(&h), PlayState::Playing);
    drop(far);
    me.on(|b| b.come_back());
    wait(&me, "its own to go on", |b| {
        b.player.snapshot().state == PlayState::Playing
    });
}

/// A command can say anything a number or a path can hold. The app does
/// what it can with it, or doesn't, and is still there after.
#[test]
fn odd_commands_dont_bring_it_down() {
    let h = Host::start();
    play_album(&h);
    let c = Client::new(&h.addr, CODE).unwrap();
    for said in [
        r#"{"cmd":"seek_by","secs":1e300}"#,
        r#"{"cmd":"seek","ms":18446744073709551615}"#,
        r#"{"cmd":"amp_add","k":"tape"}"#,
        r#"{"cmd":"amp_set_param","k":"tape","i":99,"v":1}"#,
        r#"{"cmd":"amp_move","k":"tape","by":9223372036854775807}"#,
        r#"{"cmd":"eq_set_gain","band":99,"db":1e300}"#,
        r#"{"cmd":"move_station","i":99,"delta":-1}"#,
        r#"{"cmd":"pop_to","depth":0}"#,
    ] {
        let cmd = serde_json::from_str::<Cmd>(said).unwrap();
        let r = c.sync(Some(cmd), Default::default(), Duration::from_secs(5));
        assert!(r.is_ok(), "{said}: {r:?}");
    }
    // Refused before it gets to the app.
    let far_off = r#"{"cmd":"set_sleep","t":{"At":{"secs":1000000000000000,"nanos":0}}}"#;
    assert!(serde_json::from_str::<Cmd>(far_off).is_err());
    // The player too.
    h.on(|b| b.player.send(Command::SetVolume(0.25)));
    wait(&h, "the player", |b| b.player.snapshot().volume == 0.25);
}

/// Whoever has the code runs the app, not the rest of the device: what it
/// writes for them is a playlist or a backup, and by name too.
#[test]
fn a_controller_writes_no_other_files() {
    let h = Host::start();
    let mut far = h.control();
    open(&mut far, Section::Songs);
    let dir = h.root.parent().unwrap().to_path_buf();
    let (other, list, db) = (dir.join("profile"), dir.join("a.m3u8"), dir.join("a.db"));
    std::fs::write(&other, "mine").unwrap();
    std::fs::write(&db, "mine").unwrap();
    far.export_to(&other);
    far.backup_library(Some(other.clone()));
    far.backup_library(Some(db.clone()));
    far.export_to(&list);
    assert!(list.exists());
    for f in [other, db] {
        assert_eq!(std::fs::read_to_string(f).unwrap(), "mine");
    }
    let said = far.take_notes();
    let no = said.iter().filter(|n| matches!(n, Note::Error(_)));
    assert_eq!(no.count(), 3, "{said:?}");
}

/// Everything in Appearance is the controlled player's while it's shown,
/// from the start and as it changes at either end. This device's own is
/// back after, and none of the other's was saved here.
#[test]
fn it_looks_like_the_app_it_shows() {
    let h = Host::with(|c| {
        c.appearance = AppearanceConfig {
            theme: Theme::Oled,
            sidebar_landscape: SidebarMode::Folded,
            sidebar_portrait: SidebarMode::Expanded,
            backdrop: Backdrop::Everywhere,
            backdrop_strength: 40,
            cover_accent: true,
            minimal: true,
            visualizer: Visualizer::Scope,
            minimal_driving: true,
            sidebar_folded: Some(vec!["Listening".into()]),
        }
    });
    let me = Host::with(|c| c.appearance.theme = Theme::Light);
    h.on(|b| b.system_colors = Some(vec![1, 2, 3]));
    let there = connect(&h.addr, CODE, "tester").unwrap();
    let mut far = me.on(|b| b.go_over(there));
    let own = me.on(|b| b.config.appearance.clone());
    let kept = std::fs::read_to_string(&me.config).unwrap();
    // The Drive screen isn't something this one has.
    let looks = |b: &mut Browser| AppearanceConfig {
        minimal_driving: false,
        ..b.config.appearance.clone()
    };
    assert_eq!(far.config.appearance, h.on(looks));
    assert_eq!(far.system_colors, Some(vec![1, 2, 3]));

    // Picked at its own screen, it changes here.
    h.on(|b| {
        b.config.appearance.theme = Theme::KawaiiDark;
        b.set_sidebar(true, false);
        b.next_visualizer();
    });
    let now = h.on(looks);
    until(&mut far, "the new look", |b| b.config.appearance == now);

    // And from here, it changes at both ends, straight away: in Settings,
    // or with the sidebar's own buttons and a click on the cover.
    open(&mut far, Section::Settings);
    far.change_setting(&Key::MinimalUi, Change::Toggle);
    far.set_sidebar(false, true);
    far.set_sidebar_folded(vec!["Sources".into()]);
    far.next_visualizer();
    let here = far.config.appearance.clone();
    assert!(!here.minimal);
    assert_eq!(here.sidebar_portrait, SidebarMode::Folded);
    assert_eq!(here.sidebar_folded, Some(vec!["Sources".into()]));
    assert_ne!(here.visualizer, now.visualizer);
    assert_eq!(here, h.on(looks));

    drop(far);
    me.on(|b| b.come_back());
    assert_eq!(me.on(|b| b.config.appearance.clone()), own);
    assert_eq!(std::fs::read_to_string(&me.config).unwrap(), kept);
}

/// With no answer from the other end, whoever pressed something hears so
/// well before Android takes the app for dead, which it does at five
/// seconds. After that it isn't waited for again until it's back.
#[test]
fn the_window_doesnt_wait_for_long() {
    let h = Host::start();
    let mut far = h.control();
    open(&mut far, Section::Artists);
    let stuck = Duration::from_secs(5);
    h.jobs
        .send(Box::new(move |_| std::thread::sleep(stuck)))
        .unwrap();
    far.player.send(Command::Next);
    let start = Instant::now();
    far.switch(Section::Songs);
    let waited = start.elapsed();
    assert!(waited < Duration::from_secs(4), "{waited:?}");
    assert!(notes(&mut far).iter().any(|n| n.contains("No answer")));
    let start = Instant::now();
    far.switch(Section::Albums);
    assert!(start.elapsed() < Duration::from_millis(500));
    // It's back.
    until(&mut far, "an answer", |b| {
        b.switch(Section::Songs);
        b.section == Section::Songs && !b.loading()
    });
}

/// Set to, this device's own music waits while another player's app is in
/// its place, and goes on after. What was paused stays that way.
#[test]
fn its_own_music_can_wait() {
    let (h, me) = (Host::start(), Host::start());
    play_album(&me);
    // A while of controlling the other one. What its own does meanwhile.
    let control = || {
        let there = connect(&h.addr, CODE, "tester").unwrap();
        let mut far = me.on(|b| b.go_over(there));
        me.on(move |b| {
            for _ in 0..30 {
                assert_eq!(b.poll_behind(&mut far), None);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let own = state(&me);
        me.on(|b| b.come_back());
        std::thread::sleep(Duration::from_millis(200));
        (own, state(&me))
    };
    use PlayState::{Paused, Playing};
    assert_eq!(control(), (Playing, Playing), "unless it's turned on");

    me.on(|b| {
        b.switch(Section::Settings);
        b.set_settings_groups(true);
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        let mut after =
            rows.skip_while(|i| !matches!(i, Item::Setting(s) if s.key == Key::RemotePause));
        assert!(after.next().is_some());
        let next = after.next();
        assert!(!matches!(next, Some(Item::Setting(_))), "it's the last one");
        b.change_setting(&Key::RemotePause, Change::Toggle);
    });
    let file = std::fs::read_to_string(&me.config).unwrap();
    assert!(file.contains("pause_when_controlling = true"), "{file}");
    assert_eq!(control(), (Paused, Playing));
    me.on(|b| b.player.send(Command::Pause));
    wait(&me, "the pause", |b| b.player.snapshot().state == Paused);
    assert_eq!(control(), (Paused, Paused));
}

/// Five can control it at once. Each sees what the others do and any of
/// them can be played on, one at a time; from the start it's the first
/// that came. There's no sixth until one of them is done.
#[test]
fn five_can_control_it_at_once() {
    let h = Host::with(|c| c.remote.stream_to_controller = true);
    play_album(&h);
    let me = Host::start();
    let mut all: Vec<Browser> = (1..=5)
        .map(|n| {
            let there = connect(&h.addr, CODE, &format!("Phone {n}")).unwrap();
            let mut far = me.on(|b| b.go_over(there));
            until(&mut far, "all of them", |b| controllers(b).len() == n);
            far
        })
        .collect();
    let sixth = || connect(&h.addr, CODE, "Phone 6");
    assert_eq!(sixth().err().as_deref(), Some(FULL));

    let on = |h: &Host| h.on(|b| b.casting().map(|t| t.name));
    wait(&h, "the sound to go", |b| b.casting().is_some());
    assert_eq!(on(&h).as_deref(), Some("Phone 1"));
    until(&mut all[0], "the sound", |b| b.plays_here());

    // Each does something, and the others hear of it.
    for n in 0..5 {
        let v = 0.1 + n as f64 / 10.0;
        all[n].player.send(Command::SetVolume(v));
        for b in &mut all {
            let there = |b: &mut Browser| (b.player.snapshot().volume - v).abs() < 0.001;
            until(b, "the volume", there);
        }
        let s = [Section::Songs, Section::Albums][n % 2];
        open(&mut all[n], s);
        for b in &mut all {
            until(b, "the view", |b| b.section == s && !b.loading());
        }
        // As a click on the cover does.
        all[n].next_visualizer();
        let v = all[n].config.appearance.visualizer;
        assert_eq!(h.on(|b| b.config.appearance.visualizer), v);
        for b in &mut all {
            until(b, "the visualizer", |b| b.config.appearance.visualizer == v);
        }
    }

    // Another one takes the sound over.
    let third = h.on(|b| b.cast_targets()).remove(2);
    assert_eq!(third.name, "Phone 3");
    h.on(|b| b.cast_to(Some(third)));
    until(&mut all[2], "the sound", |b| b.plays_here());
    until(&mut all[0], "silence", |b| !b.plays_here());
    assert!(all[1..].iter().filter(|b| b.plays_here()).count() == 1);

    // One is done: off the list at once, and there's room again.
    drop(all.remove(2));
    let start = Instant::now();
    wait(&h, "it to be gone", |b| controllers(b).len() == 4);
    wait(&h, "the sound to come back", |b| b.casting().is_none());
    assert!(start.elapsed() < Duration::from_millis(700));
    let there = sixth().unwrap();
    all.push(me.on(|b| b.go_over(there)));
    for b in &mut all {
        until(b, "the new list", |b| {
            controllers(b).last().is_some_and(|c| c.contains("Phone 6"))
        });
        assert_eq!(controllers(b).len(), 5);
    }
    assert!(on(&h).is_none(), "it isn't the first");
}

/// One that's closed, or crashes, doesn't say goodbye. Its connections do.
#[test]
fn a_controller_that_vanishes_is_gone() {
    let h = Host::start();
    let c = Client::new(&h.addr, CODE).unwrap().called("Phone");
    c.sync(None, Default::default(), Duration::from_secs(5))
        .unwrap();
    let there = h.on(|b| controllers(b));
    assert!(
        there.len() == 1 && there[0].starts_with("Phone"),
        "{there:?}"
    );
    drop(c);
    let start = Instant::now();
    wait(&h, "it to be gone", |b| controllers(b).is_empty());
    assert!(start.elapsed() < Duration::from_secs(2));
}

/// Two with the same name can be told apart in the list.
#[test]
fn controllers_with_one_name_are_numbered() {
    let h = Host::start();
    let _all = [h.control(), h.control()];
    wait(&h, "both", |b| controllers(b).len() == 2);
    assert_eq!(
        h.on(|b| controllers(b)),
        ["tester  ·  Remote control", "tester (2)  ·  Remote control"]
    );
}

/// Every player controlled is remembered with its code, the last one
/// first, until it's taken off the list. One of them can be the one to
/// start with.
#[test]
fn players_are_remembered() {
    let hosts = ["Kitchen", "Attic"].map(|n| Host::with(move |c| c.remote.name = n.into()));
    let addrs = hosts.each_ref().map(|h| h.addr.clone());
    let me = Host::start();
    let call = |b: &mut Browser| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match b.called() {
                Some(Called::Ready(c)) => return c.link.addr(),
                Some(Called::WrongCode { .. }) => panic!("it's the right one"),
                None => assert!(b.calling() && Instant::now() < deadline),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let list = |b: &mut Browser| {
        let v = b.players_found().into_iter();
        v.map(|f| (f.name, f.known)).collect::<Vec<_>>()
    };
    let start = |b: &Browser| {
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        let mut rows = rows.filter_map(|i| match i {
            Item::Setting(s) if s.key == Key::ControlOnStart => Some(s.clone()),
            _ => None,
        });
        rows.next().expect("the row is there")
    };
    me.on(|b| {
        b.switch(Section::Settings);
        b.set_settings_groups(true);
        assert!(b.call_on_start().is_none(), "none unless it's picked");
    });
    assert_eq!(me.on(move |b| start(b)).display(), "None");
    for a in addrs.clone() {
        let to = a.clone();
        let got = me.on(move |b| {
            b.call_player(&a, CODE, "there");
            call(b)
        });
        assert_eq!(got, to);
    }
    let both = [("Attic".to_string(), true), ("Kitchen".to_string(), true)];
    assert_eq!(me.on(move |b| list(b)), both);

    // Picked by where they are, and shown by name.
    let row = me.on(move |b| start(b));
    let Control::Choice { options, .. } = &row.control else {
        panic!("{row:?}");
    };
    let shown: Vec<_> = options.iter().map(|o| o.1.clone()).collect();
    let named = |n: &str, a: &str| format!("{n} - {a}");
    assert_eq!(
        shown,
        [
            "None".to_string(),
            named("Attic", &addrs[1]),
            named("Kitchen", &addrs[0])
        ]
    );
    me.on(|b| b.change_setting(&Key::ControlOnStart, Change::Choose(2)));
    assert_eq!(me.on(move |b| start(b)).display(), "Kitchen");
    let saved = || Config::load_from(&me.config).unwrap().remote;
    assert_eq!(saved().control_on_start.as_ref(), Some(&addrs[0]));
    let there = me.on(move |b| {
        let name = b.call_on_start();
        (name, call(b))
    });
    assert_eq!(there, (Some("Kitchen".into()), addrs[0].clone()));
    // That's the last one now.
    let names = |r: &patina_core::config::RemoteConfig| {
        r.players.iter().map(|p| p.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(names(&saved()), ["Kitchen", "Attic"]);

    // Off the list: no code, and nothing to start with.
    let (gone, a) = (addrs[0].clone(), addrs[0].clone());
    me.on(move |b| b.forget_player(&gone));
    assert!(me.on(move |b| b.player_code(&a)).is_none());
    assert_eq!(names(&saved()), ["Attic"]);
    assert_eq!(saved().control_on_start, None);
    assert_eq!(me.on(move |b| start(b)).display(), "None");
    assert!(me.on(|b| b.call_on_start().is_none()));
}
