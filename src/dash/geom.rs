//! Flat geometry for triage: local east/north metres round an origin (fine
//! over a few km) and polygon distances (port of triage.py's helpers).

pub const M_PER_DEG: f64 = 111_320.0;

pub type Xy = (f64, f64);

#[derive(Clone, Copy)]
pub struct Frame {
    lat0: f64,
    lon0: f64,
    kx: f64,
}

impl Frame {
    pub fn new(lat0: f64, lon0: f64) -> Self {
        Self { lat0, lon0, kx: M_PER_DEG * lat0.to_radians().cos() }
    }

    pub fn xy(&self, lat: f64, lon: f64) -> Xy {
        ((lon - self.lon0) * self.kx, (lat - self.lat0) * M_PER_DEG)
    }

    pub fn ll(&self, x: f64, y: f64) -> (f64, f64) {
        (self.lat0 + y / M_PER_DEG, self.lon0 + x / self.kx)
    }
}

pub fn wrap180(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

fn seg_pt(p: Xy, a: Xy, b: Xy) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

fn cross(o: Xy, a: Xy, b: Xy) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn segs_cross(a: Xy, b: Xy, c: Xy, d: Xy) -> bool {
    let (d1, d2, d3, d4) = (cross(c, d, a), cross(c, d, b), cross(a, b, c), cross(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

pub fn in_poly(p: Xy, poly: &[Xy]) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let ((x1, y1), (x2, y2)) = (poly[i], poly[(i + 1) % n]);
        if (y1 > p.1) != (y2 > p.1) && p.0 < x1 + (p.1 - y1) * (x2 - x1) / (y2 - y1) {
            inside = !inside;
        }
    }
    inside
}

fn edges(p: &[Xy]) -> impl Iterator<Item = (Xy, Xy)> + '_ {
    (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))
}

/// Distance between two polygons; 0 if they overlap.
pub fn poly_dist(a: &[Xy], b: &[Xy]) -> f64 {
    if a.iter().any(|p| in_poly(*p, b)) || b.iter().any(|p| in_poly(*p, a)) {
        return 0.0;
    }
    if edges(a).any(|(p, q)| edges(b).any(|(r, s)| segs_cross(p, q, r, s))) {
        return 0.0;
    }
    let ab = a.iter().flat_map(|p| edges(b).map(move |(r, s)| seg_pt(*p, r, s))).fold(f64::INFINITY, f64::min);
    let ba = b.iter().flat_map(|p| edges(a).map(move |(r, s)| seg_pt(*p, r, s))).fold(f64::INFINITY, f64::min);
    ab.min(ba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygons() {
        let sq = |x: f64, y: f64, s: f64| vec![(x, y), (x + s, y), (x + s, y + s), (x, y + s)];
        assert_eq!(poly_dist(&sq(0.0, 0.0, 10.0), &sq(5.0, 5.0, 10.0)), 0.0);
        assert!((poly_dist(&sq(0.0, 0.0, 10.0), &sq(20.0, 0.0, 10.0)) - 10.0).abs() < 1e-9);
        assert!(in_poly((5.0, 5.0), &sq(0.0, 0.0, 10.0)) && !in_poly((15.0, 5.0), &sq(0.0, 0.0, 10.0)));
        let f = Frame::new(25.49, -80.38);
        let (x, y) = f.xy(25.491, -80.379);
        let (lat, lon) = f.ll(x, y);
        assert!((lat - 25.491).abs() < 1e-9 && (lon + 80.379).abs() < 1e-9);
        assert_eq!(wrap180(190.0), -170.0);
    }
}
