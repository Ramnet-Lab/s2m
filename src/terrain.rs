//! Ground height, for heights above ground.
//!
//! Nodes report their position from their own GPS (height above the WGS84
//! ellipsoid). A node on a roof or a mast is that far above the ground under
//! it, which only the terrain knows. The grid is the dashboard's bare-earth
//! model (`dashboard/terrain/site.json` + `site.bin.gz`: USGS 3DEP lidar DEM,
//! ellipsoid heights, int16 x `scale`, rows north to south, grid points on the
//! edges), the same one the dashboard's 3D view and camera use.
//!
//! Without the grid, or outside it, the ground is taken as `[cue] floor_m`
//! below the detecting node, as before.

use crate::geo::Llh;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

#[derive(Deserialize)]
struct Header {
    west: f64,
    south: f64,
    east: f64,
    north: f64,
    nx: usize,
    ny: usize,
    scale: f64,
}

pub struct Terrain {
    h: Header,
    data: Vec<i16>,
}

impl Terrain {
    /// From the grid's JSON header; the data is the `.bin.gz` beside it.
    pub fn load(json: &Path) -> Result<Self> {
        let h: Header = serde_json::from_str(&std::fs::read_to_string(json).with_context(|| format!("reading {}", json.display()))?)
            .with_context(|| format!("parsing {}", json.display()))?;
        let bin = json.with_extension("bin.gz");
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&bin).with_context(|| format!("opening {}", bin.display()))?)
            .read_to_end(&mut raw)
            .with_context(|| format!("reading {}", bin.display()))?;
        if h.nx < 2 || h.ny < 2 || raw.len() != h.nx * h.ny * 2 {
            bail!("{}: {} bytes for a {} x {} grid", bin.display(), raw.len(), h.nx, h.ny);
        }
        let data = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        Ok(Self { h, data })
    }

    /// Ground height (m above the ellipsoid), bilinear between grid points;
    /// None outside the grid.
    pub fn at(&self, lat: f64, lon: f64) -> Option<f64> {
        let h = &self.h;
        if !(h.south..=h.north).contains(&lat) || !(h.west..=h.east).contains(&lon) {
            return None;
        }
        let x = (lon - h.west) / (h.east - h.west) * (h.nx - 1) as f64;
        let y = (h.north - lat) / (h.north - h.south) * (h.ny - 1) as f64;
        let (c, r) = ((x as usize).min(h.nx - 2), (y as usize).min(h.ny - 2));
        let (fx, fy) = (x - c as f64, y - r as f64);
        let v = |r: usize, c: usize| {
            let z = self.data[r * h.nx + c];
            (z != i16::MIN).then(|| z as f64 * h.scale)
        };
        let (a, b, cc, d) = (v(r, c)?, v(r, c + 1)?, v(r + 1, c)?, v(r + 1, c + 1)?);
        Some((a * (1.0 - fx) + b * fx) * (1.0 - fy) + (cc * (1.0 - fx) + d * fx) * fy)
    }
}

/// The ground, from the terrain grid where there is one, else `floor_m`
/// below the sensor.
#[derive(Clone)]
pub struct Ground {
    terrain: Option<Arc<Terrain>>,
    floor_m: f64,
}

impl Ground {
    pub fn new(terrain: Option<Arc<Terrain>>, floor_m: f64) -> Self {
        Self { terrain, floor_m }
    }

    /// Flat ground `floor_m` below each sensor (no terrain).
    #[cfg(test)]
    pub fn flat(floor_m: f64) -> Self {
        Self::new(None, floor_m)
    }

    /// Ground height under (`lat`, `lon`), for a target seen from `sensor`.
    pub fn at(&self, sensor: Llh, lat: f64, lon: f64) -> f64 {
        self.terrain.as_ref().and_then(|t| t.at(lat, lon)).unwrap_or(sensor.2 - self.floor_m)
    }

    /// Ground height from the terrain grid only.
    pub fn terrain_at(&self, lat: f64, lon: f64) -> Option<f64> {
        self.terrain.as_ref().and_then(|t| t.at(lat, lon))
    }
}

/// Slant ranges along a bearing where it is between `lo` and `hi` metres above
/// the ground below it, within [`rmin`, `rmax`]: (first, middle, last), the
/// middle where it is halfway between `lo` and `hi` (or nearest that). None if
/// the bearing never is.
#[allow(clippy::too_many_arguments)]
pub fn band(ground: &Ground, sensor: Llh, az_deg: f64, el_deg: f64, rmin: f64, rmax: f64, lo: f64, hi: f64) -> Option<(f64, f64, f64)> {
    const STEP_M: f64 = 2.0;
    let mid = (lo + hi) / 2.0;
    let (mut first, mut last, mut best) = (None, None, (f64::INFINITY, 0.0));
    let n = ((rmax - rmin) / STEP_M).ceil().max(1.0) as usize;
    for i in 0..=n {
        let r = (rmin + i as f64 * STEP_M).min(rmax);
        let (lat, lon, hae) = crate::geo::project(sensor.0, sensor.1, sensor.2, az_deg, el_deg, r);
        let agl = hae - ground.at(sensor, lat, lon);
        if (lo..=hi).contains(&agl) {
            first.get_or_insert(r);
            last = Some(r);
            if (agl - mid).abs() < best.0 {
                best = ((agl - mid).abs(), r);
            }
        }
    }
    Some((first?, best.1, last?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_on_flat_ground() {
        // Sensor 5 m up, 30 deg elevation: 20 m above ground at 30 m slant,
        // 155 m at 300 m, halfway (87.5 m) at 165 m.
        let g = Ground::flat(5.0);
        let (a, m, b) = band(&g, (25.49, -80.38, 0.0), 90.0, 30.0, 20.0, 400.0, 20.0, 155.0).unwrap();
        assert!((a - 30.0).abs() <= 2.0 && (m - 165.0).abs() <= 2.0 && (b - 300.0).abs() <= 2.0, "{a} {m} {b}");
        // Looking down from the sensor, never 20 m up.
        assert!(band(&g, (25.49, -80.38, 0.0), 90.0, -5.0, 20.0, 400.0, 20.0, 155.0).is_none());
    }

    #[test]
    fn band_from_a_roof_starts_at_the_sensor() {
        // 37 m up on a roof: already in the band at the near end.
        let g = Ground::flat(37.0);
        let (a, _, b) = band(&g, (25.49, -80.38, 0.0), 0.0, 60.0, 20.0, 400.0, 20.0, 155.0).unwrap();
        assert!((a - 20.0).abs() < 1e-9);
        assert!((b - (155.0 - 37.0) / 60f64.to_radians().sin()).abs() <= 2.0);
    }
}
