//! Search cues for MEDUSA: where to look, independent of any camera.
//!
//! One node gives a bearing ray: the target is somewhere along it between a
//! minimum range and wherever the ray leaves the search volume (max range,
//! altitude ceiling, or the ground). With the bearing error that is a cone
//! segment, sent as points along the ray, each with a radius. A camera
//! anywhere can turn that into its own pan/tilt arc.
//!
//! When rays from two or more nodes pass close to each other, their
//! least-squares intersection is a fix: a point with altitude and an error
//! radius.

use crate::config::CueCfg;
use crate::geo::{self, Llh};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::collections::HashMap;

/// One node's latest look at one candidate.
#[derive(Debug, Clone)]
pub struct Bearing {
    pub node: String,
    pub candidate: String,
    pub time: DateTime<Utc>,
    pub sensor: Llh,
    pub az_deg: f64,
    pub el_deg: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Cue {
    pub uid: String,
    /// "bearing" (one node) or "fix" (two or more nodes intersect).
    pub kind: &'static str,
    pub time: DateTime<Utc>,
    pub stale: DateTime<Utc>,
    pub sources: Vec<Source>,
    /// Bearing cues: the search cone along the ray.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ray: Option<Ray>,
    /// Fix cues: the intersection point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub node: String,
    pub candidate: String,
    pub sensor_lat: f64,
    pub sensor_lon: f64,
    pub sensor_hae: f64,
    /// True azimuth (clockwise from north) and elevation above horizon.
    pub az_deg: f64,
    pub el_deg: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
    /// Height above WGS84 ellipsoid (if the node reports HAE), metres.
    pub hae: f64,
    /// Slant range from the sensor, metres.
    pub range_m: f64,
    /// Search radius around this point (bearing error x range), metres.
    pub radius_m: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ray {
    /// 1-sigma bearing error the radii are based on.
    pub sigma_deg: f64,
    /// What ended the ray: "max_range", "ceiling" or "ground".
    pub limited_by: &'static str,
    pub start: Point,
    pub end: Point,
    /// Single best guess along the ray (geometric middle of start and end).
    pub aim: Point,
    /// Points from start to end, closer together near the sensor.
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    /// Rough 1-sigma position error, metres.
    pub err_m: f64,
    /// RMS distance from the point to the rays.
    pub miss_m: f64,
    /// Largest time gap between the bearings used. A moving target moves
    /// this long between looks, which adds error the miss distance hides.
    pub skew_s: f64,
}

pub struct Cuer {
    cfg: CueCfg,
    bearings: HashMap<(String, String), Bearing>,
    last_sent: HashMap<String, DateTime<Utc>>,
}

/// Points sent along a bearing ray, start and end included.
const RAY_POINTS: usize = 16;

impl Cuer {
    pub fn new(cfg: CueCfg) -> Self {
        Self { cfg, bearings: HashMap::new(), last_sent: HashMap::new() }
    }

    pub fn remove(&mut self, node: &str, candidate: &str) {
        self.bearings.remove(&(node.to_string(), candidate.to_string()));
    }

    /// Record a bearing and return a cue unless one for the same target went
    /// out less than `interval_s` ago.
    pub fn bearing(&mut self, b: Bearing) -> Option<Cue> {
        self.bearings.insert((b.node.clone(), b.candidate.clone()), b.clone());
        let cue = match self.fuse(&b) {
            Some((rays, fix)) => self.fix_cue(&b, rays, fix),
            None => self.bearing_cue(&b),
        };
        let min_gap = Duration::milliseconds((self.cfg.interval_s * 1000.0) as i64);
        if let Some(last) = self.last_sent.get(&cue.uid)
            && cue.time - *last < min_gap
            && cue.time >= *last
        {
            return None;
        }
        self.last_sent.insert(cue.uid.clone(), cue.time);
        // Keep the throttle table from growing without bound.
        let horizon = cue.time - Duration::seconds(60);
        self.last_sent.retain(|_, t| *t > horizon);
        Some(cue)
    }

    fn sigma(&self) -> f64 {
        self.cfg.bearing_sigma_deg.to_radians()
    }

    fn stale(&self, t: DateTime<Utc>) -> DateTime<Utc> {
        t + Duration::milliseconds((self.cfg.interval_s * 3000.0).max(3000.0) as i64)
    }

    /// Find the best-matching recent bearing from each other node and intersect.
    /// Returns the rays used and the fix, or None if fewer than two agree.
    fn fuse(&self, b: &Bearing) -> Option<(Vec<Bearing>, Fix)> {
        let window = Duration::milliseconds((self.cfg.correlate_window_s * 1000.0) as i64);
        let mut best: HashMap<&str, (f64, &Bearing)> = HashMap::new();
        for o in self.bearings.values() {
            if o.node == b.node || (o.time - b.time).abs() > window {
                continue;
            }
            let Some((_, miss, ranges)) = intersect(b.sensor, &[b, o]) else { continue };
            if !self.plausible(b.sensor, &[b, o], &ranges, miss) {
                continue;
            }
            let e = best.entry(o.node.as_str()).or_insert((f64::INFINITY, o));
            if miss < e.0 {
                *e = (miss, o);
            }
        }
        if best.is_empty() {
            return None;
        }
        let mut rays: Vec<Bearing> = vec![b.clone()];
        let mut others: Vec<_> = best.into_values().map(|(_, o)| o.clone()).collect();
        others.sort_by(|x, y| x.node.cmp(&y.node));
        rays.extend(others);
        let refs: Vec<&Bearing> = rays.iter().collect();
        let (p, miss, ranges) = intersect(b.sensor, &refs)?;
        if !self.plausible(b.sensor, &refs, &ranges, miss) {
            return None;
        }
        let far = ranges.iter().cloned().fold(0.0, f64::max);
        let (lat, lon, hae) = geo::from_enu(b.sensor, p);
        let skew_s = rays.iter().map(|r| (r.time - b.time).abs()).max().unwrap_or_default().as_seconds_f64();
        Some((rays, Fix { lat, lon, hae, err_m: miss.max(self.sigma() * far), miss_m: miss, skew_s }))
    }

    fn plausible(&self, origin: Llh, rays: &[&Bearing], ranges: &[f64], miss: f64) -> bool {
        let far = ranges.iter().cloned().fold(0.0, f64::max);
        if miss > self.cfg.gate_m + 2.0 * self.sigma() * far {
            return false;
        }
        rays.iter().zip(ranges).all(|(r, &t)| {
            let up = geo::enu(origin, r.sensor)[2] + t * r.el_deg.to_radians().sin();
            t >= self.cfg.min_range_m.min(10.0)
                && t <= self.cfg.max_range_m * 1.5
                && up <= self.cfg.ceiling_m * 1.25
                && up >= -self.cfg.floor_m - 10.0
        })
    }

    /// Slant range span of the ray inside the search volume.
    fn span(&self, el_deg: f64) -> (f64, f64, &'static str) {
        let s = el_deg.to_radians().sin();
        let (mut max, mut by) = (self.cfg.max_range_m, "max_range");
        if s > 1e-6 && self.cfg.ceiling_m / s < max {
            (max, by) = (self.cfg.ceiling_m / s, "ceiling");
        }
        if s < -1e-6 && self.cfg.floor_m / -s < max {
            (max, by) = (self.cfg.floor_m / -s, "ground");
        }
        (self.cfg.min_range_m.min(max * 0.5), max, by)
    }

    fn bearing_cue(&self, b: &Bearing) -> Cue {
        let (min, max, limited_by) = self.span(b.el_deg);
        let tan_s = self.sigma().tan();
        let at = |r: f64| {
            let (lat, lon, hae) = geo::project(b.sensor.0, b.sensor.1, b.sensor.2, b.az_deg, b.el_deg, r);
            Point { lat, lon, hae, range_m: r, radius_m: r * tan_s }
        };
        // Geometric spacing: seen from off to the side, the near part of the
        // ray sweeps through the widest angle.
        let ratio = (max / min).max(1.0);
        let points: Vec<Point> =
            (0..RAY_POINTS).map(|i| at(min * ratio.powf(i as f64 / (RAY_POINTS - 1) as f64))).collect();
        Cue {
            uid: format!("s2m-cue-{}-{}", b.node, b.candidate),
            kind: "bearing",
            time: b.time,
            stale: self.stale(b.time),
            sources: vec![source(b)],
            ray: Some(Ray {
                sigma_deg: self.cfg.bearing_sigma_deg,
                limited_by,
                start: points[0],
                end: points[RAY_POINTS - 1],
                aim: at((min * max).sqrt()),
                points,
            }),
            fix: None,
        }
    }

    fn fix_cue(&self, b: &Bearing, rays: Vec<Bearing>, fix: Fix) -> Cue {
        let mut ids: Vec<String> = rays.iter().map(|r| format!("{}-{}", r.node, r.candidate)).collect();
        ids.sort();
        Cue {
            uid: format!("s2m-fix-{}", ids.join("+")),
            kind: "fix",
            time: b.time,
            stale: self.stale(b.time),
            sources: rays.iter().map(source).collect(),
            ray: None,
            fix: Some(fix),
        }
    }
}

fn source(b: &Bearing) -> Source {
    Source {
        node: b.node.clone(),
        candidate: b.candidate.clone(),
        sensor_lat: b.sensor.0,
        sensor_lon: b.sensor.1,
        sensor_hae: b.sensor.2,
        az_deg: b.az_deg,
        el_deg: b.el_deg,
    }
}

/// Least-squares intersection of rays, in ENU about `origin`. Returns the
/// point, RMS miss distance, and the slant range along each ray.
fn intersect(origin: Llh, rays: &[&Bearing]) -> Option<([f64; 3], f64, Vec<f64>)> {
    let mut a = [[0.0f64; 3]; 3];
    let mut v = [0.0f64; 3];
    let mut lines = Vec::with_capacity(rays.len());
    for r in rays {
        let o = geo::enu(origin, r.sensor);
        let d = geo::dir(r.az_deg, r.el_deg);
        for i in 0..3 {
            for j in 0..3 {
                let m = if i == j { 1.0 } else { 0.0 } - d[i] * d[j];
                a[i][j] += m;
                v[i] += m * o[j];
            }
        }
        lines.push((o, d));
    }
    let p = solve3(a, v)?;
    let mut sq = 0.0;
    let mut ranges = Vec::with_capacity(lines.len());
    for (o, d) in &lines {
        let w = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        let t = w[0] * d[0] + w[1] * d[1] + w[2] * d[2];
        let q = [w[0] - t * d[0], w[1] - t * d[1], w[2] - t * d[2]];
        sq += q[0] * q[0] + q[1] * q[1] + q[2] * q[2];
        ranges.push(t);
    }
    Some((p, (sq / lines.len() as f64).sqrt(), ranges))
}

/// Solve a 3x3 linear system by Cramer's rule; None when near singular
/// (rays parallel, or one ray only).
fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d.abs() < 1e-6 {
        return None;
    }
    let mut x = [0.0; 3];
    for (k, xk) in x.iter_mut().enumerate() {
        let mut m = a;
        for i in 0..3 {
            m[i][k] = b[i];
        }
        *xk = det(m) / d;
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: Llh = (25.4783, -80.3894, 2.6);

    fn bearing_to(node: &str, sensor: Llh, target: Llh) -> Bearing {
        let (az, el, _) = geo::look([0.0; 3], geo::enu(sensor, target));
        Bearing { node: node.into(), candidate: "c1".into(), time: Utc::now(), sensor, az_deg: az, el_deg: el }
    }

    #[test]
    fn bearing_ray_clipped_by_ceiling() {
        let mut c = Cuer::new(CueCfg::default());
        let b = Bearing { node: "n".into(), candidate: "c".into(), time: Utc::now(), sensor: O, az_deg: 120.0, el_deg: 30.0 };
        let cue = c.bearing(b).unwrap();
        assert_eq!(cue.kind, "bearing");
        let ray = cue.ray.unwrap();
        // 400 m ceiling at 30 deg up ends the ray at 800 m slant.
        assert_eq!(ray.limited_by, "ceiling");
        assert!((ray.end.range_m - 800.0).abs() < 1e-6);
        assert!((ray.end.hae - (O.2 + 400.0)).abs() < 1e-6);
        assert!((ray.end.radius_m - 800.0 * 3f64.to_radians().tan()).abs() < 1e-6);
        assert_eq!(ray.points.len(), RAY_POINTS);
        // Every point lies on the bearing.
        for p in &ray.points {
            let (az, el, r) = geo::look([0.0; 3], geo::enu(O, (p.lat, p.lon, p.hae)));
            assert!((az - 120.0).abs() < 1e-6 && (el - 30.0).abs() < 1e-6 && (r - p.range_m).abs() < 1e-6);
        }
    }

    #[test]
    fn downward_ray_stops_at_ground() {
        let mut c = Cuer::new(CueCfg::default());
        let b = Bearing { node: "n".into(), candidate: "c".into(), time: Utc::now(), sensor: O, az_deg: 0.0, el_deg: -1.0 };
        let ray = c.bearing(b).unwrap().ray.unwrap();
        assert_eq!(ray.limited_by, "ground");
        assert!((ray.end.hae - (O.2 - 5.0)).abs() < 1e-6);
    }

    #[test]
    fn two_nodes_fix_target() {
        let target = geo::from_enu(O, [300.0, 400.0, 120.0]);
        let s2 = geo::from_enu(O, [600.0, 0.0, 1.0]);
        let mut c = Cuer::new(CueCfg::default());
        assert_eq!(c.bearing(bearing_to("a", O, target)).unwrap().kind, "bearing");
        let cue = c.bearing(bearing_to("b", s2, target)).unwrap();
        assert_eq!(cue.kind, "fix");
        assert_eq!(cue.sources.len(), 2);
        let f = cue.fix.unwrap();
        let e = geo::enu(O, (f.lat, f.lon, f.hae));
        assert!((e[0] - 300.0).abs() < 0.1 && (e[1] - 400.0).abs() < 0.1 && (e[2] - 120.0).abs() < 0.1, "{e:?}");
    }

    #[test]
    fn diverging_rays_do_not_fix() {
        let s2 = geo::from_enu(O, [600.0, 0.0, 1.0]);
        let mut c = Cuer::new(CueCfg::default());
        let a = Bearing { node: "a".into(), candidate: "c1".into(), time: Utc::now(), sensor: O, az_deg: 0.0, el_deg: 10.0 };
        let b = Bearing { node: "b".into(), candidate: "c9".into(), time: Utc::now(), sensor: s2, az_deg: 90.0, el_deg: 10.0 };
        c.bearing(a);
        assert_eq!(c.bearing(b).unwrap().kind, "bearing");
    }
}
