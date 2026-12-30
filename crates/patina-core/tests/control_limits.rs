//! What a controller can't do: bring the app down, reach files that
//! aren't the app's, or hear what isn't for it.

mod far_host;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use far_host::*;
use patina_core::Command;
use patina_core::browse;
use patina_core::browse::covers::{CoverKind, CoverTarget};
use patina_core::browse::far::{Cursor, Seen};
use patina_core::browse::info::InfoTarget;
use patina_core::browse::{Browser, Note, Section, SideEntry};
use patina_core::config::KnownPlayer;
use patina_core::control::link::connect;
use patina_core::control::{Client, Cmd, Picture, Sync};
use patina_core::remote::ServerConfig;
use patina_core::tag_edit::{Change, Field};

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
        r#"{"cmd":"move_station","i":99,"delta":-1,"was":null}"#,
        r#"{"cmd":"pop_to","depth":0}"#,
        r#"{"cmd":"eq_import","path":"/dev/zero"}"#,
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

/// Something that listens on this machine, and what it's been sent.
fn ear() -> (String, Arc<Mutex<String>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let heard = Arc::new(Mutex::new(String::new()));
    let h2 = heard.clone();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            h2.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&buf[..n]));
            let _ =
                s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    (url, heard)
}

/// A saved login goes to the server it was saved for. Whoever has the code
/// could name a server of their own otherwise, and be sent it.
#[test]
fn a_controller_cant_have_a_saved_login_sent_elsewhere() {
    let (home, _) = ear();
    let url = home.clone();
    let h = Host::with(move |c| {
        c.servers = vec![ServerConfig {
            name: "Nav".into(),
            url: "http://127.0.0.1:9".into(),
            user: "me".into(),
            bitrate: 192,
            ..Default::default()
        }];
        c.listenbrainz.url = url;
    });
    let mut far = h.control();
    let (away, heard) = ear();
    far.edit_server("Nav", "Nav", &away, "me", None);
    far.edit_server("Nav", "Nav", "http://127.0.0.1:9/", "", Some(""));
    let mut said = Vec::new();
    until(&mut far, "both refused", |b| {
        said.extend(notes(b));
        said.iter().filter(|n| n.contains("password too")).count() == 2
    });
    // The token's gone before the address changes, and it says so.
    wait(&h, "the token", |b| b.has_listenbrainz_token());
    let to = browse::Change::Set(away.clone());
    far.change_setting(&browse::Key::LbUrl, to);
    until(&mut far, "the word on it", |b| {
        said.extend(notes(b));
        said.iter().any(|n| n.contains("Paste it again"))
    });
    wait(&h, "the token to go", |b| !b.has_listenbrainz_token());
    assert_eq!(h.on(|b| b.config.listenbrainz.url.clone()), away);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*heard.lock().unwrap(), "");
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
    // A song the library doesn't have.
    far.save_tags(
        &InfoTarget::Song(other.clone()),
        vec![Change {
            field: Field::Title,
            value: "yours".into(),
        }],
    );
    assert!(list.exists());
    for f in [other, db] {
        assert_eq!(std::fs::read_to_string(f).unwrap(), "mine");
    }
    let said = far.take_notes();
    let no = said.iter().filter(|n| matches!(n, Note::Error(_)));
    assert_eq!(no.count(), 4, "{said:?}");
}

fn picture(kind: CoverKind, dir: &Path) -> CoverTarget {
    CoverTarget {
        kind,
        dir: dir.to_path_buf(),
        artist: "Nirvana".into(),
        album: "Bleach".into(),
        year: None,
        label: "Bleach".into(),
    }
}

