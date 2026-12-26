//! The Mini Player: what it shows beyond what the bottom bar does, its
//! waveform, and the lyrics while their tab is open. Its lists are in
//! `mini_queue.rs`.

use super::*;
use patina_core::queue::EntryId;

/// The window's least size away from the Mini Player, which goes on down
/// from it. The same as `min-width` and `min-height` in `app.slint`.
const LEAST: (f32, f32) = (360.0, 420.0);

/// The Mini Player as last drawn.
#[derive(Default)]
pub(super) struct Mini {
    /// It's on screen.
    shown: bool,
    /// The lyrics are open for its tab, not for the panel in the window.
    lyrics: bool,
    /// The song they were last asked for. One that has none, or no song at
    /// all, isn't asked for again and again.
    asked: Option<Option<EntryId>>,
    /// The waveform its bars were made from, and how many.
    wave: Option<(std::sync::Arc<Vec<u8>>, usize)>,
    bars: Rc<VecModel<f32>>,
}

impl Mini {
    pub fn bars(&self) -> ModelRc<f32> {
        ModelRc::from(self.bars.clone())
    }
}

impl State {
    pub(super) fn sync_mini(&mut self, ui: &AppWindow) {
        let shown = ui.get_mini_view();
        if std::mem::replace(&mut self.mini.shown, shown) != shown {
            if shown {
                self.mini_opened(ui);
            } else {
                fit_window(ui);
            }
        }
        self.mini_lyrics(ui);
        if shown || ui.get_song_shown() {
            self.mini_song(ui);
            self.mini_wave(ui);
        }
    }

    /// What was open beside the list goes on in its tabs.
    fn mini_opened(&mut self, ui: &AppWindow) {
        let lyrics = ui.get_lyrics_open();
        ui.set_mini_tab(if lyrics { 2 } else { 1 });
        // The Minimal look has the cover up, unless the lyrics were.
        ui.set_mini_list(lyrics);
        ui.set_mini_scroll(0.0);
        // The queue's covers were for what was in view before.
        self.last_queue_ver = u64::MAX;
        self.queue_built = None;
        // Songs picked in Up next don't show here, and its menu is only
        // about the one it's opened on.
        self.b.clear_queue_marks();
        self.queue_marking = false;
    }

    /// Lyrics are looked up when they're asked for, and the tab being open
    /// is that. Followed from song to song like the panel's.
    fn mini_lyrics(&mut self, ui: &AppWindow) {
        let tab = ui.get_mini_lyrics();
        if !tab {
            self.mini.asked = None;
            if std::mem::take(&mut self.mini.lyrics) {
                self.b.lyrics_hide();
            }
        } else if self.b.lyrics().is_none() && self.mini.asked != Some(self.snap.current) {
            self.mini.asked = Some(self.snap.current);
            self.b.lyrics_show();
            self.mini.lyrics = true;
        }
    }

    fn mini_song(&mut self, ui: &AppWindow) {
        let s = &self.snap;
        let (codec, rate) = s.track.as_ref().map(format_parts).unwrap_or_default();
        ui.set_np_codec(ss(codec));
        ui.set_np_rate_text(ss(rate));
        ui.set_np_facts(ss(s.track.as_ref().map(facts_line).unwrap_or_default()));
        ui.set_np_album_line(ss(s.track.as_ref().map(album_line).unwrap_or_default()));
        ui.set_total(ss(s.duration.map(fmt_duration).unwrap_or_default()));
    }

