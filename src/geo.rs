//! WGS84 geometry on a local tangent plane (east, north, up in metres).
//!
//! Uses the ellipsoid radii of curvature at the origin. Earth curvature drop is
//! ignored: about 2 m at 5 km, small next to acoustic bearing error.

const A: f64 = 6_378_137.0; // WGS84 semi-major axis, metres
const F: f64 = 1.0 / 298.257_223_563;
const E2: f64 = F * (2.0 - F);

/// (lat deg, lon deg, height above ellipsoid m)
pub type Llh = (f64, f64, f64);

fn radii(lat: f64) -> (f64, f64) {
    let s2 = lat.to_radians().sin().powi(2);
    let m = A * (1.0 - E2) / (1.0 - E2 * s2).powf(1.5); // meridian
    let n = A / (1.0 - E2 * s2).sqrt(); // prime vertical
    (m, n)
}

/// Unit vector (E, N, U) for true azimuth (clockwise from north) and elevation.
pub fn dir(az_deg: f64, el_deg: f64) -> [f64; 3] {
    let (az, el) = (az_deg.to_radians(), el_deg.to_radians());
    [el.cos() * az.sin(), el.cos() * az.cos(), el.sin()]
}

/// Position of `p` relative to origin `o`, in metres east, north, up.
pub fn enu(o: Llh, p: Llh) -> [f64; 3] {
    let (m, n) = radii(o.0);
    let north = (p.0 - o.0).to_radians() * (m + o.2);
    let east = (p.1 - o.1).to_radians() * (n + o.2) * o.0.to_radians().cos();
    [east, north, p.2 - o.2]
}

/// Inverse of `enu`.
pub fn from_enu(o: Llh, v: [f64; 3]) -> Llh {
    let (m, n) = radii(o.0);
    let dlat = v[1] / (m + o.2);
    let dlon = v[0] / ((n + o.2) * o.0.to_radians().cos());
    (o.0 + dlat.to_degrees(), o.1 + dlon.to_degrees(), o.2 + v[2])
}

/// True azimuth, elevation (deg) and slant range (m) from `from` to `to`, both ENU.
#[cfg(test)]
pub fn look(from: [f64; 3], to: [f64; 3]) -> (f64, f64, f64) {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let horiz = d[0].hypot(d[1]);
    let az = d[0].atan2(d[1]).to_degrees().rem_euclid(360.0);
    let el = d[2].atan2(horiz).to_degrees();
    (az, el, horiz.hypot(d[2]))
}

/// Project from a sensor at (`lat`, `lon`, `hae`) along `az_deg`/`el_deg` to
/// slant range `range_m`. Returns (lat, lon, hae) of the point.
pub fn project(lat: f64, lon: f64, hae: f64, az_deg: f64, el_deg: f64, range_m: f64) -> Llh {
    let d = dir(az_deg, el_deg);
    from_enu((lat, lon, hae), [d[0] * range_m, d[1] * range_m, d[2] * range_m])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_north_level() {
        // 1 km due north at the equator is about 0.009044 deg of latitude.
        let (lat, lon, h) = project(0.0, 0.0, 0.0, 0.0, 0.0, 1000.0);
        assert!((lat - 0.009_044).abs() < 1e-5, "lat {lat}");
        assert!(lon.abs() < 1e-12);
        assert!(h.abs() < 1e-9);
    }

    #[test]
    fn elevation_gives_altitude() {
        // 30 deg up at 200 m slant: 100 m higher, 173.2 m horizontal.
        let (_, lon, h) = project(0.0, 0.0, 10.0, 90.0, 30.0, 200.0);
        assert!((h - 110.0).abs() < 1e-9);
        assert!(lon > 0.0);
    }

    #[test]
    fn enu_round_trip_and_look() {
        let o = (25.4783, -80.3894, 2.6);
        let p = project(o.0, o.1, o.2, 135.0, 20.0, 800.0);
        let v = enu(o, p);
        let back = from_enu(o, v);
        assert!((back.0 - p.0).abs() < 1e-12 && (back.1 - p.1).abs() < 1e-12);
        let (az, el, r) = look([0.0; 3], v);
        assert!((az - 135.0).abs() < 1e-6 && (el - 20.0).abs() < 1e-6 && (r - 800.0).abs() < 1e-6);
    }
}
