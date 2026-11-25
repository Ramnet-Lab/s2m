//! Turn SquareHead frames into normalized track events.

use crate::config::Config;
use crate::cue::{Bearing, Cue, Cuer};
use crate::registry::Registry;
use crate::geo;
use crate::ingest::Frame;
use crate::squarehead::{self, Candidate, Inbound};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tracing::warn;

#[derive(Debug, Clone, Serialize)]
pub struct SensorPose {
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    pub uid: String,
    pub node: String,
    pub detector: String,
    pub candidate: String,
    /// Detection time from the node clock (falls back to arrival time).
    pub time: DateTime<Utc>,
    pub abs_azimuth_deg: f64,
    pub abs_elevation_deg: f64,
    pub rel_azimuth_deg: f64,
    pub rel_elevation_deg: f64,
    pub confidence: f64,
    pub threshold: Option<f64>,
    pub sensor: SensorPose,
    /// Estimated target point along the bearing ray.
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    pub range_m: f64,
    /// "assumed" until DetectorRangeEstimate is decoded.
    pub range_source: &'static str,
    pub ce_m: f64,
    pub le_m: f64,
}

#[derive(Debug, Clone)]
pub enum Event {
    Track(Box<Track>),
    Drop { uid: String },
    Cue(Box<Cue>),
}

pub struct Translator {
    reg: Arc<Registry>,
    assumed_range_m: f64,
    ce_m: f64,
    poses: HashMap<(String, String), SensorPose>,
    /// Live candidates per node, so removals only fire for tracks we emitted.
    active: HashMap<(String, String), String>,
    cuer: Cuer,
}

pub fn uid(node: &str, candidate: &str) -> String {
    format!("s2m-{node}-{candidate}")
}

impl Translator {
    pub fn new(cfg: &Config, reg: Arc<Registry>) -> Self {
        Self {
            reg,
            assumed_range_m: cfg.range.assumed_m,
            ce_m: cfg.range.ce_m,
            poses: HashMap::new(),
            active: HashMap::new(),
            cuer: Cuer::new(cfg.cue.clone()),
        }
    }

    pub fn handle(&mut self, f: &Frame) -> Vec<Event> {
        match squarehead::parse(&f.msg) {
            Inbound::DetectorPosition { detector, pos } => {
                let pose = SensorPose { lat: pos.lat, lon: pos.lon, hae: pos.alt };
                self.poses.insert((f.node.clone(), detector), pose);
                vec![]
            }
            Inbound::Candidate(c) => {
                let Some(t) = self.candidate(&f.node, f.recv, c) else { return vec![] };
                let cue = self.cuer.bearing(Bearing {
                    node: t.node.clone(),
                    candidate: t.candidate.clone(),
                    time: t.time,
                    sensor: (t.sensor.lat, t.sensor.lon, t.sensor.hae),
                    az_deg: t.abs_azimuth_deg,
                    el_deg: t.abs_elevation_deg,
                });
                let mut out = vec![Event::Track(Box::new(t))];
                out.extend(cue.map(|c| Event::Cue(Box::new(c))));
                out
            }
            Inbound::CandidateRemoved { candidate } => {
                self.cuer.remove(&f.node, &candidate);
                self.active
                    .remove(&(f.node.clone(), candidate.clone()))
                    .map(|_| Event::Drop { uid: uid(&f.node, &candidate) })
                    .into_iter()
                    .collect()
            }
            _ => vec![],
        }
    }

    fn sensor_pose(&self, node: &str, detector: &str) -> Option<SensorPose> {
        if let Some(p) = self.reg.position(node) {
            return Some(SensorPose { lat: p.lat, lon: p.lon, hae: p.hae });
        }
        self.poses.get(&(node.to_string(), detector.to_string())).cloned()
    }

    fn candidate(&mut self, node: &str, recv: DateTime<Utc>, c: Candidate) -> Option<Track> {
        let Some(sensor) = self.sensor_pose(node, &c.detector_identifier) else {
            warn!(%node, detector = %c.detector_identifier, "no sensor position yet; dropping candidate update");
            return None;
        };
        // Live nodes send "SqTimestamp:2026-11-25T13:44:23.509809000Z".
        let ts = c.time_stamp.strip_prefix("SqTimestamp:").unwrap_or(&c.time_stamp);
        let time = DateTime::parse_from_rfc3339(ts).map(|t| t.with_timezone(&Utc)).unwrap_or(recv);
        let range_m = self.assumed_range_m;
        let (lat, lon, hae) =
            geo::project(sensor.lat, sensor.lon, sensor.hae, c.absolute_azimuth, c.absolute_elevation, range_m);
        // Range error is along the ray; its vertical share scales with sin(el).
        let le_m = (self.ce_m * c.absolute_elevation.to_radians().sin().abs()).max(10.0);

        self.active.insert((node.to_string(), c.candidate_identifier.clone()), c.detector_identifier.clone());
        Some(Track {
            uid: uid(node, &c.candidate_identifier),
            node: node.to_string(),
            detector: c.detector_identifier,
            candidate: c.candidate_identifier,
            time,
            abs_azimuth_deg: c.absolute_azimuth,
            abs_elevation_deg: c.absolute_elevation,
            rel_azimuth_deg: c.relative_azimuth,
            rel_elevation_deg: c.relative_elevation,
            confidence: c.confidence,
            threshold: c.threshold,
            sensor,
            lat,
            lon,
            hae,
            range_m,
            range_source: "assumed",
            ce_m: self.ce_m,
            le_m,
        })
    }
}
