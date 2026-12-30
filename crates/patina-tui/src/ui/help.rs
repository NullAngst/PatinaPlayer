//! The key help.

use super::*;

/// Longer than most terminals are high, so it scrolls.
pub(super) fn draw_help(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    const KEYS: &[(&str, &str)] = &[
        (":", "Run anything by name: type a few letters of it"),
        ("c   Ctrl+Space", "Play / pause (Space too, outside lists)"),
        (
            "Space   U   Esc",
            "Pick the row and move down; pick every row or none; let them go",
        ),
        ("n / b", "Next / back"),
        ("Left / Right", "Seek 5 s (Shift: 30 s)"),
        ("+ / -   m", "Volume, mute"),
        ("s   r", "Shuffle, cycle repeat"),
        (
            "1 to 9, 0",
            "Folders, Artists, Albums, Songs, Genres, Playlists, Radio, Podcasts, Queue, Downloads",
        ),
        ("Tab", "Switch between sidebar and list"),
        ("/", "Search the library; in Settings, find a setting"),
        ("Enter", "Open, or play from here"),
        ("v / V", "Play the whole view in order / shuffled"),
        ("e", "Add the whole view to the queue"),
        ("P", "Add the whole view to a playlist"),
        ("Esc / Backspace", "Back up a level"),
        ("a / A", "Add to queue / play next"),
        ("i / I", "Go to the selected song's album / artist"),
        ("p", "Add to a playlist"),
        ("T", "Edit the tags of a song or a whole album"),
        (
            "f / F",
            "Keep the selection / the whole view offline, or stop",
        ),
        (
            "X",
            "Mix from the selection: an artist, album, song, or the marked genres",
        ),
        (
            "M",
            "Genres: mark one for a genre mix. Queue: save the mix playing",
        ),
        ("o / O", "Sort Albums or Songs / reverse Songs"),
        ("B", "Browse the next source: all, local, each server"),
        (
            "t",
            "Artists: album or track artist. Genre: albums or songs",
        ),
        ("[ ]   z", "Podcast speed, silence trimming"),
        (
            "Z",
            "Sleep timer: pause after a while (45, 1h30), at a time (23:30), or at the end of the song (end)",
        ),
        ("q", "Queue panel"),
        (".", "Go to the playing track in Queue"),
        (
            "Queue",
            "d remove (the picked ones, if any), J/K move, S add to a playlist, > export, L load the server's queue, C clear",
        ),
        (
            "Playlists",
            "N new, S new smart, R rename, E edit smart, D delete; inside: d, J/K",
        ),
        (
            "< / >",
            "Import an .m3u/.m3u8/.pls file or a smart playlist file / export the playlist, the view or the queue",
        ),
        (
            "}",
            "Export a smart playlist's rules, to import on another device with <",
        ),
        (
            "Ctrl+T",
            "Play on a device: another PatinaPlayer, a TV, a Chromecast, DLNA or Snapcast",
        ),
        (
            "Ctrl+G",
            "Output On: play on several devices at once, in step",
        ),
        (
            "Ctrl+R / Ctrl+X",
            "Control a device: its app takes over this screen / exit remote control",
        ),
        (
            "Ctrl+Z",
            "Undo: put back what was just deleted or taken out (for 10 seconds)",
        ),
        ("H", "Recently played"),
        (
            "Ctrl+N",
            "Now Playing: the cover, the format and the sound chain",
        ),
        (
            "Ctrl+P",
            "Send the picked rows, or the selection, to the iPod",
        ),
        ("Radio", "N new, E edit, T test, D delete, J/K move"),
        (
            "Settings",
            "Enter change, h/l step, N add folder, d remove folder or server; on a server Enter syncs, E edits",
        ),
        (
            "Podcasts",
            "N subscribe, D unsubscribe; episodes: w download, x delete, P played",
        ),
        (
            "Downloads",
            "w pause or resume, x cancel or unpin, W pause all, C clear the cache",
        ),
        (
            "EQ (Ctrl+E)",
            "Enter change, h/l ±0.5 dB, H/L move a band, o on/off, d remove a band",
        ),
        (
            "Amp (Ctrl+A)",
            "Enter change, h/l turn a knob, o rack on/off; add, move and remove devices from their rows",
        ),
        ("Ctrl+O", "Pick the output device"),
        (
            "Ctrl+L",
            "Lyrics for the song playing (looked up only then)",
        ),
        (
            "* / y / Y",
            "Star a folder, album or artist; rate the selection; rate the song playing",
        ),
        ("F5", "Check folders and podcast feeds for changes"),
        (
            "Mouse",
            "Click, double-click to play, right-click back, drag bars",
        ),
        (
            "l",
            "Love the song playing (Last.fm, and a star on its server if set)",
        ),
        (
            "Media keys",
            "Work through MPRIS, as does the desktop's media widget",
        ),
        ("Ctrl+Q", "Quit"),
    ];
    const KEYS_W: usize = 18;
    let w = 84.min(area.width);
    let says_w = (w as usize).saturating_sub(KEYS_W + 3);
    let lines: Vec<Line> = KEYS
        .iter()
        .flat_map(|(k, v)| {
            let says = textwrap_lines(v, says_w).into_iter().enumerate();
            says.map(|(i, says)| {
                let k = if i == 0 { *k } else { "" };
                Line::from(vec![
                    Span::styled(format!(" {k:<17}"), Style::default().fg(t.verdigris)),
                    Span::styled(says, Style::default().fg(t.text)),
                ])
            })
        })
        .collect();
    let r = popup(area, w, lines.len() as u16 + 2);
    f.render_widget(Clear, r);
    let more = lines
        .len()
        .saturating_sub(r.height.saturating_sub(2) as usize);
    app.help_top = app.help_top.min(more);
    let title = if more == 0 {
        "Keys"
    } else {
        "Keys. Up and Down scroll, any other key closes"
    };
    let page = Paragraph::new(lines).scroll((app.help_top as u16, 0));
    f.render_widget(page.block(frame_block(app, title)), r);
}
