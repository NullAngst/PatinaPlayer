//! ListenBrainz against a stand-in: which answers cost a listen, and which
//! leave it waiting.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Request, Response};
use patina_core::lastfm::Play;
use patina_core::library::Library;
use patina_core::listenbrainz::{ListenBrainz, SECRET_NAME};
use patina_core::secrets::Secrets;
use serde_json::json;

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "never {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_wrong_address_costs_nothing_and_a_bad_listen_only_itself() {
    // What it answers, and how many requests it has had.
    let state = Arc::new(Mutex::new((404u16, 0usize)));
    let st = state.clone();
    let url = common::serve(Arc::new(move |_: &Request| {
        let mut s = st.lock().unwrap();
        s.1 += 1;
        let mut r = Response::json(json!({ "error": "no" }));
        r.status = s.0;
        // The first one it's asked to take is no good, the rest are.
        if s.0 == 400 {
            s.0 = 200;
        }
        r
    }));
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let lib = Library::open(&db).unwrap();
    for n in 0..3 {
        lib.queue_listen(&Play {
            artist: "Nirvana".into(),
            track: format!("Song {n}"),
            timestamp: 1_700_000_000 + n,
            ..Default::default()
        })
        .unwrap();
    }
    let secrets = Arc::new(Secrets::with(None, dir.path().join("secrets.toml")));
    secrets.set(SECRET_NAME, "token", "token").unwrap();
    let lb = ListenBrainz::start(&db, &url, "user", secrets).unwrap();
    wait_for("said what's wrong", || lb.status().problem.is_some());
    assert_eq!(lib.listens_waiting().unwrap(), 3);

    *state.lock().unwrap() = (400, 0);
    lb.flush();
    wait_for("sent them", || lib.listens_waiting().unwrap() == 0);
    // The three, turned down; then the other two.
    assert_eq!(state.lock().unwrap().1, 2);
}
