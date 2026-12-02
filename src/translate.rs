//! Turn SquareHead frames into fused track events.

use crate::config::{BearingCfg, Config, CueCfg};
use crate::cue::{self, Cue};
use crate::fuse::{Bearing, Fuser};
use crate::ingest::Frame;
use crate::registry::Registry;
use crate::squarehead::{self, Candidate, Inbound};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use crate::terrain::Ground;
use tracing::{info, warn};

#[derive(Debug, Clone, Serialize)]
pub struct SensorPose {
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
}

/// One target, as sent to MEDUSA, CoT and REST.
#[derive(Debug, Clone, Serialize)]
pub struct Track {
    /// Stable for the life of the target, whichever nodes hear it.
    pub uid: String,
    /// "single": one node's bearing, point placed at `range_source` range.
    /// "fused": two or more nodes, triangulated and filtered.
    pub kind: &'static str,
    /// Time of the estimate, node clock.
    pub time: DateTime<Utc>,
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    /// 1-sigma horizontal (major axis) and vertical error, metres.
    pub ce_m: f64,
    pub le_m: f64,
    /// Fused tracks: ground course (deg true) and speed (m/s).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_mps: Option<f64>,
    /// "band" (halfway up the `[cue] band_agl_m` altitude band), "estimate"
    /// (the array's range model), "assumed" (configured range), "last_fix"
    /// (range from the last fused estimate) or "triangulated".
    pub range_source: &'static str,
    /// Single tracks with a range estimate: where the array's detection
    /// probability reaches `[range] max_p`; the search box ends here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_max_m: Option<f64>,
    /// Single tracks placed by a carried altitude: the heights above ground
    /// (lowest, highest) the target is taken to be between; narrows the
    /// cue's altitude band.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band_agl_m: Option<[f64; 2]>,
    pub confidence: f64,
    /// The bearings behind this track, one per node.
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub node: String,
    pub detector: String,
    pub candidate: String,
    /// Detection time from the node clock (falls back to arrival time).
    pub time: DateTime<Utc>,
    pub sensor: SensorPose,
    pub abs_azimuth_deg: f64,
    pub abs_elevation_deg: f64,
    pub rel_azimuth_deg: f64,
    pub rel_elevation_deg: f64,
    /// 1-sigma bearing accuracy assumed at this elevation.
    pub azimuth_sigma_deg: f64,
    pub elevation_sigma_deg: f64,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// Slant range from this sensor to the track point.
    pub range_m: f64,
}

#[derive(Debug, Clone)]
pub enum Event {
    Track(Box<Track>),
    Drop { uid: String },
    Cue(Box<Cue>),
}

pub struct Translator {
    reg: Arc<Registry>,
    poses: HashMap<(String, String), SensorPose>,
    ground: Ground,
    /// Last logged height above ground per node, to log changes only.
    agl_logged: HashMap<String, f64>,
    fuser: Fuser,
    cue: CueCfg,
    noise: BearingCfg,
    interval_s: f64,
    mast_m: Option<f64>,
    masts: HashMap<String, f64>,
}

pub fn uid(node: &str, candidate: &str) -> String {
    format!("s2m-{node}-{candidate}")
}

impl Translator {
    pub fn new(cfg: &Config, reg: Arc<Registry>, ground: Ground) -> Self {
        Self {
            reg,
            poses: HashMap::new(),
            fuser: Fuser::new(cfg.fuse.clone(), cfg.bearing.clone(), cfg.cue.clone(), &cfg.range, ground.clone()),
            ground,
            agl_logged: HashMap::new(),
            cue: cfg.cue.clone(),
            noise: cfg.bearing.clone(),
            interval_s: cfg.fuse.interval_s,
            mast_m: cfg.sensors.mast_m,
            masts: cfg.sensors.masts.clone(),
        }
    }

    pub fn handle(&mut self, f: &Frame) -> Vec<Event> {
        let mut out = match squarehead::parse(&f.msg) {
            Inbound::DetectorPosition { detector, pos } => {
                let pose = SensorPose { lat: pos.lat, lon: pos.lon, hae: pos.alt };
                self.poses.insert((f.node.clone(), detector), pose);
                vec![]
            }
            Inbound::Candidate(c) => match self.bearing(&f.node, f.recv, c) {
                Some(b) => self.fuser.bearing(b),
                None => vec![],
            },
            Inbound::CandidateRemoved { candidate } => self.fuser.remove(&f.node, &candidate),
            Inbound::RangeEstimate { detector, model } => {
                self.fuser.set_range_model(&f.node, &detector, f.recv, model);
                vec![]
            }
            _ => vec![],
        };
        out.extend(self.fuser.tick(f.recv));
        self.with_cues(out)
    }

