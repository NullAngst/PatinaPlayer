//! Randomness for anything that has to be hard to guess: Subsonic salts,
//! the remote control code, Plex's device key and ids. All of it comes
//! from the system's secure random source, through aws-lc-rs (already
//! here for HTTPS).

use aws_lc_rs::rand::{SecureRandom, SystemRandom};

/// `N` random bytes. The system's random source failing is a broken
/// system, not something to carry on from with guessable values.
pub fn bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    SystemRandom::new()
        .fill(&mut b)
        .expect("the system's secure random source failed");
    b
}

/// `N` random bytes as lowercase hex, 2N characters.
pub fn hex<const N: usize>() -> String {
    hex::encode(bytes::<N>())
}

/// A random number.
pub fn number() -> u64 {
    u64::from_le_bytes(bytes())
}

/// `len` random decimal digits, every digit equally likely.
pub fn digits(len: usize) -> String {
    let mut out = String::with_capacity(len);
    while out.len() < len {
        for b in bytes::<16>() {
            // 250 is the largest multiple of 10 under 256: anything above
            // it would make 0 to 5 a little likelier, so it's dropped.
            if b < 250 && out.len() < len {
                out.push(char::from(b'0' + b % 10));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_and_no_repeats() {
        assert_eq!(hex::<8>().len(), 16);
        assert_ne!(hex::<16>(), hex::<16>());
        let d = digits(8);
        assert_eq!(d.len(), 8);
        assert!(d.bytes().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn digits_are_spread_evenly() {
        let mut seen = [0u32; 10];
        for c in digits(20_000).bytes() {
            seen[(c - b'0') as usize] += 1;
        }
        // 2000 each on average; a biased digit would sit far outside this.
        assert!(seen.iter().all(|&n| (1700..2300).contains(&n)), "{seen:?}");
    }
}
