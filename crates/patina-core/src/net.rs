//! The HTTP client every part of the app starts from.
//!
//! On Linux, HTTPS trusts the system's certificate store through the
//! platform verifier. On Android that verifier needs Java glue of its own,
//! so the Android build reads the system's CA files directly instead (the
//! same store Android's own apps trust, minus certificates a user added).
//!
//! FFmpeg does its own HTTPS for streams (radio, and server songs played
//! straight from the server). On Linux its GnuTLS reads the system store
//! by itself. On Android it's Mbed TLS, which has no store of its own, and
//! FFmpeg verifies certificates by default, so every HTTPS stream failed
//! with an I/O error. [`ffmpeg_ca_file`] gives it the same CAs as a file.
//!
//! Both also trust the extra CAs from [`crate::extra_certs`], when there
//! are any.

/// A blocking client builder with the app's TLS trust and User-Agent set
/// up. Every HTTP client in the app starts here.
pub fn client_builder() -> reqwest::blocking::ClientBuilder {
    let b = reqwest::blocking::Client::builder()
        .user_agent(crate::version::USER_AGENT)
        // An address of ours can hold a login, and a host we're sent on to
        // has no business reading it.
        .referer(false);
    let extra = crate::extra_certs::certificates();
    #[cfg(target_os = "android")]
    let b = b.tls_certs_only(android_roots().iter().cloned().chain(extra));
    #[cfg(not(target_os = "android"))]
    let b = if extra.is_empty() {
        b
    } else {
        b.tls_certs_merge(extra)
    };
    b
}

/// A failed request, said without its URL (some carry a login or a
/// Last.fm session key) and with its causes, since reqwest's own message
/// alone is only "error sending request".
pub fn error_text(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(s) = src {
        msg = format!("{msg}: {s}");
        src = s.source();
    }
    msg
}

/// Whether an address is one for a web server.
pub fn is_http(url: &str) -> bool {
    let is = |scheme: &str| {
        url.get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    };
    is("http://") || is("https://")
}

/// The most a response may hold, by what it is, so a broken host or a
/// captive portal can't fill memory. Your own servers' answers have a limit
/// of their own, in `remote/http.rs`.
pub const BODY_JSON: usize = 8 << 20;
pub const BODY_IMAGE: usize = 40 << 20;
pub const BODY_FEED: usize = 64 << 20;

/// The longest a response may take. A client's own timeout only covers one
/// read at a time here, so a host that sends a byte now and then would hold
/// the thread for as long as it likes.
const BODY_TIME: std::time::Duration = std::time::Duration::from_secs(120);

/// A response's body, or an error if it's bigger than `max` bytes or takes
/// too long.
pub fn read_body(resp: reqwest::blocking::Response, max: usize) -> std::io::Result<Vec<u8>> {
    read_body_within(resp, max, BODY_TIME)
}

fn read_body_within(
    mut resp: reqwest::blocking::Response,
    max: usize,
    time: std::time::Duration,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let until = std::time::Instant::now() + time;
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_big(max));
    }
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match resp.read(&mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(without_url(e)),
        }
        if out.len() > max {
            return Err(too_big(max));
        }
        if std::time::Instant::now() >= until {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the answer takes too long",
            ));
        }
    }
}

/// A read error with reqwest's URL taken out: some carry a login or a
/// Last.fm session key in the query.
fn without_url(e: std::io::Error) -> std::io::Error {
    let kind = e.kind();
    match e.into_inner() {
        Some(inner) => match inner.downcast::<reqwest::Error>() {
            Ok(re) => std::io::Error::new(kind, re.without_url()),
            Err(other) => std::io::Error::new(kind, other),
        },
        None => kind.into(),
    }
}

fn too_big(max: usize) -> std::io::Error {
    std::io::Error::other(format!("the answer is over {} MB", max >> 20))
}

/// Where Android keeps its CA certificates: the updatable module first
/// (Android 14 and later), then the system image.
#[cfg(target_os = "android")]
const ANDROID_CA_DIRS: [&str; 2] = [
    "/apex/com.android.conscrypt/cacerts",
    "/system/etc/security/cacerts",
];

#[cfg(target_os = "android")]
fn android_roots() -> &'static [reqwest::Certificate] {
    static ROOTS: std::sync::OnceLock<Vec<reqwest::Certificate>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| {
        for dir in ANDROID_CA_DIRS {
            let v = load_roots(std::path::Path::new(dir));
            if !v.is_empty() {
                return v;
            }
        }
        log::warn!("no CA certificates found; HTTPS won't work");
        Vec::new()
    })
}

