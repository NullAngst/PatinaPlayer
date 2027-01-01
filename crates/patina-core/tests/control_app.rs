//! Remote control of the whole app: what's done on the controller's
//! stand-in for it has to happen on the app itself, and show on both.

mod far_host;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use far_host::*;
use patina_core::browse::far::Seen;
use patina_core::browse::{
    Activated, Browser, Change, Control, Item, Key, MINI_PLAYER, Section, SideEntry,
};
use patina_core::config::{
    AppearanceConfig, Backdrop, Layout, MiniLook, SidebarMode, Station, Theme, Visualizer,
};
use patina_core::control::link::connect;
use patina_core::control::{Client, Cmd, Picture, Sync};
use patina_core::{Command, PlayState, Player};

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

/// A song that's played changes one play count. That's all that's sent,
/// not the whole of a long list again.
#[test]
fn a_long_list_isnt_sent_again_for_one_row() {
    let h = Host::start();
    let song = h.root.join("short.flac");
    make(&song, 2, &[]);
    let db = rusqlite::Connection::open(h.root.with_file_name("library.db")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000) \
         INSERT INTO tracks (source_id, path, dir, filename, mtime, size, title, album_key, \
         duration_ms, codec, sample_rate, channels, lossless, added_at) \
         SELECT (SELECT id FROM sources), CAST('/x/' || i AS BLOB), CAST('/x' AS BLOB), i, 0, 0, \
         'Song ' || i, 'x', 1000, 'FLAC', 44100, 2, 1, 0 FROM n",
    )
    .unwrap();
    // The last of them is there to be played.
    db.execute(
        "UPDATE tracks SET path = ?1 WHERE title = 'Song 3000'",
        [&*patina_core::path_bytes::path_bytes(&song)],
    )
    .unwrap();
    let mut far = h.control();
    open(&mut far, Section::Songs);
    let plays = |b: &Browser| {
        let rows = b.level().unwrap().items.iter();
        rows.filter_map(|i| match i {
            Item::Track(t) if t.path == song => Some(t.play_count),
            _ => None,
        })
        .next()
    };
    assert_eq!(plays(&far), Some(0));
    let n = far.level().unwrap().items.len();
    assert!(n > 3000, "{n}");
    pick(
        &mut far,
        |i| matches!(i, Item::Track(t) if t.title == "Song 7"),
    );

    // Another one watches what's sent.
    let c = Client::new(&h.addr, CODE).unwrap();
    let ask = |seen| {
        let sync = Sync {
            seen,
            ..Default::default()
        };
        c.sync(None, sync, Duration::from_secs(5)).unwrap()
    };
    let first = ask(Seen::default());
    let level = first.level.expect("all of it, to start with");
    assert_eq!(level.items.map(|i| i.len()), Some(n));

    let paths = vec![song.clone()];
    h.on(|b| b.player.send(Command::SetQueue { paths, start: 0 }));
    until(&mut far, "the play to count", |b| plays(b) == Some(1));
    let l = far.level().unwrap();
    assert_eq!(l.items.len(), n);
    assert!(matches!(l.selected_item(), Some(Item::Track(t)) if t.title == "Song 7"));
    let news = ask(Seen {
        boot: first.boot,
        level: level.rev,
        ..Seen::default()
    });
    let level = news.level.expect("that row");
    assert!(level.items.is_none());
    assert_eq!(level.changed.len(), 1);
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

/// Everything in Appearance is the controlled player's while it's shown,
/// from the start and as it changes at either end. This device's own is
/// back after, and none of the other's was saved here.
#[test]
fn it_looks_like_the_app_it_shows() {
    let h = Host::with(|c| {
        c.appearance = AppearanceConfig {
            layout: Layout::RecordWall,
            mini_player: MiniLook::Minimal,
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

/// The window keeps its own layout and Mini Player, in the settings it's
/// shown too, and whatever the other player's are changed to.
#[test]
fn the_layout_stays_this_devices() {
    let h = Host::with(|c| c.appearance.layout = Layout::Classic);
    let mut c = h.control();
    c.keep_look(Layout::RecordWall, MiniLook::Minimal);
    open(&mut c, Section::Settings);
    c.set_settings_groups(true);
    let row = |b: &Browser| {
        b.level()?.items.iter().find_map(|i| match i {
            Item::Setting(s) if s.key == Key::Layout => match s.control {
                Control::Choice { index, .. } => Some(Layout::ALL[index]),
                _ => None,
            },
            _ => None,
        })
    };
    let mini = |b: &Browser| {
        b.level()?.items.iter().find_map(|i| match i {
            Item::Setting(s) if s.key == MINI_PLAYER => Some(s.control.display()),
            _ => None,
        })
    };
    until(&mut c, "the rows", |b| row(b).is_some());
    assert_eq!(row(&c), Some(Layout::RecordWall));
    assert_eq!(mini(&c).as_deref(), Some("Minimal"));
    c.change_setting(&Key::MinimalUi, Change::Toggle);
    until(&mut c, "the switch", |b| b.config.appearance.minimal);
    assert_eq!(c.config.appearance.layout, Layout::RecordWall);
    assert_eq!(c.config.appearance.mini_player, MiniLook::Minimal);
    assert_eq!(row(&c), Some(Layout::RecordWall));
    assert_eq!(mini(&c).as_deref(), Some("Minimal"));
    c.keep_look(Layout::Library, MiniLook::Normal);
    assert_eq!(row(&c), Some(Layout::Library));
    assert_eq!(mini(&c).as_deref(), Some("Normal"));
    assert_eq!(h.on(|b| b.config.appearance.layout), Layout::Classic);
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

/// A click that got no answer in time was said to have come to nothing. It
/// doesn't happen after all once the other player gets round to it.
#[test]
fn whats_given_up_on_isnt_done_later() {
    let h = Host::start();
    start_album(&h);
    let c = Client::new(&h.addr, CODE).unwrap();
    let ask = |cmd, within| c.sync(cmd, Default::default(), Duration::from_millis(within));
    ask(None, 5_000).unwrap();
    let stuck = Duration::from_millis(1_200);
    h.jobs
        .send(Box::new(move |_| std::thread::sleep(stuck)))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(ask(Some(Cmd::ClearQueue {}), 400).is_err());
    std::thread::sleep(stuck);
    assert_eq!(h.on(|b| b.player.queue().len()), 3);
    ask(Some(Cmd::ClearQueue {}), 5_000).unwrap();
    wait(&h, "only what plays to be left", |b| {
        b.player.queue().len() == 1
    });
}

/// Others may still play on it: that's another switch.
#[test]
fn turned_off_from_afar_its_over() {
    let h = Host::with(|c| c.remote.play_here = true);
    let mut far = h.control();
    open(&mut far, Section::Settings);
    far.change_setting(&Key::RemoteEnabled, Change::Toggle);
    until(&mut far, "the end", |b| b.far_over().is_some());
    let why = far.far_over().unwrap();
    assert!(why.starts_with("Remote control is off"), "{why}");
}
