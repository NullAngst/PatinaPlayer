//! Plain WAV files, made and read without anything else installed.
#![allow(dead_code)]

use std::path::Path;

/// `frames` of a sine at half of full scale, at 44.1 kHz.
pub fn tone(hz: f64, frames: usize) -> Vec<i16> {
    (0..frames)
        .map(|i| {
            let t = i as f64 / 44_100.0;
            ((t * hz * std::f64::consts::TAU).sin() * 16_000.0) as i16
        })
        .collect()
}

/// Write it as 16-bit stereo, the same on both sides.
pub fn write(p: &Path, mono: &[i16], rate: u32) {
    let len = mono.len() as u32 * 4;
    let mut b = Vec::with_capacity(44 + len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(len + 36).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 2] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in [rate, rate * 4] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in [4u16, 16] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&len.to_le_bytes());
    for s in mono {
        b.extend_from_slice(&s.to_le_bytes());
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(p, b).unwrap();
}
