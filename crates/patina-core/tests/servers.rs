//! The Subsonic and Ampache clients and the sync into the index, against
//! the stand-in servers in `common`. Needs the `ffmpeg` command.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use common::{Ampache, Flavor, Subsonic};
use patina_core::library::Library;
use patina_core::remote::service::Job;
use patina_core::remote::{
    self, Client, RemoteError, RemoteEvent, RemoteService, ServerConfig, ServerKind, ServerState,
    ServerStatus, StreamFormat, sync,
};
use patina_core::secrets::Secrets;

fn cfg(name: &str, url: &str, user: &str, kind: ServerKind) -> ServerConfig {
    ServerConfig {
        name: name.into(),
        url: url.into(),
        user: user.into(),
        kind,
        stream: StreamFormat::Raw,
        bitrate: 192,
        udn: String::new(),
        extras: false,
    }
}

fn sync_all(lib: &mut Library, name: &str, kind: ServerKind, c: &dyn Client) -> sync::SyncStats {
    let s = sync::sync_library(
        lib,
        name,
        kind,
        c,
        false,
        &|_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    sync::sync_playlists(lib, name, kind, c).unwrap();
    s
}

#[test]
fn wrong_passwords_are_told_apart_from_dead_servers() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let bad = remote::connect(&cfg("A", &srv.url, "user", ServerKind::Subsonic), "nope");
    assert_eq!(bad.err(), Some(RemoteError::Auth));
    let dead = remote::connect(
        &cfg("B", "http://127.0.0.1:9", "user", ServerKind::Subsonic),
        "pw",
    );
    assert!(matches!(dead.err(), Some(RemoteError::Http(_))));
    let amp = Ampache::start("user", "pw");
    let bad = remote::connect(&cfg("C", &amp.url, "user", ServerKind::Ampache), "nope");
    assert_eq!(bad.err(), Some(RemoteError::Auth));
}

#[test]
fn the_kind_of_server_is_found_by_logging_in() {
    let nd = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let (kind, info) = remote::detect(&nd.url, "user", "pw").unwrap();
    assert_eq!(kind, ServerKind::Subsonic);
    assert_eq!(info.product, "Navidrome 0.58.0");
    assert!(info.open_subsonic);
    let amp = Ampache::start("user", "pw");
    let (kind, info) = remote::detect(&format!("{}/", amp.url), "user", "pw").unwrap();
    assert_eq!(kind, ServerKind::Ampache);
    assert_eq!(info.product, "Ampache 6.6.0");
    // Ampache that says no is a wrong password, not "maybe Subsonic".
    assert_eq!(
        remote::detect(&amp.url, "user", "nope").err(),
        Some(RemoteError::Auth)
    );
}

#[test]
fn api_keys_work_where_the_server_offers_them() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", Some("KEY123"));
    let c = remote::connect(&cfg("K", &srv.url, "", ServerKind::Subsonic), "KEY123").unwrap();
    assert_eq!(c.albums().unwrap().len(), 2);
    let calls = srv.state.lock().unwrap().calls.clone();
    assert!(calls.contains(&"getAlbumList2".to_string()));
}

