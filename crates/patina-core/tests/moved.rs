//! Files that are moved or renamed are the same songs: what's known about
//! them goes along. Needs the `ffmpeg` command on PATH.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::time::Duration;

#[cfg(unix)]
use patina_core::library::marks::FavKind;
use patina_core::library::{Folders, LibEvent, Library, LibraryService};

/// A song `ms` long. Lengths differ like real songs' do.
fn make(path: &Path, ms: u32, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let source = format!("sine=f=440:r=44100:d={}", f64::from(ms) / 1000.0);
    let mut cmd = Proc::new("ffmpeg");
    cmd.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &source]);
    for (k, v) in tags {
        cmd.args(["-metadata", &format!("{k}={v}")]);
    }
    assert!(cmd.arg(path).status().expect("ffmpeg").success());
}

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    lib: Library,
}

impl Setup {
    /// A library with an album of two songs, in Bjork/Post.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap().join("Music");
        for (n, title) in [(1, "Army of Me"), (2, "Hyperballad")] {
            let tags = [("title", title), ("artist", "Bjork"), ("album", "Post")];
            make(
                &root.join(format!("Bjork/Post/{n}.flac")),
                200 + n * 10,
                &tags,
            );
        }
        let lib = Library::open(&dir.path().join("library.db")).unwrap();
        let mut s = Self {
            _dir: dir,
            root,
            lib,
        };
        s.scan();
        s
    }
    fn scan(&mut self) {
        self.lib
            .index_folders(std::slice::from_ref(&self.root))
            .unwrap();
    }
    fn at(&self, p: &str) -> PathBuf {
        self.root.join(p)
    }
    fn mv(&self, from: &str, to: &str) {
        let to = self.at(to);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(self.at(from), to).unwrap();
    }
    /// Play the song twice, rate it 4, and put it in a playlist.
    fn use_song(&mut self, p: &str) -> i64 {
        let p = self.at(p);
        self.lib.record_play(&p).unwrap();
        self.lib.record_play(&p).unwrap();
        self.lib.set_song_rating(&p, 4, false).unwrap();
        let id = self.lib.create_playlist("Mine").unwrap();
        self.lib.append_to_playlist(id, &[p]).unwrap();
        id
    }
    fn check_song(&self, p: &str, playlist: i64) {
        let t = self.lib.track_by_path(&self.at(p)).unwrap().expect(p);
        assert_eq!((t.play_count, t.rating), (2, 4), "{p}");
        let items = self.lib.playlist_items(playlist).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].1.as_ref().map(|t| &t.path), Some(&self.at(p)));
        let plays = self.lib.recent_plays(10).unwrap();
        assert_eq!(plays.len(), 2, "the history follows too");
        assert!(plays.iter().all(|x| x.track.path == self.at(p)));
    }
}

#[test]
fn a_renamed_file_keeps_its_plays_rating_and_playlists() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    s.mv("Bjork/Post/1.flac", "Bjork/Post/01 Army of Me.flac");
    s.scan();
    s.check_song("Bjork/Post/01 Army of Me.flac", list);
    let two = s
        .lib
        .track_by_path(&s.at("Bjork/Post/2.flac"))
        .unwrap()
        .unwrap();
    assert_eq!((two.play_count, two.rating), (0, 0));
    assert_eq!(s.lib.track_count().unwrap(), 2);
}

/// No album artist, so the folder is part of what makes it an album.
// Known by the file's number, which only Unix has without a slot filled.
#[cfg(unix)]
#[test]
fn a_renamed_folder_keeps_its_albums_rating_and_its_star() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    let album = |s: &Setup| s.lib.albums(Default::default()).unwrap()[0].clone();
    let old = album(&s);
    s.lib.set_album_rating(&old.key, 5, false).unwrap();
    let star = |s: &Setup, kind, key: &[u8], label: &str| {
        s.lib.add_favorite(kind, key, label, None).unwrap();
    };
    star(&s, FavKind::Album, old.key.as_bytes(), "Post");
    let folder = s.at("Bjork").into_os_string().into_encoded_bytes();
    star(&s, FavKind::Folder, &folder, "Bjork");

    s.mv("Bjork", "Iceland/Björk");
    s.scan();
    s.check_song("Iceland/Björk/Post/1.flac", list);
    let new = album(&s);
    assert_ne!(new.key, old.key);
    assert_eq!((new.rating, new.play_count), (5, 2));
    let favs = s.lib.favorites().unwrap();
    assert_eq!(favs.len(), 2);
    assert_eq!(favs[0].key, new.key.as_bytes());
    assert_eq!(favs[1].path(), s.at("Iceland/Björk"));
    assert_eq!(favs[1].label, "Björk");
}

/// Sorted on another computer, or moved while a scan was between the two.
#[test]
fn a_song_that_comes_back_later_is_the_same_one() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    let away = s.root.with_extension("away");
    std::fs::rename(s.at("Bjork/Post/1.flac"), &away).unwrap();
    s.scan();
    assert!(s.lib.playlist_items(list).unwrap()[0].1.is_none());

    std::fs::create_dir_all(s.at("Sorted")).unwrap();
    // Copied, so it's another file on the disk with the same song in it.
    std::fs::copy(&away, s.at("Sorted/army.flac")).unwrap();
    s.scan();
    s.check_song("Sorted/army.flac", list);
}