/// Every PEM certificate in a folder. Android's files are named by hash
/// (`9d520b32.0`) and carry a text dump before the PEM block, which the
/// parser skips.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn load_roots(dir: &std::path::Path) -> Vec<reqwest::Certificate> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| std::fs::read(e.path()).ok())
        // The parser only checks the PEM later, at connect time; anything
        // without a certificate block in it would fail every connection.
        .filter(|b| b.windows(27).any(|w| w == b"-----BEGIN CERTIFICATE-----"))
        .filter_map(|b| reqwest::Certificate::from_pem(&b).ok())
        .collect()
}

/// A PEM file of trusted CAs for FFmpeg's `ca_file` option, or None when
/// this system keeps none where we look. On Android it's one we write (Mbed
/// TLS has no store of its own). Elsewhere it's the system's own, or with
/// extra CAs one of ours: a `ca_file` replaces GnuTLS's system trust rather
/// than adding to it, so that file holds the system's bundle and the extras
/// together.
/// Built once per run, so CA updates from the system land on next start.
pub fn ffmpeg_ca_file() -> Option<&'static str> {
    static FILE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FILE.get_or_init(build_ffmpeg_ca_file).as_deref()
}

#[cfg(target_os = "android")]
fn build_ffmpeg_ca_file() -> Option<String> {
    let out = crate::config::cache_dir().join("ca-bundle.pem");
    let extra = crate::extra_certs::blocks();
    for dir in ANDROID_CA_DIRS {
        match write_bundle(std::path::Path::new(dir), &extra, &out, mbed::parses) {
            Ok((0, _)) => continue,
            Ok((n, skipped)) => {
                if skipped > 0 {
                    log::info!("CA bundle: {n} from {dir}, {skipped} Mbed TLS can't read left out");
                }
                return Some(out.to_string_lossy().into_owned());
            }
            Err(e) => {
                log::warn!("can't write the CA bundle to {}: {e}", out.display());
                return None;
            }
        }
    }
    log::warn!("no CA certificates found; HTTPS streams won't play");
    None
}

/// The system's CA bundle file, by distribution.
#[cfg(not(target_os = "android"))]
const SYSTEM_BUNDLES: [&str; 6] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
    "/usr/local/share/certs/ca-root-nss.crt",
];

#[cfg(not(target_os = "android"))]
fn build_ffmpeg_ca_file() -> Option<String> {
    let extra = crate::extra_certs::blocks();
    let found = SYSTEM_BUNDLES
        .iter()
        .find_map(|p| Some((*p, std::fs::read_to_string(p).ok()?)));
    if extra.is_empty() {
        // Named even when it's the store FFmpeg would read by itself: not
        // every build of it knows where that is.
        return found.map(|(p, _)| p.to_string());
    }
    let Some((_, system)) = found else {
        log::warn!("no system CA bundle found; streams played by FFmpeg won't trust the extra CA");
        return None;
    };
    let out = crate::config::cache_dir().join("ca-bundle.pem");
    let mut text = system;
    for b in &extra {
        text.push('\n');
        text.push_str(b);
    }
    text.push('\n');
    match crate::atomic_write::write(&out, text) {
        Ok(()) => Some(out.to_string_lossy().into_owned()),
        Err(e) => {
            log::warn!("can't write the CA bundle to {}: {e}", out.display());
            None
        }
    }
}

/// Every PEM certificate block in `dir`, then the `extra` blocks, written
/// to `out` as one file. `accept` gets each block (NUL-terminated, as Mbed
/// TLS wants it) and says whether it goes in. Mbed TLS refuses the whole
/// file if one block in it won't parse, so anything it can't read has to
/// stay out. Returns how many went in and how many were left out; (0, _)
/// writes nothing.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn write_bundle(
    dir: &std::path::Path,
    extra: &[String],
    out: &std::path::Path,
    accept: impl Fn(&[u8]) -> bool,
) -> std::io::Result<(usize, usize)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok((0, 0));
    };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    files.sort();
    let mut blocks: Vec<String> = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|t| crate::extra_certs::pem_blocks(&t))
        .collect();
    let from_dir = blocks.len();
    blocks.extend(extra.iter().cloned());
    let (mut bundle, mut n, mut skipped) = (String::new(), 0, 0);
    for (i, block) in blocks.iter().enumerate() {
        let mut z = Vec::with_capacity(block.len() + 2);
        z.extend_from_slice(block.as_bytes());
        z.extend_from_slice(b"\n\0");
        if accept(&z) {
            bundle.push_str(block);
            bundle.push('\n');
            // The folder's own count: extras alone don't make a store.
            if i < from_dir {
                n += 1;
            }
        } else {
            skipped += 1;
        }
    }
    if n == 0 {
        return Ok((0, skipped));
    }
    // Replaced whole, so FFmpeg never reads half a file.
    crate::atomic_write::write(out, bundle)?;
    Ok((n, skipped))
}