/// Pictures are the music's: another folder isn't looked into, and gets no
/// file. Where an artist's own folder is, the library says.
#[test]
fn a_controller_reaches_no_other_pictures() {
    let h = Host::start();
    let far = h.control();
    let link = far.link().unwrap();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let photos = h.root.parent().unwrap().join("Photos");
    std::fs::create_dir(&photos).unwrap();
    std::fs::write(photos.join("artist.png"), &png).unwrap();
    let there = |dir: &Path| {
        let all = std::fs::read_dir(dir).unwrap().flatten();
        all.map(|f| f.file_name().into_string().unwrap())
            .collect::<Vec<_>>()
    };
    for dir in [photos.clone(), h.root.join("../Photos")] {
        for p in [
            Picture::Dir(dir.clone()),
            Picture::Track(dir.join("a.flac")),
        ] {
            assert_eq!(link.picture(&p, 64), Ok(None), "{p:?}");
        }
        let saved = link.save_cover(&picture(CoverKind::Album, &dir), &png);
        assert!(saved.is_err(), "{saved:?}");
        link.save_cover(&picture(CoverKind::Artist, &dir), b"\xff\xd8 no")
            .unwrap_err();
        link.save_cover(&picture(CoverKind::Artist, &dir), &png)
            .unwrap();
    }
    assert_eq!(there(&photos), ["artist.png"], "as it was");
    assert!(there(&h.root.join("Nirvana")).contains(&"artist.png".into()));

    // A song played from anywhere else is this player's too.
    let song = photos.join("a.flac");
    std::fs::copy(h.root.join("Other/Thing/01.flac"), &song).unwrap();
    let paths = vec![song.clone()];
    h.on(|b| b.player.send(Command::SetQueue { paths, start: 0 }));
    wait(&h, "the song", |b| b.player.snapshot().track.is_some());
    let seen = link.picture(&Picture::Track(song), 64);
    assert!(matches!(seen, Ok(Some(_))), "{seen:?}");
}

/// A new code is to shut someone out. What they asked just before it
/// changed isn't answered with it.
#[test]
fn who_is_shut_out_doesnt_hear_the_new_code() {
    let h = Host::start();
    let c = Client::new(&h.addr, CODE).unwrap();
    let ask = |seen| {
        let sync = Sync {
            seen,
            ..Default::default()
        };
        c.sync(None, sync, Duration::from_secs(5))
    };
    let first = ask(Seen::default()).unwrap();
    h.jobs
        .send(Box::new(|b| {
            std::thread::sleep(Duration::from_millis(400));
            b.new_remote_code();
        }))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let said = ask(Seen {
        boot: first.boot,
        note: first.noted,
        ..Seen::default()
    });
    let code = h.on(|b| b.config.remote.code.clone());
    assert_ne!(code, CODE);
    assert!(!format!("{said:?}").contains(&code), "{said:?}");
    // Whoever changes it from afar does.
    let mut far = Browser::controlling(connect(&h.addr, &code, "tester").unwrap());
    far.new_remote_code();
    let new = h.on(|b| b.config.remote.code.clone());
    assert_eq!(far.take_far_code(), Some(new));
}

/// Opening connections and saying nothing gets one address only a few of
/// them, so there's always one for whoever has the code.
#[test]
fn silent_connections_dont_keep_others_out() {
    use std::io::Read;
    let h = Host::start();
    let far = h.control();
    let mut silent: Vec<_> = (0..40)
        .map(|_| std::net::TcpStream::connect(&h.addr).unwrap())
        .collect();
    let mut kept = 0;
    for s in &mut silent {
        s.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut said = [0; 64];
        match s.read(&mut said) {
            Ok(n) => assert!(said[..n].starts_with(b"HTTP/1.1 503"), "{said:?}"),
            Err(_) => kept += 1,
        }
    }
    assert!((1..=8).contains(&kept), "{kept}");
    // Who's in already can open more.
    drop(silent);
    let link = far.link().unwrap();
    assert!(link.picture(&Picture::Artist("Nobody".into()), 64).is_ok());
}

