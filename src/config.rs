use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
pub struct Config {
    /// Which sensors to pull from: the dashboard's device list.
    #[serde(default)]
    pub sensors: SensorsCfg,
    #[serde(default)]
    pub api: ApiCfg,
    #[serde(default)]
    pub range: RangeCfg,
    #[serde(default)]
    pub bearing: BearingCfg,
    #[serde(default)]
    pub cue: CueCfg,
    #[serde(default)]
    pub fuse: FuseCfg,
    #[serde(default)]
    pub terrain: TerrainCfg,
    #[serde(default)]
    pub dashboard: DashCfg,
    pub cot: Option<CotCfg>,
    pub rest: Option<RestCfg>,
    pub medusa: Option<MedusaCfg>,
}

/// Sensors come from the dashboard's device list (`devices.json`): every
/// device whose group starts with `group` is pulled from at
/// `ws://{ip}:{port}{path}`. The file is re-read when it changes.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SensorsCfg {
    /// Relative paths are taken from the config file's directory.
    pub devices_file: PathBuf,
    /// Case-insensitive prefix of the device group, as the dashboard uses.
    pub group: String,
    pub port: u16,
    pub path: String,
    /// SquareHead `filtered` flag: true = only 'drone' labelled candidates.
    pub filtered: bool,
    /// How often to check the file for changes, seconds.
    pub poll_s: f64,
    /// Subscribe to the arrays' range model (DetectorRangeEstimate). Not read
    /// from [sensors]: set from `[range] use_estimate`, since the stream is
    /// heavy (about 10 grids a second per node) and only that uses it.
    #[serde(skip)]
    pub range_estimate: bool,
    /// Array height above the terrain under it, metres. The arrays' GPS
    /// altitude is not used (it is height above sea level and noisy): an
    /// array's height is the terrain grid plus this. None = use the GPS.
    pub mast_m: Option<f64>,
    /// Per-array heights above the terrain that differ from `mast_m` (an array
    /// on a roof), by node name with or without "-sensor".
    pub masts: std::collections::HashMap<String, f64>,
}

impl Default for SensorsCfg {
    fn default() -> Self {
        Self {
            devices_file: "dashboard/devices.json".into(),
            group: "sensor".into(),
            port: 8888,
            path: "/api/v2".into(),
            filtered: true,
            poll_s: 5.0,
            range_estimate: false,
            mast_m: None,
            masts: Default::default(),
        }
    }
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Subscribe to the array's range model (from `[range] use_estimate`).
    #[serde(default)]
    pub range_estimate: bool,
    /// Surveyed sensor position. Overrides what the node reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<PositionCfg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PositionCfg {
    pub lat: f64,
    pub lon: f64,
    /// Height above WGS84 ellipsoid, metres.
    pub hae: f64,
}

/// Range for single-array tracks (a bearing has none). From the array's own
/// range model (DetectorRangeEstimate) when `use_estimate` and a recent model
/// covers the direction; otherwise the fixed `assumed_m`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct RangeCfg {
    pub assumed_m: f64,
    /// Horizontal error reported with an assumed-range point.
    pub ce_m: f64,
    pub use_estimate: bool,
    /// The point goes where detection probability falls to this.
    pub point_p: f64,
    /// The search box ends where it falls to this (0 = the model's last distance).
    pub max_p: f64,
    /// Range spread used for the point's error: half the distance between
    /// these two probabilities.
    pub spread_p: [f64; 2],
    /// Ignore a node's model older than this, seconds.
    pub max_age_s: f64,
}

impl Default for RangeCfg {
    fn default() -> Self {
        Self {
            assumed_m: 300.0,
            ce_m: 300.0,
            use_estimate: true,
            point_p: 0.5,
            max_p: 0.0,
            spread_p: [0.8, 0.2],
            max_age_s: 120.0,
        }
    }
}

