//! DLNA renderers (UPnP MediaRenderer): network speakers, AV receivers,
//! smart TVs, Kodi, gmrender. Found with an SSDP search like the media
//! servers in [`crate::remote::dlna`], and told what to play with their
//! AVTransport service: SetAVTransportURI with the stream's URL, then Play.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{Kind, Target};
use crate::control::name::tidy;
use crate::net;
use crate::remote::dlna::{ssdp_group, ssdp_search};
use crate::remote::http;

const RENDERER: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
const AVT: &str = "urn:schemas-upnp-org:service:AVTransport:1";
const RC: &str = "urn:schemas-upnp-org:service:RenderingControl:1";

/// Renderers that answer within `wait`.
pub fn discover(wait: Duration) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for loc in ssdp_search(ssdp_group(), RENDERER, wait) {
        if let Ok((name, _)) = describe(&loc)
            && !out.iter().any(|t| t.addr == loc)
        {
            out.push(Target {
                kind: Kind::Dlna,
                name,
                addr: loc,
            });
        }
    }
    out
}

/// A renderer's name and its absolute AVTransport control URL.
fn describe(location: &str) -> Result<(String, String), String> {
    parse_description(&fetch(location)?, location)
}

fn fetch(location: &str) -> Result<String, String> {
    let c = http::client().map_err(|e| e.to_string())?;
    let body = c
        .get(location)
        .timeout(Duration::from_secs(5))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    // Anything on the network can answer the search.
    let body = net::read_body(body, net::BODY_JSON).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn parse_description(body: &str, location: &str) -> Result<(String, String), String> {
    let doc = roxmltree::Document::parse(body).map_err(|e| format!("description: {e}"))?;
    let text = |node: roxmltree::Node, name: &str| -> Option<String> {
        node.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
    };
    let root = doc.root_element();
    let device = root
        .descendants()
        .find(|n| {
            n.tag_name().name() == "device"
                && text(*n, "deviceType").is_some_and(|t| t.contains("MediaRenderer"))
        })
        .ok_or("that isn't a media renderer")?;
    let control = service_url(body, location, "AVTransport")?;
    let name = text(device, "friendlyName")
        .map(|n| tidy(&n))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "DLNA renderer".into());
    Ok((name, control))
}

/// The control URL of the renderer's service called `which`.
fn service_url(body: &str, location: &str, which: &str) -> Result<String, String> {
    let doc = roxmltree::Document::parse(body).map_err(|e| format!("description: {e}"))?;
    let root = doc.root_element();
    let text = |node: roxmltree::Node, name: &str| -> Option<String> {
        let mut all = node.descendants();
        let found = all.find(|n| n.tag_name().name() == name)?;
        found.text().map(|t| t.trim().to_string())
    };
    let kind = format!(":{which}:");
    let service = root
        .descendants()
        .filter(|n| n.tag_name().name() == "service")
        .find(|n| text(*n, "serviceType").is_some_and(|t| t.contains(&kind)))
        .ok_or_else(|| format!("it has no {which}"))?;
    let control = text(service, "controlURL").unwrap_or_default();
    let base = text(root, "URLBase").filter(|b| !b.is_empty());
    let base = url::Url::parse(base.as_deref().unwrap_or(location)).map_err(|e| e.to_string())?;
    base.join(&control)
        .map(|u| u.to_string())
        .map_err(|e| e.to_string())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The DIDL-Lite a renderer gets with the URL, which some need to know
/// it's audio they can play.
fn didl(url: &str, title: &str) -> String {
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
         <item id=\"patina\" parentID=\"0\" restricted=\"1\">\
         <dc:title>{}</dc:title><upnp:artist>PatinaPlayer</upnp:artist>\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class>\
         <res protocolInfo=\"http-get:*:audio/wav:DLNA.ORG_OP=00;DLNA.ORG_CI=0;\
         DLNA.ORG_FLAGS=01700000000000000000000000000000\">{}</res></item></DIDL-Lite>",
        xml_escape(title),
        xml_escape(url)
    )
}

/// Ask for `action`. What it answered, as XML.
fn soap(control: &str, action: &str, args: &str) -> Result<String, String> {
    soap_to(AVT, control, action, args)
}

/// The same of any of its services.
fn soap_to(service: &str, control: &str, action: &str, args: &str) -> Result<String, String> {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"{service}\"><InstanceID>0</InstanceID>{args}</u:{action}>\
         </s:Body></s:Envelope>"
    );
    let c = http::client().map_err(|e| e.to_string())?;
    let r = c
        .post(control)
        .timeout(Duration::from_secs(8))
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", format!("\"{service}#{action}\""))
        .body(body)
        .send()
        .map_err(|e| e.to_string())?;
    let status = r.status();
    let text = net::read_body(r, net::BODY_JSON).unwrap_or_default();
    let text = String::from_utf8_lossy(&text).into_owned();
    if status.is_success() {
        return Ok(text);
    }
    let detail = said(&text, "errorDescription").unwrap_or_else(|| status.to_string());
    Err(format!("{action} failed: {detail}"))
}