#[test]
fn navidrome_syncs_whole_then_only_what_changed() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Home", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();

    let s = sync_all(&mut lib, "Home", ServerKind::Subsonic, c.as_ref());
    assert_eq!((s.albums, s.added), (2, 5));
    let albums = lib.albums(Default::default()).unwrap();
    assert_eq!(albums.len(), 2);
    let bleach = albums.iter().find(|a| a.name == "Bleach").unwrap();
    assert_eq!((bleach.artist.as_str(), bleach.track_count), ("Nirvana", 3));
    // Folders come from the paths Navidrome makes up from the tags.
    let root = remote::root("Home");
    let top: Vec<String> = lib
        .folder(&root)
        .unwrap()
        .into_iter()
        .map(|e| match e {
            patina_core::library::DirEntry::Dir { name, .. } => name,
            patina_core::library::DirEntry::Track(t) => t.title,
        })
        .collect();
    assert_eq!(top, vec!["My Bloody Valentine", "Nirvana"]);
    let t = lib
        .track_by_path(&root.join("Nirvana/Bleach/01 - Blew.flac"))
        .unwrap()
        .unwrap();
    assert_eq!(t.remote_id.as_deref(), Some("11"));
    assert_eq!(
        (t.sample_rate, t.bits, t.codec.as_str()),
        (44100, Some(16), "FLAC")
    );
    let info = t.to_info();
    assert_eq!(info.remote.as_ref().map(|r| r.id.as_str()), Some("11"));
    assert!(
        info.location().is_none(),
        "nothing for FFmpeg to open directly"
    );

    // Nothing changed: the album list is read, no album is fetched.
    let before = srv.state.lock().unwrap().count("getAlbum");
    let s = sync_all(&mut lib, "Home", ServerKind::Subsonic, c.as_ref());
    assert_eq!(s.albums, 0);
    assert_eq!(srv.state.lock().unwrap().count("getAlbum"), before);

    // A song added to Loveless, and Bleach gone from the server.
    {
        let mut st = srv.state.lock().unwrap();
        let mut extra = st.albums[1].songs[0].clone();
        extra.id = "23".into();
        extra.title = "When You Sleep".into();
        extra.track = 3;
        st.albums[1].songs.push(extra);
        st.albums.remove(0);
    }
    let s = sync_all(&mut lib, "Home", ServerKind::Subsonic, c.as_ref());
    assert_eq!(s.albums, 1, "only the changed album is fetched");
    assert_eq!((s.added, s.removed), (1, 3));
    assert_eq!(lib.albums(Default::default()).unwrap().len(), 1);
    assert!(lib.track_by_path(&t.path).unwrap().is_none());
}

#[test]
fn a_server_that_lists_nothing_keeps_its_songs_here() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Mt", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    // One that never had any is simply empty.
    let albums = std::mem::take(&mut srv.state.lock().unwrap().albums);
    sync_all(&mut lib, "Mt", ServerKind::Subsonic, c.as_ref());
    srv.state.lock().unwrap().albums = albums;
    sync_all(&mut lib, "Mt", ServerKind::Subsonic, c.as_ref());
    // Its music folder isn't mounted.
    srv.state.lock().unwrap().albums.clear();
    let r = sync::sync_library(
        &mut lib,
        "Mt",
        ServerKind::Subsonic,
        c.as_ref(),
        false,
        &|_, _| {},
        &AtomicBool::new(false),
    );
    assert!(matches!(r, Err(sync::SyncError::Empty)));
    assert_eq!(lib.track_count().unwrap(), 5);
}

#[test]
fn an_album_the_server_fails_on_doesnt_hold_up_the_rest() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Hf", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let broken = |n| {
        let mut st = srv.state.lock().unwrap();
        st.broken.insert("getAlbum".into(), (500, n));
    };
    broken(1);
    let s = sync_all(&mut lib, "Hf", ServerKind::Subsonic, c.as_ref());
    assert_eq!((s.albums, s.added), (1, 2), "the second one came");
    // The other one is asked for again.
    let s = sync_all(&mut lib, "Hf", ServerKind::Subsonic, c.as_ref());
    assert_eq!((s.albums, s.added), (1, 3));
}

#[test]
fn songs_keep_their_place_when_their_album_gets_a_new_id() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Mv", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    sync_all(&mut lib, "Mv", ServerKind::Subsonic, c.as_ref());
    let row = |lib: &Library, id: &str| {
        let rows = lib.tracks_by_remote("Mv", &[id.to_string()]).unwrap();
        rows.into_iter().next().unwrap()
    };
    let before = row(&lib, "11").unwrap();
    {
        let mut st = srv.state.lock().unwrap();
        st.albums[0].id = "9".into();
        // And one song that's new to it, by its id.
        st.albums[0].songs[1].id = "99".into();
    }
    sync_all(&mut lib, "Mv", ServerKind::Subsonic, c.as_ref());
    assert_eq!(lib.track_count().unwrap(), 5);
    // The same row, so its date and its plays.
    assert_eq!(row(&lib, "11").unwrap().id, before.id);
    let new = row(&lib, "99").unwrap();
    assert!(
        new.path.ends_with("02 - Floyd the Barber.flac"),
        "{:?}",
        new.path
    );
    assert!(row(&lib, "12").is_none());
}

