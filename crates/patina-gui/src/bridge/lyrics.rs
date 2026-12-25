//! The lyrics panel.

use super::*;

impl State {
    /// The lyrics panel. Synced lyrics either keep the playing line in the
    /// middle (all lines sent, the panel scrolls to it) or show from a
    /// couple of lines before it, so it stays in view without scrolling.
    pub(super) fn sync_lyrics(&mut self, ui: &AppWindow) {
        use patina_core::browse::marks::LyricsStatus;
        let stale = self.b.lyrics_stale();
        let pos = self.snap.position;
        let Some(v) = self.b.lyrics() else {
            ui.set_lyrics_open(false);
            return;
        };
        ui.set_lyrics_open(true);
        ui.set_lyrics_title(ss(&v.title));
        let (note, warn, lines, cur, synced): (String, bool, Vec<String>, i32, bool) = match &v
            .status
        {
            LyricsStatus::Looking => ("Looking…".into(), false, Vec::new(), -1, false),
            LyricsStatus::Nothing(why) => (why.clone(), false, Vec::new(), -1, false),
            LyricsStatus::Failed(e) => (format!("Couldn't look: {e}"), true, Vec::new(), -1, false),
            LyricsStatus::Found(l) => {
                let all: Vec<String> = l.lines.iter().map(|x| x.1.clone()).collect();
                let now = if stale { None } else { l.line_at(pos) };
                if l.synced && self.b.config.lyrics.center {
                    let cur = now.map(|c| c as i32).unwrap_or(-1);
                    (l.origin.label().into(), false, all, cur, true)
                } else if l.synced {
                    let first = now.map(|c| c.saturating_sub(2)).unwrap_or(0);
                    let cur = now.map(|c| (c - first) as i32).unwrap_or(-1);
                    (
                        l.origin.label().into(),
                        false,
                        all[first.min(all.len())..].to_vec(),
                        cur,
                        true,
                    )
                } else {
                    (l.origin.label().into(), false, all, -1, false)
                }
            }
        };
        let note = if stale {
            "Another song is playing. Press Lyrics to look it up.".to_string()
        } else {
            note
        };
        ui.set_lyrics_note(ss(note));
        ui.set_lyrics_warn(warn || stale);
        ui.set_lyrics_synced(synced);
        ui.set_lyrics_center(synced && self.b.config.lyrics.center);
        // The lines are only set when they're others: when the next one of
        // the same song comes up, the list just moves on.
        if self.lyrics_shown.0 != lines {
            ui.set_lyrics_lines(ModelRc::from(Rc::new(VecModel::from(
                lines.iter().map(ss).collect::<Vec<_>>(),
            ))));
            ui.set_lyrics_current(cur);
        } else if self.lyrics_shown.1 != cur {
            ui.set_lyrics_current(cur);
        }
        self.lyrics_shown = (lines, cur);
    }

    pub(super) fn toggle_lyrics(&mut self) {
        if self.b.lyrics().is_some() && !self.b.lyrics_stale() {
            self.b.lyrics_hide();
        } else {
            self.b.lyrics_show();
        }
    }
}