    /// Timeouts when no frames arrive. `now` is the local clock.
    pub fn tick(&mut self, now: DateTime<Utc>) -> Vec<Event> {
        let out = self.fuser.tick(now);
        self.with_cues(out)
    }

    /// Follow each track update with its search cue.
    fn with_cues(&self, events: Vec<Event>) -> Vec<Event> {
        let mut out = Vec::with_capacity(events.len() * 2);
        for ev in events {
            let c = match &ev {
                Event::Track(t) => Some(cue::cue(t, &self.cue, &self.noise, &self.ground, self.interval_s)),
                _ => None,
            };
            out.push(ev);
            out.extend(c.map(|c| Event::Cue(Box::new(c))));
        }
        out
    }

    fn sensor_pose(&self, node: &str, detector: &str) -> Option<SensorPose> {
        if let Some(p) = self.reg.position(node) {
            return Some(SensorPose { lat: p.lat, lon: p.lon, hae: p.hae });
        }
        let mut p = self.poses.get(&(node.to_string(), detector.to_string())).cloned()?;
        // Heights from the terrain plus the mount height, not the GPS altitude.
        // The simulator's arrays report their exact positions.
        if !node.starts_with("SIM-")
            && let Some(mast) = {
                let n = node.strip_prefix(crate::dash::replay::PREFIX).unwrap_or(node);
                self.masts.get(n).or_else(|| self.masts.get(n.trim_end_matches("-sensor"))).copied().or(self.mast_m)
            }
            && let Some(g) = self.ground.terrain_at(p.lat, p.lon)
        {
            p.hae = g + mast;
        }
        Some(p)
    }

    /// Log a node's height above ground (its GPS height minus the terrain
    /// under it) when first known and when it changes by a metre or more.
    fn log_agl(&mut self, node: &str, p: &SensorPose) {
        let Some(g) = self.ground.terrain_at(p.lat, p.lon) else { return };
        let agl = p.hae - g;
        if self.agl_logged.get(node).is_some_and(|a| (a - agl).abs() < 1.0) {
            return;
        }
        self.agl_logged.insert(node.to_string(), agl);
        if agl < -3.0 {
            warn!(%node, gps_hae = p.hae, ground_hae = g, height_agl = agl, "node GPS height is below the ground; check its position");
        } else {
            info!(%node, gps_hae = p.hae, ground_hae = g, height_agl = agl, "node height above ground");
        }
    }

    fn bearing(&mut self, node: &str, recv: DateTime<Utc>, c: Candidate) -> Option<Bearing> {
        let Some(sensor) = self.sensor_pose(node, &c.detector_identifier) else {
            warn!(%node, detector = %c.detector_identifier, "no sensor position yet; dropping candidate update");
            return None;
        };
        self.log_agl(node, &sensor);
        // Live nodes send "SqTimestamp:2026-11-25T13:44:23.509809000Z"; some
        // send no zone (taken as UTC, as DiscoToCam does).
        let ts = c.time_stamp.strip_prefix("SqTimestamp:").unwrap_or(&c.time_stamp);
        let time = DateTime::parse_from_rfc3339(ts)
            .map(|t| t.with_timezone(&Utc))
            .or_else(|_| NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%S%.f").map(|t| t.and_utc()));
        let Ok(time) = time else {
            // Fusion pairs and filters on node time; arrival time would mix clocks.
            warn!(%node, timestamp = %c.time_stamp, "unparseable candidate timestamp; dropping update");
            return None;
        };
        Some(Bearing {
            node: node.to_string(),
            detector: c.detector_identifier,
            candidate: c.candidate_identifier,
            time,
            recv,
            sensor: (sensor.lat, sensor.lon, sensor.hae),
            az_deg: c.absolute_azimuth,
            el_deg: c.absolute_elevation,
            rel_az_deg: c.relative_azimuth,
            rel_el_deg: c.relative_elevation,
            confidence: c.confidence,
            threshold: c.threshold,
        })
    }
}
