//! MEDUSA 3 output, per the C++ client SDK 1.0.0 (`integrations_docs/MADUSA_v1.0.0 2`).
//!
//! Tracks go to the Client Manager REST API:
//!
//! ```text
//! POST {url}/api/v1/Tracks?instanceID={instance_id}&category={category}
//! Authorization: Bearer {jwt}
//! Content-Type: application/json; X-Version=1.0
//!
//! [ { "Track": { "TrackIdentity": {...}, "Point": {...}, "Parametric": {...} },
//!     "aliases": [ { "domain": "Operator", "field": "Callsign", "id": "<track uid>" } ] } ]
//! ```
//!
//! The body copies the SDK's own minimal sample track. Single-node tracks
//! also carry the bearing as `Parametric.lineOfBearing`.
//!
//! The SDK has no call to delete a track, so drops are not sent; MEDUSA has
//! to age tracks out. Cues have no MEDUSA type and are not sent either.

use crate::config::MedusaCfg;
use crate::translate::{Event, Track};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use tracing::{info, warn};

pub struct MedusaOut {
    cfg: MedusaCfg,
    base: String,
    instance_id: String,
    sigma_multiplier: f64,
    client: reqwest::Client,
}

impl MedusaOut {
    /// `sigma_multiplier` sizes the line of bearing's sector, as for search boxes.
    pub fn new(cfg: MedusaCfg, sigma_multiplier: f64) -> Result<Self> {
        if !["UI", "RADAR", "EOIR"].contains(&cfg.category.as_str()) {
            bail!("medusa.category must be UI, RADAR or EOIR, not {:?}", cfg.category);
        }
        let instance_id = cfg.instance_id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if !instance_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            bail!("medusa.instance_id must be a UUID, not {instance_id:?}");
        }
        info!(url = %cfg.url, %instance_id, category = %cfg.category, "MEDUSA output");
        let base = cfg.url.trim_end_matches('/').to_string();
        let out = Self { cfg, base, instance_id, sigma_multiplier, client: reqwest::Client::new() };
        out.check_health();
        Ok(out)
    }

    /// Log what `GET /api/v1/health` says, once, so a bad URL or token shows at startup.
    fn check_health(&self) {
        let req = self.client.get(format!("{}/api/v1/health", self.base)).bearer_auth(&self.cfg.jwt);
        tokio::spawn(async move {
            match req.send().await {
                Ok(r) => {
                    let status = r.status();
                    let body = r.text().await.unwrap_or_default();
                    if status.is_success() {
                        info!("MEDUSA health: {}", truncate(&body));
                    } else {
                        warn!("MEDUSA health: status {status}: {}", truncate(&body));
                    }
                }
                Err(e) => warn!("MEDUSA health: {e}"),
            }
        });
    }

    /// Fire-and-forget POST so a slow MEDUSA never stalls ingest.
    pub fn send(&self, ev: &Event) {
        let Event::Track(t) = ev else { return };
        let url = format!(
            "{}/api/v1/Tracks?instanceID={}&category={}",
            self.base, self.instance_id, self.cfg.category
        );
        let body = json!([omni_track(t, &self.cfg, self.sigma_multiplier)]).to_string();
        let req = self
            .client
            .post(url)
            .bearer_auth(&self.cfg.jwt)
            .header(reqwest::header::ACCEPT, "*/*")
            .header(reqwest::header::CONTENT_TYPE, "application/json; X-Version=1.0")
            .body(body);
        tokio::spawn(async move {
            match req.send().await {
                Ok(r) if !r.status().is_success() => {
                    let status = r.status();
                    warn!("MEDUSA POST track: status {status}: {}", truncate(&r.text().await.unwrap_or_default()));
                }
                Ok(_) => {}
                Err(e) => warn!("MEDUSA POST track: {e}"),
            }
        });
    }
}

fn truncate(s: &str) -> &str {
    let end = s.char_indices().nth(300).map_or(s.len(), |(i, _)| i);
    &s[..end]
}

