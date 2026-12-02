//! Search cues for MEDUSA: where to look, independent of any camera.
//!
//! A single-node track is only a bearing. The target is somewhere in a box
//! around it: the measured azimuth and elevation +- `sigma_multiplier` sigma
//! (sigmas from `[bearing]`, which depend on elevation): a cone from the
//! sensor out to the arrays' maximum range. It is not cut short where the
//! measured bearing reaches the ceiling or the ground, since the elevation
//! error near the horizon is too large to say where that is. It is sent as
//! points along the bearing, each with the box's half width and its bottom
//! and top there, so a camera anywhere can turn it into its own pan/tilt
//! search.
//!
//! With `[cue] band_agl_m`, a bearing cue also carries the stretch of the
//! bearing inside the altitude band (heights above the ground below it, from
//! the terrain): where a camera should look first.
//!
//! A fused track is a point; its cue is that point with its errors.

use crate::config::{BearingCfg, CueCfg};
use crate::geo;
use crate::terrain::{self, Ground};
use crate::translate::{self, Track};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Cue {
    pub uid: String,
    /// The track this cue belongs to.
    pub track: String,
    /// "bearing" (single-node track) or "fix" (fused track).
    pub kind: &'static str,
    pub time: DateTime<Utc>,
    pub stale: DateTime<Utc>,
    pub sources: Vec<Source>,
    /// Bearing cues: the search box along the bearing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ray: Option<Ray>,
    /// Fix cues: the fused position.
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
    /// Ground under the sensor (terrain) and the sensor's height above it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensor_ground_hae: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensor_agl_m: Option<f64>,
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
    /// Half the box's width across the bearing here, metres.
    pub half_width_m: f64,
    /// Bottom and top of the box here, clipped to the ground and the ceiling.
    pub bottom_hae: f64,
    pub top_hae: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ray {
    /// 1-sigma azimuth and elevation error at the measured elevation.
    pub az_sigma_deg: f64,
    pub el_sigma_deg: f64,
    /// The box spans +- this many sigma.
    pub sigma_multiplier: f64,
    /// What ended the bearing: "range_model" (the array's own range model)
    /// or "max_range".
    pub limited_by: &'static str,
    /// Where the aim point's range came from: "estimate" (the array's range
    /// model), "assumed" (fixed `[range] assumed_m`) or "last_fix".
    pub range_source: &'static str,
    pub start: Point,
    pub end: Point,
    /// Best single guess: the track's point, kept inside the box.
    pub aim: Point,
    /// 1-sigma horizontal and vertical error of the aim point, metres (from
    /// the range model's spread and the bearing errors when the range is an
    /// estimate; the configured `[range] ce_m` when assumed).
    pub aim_err_m: f64,
    pub aim_vert_err_m: f64,
    /// Points from start to end, closer together near the sensor.
    pub points: Vec<Point>,
    /// The stretch of bearing inside the altitude band, if configured and the
    /// bearing reaches it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<Band>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Band {
    /// Heights above the ground below the bearing, metres.
    pub min_agl_m: f64,
    pub max_agl_m: f64,
    /// Where the bearing enters and leaves the band, and halfway up it.
    pub start: Point,
    pub mid: Point,
    pub end: Point,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    /// 1-sigma horizontal (major axis) and vertical error, metres.
    pub err_m: f64,
    pub vert_err_m: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_mps: Option<f64>,
}

/// Points sent along a bearing, start and end included.
const RAY_POINTS: usize = 16;

/// The cue for a track update. Its uid follows the track's, so it is stable too.
pub fn cue(t: &Track, cfg: &CueCfg, noise: &BearingCfg, ground: &Ground, interval_s: f64) -> Cue {
    let base = t.uid.strip_prefix("s2m-").unwrap_or(&t.uid);
    let (kind, ray, fix) = match (t.kind, t.sources.first()) {
        ("single", Some(s)) => {
            let mut r = ray(s, cfg, noise, ground, t.range_max_m, t.range_source, t.band_agl_m);
            (r.aim_err_m, r.aim_vert_err_m) = (t.ce_m, t.le_m);
            ("bearing", Some(r), None)
        }
        _ => {
            let fix = Fix {
                lat: t.lat,
                lon: t.lon,
                hae: t.hae,
                err_m: t.ce_m,
                vert_err_m: t.le_m,
                course_deg: t.course_deg,
                speed_mps: t.speed_mps,
            };
            ("fix", None, Some(fix))
        }
    };
    Cue {
        uid: format!("s2m-cue-{base}"),
        track: t.uid.clone(),
        kind,
        time: t.time,
        stale: t.time + Duration::milliseconds((interval_s * 3000.0).max(3000.0) as i64),
        sources: t.sources.iter().map(|s| source(s, ground)).collect(),
        ray,
        fix,
    }
}

/// Slant range span of a bearing's search cone: from the configured minimum
/// out to the arrays' maximum range (or where the array's range model says
/// detection ends, if nearer). The cone is not cut short by the ceiling or the
/// ground: near the horizon the elevation error is so large (15 deg) that the
/// measured elevation alone says little about where the bearing meets either.
fn span(cfg: &CueCfg, model_max: Option<f64>) -> (f64, f64, &'static str) {
    let (mut max, mut by) = (cfg.max_range_m, "max_range");
    if let Some(m) = model_max.filter(|m| *m > 0.0 && *m < max) {
        (max, by) = (m, "range_model");
    }
    (cfg.min_range_m.min(max * 0.5), max, by)
}

fn ray(s: &translate::Source, cfg: &CueCfg, noise: &BearingCfg, ground: &Ground, model_max: Option<f64>, range_source: &'static str, band_agl: Option<[f64; 2]>) -> Ray {
    let (az, el) = (s.abs_azimuth_deg, s.abs_elevation_deg);
    let (sensor_lat, sensor_lon, sensor_hae) = (s.sensor.lat, s.sensor.lon, s.sensor.hae);
    let az_sigma = noise.azimuth_sigma.at(el);
    let el_sigma = noise.elevation_sigma.at(el);
    let k = cfg.sigma_multiplier;
    let half_az = (k * az_sigma).min(89.0).to_radians();
    let low = (el - k * el_sigma).clamp(-89.9, 89.9).to_radians();
    let high = (el + k * el_sigma).clamp(-89.9, 89.9).to_radians();
    let sensor = (sensor_lat, sensor_lon, sensor_hae);
    let ceiling = sensor_hae + cfg.ceiling_m;
    let (min, max, limited_by) = span(cfg, model_max);
    let at = |r: f64| {
        let (lat, lon, hae) = geo::project(sensor_lat, sensor_lon, sensor_hae, az, el, r);
        let ground = ground.at(sensor, lat, lon).min(ceiling);
        let horiz = r * el.to_radians().cos();
        Point {
            lat,
            lon,
            hae,
            range_m: r,
            half_width_m: horiz * half_az.tan(),
            bottom_hae: (sensor_hae + horiz * low.tan()).clamp(ground, ceiling),
            top_hae: (sensor_hae + horiz * high.tan()).clamp(ground, ceiling),
        }
    };
    // Geometric spacing: seen from off to the side, the near part of the
    // bearing sweeps through the widest angle.
    let ratio = (max / min).max(1.0);
    let points: Vec<Point> =
        (0..RAY_POINTS).map(|i| at(min * ratio.powf(i as f64 / (RAY_POINTS - 1) as f64))).collect();
    Ray {
        az_sigma_deg: az_sigma,
        el_sigma_deg: el_sigma,
        sigma_multiplier: k,
        limited_by,
        range_source,
        aim_err_m: 0.0,
        aim_vert_err_m: 0.0,
        start: points[0],
        end: points[RAY_POINTS - 1],
        aim: at(s.range_m.clamp(min, max)),
        points,
        band: band_agl.or(cfg.band_agl_m).and_then(|[lo, hi]| {
            let (r0, rm, r1) = terrain::band(ground, sensor, az, el, min, max, lo, hi)?;
            Some(Band { min_agl_m: lo, max_agl_m: hi, start: at(r0), mid: at(rm), end: at(r1) })
        }),
    }
}

fn source(s: &translate::Source, ground: &Ground) -> Source {
    let g = ground.terrain_at(s.sensor.lat, s.sensor.lon);
    Source {
        node: s.node.clone(),
        candidate: s.candidate.clone(),
        sensor_lat: s.sensor.lat,
        sensor_lon: s.sensor.lon,
        sensor_hae: s.sensor.hae,
        sensor_ground_hae: g,
        sensor_agl_m: g.map(|g| s.sensor.hae - g),
        az_deg: s.abs_azimuth_deg,
        el_deg: s.abs_elevation_deg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Llh;
    use crate::translate::SensorPose;

    const O: Llh = (25.4783, -80.3894, 2.6);

    fn single(az: f64, el: f64) -> Track {
        Track {
            uid: "s2m-n-c".into(),
            kind: "single",
            time: Utc::now(),
            lat: 0.0,
            lon: 0.0,
            hae: 0.0,
            ce_m: 300.0,
            le_m: 10.0,
            course_deg: None,
            speed_mps: None,
            range_source: "assumed",
            range_max_m: None,
            band_agl_m: None,
            confidence: 0.9,
            sources: vec![translate::Source {
                node: "n".into(),
                detector: "d".into(),
                candidate: "c".into(),
                time: Utc::now(),
                sensor: SensorPose { lat: O.0, lon: O.1, hae: O.2 },
                abs_azimuth_deg: az,
                abs_elevation_deg: el,
                rel_azimuth_deg: az,
                rel_elevation_deg: el,
                azimuth_sigma_deg: 0.0,
                elevation_sigma_deg: 0.0,
                confidence: 0.9,
                threshold: None,
                range_m: 300.0,
            }],
        }
    }

    fn cue_of(t: &Track) -> Cue {
        cue(t, &CueCfg::default(), &BearingCfg::default(), &Ground::flat(CueCfg::default().floor_m), 0.5)
    }

    #[test]
    fn bearing_cone_runs_to_max_range() {
        let c = cue_of(&single(120.0, 30.0));
        assert_eq!((c.kind, c.uid.as_str(), c.track.as_str()), ("bearing", "s2m-cue-n-c", "s2m-n-c"));
        let ray = c.ray.unwrap();
        // Not cut at the 400 m ceiling (800 m slant at 30 deg up): out to max range.
        assert_eq!(ray.limited_by, "max_range");
        assert!((ray.end.range_m - CueCfg::default().max_range_m).abs() < 1e-6);
        // Default tables at 30 deg: azimuth 2.3, elevation 3.8 deg; box +- 2 sigma.
        assert!((ray.az_sigma_deg - 2.3).abs() < 1e-9 && (ray.el_sigma_deg - 3.8).abs() < 1e-9);
        let horiz = ray.end.range_m * 30f64.to_radians().cos();
        assert!((ray.end.half_width_m - horiz * 4.6f64.to_radians().tan()).abs() < 1e-6);
        assert!((ray.end.top_hae - (O.2 + 400.0)).abs() < 1e-6, "top held at the ceiling");
        assert!((ray.aim.range_m - 300.0).abs() < 1e-9);
        assert_eq!(ray.points.len(), RAY_POINTS);
        for p in &ray.points {
            let (az, el, r) = geo::look([0.0; 3], geo::enu(O, (p.lat, p.lon, p.hae)));
            assert!((az - 120.0).abs() < 1e-6 && (el - 30.0).abs() < 1e-6 && (r - p.range_m).abs() < 1e-6);
        }
    }

    #[test]
    fn low_bearing_is_not_cut_at_the_ground() {
        // Measured 1 deg down: the centre line meets the floor at ~286 m, but
        // with 15 deg of elevation error the target may well be beyond it.
        let ray = cue_of(&single(0.0, -1.0)).ray.unwrap();
        assert_eq!(ray.limited_by, "max_range");
        assert!((ray.aim.range_m - 300.0).abs() < 1e-9, "aim not pulled in");
        assert!(ray.points.iter().all(|p| p.bottom_hae >= O.2 - 5.0 - 1e-9), "box floor still the ground");
    }

    #[test]
    fn bearing_cue_carries_the_altitude_band() {
        // Sensor 5 m above flat ground, 30 deg up: 20-155 m above ground from
        // 30 m to 300 m slant, halfway up (87.5 m) at 165 m.
        let cfg = CueCfg { band_agl_m: Some([20.0, 155.0]), ..CueCfg::default() };
        let c = cue(&single(120.0, 30.0), &cfg, &BearingCfg::default(), &Ground::flat(5.0), 0.5);
        let b = c.ray.unwrap().band.unwrap();
        assert!((b.start.range_m - 30.0).abs() <= 2.0 && (b.mid.range_m - 165.0).abs() <= 2.0 && (b.end.range_m - 300.0).abs() <= 2.0);
        assert!((b.end.hae - (O.2 - 5.0 + 155.0)).abs() <= 1.5, "band top is 155 m above the ground");
        // Without a band configured, none.
        assert!(cue_of(&single(120.0, 30.0)).ray.unwrap().band.is_none());
    }

    #[test]
    fn fused_track_cues_a_fix() {
        let mut t = single(0.0, 10.0);
        t.kind = "fused";
        t.ce_m = 12.0;
        t.le_m = 30.0;
        t.speed_mps = Some(15.0);
        let c = cue_of(&t);
        assert_eq!(c.kind, "fix");
        assert!(c.ray.is_none());
        let f = c.fix.unwrap();
        assert_eq!((f.err_m, f.vert_err_m, f.speed_mps), (12.0, 30.0, Some(15.0)));
    }
}