/// What's in the element `name` of an answer.
fn said(xml: &str, name: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let node = doc.descendants().find(|n| n.tag_name().name() == name)?;
    node.text().map(|t| t.trim().to_string())
}

/// Where to ask a renderer things.
pub(super) struct Controls {
    transport: String,
    /// Its volume. Not every one has that.
    rendering: Option<String>,
}

pub(super) fn controls(location: &str) -> Result<Controls, String> {
    let body = fetch(location)?;
    Ok(Controls {
        transport: parse_description(&body, location)?.1,
        rendering: service_url(&body, location, "RenderingControl").ok(),
    })
}

/// How far into the stream it is, in seconds, and whether it counts only
/// whole ones. None while it doesn't play, or doesn't say.
pub(super) fn position(c: &Controls) -> Result<Option<(f64, bool)>, String> {
    let xml = soap(&c.transport, "GetPositionInfo", "")?;
    Ok(said(&xml, "RelTime").and_then(|t| seconds(&t)))
}

pub(super) fn mute(c: &Controls, on: bool) -> Result<(), String> {
    let control = c.rendering.as_deref().ok_or("it has no volume")?;
    let args = format!(
        "<Channel>Master</Channel><DesiredMute>{}</DesiredMute>",
        u8::from(on)
    );
    soap_to(RC, control, "SetMute", &args).map(|_| ())
}

/// "0:01:02.500" as seconds.
fn seconds(t: &str) -> Option<(f64, bool)> {
    let mut all = t.split(':');
    let (h, m, s) = (all.next()?, all.next()?, all.next()?);
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let secs: f64 = s.parse().ok()?;
    let secs = f64::from(h) * 3600.0 + f64::from(m) * 60.0 + secs;
    (secs.is_finite() && secs > 0.0).then_some((secs, !s.contains('.')))
}

/// Whether somebody else's music is on the renderer by now, and not the
/// stream at `url`. One that doesn't say has ours.
fn taken_over(control: &str, url: &str) -> bool {
    let on = soap(control, "GetMediaInfo", "").ok();
    on.and_then(|xml| said(&xml, "CurrentURI"))
        .is_some_and(|on| !on.is_empty() && on != url)
}

/// Point the renderer at the stream and start it, then wait for `stop`
/// and stop it.
pub(super) fn run(t: &Target, url: &str, title: &str, stop: &AtomicBool) -> Result<(), String> {
    let (_, control) = describe(&t.addr)?;
    // Whatever it was playing first, or some refuse a new URI.
    let _ = soap(&control, "Stop", "");
    soap(
        &control,
        "SetAVTransportURI",
        &format!(
            "<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
            xml_escape(url),
            xml_escape(&didl(url, title))
        ),
    )?;
    soap(&control, "Play", "<Speed>1</Speed>")?;
    log::info!("cast: {} is playing the stream", t.name);
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
    }
    if !taken_over(&control, url) {
        let _ = soap(&control, "Stop", "");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renderer_description_gives_its_avtransport() {
        let xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <friendlyName>Living Room</friendlyName>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
        <controlURL>/rc/control</controlURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/avt/control</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;
        let (name, control) =
            parse_description(xml, "http://10.0.0.9:1400/xml/device.xml").unwrap();
        assert_eq!(name, "Living Room");
        assert_eq!(control, "http://10.0.0.9:1400/avt/control");
        let volume = service_url(xml, "http://10.0.0.9:1400/d.xml", "RenderingControl");
        assert_eq!(volume.unwrap(), "http://10.0.0.9:1400/rc/control");
    }

    #[test]
    fn a_place_in_the_stream_is_read() {
        assert_eq!(seconds("0:01:02"), Some((62.0, true)));
        assert_eq!(seconds("01:00:00.250"), Some((3600.25, false)));
        for no in ["NOT_IMPLEMENTED", "0:00:00", "1:2", "", "0:00:-4"] {
            assert_eq!(seconds(no), None, "{no}");
        }
    }

    #[test]
    fn a_server_is_not_a_renderer() {
        let xml = r#"<root><device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType></device></root>"#;
        assert!(parse_description(xml, "http://x/").is_err());
    }

    #[test]
    fn the_metadata_is_escaped() {
        let d = didl("http://h/stream.wav?a=1&b=2", "Rock & Roll");
        assert!(d.contains("Rock &amp; Roll"));
        assert!(d.contains("a=1&amp;b=2"));
    }
}