/// One element of the POST body.
pub fn omni_track(t: &Track, cfg: &MedusaCfg, sigma_multiplier: f64) -> Value {
    let mut track = json!({
        "TrackIdentity": { "environment": cfg.environment, "identity": cfg.identity },
        "Point": {
            "latitude": t.lat,
            "longitude": t.lon,
            "hae": t.hae,
            // Not known: needs a geoid model. 0 as in the SDK's minimal sample.
            "mslAltitude": 0.0,
            "circularError": t.ce_m,
            "linearError": t.le_m,
            "course": t.course_deg.unwrap_or(0.0),
            "speed": t.speed_mps.unwrap_or(0.0),
            "ecefData": null,
        },
    });
    if let ("single", Some(s)) = (t.kind, t.sources.first()) {
        track["Parametric"] = json!({
            "lineOfBearing": {
                "bearing": s.abs_azimuth_deg,
                "elevationAngle": s.abs_elevation_deg,
                "accuracyDegrees": s.azimuth_sigma_deg,
                "sectorWidth": 2.0 * sigma_multiplier * s.azimuth_sigma_deg,
                "originOfBearing": { "domain": "S2M", "field": "Node", "networkName": "S2M", "id": s.node },
            }
        });
    }
    json!({
        "Track": track,
        "aliases": [{ "domain": "Operator", "field": "Callsign", "id": t.uid }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::{SensorPose, Source};
    use chrono::Utc;

    fn cfg() -> MedusaCfg {
        MedusaCfg {
            url: "http://medusa:28456/".into(),
            jwt: "t".into(),
            category: "RADAR".into(),
            instance_id: Some("2b0c5f3e-0000-4000-8000-000000000001".into()),
            environment: 1,
            identity: 1,
        }
    }

    fn track(kind: &'static str) -> Track {
        Track {
            uid: "s2m-north-c1".into(),
            kind,
            time: Utc::now(),
            lat: 25.48,
            lon: -80.39,
            hae: 120.0,
            ce_m: 15.0,
            le_m: 40.0,
            course_deg: (kind == "fused").then_some(90.0),
            speed_mps: (kind == "fused").then_some(15.0),
            range_source: if kind == "fused" { "triangulated" } else { "assumed" },
            range_max_m: None,
            band_agl_m: None,
            confidence: 0.9,
            sources: vec![Source {
                node: "north".into(),
                detector: "d".into(),
                candidate: "c1".into(),
                time: Utc::now(),
                sensor: SensorPose { lat: 25.47, lon: -80.39, hae: 2.6 },
                abs_azimuth_deg: 14.0,
                abs_elevation_deg: 16.0,
                rel_azimuth_deg: 14.0,
                rel_elevation_deg: 16.0,
                azimuth_sigma_deg: 2.1,
                elevation_sigma_deg: 6.2,
                confidence: 0.9,
                threshold: None,
                range_m: 300.0,
            }],
        }
    }

    #[test]
    fn fused_track_body_matches_sdk_sample_shape() {
        let v = omni_track(&track("fused"), &cfg(), 2.0);
        assert_eq!(v["aliases"][0], json!({ "domain": "Operator", "field": "Callsign", "id": "s2m-north-c1" }));
        let t = &v["Track"];
        assert_eq!(t["TrackIdentity"], json!({ "environment": 1, "identity": 1 }));
        assert_eq!(t["Point"]["latitude"], json!(25.48));
        assert_eq!(t["Point"]["hae"], json!(120.0));
        assert_eq!(t["Point"]["circularError"], json!(15.0));
        assert_eq!(t["Point"]["course"], json!(90.0));
        assert!(t.get("Parametric").is_none());
    }

    #[test]
    fn single_track_carries_line_of_bearing() {
        let v = omni_track(&track("single"), &cfg(), 2.0);
        let lob = &v["Track"]["Parametric"]["lineOfBearing"];
        assert_eq!(lob["bearing"], json!(14.0));
        assert_eq!(lob["elevationAngle"], json!(16.0));
        assert_eq!(lob["sectorWidth"], json!(8.4));
        assert_eq!(lob["originOfBearing"]["id"], json!("north"));
    }

    #[test]
    fn rejects_unknown_category() {
        let mut c = cfg();
        c.category = "ACOUSTIC".into();
        assert!(MedusaOut::new(c, 2.0).is_err());
    }
}
