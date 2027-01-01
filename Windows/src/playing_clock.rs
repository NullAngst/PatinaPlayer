//! When sound that's handed to Windows comes out, from the device's own
//! clock. Output On keeps rooms in step by it.

use std::time::Duration;

use patina_core::audio::output::heard;
use wasapi::{AudioClient, AudioClock};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub struct PlayingClock {
    clock: AudioClock,
    /// What the position is counted in, per second.
    per_second: f64,
    rate: u32,
}

impl PlayingClock {
    /// None if the device has no clock to ask.
    pub fn of(client: &AudioClient, rate: u32) -> Option<Self> {
        let clock = client.get_audioclock().ok()?;
        let per_second = clock.get_frequency().ok().filter(|f| *f > 0)? as f64;
        Some(Self {
            clock,
            per_second,
            rate,
        })
    }

    /// When the frame after the `written` ones is heard, as
    /// [`heard::now`] tells it. None until the first has been.
    pub fn next_heard(&self, written: u64) -> Option<i64> {
        let (pos, at) = self.clock.get_position().ok()?;
        if pos == 0 {
            return None;
        }
        let played = pos as f64 / self.per_second * f64::from(self.rate);
        let ago = ticks_now()? - at as i64;
        let ahead = heard::ns(written as f64 - played, self.rate);
        Some(heard::now() - ago * 100 + ahead)
    }
}

impl PlayingClock {
    /// How long until the last of the `written` frames has been heard. Longer
    /// than until the buffer is empty: Windows has some on its way then.
    pub fn until_heard(&self, written: u64) -> Option<Duration> {
        let left = self.next_heard(written)? - heard::now();
        Some(Duration::from_nanos(left.max(0) as u64))
    }
}

/// The performance counter, in the 100 ns the device's clock has it in.
fn ticks_now() -> Option<i64> {
    let (mut count, mut per_second) = (0i64, 0i64);
    // SAFETY: both only write the number they're given.
    unsafe {
        QueryPerformanceCounter(&mut count).ok()?;
        QueryPerformanceFrequency(&mut per_second).ok()?;
    }
    (per_second > 0).then(|| (i128::from(count) * 10_000_000 / i128::from(per_second)) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

    /// Frame after frame comes out a frame later, by the clock. That's what
    /// keeps rooms in step.
    #[test]
    #[ignore = "needs a sound device"]
    fn the_clock_runs_evenly() {
        const RATE: u32 = 44_100;
        windows::core::init_mta().unwrap();
        let d = DeviceEnumerator::new()
            .unwrap()
            .get_default_device(Direction::Render)
            .unwrap();
        let mut c = d.get_iaudioclient().unwrap();
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 2_000_000,
        };
        let f = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
        c.initialize_client(&f, Direction::Render, mode, None)
            .unwrap();
        let room = c.set_get_eventhandle().unwrap();
        let out = c.get_audiorenderclient().unwrap();
        let clock = PlayingClock::of(&c, RATE).expect("a clock");
        let (mut written, mut started) = (0u64, Vec::new());
        let begin = heard::now();
        while heard::now() - begin < 3_000_000_000 {
            let n = c.get_available_space_in_frames().unwrap();
            out.write_to_device(&vec![0; n as usize * 8], None).unwrap();
            if written == 0 {
                c.start_stream().unwrap();
            }
            written += u64::from(n);
            if heard::now() - begin > 500_000_000
                && let Some(at) = clock.next_heard(written)
            {
                assert!(at > heard::now() - 5_000_000, "heard before it was sent");
                // When the very first frame must have been heard.
                started.push(at - heard::ns(written as f64, RATE));
            }
            let _ = room.wait_for_event(200);
        }
        c.stop_stream().unwrap();
        let (min, max) = (started.iter().min().unwrap(), started.iter().max().unwrap());
        let ms = (max - min) as f64 / 1e6;
        let from_first = |at: &i64| (at - started[0]) as f64 / 1e6;
        let some: Vec<f64> = started.iter().step_by(10).map(from_first).collect();
        println!("{} times, {ms:.3} ms apart: {some:.2?}", started.len());
        assert!(started.len() > 50 && ms < 3.0, "{ms} ms apart");
    }
}
