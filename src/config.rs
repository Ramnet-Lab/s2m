use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
pub struct Config {
    /// Sensor registry (JSON), managed through the API / dashboard.
    #[serde(default = "default_nodes_file")]
    pub nodes_file: PathBuf,
    #[serde(default)]
    pub api: ApiCfg,
    #[serde(default)]
    pub range: RangeCfg,
    #[serde(default)]
    pub cue: CueCfg,
    pub cot: Option<CotCfg>,
    pub rest: Option<RestCfg>,
}

#[derive(Debug, Deserialize)]
pub struct ApiCfg {
    /// Local HTTP API for the dashboard. Keep on loopback unless needed.
    pub bind: String,
}

impl Default for ApiCfg {
    fn default() -> Self {
        Self { bind: "127.0.0.1:8767".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeCfg {
    /// Short name, used in track UIDs. Must be unique.
    pub name: String,
    /// Full WebSocket URL, e.g. ws://10.0.0.5:8888/api/v2
    pub url: String,
    /// Only subscribe to these detectors. Empty = all from ListDetectors.
    #[serde(default)]
    pub detectors: Vec<String>,
    /// SquareHead `filtered` flag: true = only 'drone' labelled candidates.
    #[serde(default = "yes")]
    pub filtered: bool,
    /// Surveyed sensor position. Overrides what the node reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<PositionCfg>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PositionCfg {
    pub lat: f64,
    pub lon: f64,
    /// Height above WGS84 ellipsoid, metres.
    pub hae: f64,
}

/// Fallback range used until DetectorRangeEstimate is decoded.
#[derive(Debug, Deserialize)]
pub struct RangeCfg {
    pub assumed_m: f64,
    /// Horizontal error reported with an assumed-range point.
    pub ce_m: f64,
}

impl Default for RangeCfg {
    fn default() -> Self {
        Self { assumed_m: 300.0, ce_m: 300.0 }
    }
}

/// Search cue geometry. Heights are relative to the detecting sensor.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CueCfg {
    /// 1-sigma acoustic bearing error, applied to azimuth and elevation.
    pub bearing_sigma_deg: f64,
    /// Search the bearing ray from this slant range...
    pub min_range_m: f64,
    /// ...out to this one (further cut by ceiling and floor).
    pub max_range_m: f64,
    /// Highest a target is expected to be, above the sensor.
    pub ceiling_m: f64,
    /// Ground level below the sensor (array mount height).
    pub floor_m: f64,
    /// Bearings from different nodes this close in time may be fused.
    pub correlate_window_s: f64,
    /// Rays may miss each other by this much plus sigma x range and still fuse.
    pub gate_m: f64,
    /// At most one cue per candidate (or fix) per this many seconds.
    pub interval_s: f64,
}

impl Default for CueCfg {
    fn default() -> Self {
        Self {
            bearing_sigma_deg: 3.0,
            min_range_m: 20.0,
            max_range_m: 1000.0,
            ceiling_m: 400.0,
            floor_m: 5.0,
            correlate_window_s: 2.0,
            gate_m: 30.0,
            interval_s: 1.0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CotCfg {
    /// Destination, e.g. 239.2.3.1:6969 (multicast) or a unicast host:port.
    pub addr: String,
    #[serde(default = "default_cot_type")]
    pub event_type: String,
    #[serde(default = "default_how")]
    pub how: String,
    #[serde(default = "default_stale")]
    pub stale_s: i64,
    #[serde(default = "default_ttl")]
    pub multicast_ttl: u32,
}

#[derive(Debug, Deserialize)]
pub struct RestCfg {
    pub url: String,
    pub bearer_token: Option<String>,
}

fn default_nodes_file() -> PathBuf {
    "nodes.json".into()
}
fn yes() -> bool {
    true
}
fn default_cot_type() -> String {
    "a-u-A-M-F-Q".into()
}
fn default_how() -> String {
    "m-r".into()
}
fn default_stale() -> i64 {
    10
}
fn default_ttl() -> u32 {
    1
}

pub fn load(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let cfg: Config = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(cfg)
}