    fn mini_wave(&mut self, ui: &AppWindow) {
        let n = ui.get_wave_columns().max(0) as usize;
        // The strip has none, so none are made for it.
        let points = (n > 0).then(|| self.b.waveform(&self.snap)).flatten();
        let now = points.map(|p| (p, n));
        let same = match (&now, &self.mini.wave) {
            (Some((a, n)), Some((b, m))) => n == m && std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let bars = match &now {
            Some((points, n)) => patina_core::waveform::bars(points, *n),
            None => Vec::new(),
        };
        self.mini.bars.set_vec(bars);
        self.mini.wave = now;
    }
}

/// The codec, and the rate and depth, apart: they sit either side of the
/// stars.
fn format_parts(t: &TrackInfo) -> (String, String) {
    let badge = t.badge();
    if t.is_live() {
        return (String::new(), badge);
    }
    match badge.split_once(' ') {
        Some((codec, rate)) if t.lossless => (codec.into(), rate.replace('/', " / ")),
        Some((codec, rate)) => (codec.into(), format!("{rate} kbps")),
        None => (badge, String::new()),
    }
}

/// The format on one line, the way the Minimal look has it: the rate, the
/// depth or the bitrate, and the codec. A station says it's live.
fn facts_line(t: &TrackInfo) -> String {
    if t.is_live() {
        return format!("Live • {}", t.badge())
            .trim_end_matches([' ', '•'])
            .into();
    }
    let khz = (t.sample_rate > 0).then(|| format!("{} kHz", f64::from(t.sample_rate) / 1000.0));
    let how = if t.lossless {
        t.bits.map(|b| format!("{b} bit"))
    } else {
        t.kbps.map(|k| format!("{k} kbps"))
    };
    let codec = (!t.codec.is_empty()).then(|| t.codec.clone());
    let parts: Vec<String> = [khz, how, codec].into_iter().flatten().collect();
    parts.join(" • ")
}

/// The album and its year. A station's is only its name again.
fn album_line(t: &TrackInfo) -> String {
    if t.is_live() {
        return String::new();
    }
    match (t.album.as_deref().unwrap_or_default(), t.year) {
        ("", _) => String::new(),
        (album, Some(y)) if y > 0 => format!("{album} ({y})"),
        (album, _) => album.into(),
    }
}

/// Out of a Mini Player that's smaller than the rest of the window can be.
fn fit_window(ui: &AppWindow) {
    if cfg!(target_os = "android") {
        return;
    }
    let w = ui.window();
    let size = w.size().to_logical(w.scale_factor());
    if size.width < LEAST.0 || size.height < LEAST.1 {
        let to = (size.width.max(LEAST.0), size.height.max(LEAST.1));
        w.set_size(slint::LogicalSize::new(to.0, to.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_either_side_of_the_stars() {
        let of = |codec: &str, lossless, bits, kbps, sample_rate| {
            format_parts(&TrackInfo {
                codec: codec.into(),
                lossless,
                bits,
                kbps,
                sample_rate,
                ..Default::default()
            })
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let flac = of("FLAC", true, Some(16), None, 44_100);
        assert_eq!(flac, pair("FLAC", "44.1 / 16"));
        let mp3 = of("MP3", false, None, Some(320), 44_100);
        assert_eq!(mp3, pair("MP3", "320 kbps"));
        assert_eq!(of("AAC", false, None, None, 0), pair("AAC", ""));
        assert_eq!(of("", false, None, None, 0), pair("", ""));
    }

    #[test]
    fn the_format_on_one_line() {
        let mut t = TrackInfo {
            codec: "FLAC".into(),
            lossless: true,
            bits: Some(16),
            sample_rate: 44_100,
            ..Default::default()
        };
        assert_eq!(facts_line(&t), "44.1 kHz • 16 bit • FLAC");
        t.sample_rate = 96_000;
        t.bits = Some(24);
        assert_eq!(facts_line(&t), "96 kHz • 24 bit • FLAC");
        (t.codec, t.lossless, t.bits, t.kbps) = ("MP3".into(), false, None, Some(320));
        t.sample_rate = 22_050;
        assert_eq!(facts_line(&t), "22.05 kHz • 320 kbps • MP3");
        assert_eq!(facts_line(&TrackInfo::default()), "");
    }

    #[test]
    fn the_album_with_its_year() {
        let of = |album: Option<&str>, year| {
            album_line(&TrackInfo {
                album: album.map(Into::into),
                year,
                ..Default::default()
            })
        };
        assert_eq!(of(Some("Bleach"), Some(1989)), "Bleach (1989)");
        assert_eq!(of(Some("Bleach"), None), "Bleach");
        assert_eq!(of(None, Some(1989)), "");
    }
}
