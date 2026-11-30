//! The arrays' own range model (`DetectorRangeEstimate`, type
//! `ProbabilitiesToDistances`, `RelativeDirections`).
//!
//! Each message is a grid of directions in the array's own frame (15 x 15,
//! about +-74 deg). For each, a curve of `[probability, distance m]` pairs,
//! probability falling from 1 to 0 as distance grows. Read as: how likely the
//! array is to hear a drone at that distance in that direction, given the
//! current background noise. It is not the range to any one detection, and
//! SquareHead has not documented it; this reading fits the data (curves fall
//! with distance and move with noise). See README "Range from the arrays'
//! model".
//!
//! Single-array tracks use it to place their point (distance at `point_p`) and
//! to end their search box (distance at `max_p`).

use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;

/// Directions further than this from every grid point have no estimate.
const MAX_LOOKUP_DEG: f64 = 15.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Curve(Vec<(f64, f64)>);

impl Curve {
    /// From `[[p, d], ...]`. Needs two or more points; sorted by distance.
    pub fn new(mut pts: Vec<(f64, f64)>) -> Option<Self> {
        pts.retain(|(p, d)| p.is_finite() && d.is_finite() && *d >= 0.0);
        if pts.len() < 2 {
            return None;
        }
        pts.sort_by(|a, b| a.1.total_cmp(&b.1));
        Some(Self(pts))
    }

    /// Distance at which detection probability falls to `p`, interpolated.
    /// The first distance where the curve reaches `p` (curves are meant to
    /// fall monotonically; this tolerates small wiggles).
    pub fn distance_at(&self, p: f64) -> f64 {
        let v = &self.0;
        if p >= v[0].0 {
            return v[0].1;
        }
        for w in v.windows(2) {
            let ((p0, d0), (p1, d1)) = (w[0], w[1]);
            if p1 <= p && p <= p0 {
                return if p0 == p1 { d0 } else { d0 + (p0 - p) / (p0 - p1) * (d1 - d0) };
            }
        }
        v[v.len() - 1].1
    }
}

#[derive(Debug, Clone)]
pub struct Model {
    /// (relative azimuth, relative elevation) deg, curve.
    pub entries: Vec<(f64, f64, Curve)>,
}

impl Model {
    /// The `data` of a DetectorRangeEstimate message.
    pub fn parse(data: &Value) -> Option<Self> {
        let mut entries = Vec::new();
        for e in data.get("entries")?.as_array()? {
            let dir = e.get("direction")?;
            let az = dir.get("azimuthInDeg")?.as_f64()?;
            let el = dir.get("elevationInDeg")?.as_f64()?;
            let pts = e
                .get("probabilityToDistanceInMeters")?
                .as_array()?
                .iter()
                .filter_map(|pd| Some((pd.get(0)?.as_f64()?, pd.get(1)?.as_f64()?)))
                .collect();
            if let Some(c) = Curve::new(pts) {
                entries.push((az, el, c));
            }
        }
        (!entries.is_empty()).then_some(Self { entries })
    }

    /// The curve for the grid direction nearest (rel_az, rel_el).
    pub fn lookup(&self, rel_az: f64, rel_el: f64) -> Option<&Curve> {
        self.entries
            .iter()
            .map(|(az, el, c)| ((az - rel_az).hypot(el - rel_el), c))
            .filter(|(d, _)| *d <= MAX_LOOKUP_DEG)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }
}

/// Latest model per (node, detector), with its local arrival time.
#[derive(Default)]
pub struct Models(HashMap<(String, String), (DateTime<Utc>, Model)>);

impl Models {
    pub fn set(&mut self, node: &str, detector: &str, recv: DateTime<Utc>, m: Model) {
        self.0.insert((node.to_string(), detector.to_string()), (recv, m));
    }

    /// The curve for a direction, if the node's model is newer than `max_age_s`.
    pub fn lookup(&self, node: &str, detector: &str, rel_az: f64, rel_el: f64, now: DateTime<Utc>, max_age_s: f64) -> Option<&Curve> {
        let (t, m) = self.0.get(&(node.to_string(), detector.to_string()))?;
        if (now - *t).as_seconds_f64() > max_age_s {
            return None;
        }
        m.lookup(rel_az, rel_el)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn curve() -> Curve {
        Curve::new(vec![(1.0, 90.0), (0.9, 100.0), (0.5, 165.0), (0.2, 300.0), (0.0, 500.0)]).unwrap()
    }

    #[test]
    fn distance_interpolates_and_holds_ends() {
        let c = curve();
        assert_eq!(c.distance_at(1.0), 90.0);
        assert_eq!(c.distance_at(0.5), 165.0);
        assert!((c.distance_at(0.1) - 400.0).abs() < 1e-9);
        assert_eq!(c.distance_at(0.0), 500.0);
        assert!((c.distance_at(0.7) - 132.5).abs() < 1e-9);
    }

    #[test]
    fn parses_live_shape_and_finds_nearest() {
        let d = json!({"detectorIdentifier":"f95199f0","entries":[
            {"direction":{"azimuthInDeg":-73.5,"elevationInDeg":-73.5},"probabilityToDistanceInMeters":[[1,90],[0.5,165],[0,500]]},
            {"direction":{"azimuthInDeg":10.5,"elevationInDeg":21.0},"probabilityToDistanceInMeters":[[1,160],[0.5,300],[0,840]]}]});
        let m = Model::parse(&d).unwrap();
        assert_eq!(m.entries.len(), 2);
        assert_eq!(m.lookup(12.0, 18.0).unwrap().distance_at(0.5), 300.0);
        assert!(m.lookup(60.0, 60.0).is_none(), "nothing within 15 deg");
    }

    #[test]
    fn stale_models_are_ignored() {
        let d = json!({"entries":[{"direction":{"azimuthInDeg":0,"elevationInDeg":0},"probabilityToDistanceInMeters":[[1,90],[0,500]]}]});
        let mut ms = Models::default();
        let t0 = Utc::now();
        ms.set("n", "d", t0, Model::parse(&d).unwrap());
        assert!(ms.lookup("n", "d", 0.0, 0.0, t0 + chrono::Duration::seconds(10), 120.0).is_some());
        assert!(ms.lookup("n", "d", 0.0, 0.0, t0 + chrono::Duration::seconds(200), 120.0).is_none());
        assert!(ms.lookup("other", "d", 0.0, 0.0, t0, 120.0).is_none());
    }
}