#[test]
fn a_song_deleted_and_put_back_picks_up_where_it_was() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    let away = s.root.with_extension("away");
    std::fs::rename(s.at("Bjork/Post/1.flac"), &away).unwrap();
    s.scan();
    std::fs::rename(&away, s.at("Bjork/Post/1.flac")).unwrap();
    s.scan();
    s.check_song("Bjork/Post/1.flac", list);
}

/// The new place is in Settings first, and the old one taken out after.
#[test]
fn a_library_moved_to_another_folder_keeps_everything() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    let (old, new) = (s.root.clone(), s.root.with_extension("new"));
    std::fs::rename(&old, &new).unwrap();
    // The old folder isn't there, so it isn't scanned and nothing's gone.
    s.lib.index_folders(&[old, new.clone()]).unwrap();
    assert_eq!(s.lib.track_count().unwrap(), 4);
    s.root = new;
    s.scan();
    assert_eq!(s.lib.track_count().unwrap(), 2);
    s.check_song("Bjork/Post/1.flac", list);
}

/// What a tagger does: new tags and a new name in one go. Only the file on
/// the disk is still the same one.
#[cfg(unix)]
#[test]
fn a_file_renamed_and_retagged_at_once_is_still_the_same_song() {
    let mut s = Setup::new();
    if std::fs::metadata(&s.root).unwrap().created().is_err() {
        eprintln!("this disk doesn't say when files were made, skipping");
        return;
    }
    let list = s.use_song("Bjork/Post/1.flac");
    let other = s.root.with_extension("other.flac");
    make(&other, 210, &[("title", "Army Of Me"), ("album", "Post!")]);
    // Written into the same file, the way taggers do.
    std::fs::write(s.at("Bjork/Post/1.flac"), std::fs::read(&other).unwrap()).unwrap();
    s.mv("Bjork/Post/1.flac", "Björk/Post/01.flac");
    s.scan();
    s.check_song("Björk/Post/01.flac", list);
}

#[test]
fn an_album_with_new_tags_keeps_its_rating() {
    let mut s = Setup::new();
    let old = s.lib.albums(Default::default()).unwrap()[0].key.clone();
    s.lib.set_album_rating(&old, 5, false).unwrap();
    for n in 1..=2 {
        let tags = [("title", "x"), ("album", "Post (Deluxe)")];
        make(&s.at(&format!("Bjork/Post/{n}.flac")), 300 + n, &tags);
    }
    s.scan();
    let now = s.lib.albums(Default::default()).unwrap();
    assert_eq!((now.len(), now[0].rating), (1, 5));
    assert_eq!(now[0].name, "Post (Deluxe)");
}

#[test]
fn two_copies_that_both_move_each_keep_their_own() {
    let mut s = Setup::new();
    std::fs::create_dir_all(s.at("Best of")).unwrap();
    std::fs::copy(s.at("Bjork/Post/1.flac"), s.at("Best of/1.flac")).unwrap();
    s.scan();
    let best = s.at("Best of/1.flac");
    s.lib.record_play(&best).unwrap();
    let list = s.use_song("Bjork/Post/1.flac");
    s.lib
        .set_playlist_items(
            list,
            &[patina_core::library::file_uri(&s.at("Bjork/Post/1.flac"))],
        )
        .unwrap();
    s.mv("Best of", "New/Best of");
    s.mv("Bjork", "New/Bjork");
    s.scan();
    let count = |p: &str| s.lib.track_by_path(&s.at(p)).unwrap().expect(p).play_count;
    assert_eq!(count("New/Best of/1.flac"), 1);
    assert_eq!(count("New/Bjork/Post/1.flac"), 2);
}

/// Two recordings straight off a recorder: same length, same size, no tags.
#[test]
fn untagged_files_with_other_names_are_other_songs() {
    let mut s = Setup::new();
    make(&s.at("Takes/monday.wav"), 200, &[]);
    s.scan();
    s.lib.record_play(&s.at("Takes/monday.wav")).unwrap();
    std::fs::remove_file(s.at("Takes/monday.wav")).unwrap();
    std::fs::write(s.root.with_extension("x"), b"takes the free inode").unwrap();
    make(&s.at("Takes/tuesday.wav"), 200, &[]);
    s.scan();
    let t = s
        .lib
        .track_by_path(&s.at("Takes/tuesday.wav"))
        .unwrap()
        .unwrap();
    assert_eq!(t.play_count, 0);
}

#[test]
fn a_folder_moved_while_the_app_runs_keeps_its_plays() {
    let mut s = Setup::new();
    let list = s.use_song("Bjork/Post/1.flac");
    let db = s.root.parent().unwrap().join("library.db");
    let folders = Folders {
        roots: vec![s.root.clone()],
        watch: true,
        ..Default::default()
    };
    let svc = LibraryService::start(&db, folders).unwrap();
    let wait = |f: &dyn Fn(&LibEvent) -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !matches!(svc.events().recv_deadline(end), Ok(e) if f(&e)) {
            assert!(std::time::Instant::now() < end, "timed out");
        }
    };
    wait(&|e| matches!(e, LibEvent::Ready));
    s.mv("Bjork", "A/Bjork");
    wait(&|e| matches!(e, LibEvent::Changed(st) if st.added > 0 || st.removed > 0));
    s.check_song("A/Bjork/Post/1.flac", list);
}
