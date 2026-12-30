//! Pictures you give to radio stations: where they show, and that they
//! stay with their station.

mod far_host;

use far_host::*;
use patina_core::browse::covers::CoverTarget;
use patina_core::browse::{Browser, Item, Section};
use patina_core::config::Station;
use patina_core::control::Picture;
use patina_core::{art, station_art};

fn stations(names: &'static [(&str, &str)]) -> Host {
    Host::with(move |c| {
        c.stations = names
            .iter()
            .map(|(name, url)| Station {
                name: name.to_string(),
                url: url.to_string(),
            })
            .collect();
    })
}

fn red() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(64, 64, image::Rgb([200, 30, 30]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

/// The first station in Radio.
fn target(b: &mut Browser) -> CoverTarget {
    b.switch(Section::Radio);
    let row = b.level().unwrap().items[0].clone();
    assert!(matches!(row, Item::Station { .. }));
    b.cover_target(&row).expect("a station has a picture")
}

fn shows(url: &str) -> bool {
    let path = station_art::path(url);
    let img = art::load(&path, 32);
    assert_eq!(art::cached_file(&path, 32).is_some(), img.is_some());
    img.is_some_and(|i| i.get_pixel(16, 16)[0] > 150)
}

#[test]
fn it_stays_with_its_station() {
    const OLD: &str = "http://127.0.0.1:9/old";
    const NEW: &str = "http://127.0.0.1:9/new";
    let h = stations(&[("Kept", OLD)]);
    h.on(|b| {
        assert!(!shows(OLD));
        let t = target(b);
        let saved = t.save(&red()).unwrap();
        b.cover_saved(&t, &saved);
        assert!(shows(OLD));
        assert!(!shows(NEW), "only that one's");
        // Another name and address.
        b.save_station(Some(0), "Moved", NEW);
        assert!(shows(NEW) && !shows(OLD));
        // Deleted by mistake.
        b.delete_station(0);
        b.undo();
        assert_eq!(b.stations[0].name, "Moved");
        assert!(shows(NEW));
        let t = target(b);
        b.clear_station_picture(&t);
        assert!(!shows(NEW));
    });
}

#[test]
fn two_at_one_address_both_keep_it() {
    const SAME: &str = "http://127.0.0.1:9/same";
    const ELSE: &str = "http://127.0.0.1:9/else";
    let h = stations(&[("One", SAME), ("Two", SAME)]);
    h.on(|b| {
        target(b).save(&red()).unwrap();
        b.save_station(Some(0), "One", ELSE);
        assert!(shows(ELSE) && shows(SAME));
        for url in [ELSE, SAME] {
            assert!(station_art::forget(&station_art::path(url)));
        }
    });
}

/// Picked on a phone that controls the player, while it plays the station.
#[test]
fn a_controller_can_give_it_one() {
    const URL: &str = "http://127.0.0.1:9/far";
    let h = stations(&[("Far", URL)]);
    let mut c = h.control();
    until(&mut c, "the stations", |b| !b.stations.is_empty());
    c.switch(Section::Radio);
    until(&mut c, "the rows", |b| {
        b.level().is_some_and(|l| !l.items.is_empty())
    });
    let t = target(&mut c);
    let link = c.link().unwrap();
    let there = Picture::Track(t.dir.clone());
    assert!(link.picture(&there, 64) == Ok(None));
    let saved = t.save_on(Some(&link), &red()).unwrap();
    c.cover_saved(&t, &saved);
    assert!(link.picture(&there, 64).unwrap().is_some());
    assert_eq!(h.on(|b| b.take_new_covers().len()), 1, "told there too");
    c.clear_station_picture(&t);
    assert!(link.picture(&there, 64) == Ok(None));
}
