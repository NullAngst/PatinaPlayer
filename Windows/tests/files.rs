//! The library on Windows' own file system, with the slots filled as in the
//! app.
#![cfg(windows)]

use std::path::{Path, PathBuf};

use patina_core::audio::decoder::Source;
use patina_core::library::marks::FavKind;
use patina_core::library::{Folders, LibEvent, Library, LibraryService};
use patina_core::path_bytes::path_bytes;
use patina_core::tag_edit::{Change, Field, write};

mod wav;

fn setup() -> (tempfile::TempDir, PathBuf) {
    patina_windows::start_with_windows();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Müsic");
    for p in [
        "Björk/Post/1.wav",
        "Björk/Post/2.wav",
        "Björk/Postcards/3.wav",
    ] {
        let p = root.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        wav::write(&p, &wav::tone(440.0, 8000), 44_100);
    }
    (dir, root)
}

fn mark_hidden(p: &Path) {
    let done = std::process::Command::new("attrib")
        .arg("+h")
        .arg(p)
        .status();
    assert!(done.unwrap().success());
}

#[test]
fn folders_hold_their_own_songs_and_paths_come_back_as_written() {
    let (_dir, root) = setup();
    let mut lib = Library::open_in_memory().unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    assert_eq!(lib.track_count().unwrap(), 3);
    let post = lib.tracks_under(&root.join("Björk").join("Post")).unwrap();
    assert_eq!(post.len(), 2, "and none of Postcards");
    let first = root.join("Björk").join("Post").join("1.wav");
    let row = lib.track_by_path(&first).unwrap().unwrap();
    // To the letter: this is what other apps are given.
    assert_eq!(row.path.as_os_str(), first.as_os_str());
    assert!(!row.path.to_str().unwrap().contains('/'));
    assert!(!path_bytes(&row.path).contains(&b'\\'));
}

#[test]
fn what_windows_hides_stays_out() {
    let (_dir, root) = setup();
    for name in ["$RECYCLE.BIN", "Secret"] {
        let d = root.join(name);
        std::fs::create_dir(&d).unwrap();
        wav::write(&d.join("gone.wav"), &wav::tone(440.0, 8000), 44_100);
        mark_hidden(&d);
    }
    mark_hidden(&root.join("Björk").join("Post").join("2.wav"));
    let mut lib = Library::open_in_memory().unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    assert_eq!(lib.track_count().unwrap(), 2);
}

#[test]
fn a_moved_song_keeps_its_plays() {
    let (dir, root) = setup();
    let mut lib = Library::open(&dir.path().join("library.db")).unwrap();
    let scan = |lib: &mut Library| lib.index_folders(std::slice::from_ref(&root)).unwrap();
    scan(&mut lib);
    let (from, to) = (
        root.join("Björk").join("Post").join("1.wav"),
        root.join("Loose").join("Army of Me.wav"),
    );
    lib.record_play(&from).unwrap();
    std::fs::create_dir(to.parent().unwrap()).unwrap();
    std::fs::rename(&from, &to).unwrap();
    scan(&mut lib);
    let t = lib.track_by_path(&to).unwrap().unwrap();
    assert_eq!(t.play_count, 1);
    assert!(lib.track_by_path(&from).unwrap().is_none());
}

/// What a tagger does: new tags and a new name in one go. Only the file on
/// the disk is still the same one.
#[test]
fn a_song_renamed_and_changed_at_once_is_still_the_same_one() {
    let (_dir, root) = setup();
    let mut lib = Library::open_in_memory().unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    let from = root.join("Björk").join("Post").join("1.wav");
    lib.set_song_rating(&from, 4, false).unwrap();
    wav::write(&from, &wav::tone(880.0, 12_345), 44_100);
    let to = root.join("Björk").join("Post").join("01 Army of Me.wav");
    std::fs::rename(&from, &to).unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    assert_eq!(lib.track_by_path(&to).unwrap().unwrap().rating, 4);
}

#[test]
fn a_renamed_folder_keeps_its_star() {
    let (_dir, root) = setup();
    let mut lib = Library::open_in_memory().unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    let (old, new) = (
        root.join("Björk"),
        root.join("Iceland").join("Björk (live)"),
    );
    lib.add_favorite(FavKind::Folder, &path_bytes(&old), "Björk", None)
        .unwrap();
    std::fs::create_dir(new.parent().unwrap()).unwrap();
    std::fs::rename(&old, &new).unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    let stars = lib.favorites().unwrap();
    assert_eq!(stars.len(), 1);
    assert_eq!(stars[0].path().as_os_str(), new.as_os_str());
    assert_eq!(stars[0].label, "Björk (live)");
}

/// Every way another player on Windows writes down where a song is.
#[test]
fn playlists_from_other_players_find_their_songs() {
    let (_dir, root) = setup();
    let mut lib = Library::open_in_memory().unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    let song = root.join("Björk").join("Post").join("1.wav");
    let whole = song.to_str().unwrap();
    let web = format!("file:///{}", whole.replace('\\', "/").replace(' ', "%20"));
    let lines = [whole, &web, r"Björk\Post\1.wav", "Björk/Post/1.wav"];
    let list = root.join("mine.m3u8");
    std::fs::write(&list, lines.join("\r\n")).unwrap();
    let got = lib.import_playlist(&list, "Mine").unwrap();
    assert_eq!((got.matched, got.missing), (4, 0));
    let id = lib.playlists().unwrap()[0].id;
    for (_, t) in lib.playlist_items(id).unwrap() {
        assert_eq!(t.unwrap().path.as_os_str(), song.as_os_str());
    }
}

/// What `canonicalize` makes of a folder isn't how anybody writes it.
#[test]
fn a_folder_added_to_the_library_is_written_as_people_do() {
    let (dir, root) = setup();
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "").unwrap();
    let said = patina_core::session::edit_folders(Some(&config), Some(&root), None).unwrap();
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("Müsic"), "{text}\n{said:?}");
    assert!(!text.contains(r"\\?\"), "{text}");
    let cfg = patina_core::config::Config::load_from(&config).unwrap();
    assert_eq!(cfg.library.folders.len(), 1);
    assert!(cfg.library.folders[0].is_dir());
}

#[test]
fn a_song_that_is_open_takes_new_tags() {
    let (_dir, root) = setup();
    let p = root.join("Björk").join("Post").join("1.wav");
    let mut playing = Source::open(&p).unwrap();
    let mut pcm = Vec::new();
    playing.decode_into(&mut pcm).unwrap();
    let title = Change {
        field: Field::Title,
        value: "Army of Me".into(),
    };
    write(&p, &[title]).unwrap();
    let t = patina_core::track::TrackInfo::probe(&p).unwrap();
    assert_eq!(t.title.as_deref(), Some("Army of Me"));
    // And it plays on to its end.
    while playing.decode_into(&mut pcm).unwrap() > 0 {}
    assert_eq!(pcm.len(), 2 * 8000);
}

#[test]
fn a_new_song_shows_up_by_itself() {
    let (dir, root) = setup();
    let folders = Folders {
        roots: vec![root.clone()],
        watch: true,
        ..Default::default()
    };
    let svc = LibraryService::start(&dir.path().join("library.db"), folders).unwrap();
    let wait = |what: &str| {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            match svc.events().recv_timeout(left) {
                Ok(LibEvent::Changed(_)) => return,
                Ok(_) => {}
                Err(_) => panic!("never saw {what}"),
            }
        }
    };
    wait("the first scan");
    wav::write(&root.join("new.wav"), &wav::tone(440.0, 8000), 44_100);
    wait("the new song");
}
