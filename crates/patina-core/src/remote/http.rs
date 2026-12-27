//! HTTP and JSON bits both server kinds share.

use std::time::Duration;

use serde::{Deserialize, Deserializer};

use super::{RemoteError, Result};

/// The most one answer from your own server may hold. An 85,000 song
/// library is a big answer, and a broken server's never ends.
pub const BODY_SERVER: usize = 256 << 20;

pub fn client() -> Result<reqwest::blocking::Client> {
    build(true)
}

/// One that only follows a server's redirects to itself: Plex's token is
/// in a header, which would go along to anywhere.
pub fn client_for_one_host() -> Result<reqwest::blocking::Client> {
    build(false)
}

/// Whether a server may send us on from one address to the other. Never
/// off HTTPS: the login would cross the network for anybody to read.
fn may_follow(from: &url::Url, to: &url::Url, elsewhere: bool) -> std::result::Result<(), String> {
    if from.scheme() == "https" && to.scheme() != "https" {
        return Err("the server sends us from HTTPS to an address without it".into());
    }
    if !elsewhere && from.host_str() != to.host_str() {
        return Err("the server sends us to another one".into());
    }
    Ok(())
}

fn build(elsewhere: bool) -> Result<reqwest::blocking::Client> {
    crate::net::client_builder()
        .redirect(reqwest::redirect::Policy::custom(move |a| {
            if a.previous().len() > 10 {
                return a.error("too many redirects");
            }
            let ok = match a.previous().last() {
                Some(from) => may_follow(from, a.url(), elsewhere),
                None => Ok(()),
            };
            match ok {
                Ok(()) => a.follow(),
                Err(why) => a.error(why),
            }
        }))
        .connect_timeout(Duration::from_secs(10))
        // Big libraries make for slow first pages on small servers.
        .timeout(Duration::from_secs(60))
        // Let go of idle connections before a server or a phone's network
        // drops them: reusing a dead one fails the next request.
        .pool_idle_timeout(Duration::from_secs(15))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
        .map_err(|e| RemoteError::Http(e.to_string()))
}

/// The error text without the URL reqwest likes to include, since ours
/// carry credentials.
pub fn http_err(e: reqwest::Error) -> RemoteError {
    RemoteError::Http(crate::net::error_text(e))
}

/// A server's answer, whole.
pub fn body_of(resp: reqwest::blocking::Response) -> Result<Vec<u8>> {
    crate::net::read_body(resp, BODY_SERVER).map_err(|e| RemoteError::Http(e.to_string()))
}

pub fn get_bytes(
    c: &reqwest::blocking::Client,
    url: &str,
    query: &[(&str, String)],
) -> Result<(Vec<u8>, String)> {
    checked(c.get(url).query(query).send().map_err(http_err)?)
}

/// An answer's body and what it says it is, or what its HTTP status means.
/// A proxy in front of the server answers with one when the server doesn't.
pub fn checked(resp: reqwest::blocking::Response) -> Result<(Vec<u8>, String)> {
    let status = resp.status();
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = body_of(resp)?;
    if status == reqwest::StatusCode::UNAUTHORIZED {
        // Some servers answer bad logins with a 401 and a JSON body; let
        // the caller read the body if there is one.
        if !ctype.contains("json") {
            return Err(RemoteError::Auth);
        }
    } else if status == reqwest::StatusCode::INTERNAL_SERVER_ERROR && !ctype.contains("json") {
        // It's there, and tripped over this one thing. The other 5xx come
        // from a proxy in front of a server that's down.
        return Err(RemoteError::Server {
            code: 500,
            message: format!("HTTP {status}"),
        });
    } else if !status.is_success() && !ctype.contains("json") {
        return Err(RemoteError::Http(format!("HTTP {status}")));
    }
    Ok((body, ctype))
}

/// Ids come as strings from most servers and as numbers from some.
pub fn id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        S(String),
        I(i64),
        F(f64),
    }
    Ok(match Id::deserialize(d)? {
        Id::S(s) => s,
        Id::I(i) => i.to_string(),
        Id::F(f) => format!("{f}"),
    })
}

pub fn opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    struct W(#[serde(deserialize_with = "id")] String);
    Ok(Option::<W>::deserialize(d)?
        .map(|w| w.0)
        .filter(|s| !s.is_empty()))
}

