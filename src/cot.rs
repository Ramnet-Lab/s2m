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
    let _ = write!(
        x,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}" type="{ty}" how="{how}" time="{time}" start="{time}" stale="{stale}"><point lat="{lat:.7}" lon="{lon:.7}" hae="{hae:.1}" ce="{ce:.1}" le="{le:.1}"/><detail><contact callsign="{cs}"/><remarks>{remarks}</remarks><__s2m node="{node}" detector="{det}" candidate="{cand}" absAzimuth="{az:.2}" absElevation="{el:.2}" relAzimuth="{raz:.2}" relElevation="{rel:.2}" confidence="{conf:.3}" rangeM="{range:.1}" rangeSource="{rs}" sensorLat="{slat:.7}" sensorLon="{slon:.7}" sensorHae="{shae:.1}"/></detail></event>"#,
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
        cs = esc(&format!("SQH {} {}", t.node, t.candidate)),
        remarks = esc(&format!(
            "SquareHead {} az {:.1} el {:.1} conf {:.2}, range {}",
            t.node, t.abs_azimuth_deg, t.abs_elevation_deg, t.confidence, t.range_source
        )),
        node = esc(&t.node),
        det = esc(&t.detector),
        cand = esc(&t.candidate),
        az = t.abs_azimuth_deg,
        el = t.abs_elevation_deg,
        raz = t.rel_azimuth_deg,
        rel = t.rel_elevation_deg,
        conf = t.confidence,
        range = t.range_m,
        rs = t.range_source,
        slat = t.sensor.lat,
        slon = t.sensor.lon,
        shae = t.sensor.hae,
    );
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
    use crate::translate::SensorPose;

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
        let t = Track {
            uid: "s2m-a<b-1".into(),
            node: "a<b".into(),
            detector: "d".into(),
            candidate: "1".into(),
            time: Utc::now(),
            abs_azimuth_deg: 45.0,
            abs_elevation_deg: 10.0,
            rel_azimuth_deg: 0.0,
            rel_elevation_deg: 0.0,
            confidence: 0.8,
            threshold: None,
            sensor: SensorPose { lat: 1.0, lon: 2.0, hae: 3.0 },
            lat: 1.1,
            lon: 2.1,
            hae: 50.0,
            range_m: 300.0,
            range_source: "assumed",
            ce_m: 300.0,
            le_m: 52.0,
        };
        let x = track_event(&t, &cfg(), Utc::now());
        assert!(x.contains(r#"uid="s2m-a&lt;b-1""#));
        assert!(x.contains(r#"<point lat="1.1000000" lon="2.1000000" hae="50.0""#));
        assert!(!x.contains("a<b"));
    }
}
