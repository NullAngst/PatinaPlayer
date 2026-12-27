//! Servers from the Browser's side, the way both apps use them: add one,
//! watch it sync into the views, edit its playlists, keep the queue on it,
//! remove it. Against the stand-in Navidrome in `common`. Needs `ffmpeg`.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{Flavor, Subsonic};
use patina_core::browse::{Browser, Item, Key, Note, Section, SettingsInfo, SideEntry, Startup};
use patina_core::config::Config;
use patina_core::library::Library;
use patina_core::remote::{RemoteService, ServerConfig, ServerState};
use patina_core::secrets::Secrets;
use patina_core::{Backend, Command, OutputConfig, Player, PlayerConfig};

struct Setup {
    _dir: tempfile::TempDir,
    b: Browser,
    config: std::path::PathBuf,
}

fn setup() -> Setup {
    setup_with(Vec::new(), "")
}

/// With these servers already there, and this password saved for them.
fn setup_with(servers: Vec<ServerConfig>, password: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "# servers test\n").unwrap();
    let secrets = Arc::new(Secrets::with(None, dir.path().join("secrets.toml")));
    for s in &servers {
        secrets.set(&s.secret_key(), &s.user, password).unwrap();
    }
    let player = Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        fade_ms: 0,
        ..Default::default()
    });
    let b = Browser::new(Startup {
        player,
        lib: Some(Library::open(&db).unwrap()),
        service: None,
        pod: None,
        remote: Some(RemoteService::start(&db, servers.clone(), secrets)),
        cache: None,
        mixes: None,
        level: None,
        scrobble: None,
        listenbrainz: None,
        config: Config {
            servers,
            ..Config::default()
        },
        settings_info: SettingsInfo {
            config_path: config.clone(),
            db_path: db,
            ..Default::default()
        },
    });
    Setup {
        _dir: dir,
        b,
        config,
    }
}