/// Acoustic bearing accuracy (1 sigma, degrees) versus measured elevation, as
/// `[[elevation_deg, sigma_deg], ...]`, linearly interpolated and held flat
/// beyond the ends. Used for search boxes and for pairing and fusion gates.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BearingCfg {
    pub azimuth_sigma: SigmaTable,
    pub elevation_sigma: SigmaTable,
}

impl Default for BearingCfg {
    /// DiscoToCam's napkin model of a flat array with 2 deg broadside accuracy:
    /// elevation is poor near the horizon, azimuth poor near the zenith.
    fn default() -> Self {
        let t = |v: &[[f64; 2]]| SigmaTable::try_from(v.to_vec()).expect("valid default table");
        Self {
            azimuth_sigma: t(&[[0.0, 2.0], [30.0, 2.3], [45.0, 2.8], [60.0, 4.0], [70.0, 5.8], [80.0, 11.5], [85.0, 23.0], [90.0, 90.0]]),
            elevation_sigma: t(&[[0.0, 15.2], [5.0, 11.0], [10.0, 8.2], [15.0, 6.4], [20.0, 5.2], [30.0, 3.8], [45.0, 2.8], [60.0, 2.3], [90.0, 2.0]]),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "Vec<[f64; 2]>")]
pub struct SigmaTable(Vec<[f64; 2]>);

impl TryFrom<Vec<[f64; 2]>> for SigmaTable {
    type Error = String;
    fn try_from(v: Vec<[f64; 2]>) -> Result<Self, String> {
        if v.is_empty() {
            return Err("sigma table is empty".into());
        }
        if v.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return Err("sigma table elevations must increase".into());
        }
        if v.iter().any(|p| p[1].is_nan() || p[1] <= 0.0) {
            return Err("sigma table values must be positive".into());
        }
        Ok(Self(v))
    }
}

impl SigmaTable {
    pub fn at(&self, el_deg: f64) -> f64 {
        let v = &self.0;
        if el_deg <= v[0][0] {
            return v[0][1];
        }
        for w in v.windows(2) {
            if el_deg <= w[1][0] {
                let f = (el_deg - w[0][0]) / (w[1][0] - w[0][0]);
                return w[0][1] + f * (w[1][1] - w[0][1]);
            }
        }
        v[v.len() - 1][1]
    }
}

/// The dashboard (src/dash), served by s2m. Off until the Python dashboard
/// (dashboard/monitor.py) is retired; both use the files in `dir`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DashCfg {
    pub enabled: bool,
    pub bind: String,
    pub port: u16,
    /// Pages, vendor libraries, terrain and the JSON stores (devices.json,
    /// poi.json, ...). Relative paths are taken from the config file's directory.
    pub dir: PathBuf,
    /// Poll radio power/GPS and array status, and sample array GPS at start.
    pub pollers: bool,
    /// Wave Relay radios asked for power and GPS first (then the "Radios" group).
    pub power_gateways: Vec<String>,
    /// Radio web login for the read-only status request (env RADIO_USER /
    /// RADIO_PASSWORD override; the radios' factory defaults otherwise).
    pub radio_user: String,
    pub radio_password: String,
    /// The arrays' API port, for status and GPS.
    pub sensor_api_port: u16,
    /// Sample every array's GPS once at startup (else only on Refresh).
    pub sample_gps_at_start: bool,
    /// CoT ingest for the map: the TAK SA multicast group and port, the
    /// interface address to join on ("" = default; env COT_IFACE), and how
    /// long an unseen track stays.
    pub cot_listen: bool,
    pub cot_group: std::net::Ipv4Addr,
    pub cot_port: u16,
    pub cot_iface: String,
    pub cot_stale_s: f64,
    /// Unicast CoT (FAAD's tracks sent back to us): UDP and TCP ports.
    /// CoT from `faad_hosts` (plus the host of any output named FAAD) counts
    /// as FAAD's on every port, the SA multicast port included.
    pub faad_hosts: Vec<std::net::IpAddr>,
    pub cot_unicast_udp: Vec<u16>,
    pub cot_unicast_tcp: Vec<u16>,
    /// The sim camera's CoT port (camera.sim in settings.local.json).
    pub simcam_port: u16,
    /// Detection event recordings: folder (in `dir`), how many kept, pre-roll and tail.
    pub events_dir: PathBuf,
    /// Recorded flights (replay-<stamp>.jsonl) that can be replayed into s2m.
    pub replay_dir: PathBuf,
    pub events_keep: usize,
    pub event_pre_s: f64,
    pub event_post_s: f64,
}