/// A number that may come as a string ("320"), a number, or null.
pub fn num<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<f64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum N {
        F(f64),
        S(String),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Option::<N>::deserialize(d)? {
        Some(N::F(f)) => Some(f),
        Some(N::S(s)) => s.trim().parse().ok(),
        Some(N::Other(_)) | None => None,
    })
}

/// A length in seconds. A server can say anything here ("inf", or a number
/// with thirty digits), and what doesn't fit is no length.
pub fn secs(s: Option<f64>) -> Option<Duration> {
    s.filter(|s| *s > 0.0)
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
}

/// A list the server may send as a single object when there's one item,
/// or leave out when there are none.
pub fn list<'de, D, T>(d: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum L<T> {
        Many(Vec<T>),
        One(T),
    }
    Ok(match Option::<L<T>>::deserialize(d)? {
        Some(L::Many(v)) => v,
        Some(L::One(t)) => vec![t],
        None => Vec::new(),
    })
}

/// ISO 8601 or RFC 3339 dates, or Unix seconds, to Unix seconds.
pub fn date_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|d| d.timestamp())
        .ok()
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S"))
                .map(|d| d.and_utc().timestamp())
                .ok()
        })
}

/// A short random string for Subsonic salts.
pub fn salt() -> String {
    crate::random::hex::<8>()
}

/// "flac" and friends, for the lossless flag on server songs.
pub fn lossless_suffix(suffix: &str) -> bool {
    matches!(
        suffix.to_ascii_lowercase().as_str(),
        "flac" | "alac" | "wav" | "aif" | "aiff" | "ape" | "wv" | "dsf" | "dff" | "tta"
    )
}

/// The codec name the badge shows, from a file extension.
pub fn codec_name(suffix: &str) -> String {
    match suffix.to_ascii_lowercase().as_str() {
        "flac" => "FLAC".into(),
        "mp3" => "MP3".into(),
        "m4a" | "aac" | "mp4" => "AAC".into(),
        "alac" => "ALAC".into(),
        "ogg" | "oga" => "Vorbis".into(),
        "opus" => "Opus".into(),
        "wav" => "WAV".into(),
        "aif" | "aiff" => "AIFF".into(),
        "ape" => "APE".into(),
        "wv" => "WavPack".into(),
        "dsf" | "dff" => "DSD".into(),
        "" => String::new(),
        other => other.to_ascii_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date_secs("1700000000"), Some(1_700_000_000));
        assert_eq!(date_secs("2023-11-14T22:13:20Z"), Some(1_700_000_000));
        assert_eq!(date_secs("2023-11-14T22:13:20.000Z"), Some(1_700_000_000));
        assert_eq!(date_secs("2023-11-14 22:13:20"), Some(1_700_000_000));
        assert_eq!(date_secs("soon"), None);
    }

    #[test]
    fn a_login_isnt_sent_on_in_the_clear() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let ok = |a: &str, b: &str, elsewhere| may_follow(&u(a), &u(b), elsewhere).is_ok();
        assert!(ok("http://nas/rest", "https://nas/rest", true));
        assert!(ok("http://nas/rest", "http://music.lan/rest", true));
        assert!(!ok("https://nas/rest", "http://nas/rest", true));
        assert!(!ok("https://nas/", "https://other/", false));
        assert!(ok("http://nas/", "http://nas:32400/web", false));
    }

    #[test]
    fn lengths() {
        assert_eq!(secs(Some(1.5)), Some(Duration::from_millis(1500)));
        for odd in [0.0, -3.0, f64::INFINITY, f64::NAN, 1e30] {
            assert_eq!(secs(Some(odd)), None, "{odd}");
        }
    }

    #[test]
    fn ids_and_lists() {
        #[derive(Deserialize)]
        struct T {
            #[serde(deserialize_with = "id")]
            a: String,
            #[serde(default, deserialize_with = "list")]
            b: Vec<u32>,
            #[serde(default, deserialize_with = "num")]
            c: Option<f64>,
        }
        let t: T = serde_json::from_str(r#"{"a": 12, "b": 3, "c": "4.5"}"#).unwrap();
        assert_eq!((t.a.as_str(), t.b, t.c), ("12", vec![3], Some(4.5)));
        let t: T = serde_json::from_str(r#"{"a": "x"}"#).unwrap();
        assert!(t.b.is_empty() && t.c.is_none());
    }
}