#[test]
fn a_server_renamed_while_it_syncs_gets_no_songs_under_its_old_name() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Rn", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let mut lib = Library::open(&db).unwrap();
    let r = sync::sync_library(
        &mut lib,
        "Rn",
        ServerKind::Subsonic,
        c.as_ref(),
        false,
        // Between the list of albums and the first one's songs.
        &|_, _| {
            let mut lib = Library::open(&db).unwrap();
            remote::rename_source(&mut lib, "Rn", "Rn 2").unwrap();
        },
        &AtomicBool::new(false),
    );
    assert!(matches!(r, Err(sync::SyncError::Cancelled)));
    assert_eq!(lib.track_count().unwrap(), 0);
}

/// A list read page by page skips an album when one before it is removed
/// meanwhile. That's no reason to forget its songs.
#[test]
fn an_album_that_slips_between_two_pages_stays() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = cfg("Slip", &srv.url, "user", ServerKind::Subsonic);
    let c = remote::connect(&c, "pw").unwrap();
    let mut lib = Library::open_in_memory().unwrap();
    sync_all(&mut lib, "Slip", ServerKind::Subsonic, c.as_ref());
    let had = lib.track_count().unwrap();
    let id = srv.state.lock().unwrap().albums[0].id.clone();
    srv.state.lock().unwrap().slips = Some(id);
    let s = sync_all(&mut lib, "Slip", ServerKind::Subsonic, c.as_ref());
    assert_eq!((s.removed, lib.track_count().unwrap()), (0, had));
    // One that's really gone goes.
    srv.state.lock().unwrap().albums.remove(0);
    let s = sync_all(&mut lib, "Slip", ServerKind::Subsonic, c.as_ref());
    assert!(s.removed > 0 && lib.track_count().unwrap() < had);
}

#[test]
fn a_server_that_sends_the_same_page_for_ever_is_read_once() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    {
        let mut s = srv.state.lock().unwrap();
        s.no_offset = true;
        let one = s.albums[0].clone();
        s.albums = (0..700)
            .map(|n| common::MAlbum {
                id: format!("al{n}"),
                ..one.clone()
            })
            .collect();
    }
    let c = cfg("Loop", &srv.url, "user", ServerKind::Subsonic);
    let c = remote::connect(&c, "pw").unwrap();
    assert_eq!(c.albums().unwrap().len(), 500);
    assert_eq!(srv.state.lock().unwrap().count("getAlbumList2"), 2);
}

/// The login is in the address of a request, and a browser would tell the
/// next server where it came from.
#[test]
fn a_server_that_sends_us_on_doesnt_pass_on_the_login() {
    use std::io::{Read, Write};
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let h2 = heard.clone();
    let there = common::serve(Arc::new(move |r: &common::Request| {
        h2.lock().unwrap().push(format!("{:?}", r.headers));
        common::Response::not_found()
    }));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.read(&mut [0u8; 8192]);
            let _ = write!(
                s,
                "HTTP/1.1 302 Found\r\nLocation: {there}/\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n"
            );
        }
    });
    let r = remote::connect(&cfg("On", &url, "user", ServerKind::Subsonic), "pw");
    assert!(r.is_err());
    let heard = heard.lock().unwrap();
    assert!(!heard.is_empty(), "it went where it was sent");
    assert!(!heard.iter().any(|h| h.contains("referer")), "{heard:?}");
}

/// The server threads, with one server and its password.
fn service(dir: &std::path::Path, c: &ServerConfig) -> RemoteService {
    Library::open(&dir.join("lib.db")).unwrap();
    let secrets = dir.join("secrets.toml");
    common::write_secret(&secrets, &c.secret_key(), &c.user, "pw");
    RemoteService::start(
        &dir.join("lib.db"),
        vec![c.clone()],
        Arc::new(Secrets::with(None, secrets)),
    )
}

