//! CoT ingest (port of monitor.py's cot_listener): listen to the TAK SA
//! multicast and keep the live tracks for the map (/api/tracks).
//!
//! XML CoT and TAK Protocol v1 mesh messages (0xbf 0x01 0xbf + protobuf) are
//! both read. Only atoms ("a-..." types: markers and tracks) are kept, not
//! drawings or control messages. Detections are left out, since the map shows
//! them as s2m's own processed tracks: s2m's CoT (uid s2m-...) and any
//! non-friendly air track, such as the arrays' built-in detections.

use super::devices::now_s;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub name: String,
    pub cot_type: String,
    pub affil: &'static str,
    pub dim: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    pub course: Option<f64>,
    pub speed: Option<f64>,
    pub at: f64,
}

pub struct CotIn {
    tracks: Mutex<HashMap<String, Track>>,
    stale_s: f64,
}

// TAK Protocol v1 (takproto's takmessage/cotevent/detail/contact/track), only
// the fields used here.
#[derive(Clone, PartialEq, prost::Message)]
struct TakMessage {
    #[prost(message, optional, tag = "2")]
    cot_event: Option<CotEvent>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct CotEvent {
    #[prost(string, tag = "1")]
    r#type: String,
    #[prost(string, tag = "5")]
    uid: String,
    #[prost(double, tag = "10")]
    lat: f64,
    #[prost(double, tag = "11")]
    lon: f64,
    #[prost(double, tag = "12")]
    hae: f64,
    #[prost(message, optional, tag = "15")]
    detail: Option<Detail>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct Detail {
    #[prost(message, optional, tag = "2")]
    contact: Option<Contact>,
    #[prost(message, optional, tag = "7")]
    track: Option<TrackPb>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct Contact {
    #[prost(string, tag = "2")]
    callsign: String,
}
#[derive(Clone, PartialEq, prost::Message)]
struct TrackPb {
    #[prost(double, tag = "1")]
    speed: f64,
    #[prost(double, tag = "2")]
    course: f64,
}

/// Affiliation and dimension from a 2525-style type like a-f-A-M-F-Q.
pub fn classify(cot_type: &str) -> (&'static str, &'static str) {
    let mut p = cot_type.split('-').skip(1);
    let affil = match p.next() {
        Some("f") => "friendly",
        Some("h") => "hostile",
        Some("n") => "neutral",
        Some("s") => "suspect",
        Some("j") => "joker",
        Some("k") => "faker",
        Some("p") => "pending",
        Some("a") => "assumedfriend",
        _ => "unknown",
    };
    let dim = match p.next() {
        Some("A") => "air",
        Some("G") => "ground",
        Some("S") => "sea",
        Some("U") => "subsurface",
        Some("F") => "sof",
        Some("P") => "space",
        _ => "other",
    };
    (affil, dim)
}

fn is_detection(uid: &str, affil: &str, dim: &str) -> bool {
    uid.starts_with("s2m-") || (dim == "air" && affil != "friendly")
}

/// (uid, track) from one datagram, if it is a track to keep.
pub fn parse(data: &[u8], now: f64) -> Option<(String, Track)> {
    let (uid, cot_type, name, lat, lon, hae, course, speed) = if data.starts_with(&[0xbf, 0x01, 0xbf]) {
        let m: TakMessage = prost::Message::decode(&data[3..]).ok()?;
        let e = m.cot_event?;
        let d = e.detail.unwrap_or_default();
        let name = d.contact.map(|c| c.callsign).filter(|c| !c.is_empty());
        let (course, speed) = match d.track {
            Some(t) if t.speed != 0.0 => (Some(t.course), Some(t.speed)),
            _ => (None, None),
        };
        (e.uid, e.r#type, name, e.lat, e.lon, e.hae, course, speed)
    } else if data.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<') {
        let text = String::from_utf8_lossy(data);
        let doc = roxmltree::Document::parse(&text).ok()?;
        let ev = doc.root_element();
        if ev.tag_name().name() != "event" {
            return None;
        }
        let pt = ev.children().find(|n| n.has_tag_name("point"))?;
        let f = |n: roxmltree::Node, k: &str| n.attribute(k).and_then(|v| v.parse::<f64>().ok());
        let detail = ev.children().find(|n| n.has_tag_name("detail"));
        let name = detail.and_then(|d| d.children().find(|n| n.has_tag_name("contact"))).and_then(|c| c.attribute("callsign")).map(str::to_string);
        let tr = detail.and_then(|d| d.children().find(|n| n.has_tag_name("track")));
        (
            ev.attribute("uid")?.to_string(),
            ev.attribute("type").unwrap_or("").to_string(),
            name,
            f(pt, "lat")?,
            f(pt, "lon")?,
            f(pt, "hae").unwrap_or(0.0),
            tr.and_then(|t| f(t, "course")),
            tr.and_then(|t| f(t, "speed")),
        )
    } else {
        return None;
    };
    if uid.is_empty() || (lat == 0.0 && lon == 0.0) || !cot_type.starts_with("a-") {
        return None;
    }
    let (affil, dim) = classify(&cot_type);
    if is_detection(&uid, affil, dim) {
        return None;
    }
    let name = name.unwrap_or_else(|| uid.clone());
    Some((uid, Track { name, cot_type, affil, dim, lat, lon, hae, course, speed, at: now }))
}

impl CotIn {
    pub fn new(stale_s: f64) -> Arc<Self> {
        Arc::new(Self { tracks: Mutex::new(HashMap::new()), stale_s })
    }

    pub fn ingest(&self, data: &[u8]) {
        if let Some((uid, t)) = parse(data, now_s()) {
            self.tracks.lock().expect("cot tracks").insert(uid, t);
        }
    }

    /// Live tracks, as /api/tracks sends them; ones unseen for stale_s are dropped.
    pub fn snapshot(&self) -> Vec<Value> {
        let now = now_s();
        let mut t = self.tracks.lock().expect("cot tracks");
        t.retain(|_, v| now - v.at <= self.stale_s);
        t.iter()
            .map(|(uid, v)| {
                json!({"uid": uid, "name": v.name, "type": v.cot_type, "affil": v.affil, "dim": v.dim,
                       "lat": v.lat, "lon": v.lon, "hae": v.hae, "course": v.course, "speed": v.speed})
            })
            .collect()
    }
}

/// Join `group` on `iface` (0.0.0.0: the default interface) and feed every datagram to `cot`.
pub async fn listen(cot: Arc<CotIn>, group: Ipv4Addr, port: u16, iface: Ipv4Addr) {
    let sock = (|| -> std::io::Result<tokio::net::UdpSocket> {
        let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
        s.set_reuse_address(true)?;
        s.set_reuse_port(true)?;
        s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port).into())?;
        s.join_multicast_v4(&group, &iface)?;
        s.set_nonblocking(true)?;
        tokio::net::UdpSocket::from_std(s.into())
    })();
    let sock = match sock {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("dashboard: CoT ingest on {group}:{port}: {e}");
            return;
        }
    };
    tracing::info!(%group, port, "dashboard: CoT ingest joined");
    let mut buf = vec![0u8; 65535];
    loop {
        if let Ok((n, _)) = sock.recv_from(&mut buf).await {
            cot.ingest(&buf[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_track() {
        let x = br#"<?xml version="1.0"?><event version="2.0" uid="ANDROID-1" type="a-f-G-U-C" how="m-g"><point lat="25.5" lon="-80.4" hae="3" ce="9" le="9"/><detail><contact callsign="BRAVO"/><track course="90" speed="2.5"/></detail></event>"#;
        let (uid, t) = parse(x, 1.0).unwrap();
        assert_eq!((uid.as_str(), t.name.as_str(), t.affil, t.dim), ("ANDROID-1", "BRAVO", "friendly", "ground"));
        assert_eq!((t.lat, t.lon, t.hae, t.course, t.speed), (25.5, -80.4, 3.0, Some(90.0), Some(2.5)));
    }

    #[test]
    fn protobuf_track_from_takproto() {
        // Encoded by takproto (Python): ANDROID-abc123, a-f-G-U-C, ALPHA 1, speed 3.5, course 270.
        let hex = "bf01bf125c0a09612d662d472d552d432a0e414e44524f49442d6162633132334a036d2d6751c976be9f1a7f394059d93d7958a81954c06100000000000029407a1f12091207414c50484120313a12090000000000000c40110000000000e07040";
        let b: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let (uid, t) = parse(&b, 1.0).unwrap();
        assert_eq!((uid.as_str(), t.cot_type.as_str(), t.name.as_str()), ("ANDROID-abc123", "a-f-G-U-C", "ALPHA 1"));
        assert_eq!((t.lat, t.lon, t.hae, t.speed, t.course), (25.4965, -80.4009, 12.5, Some(3.5), Some(270.0)));
    }

    #[test]
    fn detections_and_drawings_left_out() {
        let ev = |uid: &str, ty: &str| format!(r#"<event uid="{uid}" type="{ty}"><point lat="25.5" lon="-80.4" hae="0"/></event>"#);
        assert!(parse(ev("s2m-AS1-sensor-x", "a-u-A-M-F-Q").as_bytes(), 0.0).is_none(), "s2m's own CoT");
        assert!(parse(ev("HX128IPM-1.uas.2", "a-u-A-M-F-Q").as_bytes(), 0.0).is_none(), "array's built-in detection");
        assert!(parse(ev("s2m-lob-x", "u-d-f").as_bytes(), 0.0).is_none(), "a drawing");
        assert!(parse(ev("T1", "a-f-A-M-F-Q").as_bytes(), 0.0).is_some(), "friendly air is kept");
    }
}