/// Asks the Mbed TLS that FFmpeg is linked against whether it can read a
/// certificate, the same call FFmpeg's `ca_file` loading makes.
#[cfg(all(target_os = "android", feature = "static-ffmpeg"))]
mod mbed {
    use std::ffi::c_int;

    /// Room for an `mbedtls_x509_crt`, which is only ever handled by
    /// pointer here. 3.x's is under 1 KiB on 64-bit.
    #[repr(C, align(16))]
    struct Crt([u8; 4096]);

    unsafe extern "C" {
        fn mbedtls_x509_crt_init(crt: *mut Crt);
        fn mbedtls_x509_crt_free(crt: *mut Crt);
        fn mbedtls_x509_crt_parse(chain: *mut Crt, buf: *const u8, len: usize) -> c_int;
    }

    /// `pem` ends in a NUL, which Mbed TLS needs to take it as PEM.
    pub fn parses(pem: &[u8]) -> bool {
        let mut crt = Box::new(Crt([0; 4096]));
        // SAFETY: crt is a zeroed, aligned buffer bigger than the struct,
        // initialised before use and freed once. pem outlives the call.
        unsafe {
            mbedtls_x509_crt_init(&mut *crt);
            let r = mbedtls_x509_crt_parse(&mut *crt, pem.as_ptr(), pem.len());
            mbedtls_x509_crt_free(&mut *crt);
            r == 0
        }
    }
}

/// Without the static FFmpeg there's no Mbed TLS to ask: take them all.
#[cfg(all(target_os = "android", not(feature = "static-ffmpeg")))]
mod mbed {
    pub fn parses(_: &[u8]) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_android_style_ca_files() {
        // Any CA from this machine's store will do, written the way
        // Android writes them: text first, then the PEM block.
        let Some(pem) = std::fs::read_dir("/etc/ssl/certs").ok().and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "pem"))
                .find_map(|p| std::fs::read_to_string(p).ok())
        }) else {
            eprintln!("no system CA store here, skipping");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let text = format!("Certificate:\n    Data:\n        Version: 3 (0x2)\n{pem}");
        std::fs::write(d.path().join("9d520b32.0"), text).unwrap();
        std::fs::write(d.path().join("junk.0"), "not a certificate").unwrap();
        assert_eq!(load_roots(d.path()).len(), 1);
        assert!(load_roots(&d.path().join("missing")).is_empty());
        // The builder still makes a client.
        assert!(client_builder().build().is_ok());
    }

    #[test]
    fn bundles_pem_blocks_and_leaves_out_rejects() {
        let block = |c: char| {
            format!(
                "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
                c.to_string().repeat(8)
            )
        };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("certs");
        std::fs::create_dir(&src).unwrap();
        // Android style: a text dump first, then the block.
        std::fs::write(
            src.join("a.0"),
            format!("Certificate:\n  Data: x\n{}\n", block('A')),
        )
        .unwrap();
        std::fs::write(src.join("b.0"), format!("{}\n{}\n", block('B'), block('C'))).unwrap();
        std::fs::write(src.join("junk.0"), "not a certificate").unwrap();
        let out = d.path().join("cache/ca-bundle.pem");

        // Everything that parses goes in, NUL-terminated for the check.
        let (n, skipped) = write_bundle(&src, &[], &out, |pem| {
            assert_eq!(pem.last(), Some(&0));
            !pem.windows(8).any(|w| w == b"BBBBBBBB")
        })
        .unwrap();
        assert_eq!((n, skipped), (2, 1));
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains("AAAAAAAA") && text.contains("CCCCCCCC"));
        assert!(!text.contains("BBBBBBBB") && !text.contains("Certificate:"));
        assert!(!text.contains('\0'));

        // Extra CAs go after the folder's, through the same check.
        let with = d.path().join("with-extra.pem");
        let extra = vec![block('E')];
        assert_eq!(write_bundle(&src, &extra, &with, |_| true).unwrap(), (3, 0));
        assert!(
            std::fs::read_to_string(&with)
                .unwrap()
                .ends_with(&format!("{}\n", block('E')))
        );

        // Nothing usable: no file, and the caller tries the next folder.
        let empty = d.path().join("none.pem");
        assert_eq!(write_bundle(&src, &[], &empty, |_| false).unwrap(), (0, 3));
        assert!(!empty.exists());
        assert_eq!(
            write_bundle(&d.path().join("missing"), &[], &empty, |_| true).unwrap(),
            (0, 0)
        );
    }
}
