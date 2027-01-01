//! Files with a damaged stretch: the rest still plays. Needs the `ffmpeg`
//! command on PATH.

use std::path::Path;
use std::process::Command as Proc;

use patina_core::audio::decoder::Source;

/// Ten seconds of noise, which leaves no quiet stretches to compress away.
fn make(path: &Path, codec: &[&str]) {
    let st = Proc::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "anoisesrc=a=0.3:r=44100:d=10:seed=1"])
        .args(codec)
        .arg(path)
        .status()
        .expect("ffmpeg must be installed");
    assert!(st.success());
}

fn seconds(path: &Path) -> f64 {
    let mut src = Source::open(path).unwrap();
    let rate = src.format().rate as f64;
    let (mut out, mut total) = (Vec::new(), 0);
    loop {
        out.clear();
        match src.decode_into(&mut out) {
            Ok(0) => return total as f64 / rate,
            Ok(n) => total += n,
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                return total as f64 / rate;
            }
        }
    }
}

#[test]
fn a_damaged_stretch_doesnt_end_the_song() {
    let dir = tempfile::tempdir().unwrap();
    let kinds: [(&str, &[&str]); 7] = [
        ("flac", &[]),
        ("mp3", &["-c:a", "libmp3lame", "-b:a", "192k"]),
        ("m4a", &["-c:a", "aac"]),
        ("ogg", &["-c:a", "libvorbis"]),
        ("opus", &["-c:a", "libopus"]),
        // In blocks of a second. Newer FFmpegs make them tiny otherwise.
        ("wv", &["-af", "asetnsamples=n=44100", "-c:a", "wavpack"]),
        ("alac.m4a", &["-c:a", "alac"]),
    ];
    let mut short = Vec::new();
    for (ext, codec) in kinds {
        let p = dir.path().join(format!("a.{ext}"));
        make(&p, codec);
        let whole = seconds(&p);
        let mut b = std::fs::read(&p).unwrap();
        // 2% of the file, a third of the way in, as a bad sector leaves it.
        for fill in [0u8, 0xff, 0x55] {
            let at = b.len() / 3;
            let n = b.len() / 50;
            b[at..at + n].fill(fill);
            std::fs::write(&p, &b).unwrap();
            let left = seconds(&p);
            if left < whole - 2.0 {
                short.push(format!("{ext} {fill:02x}: {left:.2} of {whole:.2} s"));
            }
        }
    }
    assert!(short.is_empty(), "{short:#?}");
}

#[test]
fn a_file_that_is_all_damage_doesnt_open() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.m4a");
    make(&p, &["-c:a", "alac"]);
    let mut b = std::fs::read(&p).unwrap();
    // The table of contents at the end is whole; no piece of audio is.
    let toc = b.windows(4).position(|w| w == b"moov").unwrap() - 4;
    b[64..toc].fill(0x55);
    std::fs::write(&p, &b).unwrap();
    assert!(Source::open(&p).is_err());
}

/// Forty-four bytes that say they're a WAV. On repeat it would be opened
/// over and over.
#[test]
fn a_header_without_a_song_doesnt_open() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.wav");
    make(&p, &[]);
    let mut b = std::fs::read(&p).unwrap();
    let data = b.windows(4).position(|w| w == b"data").unwrap();
    b.truncate(data + 8);
    b[data + 4..].fill(0);
    std::fs::write(&p, &b).unwrap();
    assert!(Source::open(&p).is_err());
}