impl Default for DashCfg {
    fn default() -> Self {
        let env = |k: &str, d: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string());
        Self {
            enabled: false,
            bind: "0.0.0.0".into(),
            port: 8766,
            dir: "dashboard".into(),
            pollers: true,
            power_gateways: env("POWER_GATEWAYS", "10.2.60.215").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            radio_user: env("RADIO_USER", "factory"),
            radio_password: env("RADIO_PASSWORD", "password"),
            sensor_api_port: 8888,
            sample_gps_at_start: true,
            cot_listen: env("COT_LISTEN", "1") != "0",
            cot_group: env("COT_GROUP", "239.2.3.1").parse().unwrap_or(std::net::Ipv4Addr::new(239, 2, 3, 1)),
            cot_port: env("COT_PORT", "6969").parse().unwrap_or(6969),
            cot_iface: env("COT_IFACE", ""),
            cot_stale_s: env("COT_STALE_SEC", "60").parse().unwrap_or(60.0),
            cot_unicast_udp: vec![4242, 8087, 17012, 22500],
            cot_unicast_tcp: vec![8087],
            faad_hosts: vec![],
            simcam_port: env("SIMCAM_PORT", "18999").parse().unwrap_or(18999),
            events_dir: env("EVENTS_DIR", "events").into(),
            replay_dir: "logs/live".into(),
            events_keep: env("EVENTS_KEEP", "500").parse().unwrap_or(500),
            event_pre_s: env("EVENT_PRE_S", "15").parse().unwrap_or(15.0),
            event_post_s: env("EVENT_POST_S", "15").parse().unwrap_or(15.0),
        }
    }
}

/// Ground heights (see src/terrain.rs): the dashboard's bare-earth grid.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TerrainCfg {
    /// The grid's JSON header (data in the `.bin.gz` beside it). Relative
    /// paths are taken from the config file's directory. Missing: ground is
    /// `[cue] floor_m` below each sensor.
    pub file: PathBuf,
}

impl Default for TerrainCfg {
    fn default() -> Self {
        Self { file: "dashboard/terrain/site.json".into() }
    }
}

/// Search volume. The ceiling is relative to the detecting sensor; the ground
/// comes from the terrain (or `floor_m` below the sensor). Also bounds where a
/// fused position may plausibly be.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CueCfg {
    /// Search boxes span the measured bearing +- this many sigma.
    pub sigma_multiplier: f64,
    /// Search the bearing ray from this slant range...
    pub min_range_m: f64,
    /// ...out to this one (further cut by ceiling and floor).
    pub max_range_m: f64,
    /// Highest a target is expected to be, above the sensor.
    pub ceiling_m: f64,
    /// Ground level below the sensor (array mount height) where there is no terrain.
    pub floor_m: f64,
    /// Altitude band [low, high], metres above the ground below the bearing,
    /// where a single-node target is taken to be: its point goes halfway up
    /// the band and the cue carries the stretch of bearing inside it. Unset:
    /// no band (fixed `[range]` range).
    pub band_agl_m: Option<[f64; 2]>,
}

impl Default for CueCfg {
    fn default() -> Self {
        Self { sigma_multiplier: 2.0, min_range_m: 20.0, max_range_m: 1000.0, ceiling_m: 400.0, floor_m: 5.0, band_agl_m: None }
    }
}

