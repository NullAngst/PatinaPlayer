//! What the core makes of commands and of what the decoder says, with the
//! test saying it instead.

use super::*;
use crate::cast::{Kind, Target};
use crate::track::MediaKind;

const RATE: u32 = 1000;

struct Quiet;

impl Output for Quiet {
    fn describe(&self) -> String {
        "quiet".into()
    }
    fn error(&self) -> Option<String> {
        None
    }
}

type Saved = Arc<Mutex<Vec<(Duration, bool)>>>;

/// A core that plays nothing, with `n` songs of ten seconds in its queue,
/// and what it saves of a podcast's place.
fn core(n: usize) -> (Core, Vec<EntryId>, Saved) {
    let saved = Saved::default();
    let to = saved.clone();
    let hooks = Hooks {
        progress: Some(Box::new(move |_, at, done| {
            to.locked().push((at, done));
        })),
        output: Some(Box::new(|_, _| Ok(Box::new(Quiet)))),
        ..Default::default()
    };
    let mut c = Core::new(
        PlayerConfig::default(),
        hooks,
        unbounded().1,
        unbounded().0,
        Arc::default(),
        Arc::new(Mutex::new(Queue::new())),
    );
    // The real decoder would have its own say.
    c.feed_tx = unbounded().0;
    let songs = (0..n).map(|i| song(&format!("/{i}"))).collect();
    let ids = c.queue.locked().append_tracks(songs);
    (c, ids, saved)
}

fn song(path: &str) -> TrackInfo {
    TrackInfo {
        path: path.into(),
        duration: Some(Duration::from_secs(10)),
        ..Default::default()
    }
}

impl Core {
    /// The decoder has opened `entry`, which is heard from `at` on.
    fn opens(&mut self, entry: EntryId, at: Duration) {
        self.starts = 0;
        self.seeks = 0;
        let info = self.queue.locked().get(entry).unwrap().info.clone();
        self.feed_msg(FeedMsg::Segment(Segment {
            entry,
            start_frame: at.as_millis() as u64,
            start_pos: Duration::ZERO,
            rate: RATE,
            tempo: 1.0,
            marked: false,
            info,
            level: crate::level::Level::OFF,
            resample: None,
        }));
        self.update();
    }

    /// That much has been heard.
    fn heard(&mut self, at: Duration) {
        let frames = at.as_millis() as u64;
        self.shared.consumed_frames.store(frames, Ordering::Relaxed);
        self.update();
    }

    fn open_output(&mut self) {
        let format = crate::audio::StreamFormat {
            rate: RATE,
            channels: 2,
            mask: 3,
        };
        self.feed_msg(FeedMsg::Open {
            format,
            consumer: rtrb::RingBuffer::new(16).1,
            exclusive: None,
        });
    }
}