fn wait(b: &mut Browser, what: &str, mut f: impl FnMut(&mut Browser) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        b.poll();
        if f(b) {
            return;
        }
        if Instant::now() > deadline {
            let notes: Vec<Note> = b.take_notes();
            panic!(
                "timed out waiting for {what}; notes: {notes:?}; servers: {:?}",
                b.servers
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn names(b: &Browser) -> Vec<String> {
    b.level()
        .map(|l| {
            l.items
                .iter()
                .map(|i| match i {
                    Item::Album(a) => a.name.clone(),
                    Item::Track(t) => t.title.clone(),
                    Item::Playlist(p) => p.name.clone(),
                    Item::Station { station, .. } => station.name.clone(),
                    Item::Header(h) => format!("[{h}]"),
                    Item::Dir { name, .. } => name.clone(),
                    Item::Root { path, .. } => path.display().to_string(),
                    other => format!("{other:?}"),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_server_is_added_synced_used_and_removed() {
    let srv = Subsonic::start(Flavor::Navidrome, "listener", "pw", None);
    let Setup {
        _dir,
        mut b,
        config,
    } = setup();

    // A wrong password doesn't get saved.
    b.add_server("Home", &srv.url, "listener", "nope");
    wait(&mut b, "the refusal", |b| {
        b.take_notes()
            .iter()
            .any(|n| matches!(n, Note::Error(e) if e.contains("wrong user name or password")))
    });
    assert!(b.config.servers.is_empty());

    b.add_server("Home", &srv.url, "listener", "pw");
    wait(&mut b, "the sync", |b| {
        b.servers
            .iter()
            .any(|s| s.name == "Home" && s.state == ServerState::Ready && s.last_sync.is_some())
    });
    // Saved to the config, password not in it.
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("[[server]]") && text.contains("name = \"Home\""));
    assert!(!text.contains("pw\""));
    assert!(text.contains("# servers test"), "comments kept");
    assert_eq!(
        b.config.servers[0].kind,
        patina_core::remote::ServerKind::Subsonic
    );

    // The sidebar has its kind's page under Sources, and its songs are
    // in the views.
    assert!(
        b.sidebar
            .contains(&SideEntry::Section(Section::MusicServers))
    );
    assert!(!b.sidebar.iter().any(|e| matches!(
        e,
        SideEntry::Source {
            server: Some(_),
            ..
        }
    )));
    b.switch(Section::Albums);
    wait(&mut b, "albums", |b| names(b).len() == 2);
    assert_eq!(names(&b), vec!["Bleach", "Loveless"]);

    // Its station is in Radio, read-only.
    b.switch(Section::Radio);
    assert_eq!(names(&b), vec!["[On your servers]", "Server FM"]);

    // Settings doesn't have it any more: its Sources page does, with its
    // streaming choice.
    b.switch(Section::Settings);
    b.set_settings_groups(true);
    assert!(!b.level().unwrap().items.iter().any(|i| matches!(
        i,
        Item::Setting(s) if matches!(s.key, Key::Server(_) | Key::AddServer)
    )));
    b.switch(Section::MusicServers);
    let keys: Vec<Key> = b
        .level()
        .unwrap()
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Setting(s) => Some(s.key.clone()),
            _ => None,
        })
        .collect();
    assert!(keys.contains(&Key::Server("Home".into())));
    assert!(keys.contains(&Key::ServerStream("Home".into())));
    assert!(keys.contains(&Key::AddServer));
    b.change_setting(
        &Key::ServerStream("Home".into()),
        patina_core::browse::Change::Choose(2),
    );
    assert_eq!(
        b.config.servers[0].stream,
        patina_core::remote::StreamFormat::Opus
    );
    assert_eq!(b.config.servers[0].bitrate, 128);
    b.change_setting(
        &Key::ServerStream("Home".into()),
        patina_core::browse::Change::Choose(0),
    );

    // A playlist on the server, filled from a view.
    b.create_server_playlist("Home", "Road", &[]);
    wait(&mut b, "the new server playlist", |b| {
        b.playlists().iter().any(|p| p.name == "Road")
    });
    let road = b
        .playlists()
        .into_iter()
        .find(|p| p.name == "Road")
        .unwrap();
    assert_eq!(road.server.as_deref(), Some("Home"));
    b.switch(Section::Albums);
    b.select(0);
    assert!(matches!(
        b.activate(),
        patina_core::browse::Activated::Opened
    ));
    let paths = b.view_playlist_paths();
    assert_eq!(paths.len(), 3);
    b.add_to_playlist(road.id, &road.name, &paths);
    wait(&mut b, "the server to have the songs", |_| {
        srv.state
            .lock()
            .unwrap()
            .playlists
            .iter()
            .any(|p| p.name == "Road" && p.songs.len() == 3)
    });
    // Added to somewhere else since, which isn't known here yet: one more
    // goes to its end and leaves that be.
    srv.state.lock().unwrap().playlists[0]
        .songs
        .push("21".into());
    let loomer = b
        .lib
        .as_ref()
        .unwrap()
        .tracks_by_remote("Home", &["22".into()])
        .unwrap()
        .remove(0)
        .unwrap();
    b.add_to_playlist(road.id, &road.name, &[loomer.path]);
    wait(&mut b, "the server to have one more", |_| {
        let st = srv.state.lock().unwrap();
        st.playlists[0].songs == ["11", "12", "13", "21", "22"]
    });
    // Taking one out can be undone, until something else changes the list.
    b.switch(Section::Playlists);
    let at = names(&b).iter().position(|n| n == "Road").unwrap();
    b.select(at);
    b.activate();
    b.select(0);
    b.edit_playlist(true, 0);
    let there = |want: &[&str]| srv.state.lock().unwrap().playlists[0].songs == want;
    wait(&mut b, "one less", |_| there(&["12", "13", "21", "22"]));
    assert!(b.undo_offer().is_some());
    b.undo();
    wait(&mut b, "it back", |_| {
        there(&["11", "12", "13", "21", "22"])
    });
    b.select(0);
    b.edit_playlist(true, 0);
    b.move_playlist_item(0, 1);
    assert_eq!(b.undo_offer(), None);
    wait(&mut b, "the move", |_| there(&["13", "12", "21", "22"]));
    // Changed by another window: this one looks again first.
    let mut lib = Library::open(&_dir.path().join("lib.db")).unwrap();
    let items = lib.playlist_items(road.id).unwrap();
    let mut uris: Vec<Vec<u8>> = items.into_iter().map(|(u, _)| u).collect();
    uris.pop();
    lib.set_playlist_items(road.id, &uris).unwrap();
    b.take_notes();
    b.edit_playlist(true, 0);
    assert_eq!(names(&b).len(), 3, "as it is now, with nothing taken out");
    assert!(
        b.take_notes()
            .iter()
            .any(|n| matches!(n, Note::Info(m) if m.contains("changed in the meantime")))
    );
    b.switch(Section::Albums);
    // Local files can't go in a server playlist.
    b.add_to_playlist(
        road.id,
        &road.name,
        &[Path::new("/music/x.flac").to_path_buf()],
    );
    assert!(
        b.take_notes()
            .iter()
            .any(|n| matches!(n, Note::Info(m) if m.contains("Only songs from Home")))
    );

    // Playing the album saves the queue on the server.
    b.play_view(false);
    wait(&mut b, "the queue on the server", |_| {
        srv.state
            .lock()
            .unwrap()
            .queue
            .as_ref()
            .is_some_and(|q| q.0 == vec!["11", "12", "13"])
    });
    // And a queue saved elsewhere loads back in.
    srv.state.lock().unwrap().queue =
        Some((vec!["22".into(), "21".into()], Some("21".into()), 500));
    b.player.send(Command::ClearQueue);
    b.load_server_queue("Home");
    wait(&mut b, "the loaded queue", |b| {
        let q = b.player.queue();
        q.len() == 2
            && q.at(0)
                .is_some_and(|e| e.info.title.as_deref() == Some("Loomer"))
    });

    // Removing it takes its songs, playlists and password.
    b.remove_server("Home");
    wait(&mut b, "the songs to go", |b| {
        b.lib.as_ref().unwrap().track_count().unwrap() == 0
    });
    assert!(b.playlists().is_empty());
    assert!(b.config.servers.is_empty());
    assert!(
        !std::fs::read_to_string(&config)
            .unwrap()
            .contains("[[server]]")
    );
    let secrets = std::fs::read_to_string(_dir.path().join("secrets.toml")).unwrap_or_default();
    assert!(!secrets.contains("listener"), "{secrets}");
    b.player.send(Command::Quit);
}

/// Names are checked before the login, which can take a while. Two servers
/// of one name would make a config that can't be read again.
#[test]
fn a_server_added_twice_is_there_once() {
    let (one, two) = (
        Subsonic::start(Flavor::Navidrome, "user", "pw", None),
        Subsonic::start(Flavor::Navidrome, "user", "pw", None),
    );
    let Setup {
        _dir,
        mut b,
        config,
    } = setup();
    b.add_server("Nav", &one.url, "user", "pw");
    b.add_server("Nav", &one.url, "user", "pw");
    b.add_server("Nav", &two.url, "user", "pw");
    let mut said = Vec::new();
    wait(&mut b, "all three", |b| {
        said.extend(b.take_notes());
        b.config.servers.len() == 2
            && said
                .iter()
                .any(|n| matches!(n, Note::Info(t) if t.ends_with("is already added")))
    });
    let mut names: Vec<_> = b.config.servers.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Nav", "Nav 2"]);
    assert_eq!(Config::load_from(&config).unwrap().servers.len(), 2);
}

/// The password isn't in the config, so nothing there says it changed.
#[test]
fn a_new_password_is_used_at_once() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "new", None);
    let c = ServerConfig {
        name: "Nav".into(),
        url: srv.url.clone(),
        user: "user".into(),
        bitrate: 192,
        ..Default::default()
    };
    let Setup { _dir, mut b, .. } = setup_with(vec![c], "old");
    let state = |b: &Browser| b.servers.first().map(|s| s.state.clone());
    wait(&mut b, "the refusal", |b| {
        state(b) == Some(ServerState::BadLogin)
    });
    b.edit_server("Nav", "Nav", &srv.url, "user", Some("new"));
    wait(&mut b, "it to connect", |b| {
        state(b) == Some(ServerState::Ready)
    });
}

#[test]
fn sources_pages_hold_their_own_kind() {
    let Setup {
        _dir,
        mut b,
        config,
    } = setup();
    let url = common::serve(Arc::new(|r: &common::Request| match r.path.as_str() {
        "/status-json.xsl" => common::Response::json(serde_json::json!({"icestats": {
            "server_id": "Icecast 2.4.4",
            "source": {"listenurl": "http://localhost:8000/live", "server_name": "Live", "genre": "Jazz"}
        }})),
        _ => common::Response::not_found(),
    }));
    for s in Section::SOURCES {
        assert!(
            b.sidebar.contains(&SideEntry::Section(s)),
            "{s:?} in the sidebar"
        );
    }
    b.add_icecast("", &url);
    wait(&mut b, "the Icecast server", |b| {
        b.servers
            .iter()
            .any(|s| s.state == ServerState::Ready && !s.stations.is_empty())
    });
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("kind = \"icecast\""), "{text}");

    // Its page: the server, its stream under it, and the add button.
    b.switch(Section::Icecast);
    let items = &b.level().unwrap().items;
    assert!(
        items
            .iter()
            .any(|i| matches!(i, Item::Setting(s) if matches!(s.key, Key::Server(_))))
    );
    assert!(
        items
            .iter()
            .any(|i| matches!(i, Item::Setting(s) if s.key == Key::AddIcecast))
    );
    let station = items
        .iter()
        .find_map(|i| match i {
            Item::Station { station, .. } => Some(station.clone()),
            _ => None,
        })
        .expect("its stream on the page");
    assert_eq!(station.url, format!("{url}/live"));
    assert_eq!(station.name, "Live (Jazz)");
    // And in Radio.
    b.switch(Section::Radio);
    assert!(
        b.level()
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i, Item::Station { station: s, .. } if s.url == station.url))
    );

    // Plex: sign in or add by hand. Snapcast: the snapserver and its rooms.
    b.switch(Section::Plex);
    let keys: Vec<Key> = b
        .level()
        .unwrap()
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Setting(s) => Some(s.key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, vec![Key::PlexSignIn, Key::AddPlex]);
    b.switch(Section::Snapcast);
    assert!(
        b.level()
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i, Item::Setting(s) if s.key == Key::CastSnapcast))
    );
    // None of it in Settings.
    b.switch(Section::Settings);
    b.set_settings_groups(true);
    assert!(!b.level().unwrap().items.iter().any(|i| matches!(
        i,
        Item::Setting(s) if matches!(
            s.key,
            Key::Server(_) | Key::PlexSignIn | Key::AddIcecast | Key::CastSnapcast | Key::SnapRefresh
        )
    )));
}