fn first(s: &RemoteService) -> Option<ServerStatus> {
    s.statuses().into_iter().next()
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_server_edited_while_it_syncs_stays_connected() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    srv.state.lock().unwrap().album_pause = Duration::from_millis(400);
    let dir = tempfile::tempdir().unwrap();
    let mut c = cfg("Ed", &srv.url, "user", ServerKind::Subsonic);
    let s = service(dir.path(), &c);
    wait_for("the sync to start", || {
        first(&s).is_some_and(|s| matches!(s.state, ServerState::Syncing { total: 2, .. }))
    });
    c.stream = StreamFormat::Opus;
    s.set_servers(vec![c]);
    let connected = || remote::registry().client("Ed").ok();
    wait_for("the edited one", || {
        connected().is_some_and(|c| c.stream_setting().0 == StreamFormat::Opus)
    });
    let done = Instant::now() + Duration::from_secs(2);
    while Instant::now() < done {
        assert!(connected().is_some(), "the old thread took it down");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(first(&s).unwrap().state, ServerState::Ready);
}

#[test]
fn a_playlist_cut_off_halfway_is_sent_again() {
    let srv = Ampache::start("user", "pw");
    let dir = tempfile::tempdir().unwrap();
    let c = cfg("Cut", &srv.url, "user", ServerKind::Ampache);
    let s = service(dir.path(), &c);
    wait_for("the sync", || {
        first(&s).is_some_and(|s| s.state == ServerState::Ready && s.last_sync.is_some())
    });
    let songs = ["11", "12", "13"].map(String::from).to_vec();
    s.job(
        "Cut",
        Job::CreatePlaylist {
            name: "Mix".into(),
            songs: songs.clone(),
        },
    );
    let on_server = || {
        let st = srv.state.lock().unwrap();
        st.playlists
            .first()
            .map(|p| (p.id.clone(), p.songs.clone()))
    };
    wait_for("the list", || on_server().is_some_and(|p| p.1.len() == 3));
    let id = on_server().unwrap().0;
    // It empties the list, and can't fill it.
    srv.state
        .lock()
        .unwrap()
        .broken
        .insert("playlist_add_song".into(), (502, 1));
    let want = vec!["13".to_string(), "11".into()];
    s.job(
        "Cut",
        Job::ReplacePlaylist {
            id,
            songs: want.clone(),
            was: songs,
        },
    );
    wait_for("the trouble", || {
        s.events()
            .try_iter()
            .any(|e| matches!(e, RemoteEvent::Error(_)))
    });
    assert_ne!(on_server().unwrap().1, want);
    s.sync(None);
    wait_for("the list again", || on_server().unwrap().1 == want);
}

fn ready(s: &RemoteService) -> bool {
    first(s).is_some_and(|s| s.state == ServerState::Ready && s.last_sync.is_some())
}

/// A server with a playlist of three songs on it, synced.
fn with_a_playlist(name: &str, dir: &std::path::Path) -> (Subsonic, RemoteService, String) {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = cfg(name, &srv.url, "user", ServerKind::Subsonic);
    let songs = ["11", "12", "13"].map(String::from).to_vec();
    let id = remote::connect(&c, "pw")
        .unwrap()
        .create_playlist("Mix", &songs)
        .unwrap();
    let s = service(dir, &c);
    wait_for("the sync", || ready(&s));
    (srv, s, id)
}

fn songs_here(dir: &std::path::Path) -> Vec<String> {
    let lib = Library::open(&dir.join("lib.db")).unwrap();
    let id = lib.playlists().unwrap()[0].id;
    let items = lib.playlist_items(id).unwrap();
    items
        .iter()
        .map(|(u, _)| {
            String::from_utf8_lossy(u)
                .rsplit_once('#')
                .unwrap()
                .1
                .into()
        })
        .collect()
}

#[test]
fn a_playlist_somebody_else_changed_isnt_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let (srv, s, id) = with_a_playlist("Shared", dir.path());
    // Added there, and not known here yet.
    srv.state.lock().unwrap().playlists[0]
        .songs
        .push("21".into());
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let list = lib.playlists().unwrap()[0].id;
    lib.set_playlist_items(list, &[]).unwrap();
    s.job(
        "Shared",
        Job::ReplacePlaylist {
            id,
            songs: vec!["12".into(), "13".into()],
            was: vec!["11".into(), "12".into(), "13".into()],
        },
    );
    let all = ["11", "12", "13", "21"];
    wait_for("the list as it is there", || songs_here(dir.path()) == all);
    assert_eq!(srv.state.lock().unwrap().playlists[0].songs, all);
    assert!(
        s.events()
            .try_iter()
            .any(|e| matches!(e, RemoteEvent::Error(e) if e.contains("changed on Shared")))
    );
}