/// Multi-node correlation and fusion.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct FuseCfg {
    /// Bearings from different nodes this close in time (node clocks) may be paired.
    pub window_s: f64,
    /// Two nodes' candidates must pair up, unambiguously, for this long before
    /// they become one fused track.
    pub confirm_s: f64,
    /// A new candidate waits this long for another node to explain it before it
    /// goes out as a single-node track. Keep above confirm_s.
    pub hold_s: f64,
    /// A fused track coasts this long without updates, and keeps its 3D
    /// estimate this long after only one node still hears it.
    pub coast_s: f64,
    /// Typical target speed. Widens pairing gates for timing and sound travel
    /// differences between nodes, and sets the initial velocity uncertainty.
    pub target_speed_mps: f64,
    /// At most one output per track per this many seconds.
    pub interval_s: f64,
    /// At most one update per track per this many seconds to the outputs
    /// (TAK CoT, MEDUSA, REST); the dashboard gets every update (interval_s).
    pub output_interval_s: f64,
    /// A lost track is remembered (position, velocity, altitude) this long; a
    /// new detection on any array where it should be by now continues it.
    pub rejoin_s: f64,
    /// A fix's altitude is carried to the single-array track this long...
    pub alt_carry_s: f64,
    /// ...its uncertainty growing by this much a second (climb or descent).
    pub alt_drift_mps: f64,
    /// Fastest believable target (Group 1-3 UAS), m/s.
    pub max_speed_mps: f64,
}

impl Default for FuseCfg {
    fn default() -> Self {
        Self {
            window_s: 2.0,
            confirm_s: 0.5,
            hold_s: 1.0,
            coast_s: 5.0,
            target_speed_mps: 15.0,
            interval_s: 0.5,
            output_interval_s: 0.5,
            rejoin_s: 30.0,
            alt_carry_s: 60.0,
            alt_drift_mps: 2.0,
            max_speed_mps: 50.0,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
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

/// MEDUSA 3 Client Manager REST API (client SDK 1.0.0).
#[derive(Debug, Clone, Deserialize)]
pub struct MedusaCfg {
    /// Base URL, e.g. http://10.0.0.20:28456
    pub url: String,
    /// JWT issued by the MEDUSA provider, sent as `Authorization: Bearer`.
    pub jwt: String,
    /// Device category: UI, RADAR or EOIR. The SDK lists no acoustic category.
    #[serde(default = "default_category")]
    pub category: String,
    /// Producer instance id (a UUID), sent as `instanceID`. Random per run if unset.
    pub instance_id: Option<String>,
    /// `TrackIdentity.environment` and `.identity` codes sent with every track.
    #[serde(default = "one")]
    pub environment: i64,
    #[serde(default = "one")]
    pub identity: i64,
}

fn yes() -> bool {
    true
}
fn one() -> i64 {
    1
}
fn default_category() -> String {
    "RADAR".into()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses() {
        let cfg: Config = toml::from_str(include_str!("../s2m.example.toml")).unwrap();
        assert_eq!(cfg.cue.sigma_multiplier, 2.0);
        assert_eq!(cfg.fuse.hold_s, 1.0);
        assert!(cfg.medusa.is_none());
    }

    #[test]
    fn sigma_table_interpolates_and_holds_ends() {
        let t = SigmaTable::try_from(vec![[0.0, 15.0], [10.0, 5.0], [90.0, 2.0]]).unwrap();
        assert_eq!((t.at(-5.0), t.at(5.0), t.at(10.0), t.at(95.0)), (15.0, 10.0, 5.0, 2.0));
        assert!(SigmaTable::try_from(vec![[10.0, 1.0], [5.0, 1.0]]).is_err());
        assert!(SigmaTable::try_from(vec![[0.0, 0.0]]).is_err());
    }
}