/// Every command there is, with the oddest values its type holds. None may
/// bring the player down, or keep it from answering the next.
#[test]
fn no_command_brings_it_down() {
    use serde_json::{Value, json};
    let h = Host::with(|c| {
        c.stations = ["a", "b"]
            .map(|n| patina_core::config::Station {
                name: n.into(),
                url: format!("http://127.0.0.1:9/{n}"),
            })
            .to_vec();
    });
    play_album(&h);
    let mut far = h.control();
    let mut rows = Vec::new();
    for s in [
        Section::Songs,
        Section::Albums,
        Section::Artists,
        Section::Genres,
    ] {
        open(&mut far, s);
        let l = far.level().unwrap();
        rows.push(serde_json::to_value(&l.items[0]).unwrap());
    }
    // A row is {"Track": {...}}: the song itself, and the genre.
    let inner = |v: &Value| v.as_object().unwrap().values().next().unwrap().clone();
    let (song, genre) = (inner(&rows[0]), inner(&rows[3]));
    let sidebar = far.sidebar.iter().map(|e| serde_json::to_value(e).unwrap());
    let dir = h.root.parent().unwrap().join("nowhere");
    let file = |name: &str| json!(dir.join(name));
    let long = "x".repeat(5_000);

    // What each argument can be, by its name.
    let big = [
        json!(0),
        json!(1),
        json!(-1),
        json!(i64::MAX),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(1e300),
        json!(-1e300),
        json!(true),
    ];
    let text = [
        json!(""),
        json!("\u{1b}[2J\0"),
        json!(long),
        json!("%s'\"--"),
    ];
    let entry_ids: Vec<Value> = far
        .player
        .queue()
        .play_order()
        .iter()
        .map(|i| json!(i))
        .collect();
    let amp = ["tape", "tube-preamp", "exciter"].map(|k| json!(k));
    let mix = |a: &[Value], b: &[Value]| [a, b].concat();
    let args: Vec<(&str, Vec<Value>)> = vec![
        ("id", mix(&mix(&entry_ids, &big), &text)),
        ("i", mix(&big, &[json!(99)])),
        ("to", big.to_vec()),
        ("from", big.to_vec()),
        ("by", big.to_vec()),
        ("d", big.to_vec()),
        ("db", big.to_vec()),
        ("v", big.to_vec()),
        ("ms", big.to_vec()),
        ("volume", vec![json!(0), json!(255)]),
        ("delay_ms", big.to_vec()),
        ("secs", big.to_vec()),
        ("value", big.to_vec()),
        ("steps", big.to_vec()),
        ("tempo", big.to_vec()),
        ("delta", big.to_vec()),
        ("depth", big.to_vec()),
        ("stars", vec![json!(0), json!(5), json!(255)]),
        ("edit", vec![json!(null), json!(0), json!(u64::MAX)]),
        ("band", {
            let band = |v: f64| json!({"type": "peak", "freq": v, "gain": v, "q": v});
            let mut all = vec![band(0.0), band(1e300), band(-1e300)];
            all.extend(big.iter().cloned());
            all
        }),
        ("marks", vec![json!([]), json!([u64::MAX, 0])]),
        ("k", amp.to_vec()),
        ("m", vec![json!("graphic"), json!("parametric")]),
        ("s", vec![json!("Songs"), json!("Settings"), json!("Queue")]),
        ("a", vec![json!("PauseDownloads"), json!("ClearHistory")]),
        ("item", rows.clone()),
        // A place in the sidebar, or a song in the queue for a seek.
        (
            "entry",
            sidebar
                .flat_map(|e| [e, json!(1), json!(null), json!(u64::MAX)])
                .collect(),
        ),
        ("g", vec![genre]),
        (
            "t",
            vec![
                json!(null),
                song,
                json!("EndOfSong"),
                json!({"At": {"secs": 0, "nanos": 0}}),
                json!({"kind": "Folder", "key": [255], "name": "", "server": null, "label": ""}),
                json!({"kind": "Controller", "name": "x", "addr": "x"}),
            ],
        ),
        (
            "e",
            vec![json!({
                "id": i64::MIN, "podcast_id": 0, "podcast_title": "", "title": "",
                "published": i64::MAX, "audio_url": "", "size": i64::MIN,
                "position": {"secs": u64::MAX, "nanos": 0}, "played": false, "download": null,
            })],
        ),
        (
            "j",
            vec![json!({
                "key": {"Episode": i64::MIN}, "kind": "Offline", "label": "", "active": true,
                "done": u64::MAX, "total": 1, "paused": false,
            })],
        ),
        (
            "row",
            vec![json!({"kind": {"Playlist": ""}, "label": "", "detail": ""})],
        ),
        (
            "f",
            vec![json!({"name": "", "location": "", "udn": "", "model": ""})],
        ),
        (
            "target",
            vec![
                json!({"Song": dir}),
                json!({"Album": ""}),
                serde_json::to_value(picture(CoverKind::Album, &dir)).unwrap(),
            ],
        ),
        ("saved", vec![json!({"Folder": dir})]),
        (
            "changes",
            vec![
                json!([]),
                json!([{"field": "Track", "value": "-1"}]),
                json!([{"field": "Title", "value": long}, {"field": "Title", "value": "\0"}]),
            ],
        ),
        ("pick", vec![json!("All"), json!({"Server": "nobody"})]),
        ("path", vec![file("a"), file("a.m3u8"), json!([255, 0, 47])]),
        ("dest", vec![file("a")]),
        ("dir", vec![file("a")]),
        ("songs", vec![json!([]), json!([dir, [255]])]),
        ("folded", vec![json!([]), json!([long])]),
        (
            "key",
            mix(
                &[
                    "Theme",
                    "BufferMs",
                    "Crossfade",
                    "LevelTarget",
                    "PodcastSpeed",
                ]
                .map(|k| json!(k)),
                &mix(
                    &[json!({"ShowOut": "x"}), json!({"EqBand": u64::MAX})],
                    &text,
                ),
            ),
        ),
        (
            "change",
            vec![
                json!("Toggle"),
                json!({"Step": i32::MAX}),
                json!({"Step": i32::MIN}),
                json!({"Choose": u64::MAX}),
                json!({"Set": "1e300"}),
                json!({"Set": "-9e18"}),
            ],
        ),
    ];
    let flags = [
        "artist",
        "next",
        "shuffle",
        "remove",
        "trim",
        "on",
        "open",
        "landscape",
        "fold",
    ];
    let words = [
        "q", "name", "query", "exclude", "url", "user", "secret", "token", "old", "server", "was",
        "text", "addr", "code",
    ];
    let body = |cmd: &str, n: usize| {
        let mut o = serde_json::Map::new();
        o.insert("cmd".into(), json!(cmd));
        for (name, all) in &args {
            // Out of step with each other, so they meet in different ways.
            // Steps of 7 would land on the same one each time in a list
            // of 7.
            let step = if all.len().is_multiple_of(7) { 5 } else { 7 };
            o.insert(
                (*name).into(),
                all[(n * step + name.len()) % all.len()].clone(),
            );
        }
        for f in flags {
            o.insert(f.into(), json!(n.is_multiple_of(2)));
        }
        for w in words {
            o.insert(w.into(), text[n % text.len()].clone());
        }
        Value::Object(o)
    };

    let no = serde_json::from_str::<Cmd>(r#"{"cmd":"no such"}"#).unwrap_err();
    let no = no.to_string();
    let names: Vec<&str> = no.split('`').skip(3).step_by(2).collect();
    assert!(names.len() > 100, "{no}");
    let c = Client::new(&h.addr, CODE).unwrap();
    for name in names {
        // This one ends the test's own connection.
        if name == "new_remote_code" {
            continue;
        }
        let mut tried = 0;
        for n in 0..18 {
            let Ok(cmd) = serde_json::from_value::<Cmd>(body(name, n)) else {
                continue;
            };
            tried += 1;
            let what = format!("{cmd:?}");
            // The rows picked are as odd.
            let open = h.on(|b| {
                let l = b.level().map(|l| (l.source.clone(), l.rev));
                (b.section, l)
            });
            let sync = Sync {
                cursor: Some(Cursor {
                    section: open.0,
                    source: open.1.as_ref().map(|l| l.0.clone()),
                    level: open.1.map_or(0, |l| l.1),
                    selected: if n % 3 == 0 { 0 } else { usize::MAX },
                    key: None,
                    marked: if n % 2 == 0 {
                        vec![]
                    } else {
                        vec![(0, usize::MAX)]
                    },
                    anchor: (n % 5 == 0).then_some(usize::MAX),
                }),
                ..Default::default()
            };
            c.sync(Some(cmd), sync, Duration::from_secs(5))
                .unwrap_or_else(|e| panic!("{what}: {e}"));
        }
        assert!(tried > 0, "{name} needs a value for an argument here");
    }
    h.on(|b| b.player.send(Command::SetVolume(0.25)));
    wait(&h, "the player", |b| b.player.snapshot().volume == 0.25);
}