/// Changed while the server is away: it gets the change once it's back,
/// along with the plays and hearts that waited.
#[test]
fn what_a_server_missed_reaches_it_when_its_back() {
    let dir = tempfile::tempdir().unwrap();
    let (srv, s, id) = with_a_playlist("Away", dir.path());
    srv.state
        .lock()
        .unwrap()
        .broken
        .insert("ping".into(), (502, u32::MAX));
    s.check("Away");
    wait_for("it to go away", || {
        first(&s).is_some_and(|s| matches!(s.state, ServerState::Offline(_)))
    });
    let was = ["11", "12", "13"].map(String::from).to_vec();
    s.job(
        "Away",
        Job::AddToPlaylist {
            id: id.clone(),
            songs: vec!["21".into()],
        },
    );
    let mut with_new = was.clone();
    with_new.push("21".into());
    let want = vec!["21".to_string(), "13".into()];
    s.job(
        "Away",
        Job::ReplacePlaylist {
            id,
            songs: want.clone(),
            was: with_new,
        },
    );
    let song = |id: &str| remote::RemoteRef {
        server: "Away".into(),
        id: id.into(),
        episode: false,
    };
    let db = Some(dir.path().join("lib.db"));
    use patina_core::library::server_waiting::Told;
    remote::tell::tell(db.clone(), song("11"), Told::Played(1_700_000_000));
    remote::tell::tell(db.clone(), song("12"), Told::Hearted(true));
    let lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let waiting = || lib.waiting_for_server("Away").unwrap().len();
    wait_for("both to wait", || waiting() == 2);
    // Saved every half minute without being asked: nothing to say about it.
    s.events().try_iter().for_each(drop);
    s.job(
        "Away",
        Job::SaveQueue {
            ids: was,
            current: None,
            pos: Duration::ZERO,
        },
    );
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !s.events()
            .try_iter()
            .any(|e| matches!(e, RemoteEvent::Error(_)))
    );

    srv.state.lock().unwrap().broken.clear();
    s.sync(None);
    wait_for("the list", || {
        srv.state.lock().unwrap().playlists[0].songs == want
    });
    wait_for("the rest", || waiting() == 0);
    let st = srv.state.lock().unwrap();
    assert_eq!(st.reports, [("11".to_string(), true)]);
    assert_eq!(st.stars, [("12".to_string(), true)]);
}

/// A server that says no to a change: the list here is what it has.
#[test]
fn a_playlist_change_thats_refused_is_undone_here() {
    let dir = tempfile::tempdir().unwrap();
    let (srv, s, id) = with_a_playlist("No", dir.path());
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let list = lib.playlists().unwrap()[0].id;
    lib.rename_playlist(list, "Other").unwrap();
    lib.set_playlist_items(list, &[]).unwrap();
    srv.state
        .lock()
        .unwrap()
        .broken
        .insert("updatePlaylist".into(), (500, 1));
    s.job(
        "No",
        Job::RenamePlaylist {
            id,
            name: "Other".into(),
        },
    );
    wait_for("the list as it is there", || {
        lib.playlists().unwrap()[0].name == "Mix" && songs_here(dir.path()).len() == 3
    });
}

