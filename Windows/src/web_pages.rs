//! Opening a web page in the default browser.

/// The core only ever asks for http and https.
pub fn open(url: &str) -> bool {
    match open::that_detached(url) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("can't open the browser: {e}");
            false
        }
    }
}
