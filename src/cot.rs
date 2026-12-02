//! Cursor on Target (CoT) XML events.

use crate::config::CotCfg;
use crate::translate::Track;
use chrono::{DateTime, Duration, Utc};
use std::fmt::Write;

fn ts(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn track_event(t: &Track, cfg: &CotCfg, now: DateTime<Utc>) -> String {
    let mut x = String::with_capacity(1024);
    let nodes: Vec<&str> = t.sources.iter().map(|s| s.node.as_str()).collect();
    let remarks = match (t.kind, t.sources.first()) {
        ("single", Some(s)) => format!(
            "SquareHead {} bearing az {:.1} el {:.1} conf {:.2}, range {}",
            s.node, s.abs_azimuth_deg, s.abs_elevation_deg, s.confidence, t.range_source
        ),
        _ => format!("SquareHead fused from {} ({}), range {}", nodes.len(), nodes.join(", "), t.range_source),
    };
    let _ = write!(
        x,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}" type="{ty}" how="{how}" time="{time}" start="{time}" stale="{stale}"><point lat="{lat:.7}" lon="{lon:.7}" hae="{hae:.1}" ce="{ce:.1}" le="{le:.1}"/><detail><contact callsign="{cs}"/>"#,
        uid = esc(&t.uid),
        ty = esc(&cfg.event_type),
        how = esc(&cfg.how),
        time = ts(t.time),
        stale = ts(now + Duration::seconds(cfg.stale_s)),
        lat = t.lat,
        lon = t.lon,
        hae = t.hae,
        ce = t.ce_m,
        le = t.le_m,
        cs = esc(&format!("SQH {}", t.uid.strip_prefix("s2m-").unwrap_or(&t.uid))),
    );
    if let (Some(course), Some(speed)) = (t.course_deg, t.speed_mps) {
        let _ = write!(x, r#"<track course="{course:.1}" speed="{speed:.1}"/>"#);
    }
    let _ = write!(
        x,
        r#"<remarks>{}</remarks><__s2m kind="{}" rangeSource="{}" confidence="{:.3}">"#,
        esc(&remarks),
        t.kind,
        t.range_source,
        t.confidence
    );
    for s in &t.sources {
        let _ = write!(
            x,
            r#"<source node="{node}" detector="{det}" candidate="{cand}" absAzimuth="{az:.2}" absElevation="{el:.2}" relAzimuth="{raz:.2}" relElevation="{rel:.2}" azSigma="{azs:.2}" elSigma="{els:.2}" confidence="{conf:.3}" rangeM="{range:.1}" sensorLat="{slat:.7}" sensorLon="{slon:.7}" sensorHae="{shae:.1}"/>"#,
            node = esc(&s.node),
            det = esc(&s.detector),
            cand = esc(&s.candidate),
            az = s.abs_azimuth_deg,
            el = s.abs_elevation_deg,
            raz = s.rel_azimuth_deg,
            rel = s.rel_elevation_deg,
            azs = s.azimuth_sigma_deg,
            els = s.elevation_sigma_deg,
            conf = s.confidence,
            range = s.range_m,
            slat = s.sensor.lat,
            slon = s.sensor.lon,
            shae = s.sensor.hae,
        );
    }
    x.push_str("</__s2m></detail></event>");
    x
}

/// TAK-style delete: a t-x-d-d event linking the uid to remove.
pub fn delete_event(uid: &str, now: DateTime<Utc>) -> String {
    let t = ts(now);
    let stale = ts(now + Duration::seconds(20));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{u}-delete" type="t-x-d-d" how="h-g-i-g-o" time="{t}" start="{t}" stale="{stale}"><point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{u}" relation="none" type="none"/><__forcedelete/></detail></event>"#,
        u = esc(uid)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::{SensorPose, Source};

    fn cfg() -> CotCfg {
        CotCfg {
            addr: "239.2.3.1:6969".into(),
            event_type: "a-u-A-M-F-Q".into(),
            how: "m-r".into(),
            stale_s: 10,
            multicast_ttl: 1,
        }
    }

    #[test]
    fn track_xml_escapes_and_has_point() {
        let src = Source {
            node: "a<b".into(),
            detector: "d".into(),
            candidate: "1".into(),
            time: Utc::now(),
            sensor: SensorPose { lat: 1.0, lon: 2.0, hae: 3.0 },
            abs_azimuth_deg: 45.0,
            abs_elevation_deg: 10.0,
            rel_azimuth_deg: 0.0,
            rel_elevation_deg: 0.0,
            azimuth_sigma_deg: 2.0,
            elevation_sigma_deg: 8.2,
            confidence: 0.8,
            threshold: None,
            range_m: 300.0,
        };
        let mut t = Track {
            uid: "s2m-a<b-1".into(),
            kind: "single",
            time: Utc::now(),
            lat: 1.1,
            lon: 2.1,
            hae: 50.0,
            ce_m: 300.0,
            le_m: 52.0,
            course_deg: None,
            speed_mps: None,
            range_source: "assumed",
            range_max_m: None,
            band_agl_m: None,
            confidence: 0.8,
            sources: vec![src.clone()],
        };
        let x = track_event(&t, &cfg(), Utc::now());
        assert!(x.contains(r#"uid="s2m-a&lt;b-1""#));
        assert!(x.contains(r#"<point lat="1.1000000" lon="2.1000000" hae="50.0""#));
        assert!(!x.contains("a<b"));
        assert!(!x.contains("<track "));

        t.kind = "fused";
        t.range_source = "triangulated";
        t.course_deg = Some(90.0);
        t.speed_mps = Some(15.0);
        t.sources.push(Source { node: "c".into(), ..src });
        let x = track_event(&t, &cfg(), Utc::now());
        assert!(x.contains(r#"<track course="90.0" speed="15.0"/>"#));
        assert_eq!(x.matches("<source ").count(), 2);
        assert!(x.ends_with("</__s2m></detail></event>"));
    }
}
