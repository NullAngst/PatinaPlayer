//! What goes inside an encrypted message, and comes out of it: a small
//! HTTP request, or the answer to one.

use std::io::{Read, Write};

use crate::http_server::Request;

/// Answers at least this big are squeezed: a list of a few hundred songs.
/// Less is a packet or two either way. Pictures and sound aren't: it's
/// work, and they don't get much smaller.
const SQUEEZE: usize = 16 * 1024;
/// The biggest answer: a queue and a list of 100,000 songs each, with room
/// to spare.
pub const ANSWER_MAX: usize = 512 << 20;
/// The kind of anything encrypted.
pub const SEALED: &str = "application/octet-stream";

/// A request as it goes inside: "POST /api/cmd", a line break, the body.
pub fn pack_request(what: &str, body: &[u8]) -> Vec<u8> {
    [what.as_bytes(), b"\n", body].concat()
}

pub fn unpack_request(said: Vec<u8>) -> Option<Request> {
    let (what, body) = first_line(said)?;
    let (method, target) = what.split_once(' ')?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Some(Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        headers: Vec::new(),
        body,
    })
}

/// An answer as it goes inside: "200" or "200 gzip", a line break, the
/// body. Squeezed before it's encrypted, since nothing is left to squeeze
/// after.
pub fn pack_answer(status: &str, kind: &str, body: Vec<u8>) -> Vec<u8> {
    let status = status.split(' ').next().unwrap_or_default();
    let dense = kind.starts_with("image/") || kind.starts_with("audio/");
    let small = (body.len() >= SQUEEZE && !dense)
        .then(|| squeeze(&body))
        .flatten();
    match small {
        Some(b) => [status.as_bytes(), b" gzip\n", &b].concat(),
        None => [status.as_bytes(), b"\n", &body].concat(),
    }
}

pub fn unpack_answer(said: Vec<u8>) -> Option<(u16, Vec<u8>)> {
    let (status, body) = first_line(said)?;
    match status.split_once(' ') {
        Some((s, "gzip")) => Some((s.parse().ok()?, unsqueeze(&body)?)),
        Some(_) => None,
        None => Some((status.parse().ok()?, body)),
    }
}

/// The first line, and what's after it.
fn first_line(mut said: Vec<u8>) -> Option<(String, Vec<u8>)> {
    let end = said.iter().position(|&b| b == b'\n')?;
    let rest = said.split_off(end + 1);
    said.truncate(end);
    Some((String::from_utf8(said).ok()?, rest))
}

fn squeeze(body: &[u8]) -> Option<Vec<u8>> {
    let out = Vec::with_capacity(body.len() / 6);
    let mut z = flate2::write::GzEncoder::new(out, flate2::Compression::fast());
    z.write_all(body).ok()?;
    z.finish().ok()
}

fn unsqueeze(small: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(small)
        .take(ANSWER_MAX as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= ANSWER_MAX).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_inside_comes_out() {
        let r = unpack_request(pack_request("POST /api/art?target=a%20b", b"\n\0\xff\n")).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/art"));
        assert_eq!(r.param("target").unwrap(), b"a b");
        assert_eq!(r.body, b"\n\0\xff\n");

        let long = b"songs ".repeat(SQUEEZE);
        for (kind, squeezed) in [("application/json", true), ("image/png", false)] {
            for body in [&b""[..], b"\nx", &long] {
                let said = pack_answer("404 Not Found", kind, body.to_vec());
                assert_eq!(said.len() < body.len(), squeezed && body.len() > SQUEEZE);
                assert_eq!(unpack_answer(said).unwrap(), (404, body.to_vec()));
            }
        }
        for odd in ["", "200", "200 zip\n", "ok\n", "200 gzip\nnot it"] {
            assert!(unpack_answer(odd.into()).is_none(), "{odd}");
        }
    }
}