const fn s(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn next_and_back_go_on_from_a_song_thats_still_opening() {
    let (mut c, ids, _) = core(4);
    c.start_entry(ids[0], s(0));
    c.opens(ids[0], s(0));
    c.command(Command::Next);
    c.command(Command::Next);
    assert_eq!(c.on_the_way(), Some(ids[2]));
    c.command(Command::Back);
    assert_eq!(c.on_the_way(), Some(ids[1]));
    // Another output is for the one that's coming.
    c.command(Command::SetCrossfade(0));
    c.command(Command::SetOutput {
        backend: Backend::Null,
        device: None,
        buffer_ms: 200,
    });
    assert_eq!(c.on_the_way(), Some(ids[1]));
}

/// A sound card with a rate of its own is only found out about as the first
/// song opens.
#[test]
fn the_first_song_starts_over_on_another_output() {
    let (mut c, ids, _) = core(1);
    c.start_entry(ids[0], s(0));
    c.change_output(c.position());
    assert_eq!(c.starts, 2);
}

#[test]
fn a_station_moves_to_another_output_too() {
    let (mut c, ids, _) = core(1);
    let mut info = song("station");
    info.kind = MediaKind::Radio;
    info.url = Some("http://example.com/".into());
    assert!(info.is_live());
    c.queue.locked().set_info(ids[0], info);
    c.start_entry(ids[0], s(0));
    c.opens(ids[0], s(0));
    c.change_output(c.position());
    assert_eq!((c.starts, c.state), (1, PlayState::Playing));
    // Paused, there's nothing to go back to.
    c.opens(ids[0], s(0));
    c.command(Command::Pause);
    c.change_output(c.position());
    assert_eq!(c.state, PlayState::Stopped);
}

#[test]
fn an_episode_that_breaks_off_isnt_finished() {
    for broken in [true, false] {
        let (mut c, ids, saved) = core(2);
        let mut info = song("/episode");
        info.kind = MediaKind::Podcast;
        info.duration = Some(s(3600));
        c.queue.locked().set_info(ids[0], info);
        c.start_entry(ids[0], s(0));
        c.opens(ids[0], s(0));
        c.heard(s(1200));
        if broken {
            c.feed_msg(FeedMsg::TrackError {
                entry: ids[0],
                error: "no more of it".into(),
            });
        }
        // Another that doesn't open changes nothing about it.
        c.feed_msg(FeedMsg::TrackError {
            entry: 99,
            error: "not there".into(),
        });
        c.opens(ids[1], s(1201));
        c.heard(s(1202));
        assert_eq!(c.current, Some(ids[1]));
        assert_eq!(saved.locked().last(), Some(&(s(1200), !broken)));
    }
}

#[test]
fn the_sleep_timer_stops_where_a_crossfade_would_start() {
    let (mut c, ids, _) = core(2);
    c.command(Command::SetCrossfade(3000));
    c.start_entry(ids[0], s(0));
    c.opens(ids[0], s(0));
    c.command(Command::SetSleep(Some(crate::sleep::SleepTimer::EndOfSong)));
    c.heard(s(6));
    c.opens(ids[1], s(7));
    assert_eq!(c.state, PlayState::Playing);
    // Right past it, as with a sound card that takes big blocks.
    c.heard(s(7) + Duration::from_millis(100));
    assert_eq!((c.state, c.sleep), (PlayState::Paused, None));
}

#[test]
fn a_server_song_kept_here_is_the_right_one_to_follow() {
    let (mut c, ids, _) = core(3);
    let mut info = song("server://Nowhere/1");
    info.remote = Some(crate::remote::RemoteRef {
        server: "Nowhere".into(),
        id: "1".into(),
        episode: false,
    });
    c.queue.locked().set_info(ids[1], info);
    c.start_entry(ids[0], s(0));
    c.opens(ids[0], s(0));
    // The server is away, and still the decoder opened it.
    c.opens(ids[1], s(10));
    assert_eq!(c.starts, 0, "it was sent back to do that again");
    // One that goes past it is right as well.
    c.start_entry(ids[0], s(0));
    c.opens(ids[0], s(0));
    c.opens(ids[2], s(10));
    assert_eq!(c.starts, 0);
}

#[test]
fn taking_the_paused_song_out_while_it_rests_goes_on_to_the_next() {
    let (mut c, ids, _) = core(3);
    c.start_entry(ids[0], s(0));
    c.open_output();
    c.opens(ids[0], s(0));
    c.command(Command::LetGo);
    assert!(c.let_go && c.output.is_none());
    // On its way when the output was let go of.
    c.open_output();
    assert!(c.output.is_none(), "it has the sound card again");
    c.command(Command::RemoveEntry(ids[0]));
    assert_eq!(c.current, Some(ids[1]));
    assert_eq!(c.queue.locked().current(), Some(ids[1]));
    c.command(Command::Next);
    assert_eq!(c.on_the_way(), Some(ids[2]));
}

#[test]
fn a_stopped_player_lets_the_sound_card_rest() {
    let (mut c, ids, _) = core(1);
    c.start_entry(ids[0], s(0));
    c.open_output();
    c.opens(ids[0], s(0));
    c.command(Command::Stop);
    c.update();
    assert!(c.output.is_some(), "not at once");
    c.quiet_since = Instant::now().checked_sub(REST);
    c.update();
    assert!(c.output.is_none());
}

#[test]
fn a_rate_thats_set_is_for_this_devices_output() {
    let (mut c, _, _) = core(1);
    let format = |rate| Command::SetOutputFormat {
        rate,
        resampler: Default::default(),
        format: Default::default(),
        dither: Default::default(),
    };
    let set = |c: &Core| c.shared.out_rate.load(Ordering::Relaxed);
    c.command(format(96_000));
    assert_eq!(set(&c), 96_000);
    c.command(Command::SetCast(Some(Target {
        kind: Kind::Controller,
        name: "Phone".into(),
        addr: "1".into(),
    })));
    assert_eq!(set(&c), 0);
    c.command(format(44_100));
    assert_eq!(set(&c), 0, "it can't open at that");
    c.command(Command::SetCast(None));
    assert_eq!(set(&c), 44_100);
}

#[test]
fn a_shuffled_queue_plays_all_of_it() {
    let (mut c, _, _) = core(0);
    c.command(Command::ToggleShuffle);
    for start in [5, 29] {
        c.command(Command::SetQueueTracks {
            tracks: (0..30).map(|i| song(&format!("/{i}"))).collect(),
            start,
            pos: s(0),
        });
        let first = c.on_the_way().unwrap();
        let q = c.queue.locked();
        assert_eq!(q.position(first), Some(0));
        assert_eq!(
            q.get(first).unwrap().info.path,
            PathBuf::from(format!("/{start}"))
        );
    }
}