#[test]
fn gonic_quirks_sync_the_same() {
    let srv = Subsonic::start(Flavor::Gonic, "user", "pw", None);
    let c = remote::connect(&cfg("G", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    assert_eq!(c.info().product, "gonic 0.16.4");
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let s = sync_all(&mut lib, "G", ServerKind::Subsonic, c.as_ref());
    assert_eq!(s.added, 5);
    // Gonic's real paths, and its prefixed ids.
    let t = lib
        .track_by_path(&remote::root("G").join("MBV/Loveless/02 Loomer.flac"))
        .unwrap()
        .unwrap();
    assert_eq!(t.remote_id.as_deref(), Some("tr-22"));
    assert_eq!(
        t.album_artist.as_deref(),
        Some("My Bloody Valentine"),
        "from the album"
    );
    let rows = lib
        .tracks_by_remote("G", &["tr-11".into(), "tr-99".into()])
        .unwrap();
    assert!(rows[0].is_some() && rows[1].is_none());
}

#[test]
fn playlists_round_trip_through_the_server() {
    for flavor in [Flavor::Navidrome, Flavor::Gonic] {
        let srv = Subsonic::start(flavor, "user", "pw", None);
        let c = remote::connect(&cfg("P", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
        let ids: Vec<String> = srv.state.lock().unwrap().albums[0]
            .songs
            .iter()
            .map(|s| s.id.clone())
            .collect();
        // Long lists go in a POST on Navidrome, in pieces on Gonic.
        let many: Vec<String> = ids.iter().cycle().take(400).cloned().collect();
        let id = c.create_playlist("Mix", &many).unwrap();
        assert_eq!(srv.state.lock().unwrap().playlists[0].songs.len(), 400);
        c.replace_playlist(&id, &ids[..1]).unwrap();
        c.add_to_playlist(&id, &ids[1..2]).unwrap();
        assert_eq!(srv.state.lock().unwrap().playlists[0].songs, ids[..2]);
        c.rename_playlist(&id, "Mix 2").unwrap();
        let lists = c.playlists().unwrap();
        assert_eq!((lists[0].name.as_str(), lists[0].song_count), ("Mix 2", 2));
        assert!(!lists[0].readonly);

        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
        sync_all(&mut lib, "P", ServerKind::Subsonic, c.as_ref());
        let pl = lib.playlists().unwrap();
        assert_eq!(pl.len(), 1);
        assert_eq!(pl[0].server.as_deref(), Some("P"));
        let items = lib.playlist_items(pl[0].id).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].1.as_ref().unwrap().title, "Blew");

        c.delete_playlist(&id).unwrap();
        sync::sync_playlists(&mut lib, "P", ServerKind::Subsonic, c.as_ref()).unwrap();
        assert!(lib.playlists().unwrap().is_empty());
    }
}

#[test]
fn radio_podcasts_queue_and_bookmarks() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let c = remote::connect(&cfg("Q", &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let r = c.radio().unwrap();
    assert_eq!(
        (r[0].name.as_str(), r[0].url.as_str()),
        ("Server FM", "http://127.0.0.1:9/fm")
    );

    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    sync::sync_podcasts(&mut lib, "Q", c.as_ref()).unwrap();
    let pods = lib.podcasts().unwrap();
    assert_eq!(pods[0].title, "Server Pod");
    let eps = lib.episodes(pods[0].id).unwrap();
    assert_eq!(eps.len(), 1, "only what the server has downloaded");
    let info = eps[0].to_info();
    assert_eq!(info.remote.as_ref().unwrap().id, "ep1s");
    assert!(info.url.is_none());
    // The config's feed list doesn't sweep server podcasts away.
    lib.sync_podcasts(&[]).unwrap();
    assert_eq!(lib.podcasts().unwrap().len(), 1);
    // Nor does a server that has lost sight of them.
    srv.state.lock().unwrap().no_podcasts = true;
    sync::sync_podcasts(&mut lib, "Q", c.as_ref()).unwrap();
    assert_eq!(lib.podcasts().unwrap().len(), 1);

    assert!(c.load_queue().unwrap().is_none());
    c.save_queue(
        &["12".into(), "13".into()],
        Some("13"),
        Duration::from_millis(4500),
    )
    .unwrap();
    let q = c.load_queue().unwrap().unwrap();
    assert_eq!(q.ids, vec!["12", "13"]);
    assert_eq!(
        (q.current.as_deref(), q.position),
        (Some("13"), Duration::from_millis(4500))
    );
    c.bookmark("ep1", Duration::from_secs(30)).unwrap();
    assert_eq!(srv.state.lock().unwrap().bookmarks["ep1"], 30_000);
}

#[test]
fn ampache_syncs_and_logs_in_again_when_its_session_ends() {
    let srv = Ampache::start("user", "pw");
    let c = remote::connect(&cfg("Amp", &srv.url, "user", ServerKind::Ampache), "pw").unwrap();
    assert!(!c.info().play_queue);
    // The session dies every few calls; the client keeps up.
    srv.state.lock().unwrap().session_life = 3;
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("lib.db")).unwrap();
    let s = sync_all(&mut lib, "Amp", ServerKind::Ampache, c.as_ref());
    assert_eq!(s.added, 5);
    assert!(srv.state.lock().unwrap().count("handshake") > 1);
    // Paths are relative to the catalog folder.
    let t = lib
        .track_by_path(&remote::root("Amp").join("Nirvana/Bleach/02 Floyd the Barber.flac"))
        .unwrap()
        .unwrap();
    assert_eq!((t.kbps, t.sample_rate), (Some(900), 44100));

    srv.state.lock().unwrap().session_life = 0;
    let id = c
        .create_playlist("Amp mix", &["11".into(), "21".into()])
        .unwrap();
    c.replace_playlist(&id, &["22".into()]).unwrap();
    let lists = c.playlists().unwrap();
    let smart = lists.iter().find(|p| p.id == "smart_1").unwrap();
    assert!(smart.readonly, "smart lists can't be edited");
    let mine = lists.iter().find(|p| p.id == id).unwrap();
    assert_eq!(mine.song_count, 1);
    assert_eq!(c.radio().unwrap()[0].name, "Ampache FM");
    assert_eq!(
        c.podcasts().unwrap()[0].episodes[0].stream_id.as_deref(),
        Some("51")
    );
    assert_eq!(
        c.load_queue().err(),
        Some(RemoteError::Unsupported("a saved play queue"))
    );
    assert!(c.cover("album:1", 64).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn stream_urls_carry_a_token_not_the_password() {
    let srv = Subsonic::start(Flavor::Navidrome, "user", "s3cret-pw", None);
    let c = remote::connect(
        &cfg("T", &srv.url, "user", ServerKind::Subsonic),
        "s3cret-pw",
    )
    .unwrap();
    let (url, raw) = c.stream_url("11").unwrap();
    assert!(raw);
    assert!(url.contains("format=raw") && url.contains("t=") && url.contains("s="));
    assert!(!url.contains("s3cret"));
}

#[test]
fn server_songs_play_and_show_their_covers() {
    use patina_core::{Backend, Command, Event, OutputConfig, Player, PlayerConfig};
    let srv = Subsonic::start(Flavor::Navidrome, "user", "pw", None);
    let name = "PlayMe";
    let c = remote::connect(&cfg(name, &srv.url, "user", ServerKind::Subsonic), "pw").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let mut lib = Library::open(&db).unwrap();
    sync_all(&mut lib, name, ServerKind::Subsonic, c.as_ref());
    remote::registry().set_client(name, Some(c.clone()));
    remote::registry().set_db(name, Some(Library::open(&db).unwrap()));

    let t = lib
        .tracks_by_remote(name, &["12".into()])
        .unwrap()
        .pop()
        .flatten()
        .unwrap();
    // The cover comes from the server, by the song's path, and for its folder.
    let img = patina_core::art::load(&t.path, 32).unwrap();
    assert_eq!(img.width(), 32);
    assert!(patina_core::art::load_dir(t.path.parent().unwrap(), 32).is_some());

    let player = Player::spawn(PlayerConfig {
        output: OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        },
        fade_ms: 0,
        ..Default::default()
    });
    player.send(Command::SetQueueTracks {
        tracks: vec![t.to_info()],
        start: 0,
        pos: Duration::ZERO,
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let mut played = false;
    loop {
        assert!(std::time::Instant::now() < deadline, "never finished");
        match player.events().recv_timeout(Duration::from_millis(50)) {
            Ok(Event::Played(p)) => {
                assert_eq!(p, t.path);
                played = true;
            }
            Ok(Event::Finished) => break,
            Ok(Event::Error(e)) => panic!("{e}"),
            _ => {}
        }
    }
    assert!(played, "a whole song counts as a play");
    let snap = player.snapshot();
    assert!(snap.track.is_none() || snap.track.as_ref().unwrap().codec == "FLAC");
    player.send(Command::Quit);
    remote::registry().remove(name);
}
