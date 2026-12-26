//! Remote control and who's at the other end: names, players remembered,
//! several controllers at once, and none that control each other.

mod far_host;

use std::time::{Duration, Instant};

use far_host::*;
use patina_core::Command;
use patina_core::browse::far::Called;
use patina_core::browse::{Browser, Change, Control, Item, Key, Section};
use patina_core::config::Config;
use patina_core::control::link::connect;
use patina_core::control::{Client, FULL};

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

    // Between its switches and its code.
    far.set_settings_groups(true);
    until(&mut far, "the rows", |b| {
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        let keys: Vec<_> = rows
            .filter_map(|i| match i {
                Item::Setting(s) => Some(s.key.clone()),
                _ => None,
            })
            .collect();
        let four = [
            Key::RemoteEnabled,
            Key::PlayHere,
            Key::PlayerName,
            Key::RemoteCode,
        ];
        keys.windows(4).any(|w| w == four)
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
    // It's given a moment to come back, on a new connection.
    assert!(start.elapsed() < Duration::from_secs(8));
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

/// Whoever is at the controlled player hears when someone comes to control
/// it, sees them in Settings, and can end that for one of them.
#[test]
fn one_can_be_shown_out() {
    let h = Host::start();
    h.on(|b| {
        b.switch(Section::Settings);
        b.set_settings_groups(true);
    });
    let listed = |b: &Browser| {
        let rows = b.level().into_iter().flat_map(|l| &l.items);
        rows.filter_map(|i| match i {
            Item::Setting(s) if matches!(s.key, Key::ShowOut(_)) => {
                Some((s.label.clone(), s.key.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    assert!(h.on(move |b| listed(b)).is_empty());
    let mut all = ["Phone", "Den"]
        .map(|n| Browser::controlling(connect(&h.addr, CODE, n).unwrap()))
        .into_iter();
    let (mut phone, mut den) = (all.next().unwrap(), all.next().unwrap());
    wait(&h, "both", move |b| listed(b).len() == 2);
    let came = |n: &str| format!("{n} is controlling this player now");
    let said = h.on(notes);
    for n in ["Phone", "Den"] {
        assert_eq!(
            said.iter().filter(|s| **s == came(n)).count(),
            1,
            "{said:?}"
        );
    }

    let rows = h.on(move |b| listed(b));
    assert_eq!((rows[0].0.as_str(), rows[1].0.as_str()), ("Phone", "Den"));
    let phones = rows[0].1.clone();
    h.on(move |b| b.change_setting(&phones, Change::Toggle));
    until(&mut phone, "it to notice", |b| b.far_over().is_some());
    let why = phone.far_over().unwrap();
    assert!(why.contains("ended over there"), "{why}");
    // The other one stays, and sees it on the list it has open too.
    until(&mut den, "the list", |b| listed(b).len() == 1);
    assert!(den.far_over().is_none());
    // From there it can end its own.
    let own = listed(&den).remove(0);
    assert_eq!(own.0, "Den");
    den.change_setting(&own.1, Change::Toggle);
    until(&mut den, "it to be over", |b| b.far_over().is_some());
    assert!(h.on(move |b| listed(b)).is_empty());
    // With the code, someone there can start again.
    assert!(connect(&h.addr, CODE, "Phone").is_ok());
}
