//! Camera triage (port of dashboard/triage.py): of all live s2m detections,
//! pick one for the camera, where to point, and why. Only that target is sent
//! to the camera system, so it never gets conflicting cues.
//!
//! Ranking (smaller is better): distance from the detection to the nearest
//! POI box (a bearing counts with its whole search wedge, a fix with its error
//! circle), or to the camera with no POI boxes; ties: a fix before a bearing,
//! then nearer the camera. The current target is kept unless a challenger is
//! SWITCH_M closer and it has held for HOLD_S. Aim: a fix is aimed at; a
//! bearing with an altitude band is framed (the band, +- its error cone, as
//! the camera sees it, stepped through in frames if it does not fit the field
//! of view); otherwise its plotted point or the stretch inside the POI box.

use super::geom::{Frame, Xy, in_poly, poly_dist, wrap180};
use crate::cue::Cue;
use serde::Serialize;
use serde_json::{Value, json};

pub const SWITCH_M: f64 = 50.0;
pub const HOLD_S: f64 = 3.0;
pub const FOV_H_DEG: f64 = 15.0;
pub const ASPECT: f64 = 16.0 / 9.0;
pub const DWELL_S: f64 = 2.0;
const MARGIN: f64 = 1.2;

/// The camera, from settings.local.json.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Camera {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub mast_m: f64,
    pub hae: f64,
    pub cot: Option<String>,
    pub sim: bool,
    pub fov_h_deg: f64,
    pub aspect: f64,
    pub dwell_s: f64,
}

#[derive(Default)]
pub struct Triage {
    target: Option<String>,
    since: f64,
}

fn rect_poly(f: &Frame, poi: &Value) -> Option<Vec<Xy>> {
    let b = poi.get("bounds")?;
    let g = |i: usize, j: usize| b.get(i)?.get(j)?.as_f64();
    let (s, w, n, e) = (g(0, 0)?, g(0, 1)?, g(1, 0)?, g(1, 1)?);
    Some(vec![f.xy(s, w), f.xy(s, e), f.xy(n, e), f.xy(n, w)])
}

fn footprint(f: &Frame, c: &Cue) -> Option<Vec<Xy>> {
    match (c.kind, &c.fix, &c.ray, c.sources.first()) {
        ("fix", Some(fx), _, _) => {
            let (cx, cy) = f.xy(fx.lat, fx.lon);
            let r = fx.err_m.max(1.0);
            Some((0..16).map(|k| {
                let a = 2.0 * std::f64::consts::PI * k as f64 / 16.0;
                (cx + r * a.cos(), cy + r * a.sin())
            }).collect())
        }
        ("bearing", _, Some(ray), Some(s)) => {
            let az = s.az_deg.to_radians();
            let (px, py) = (az.cos(), -az.sin()); // across the bearing
            let left = ray.points.iter().map(|p| {
                let (x, y) = f.xy(p.lat, p.lon);
                (x + px * p.half_width_m, y + py * p.half_width_m)
            });
            let right: Vec<Xy> = ray.points.iter().map(|p| {
                let (x, y) = f.xy(p.lat, p.lon);
                (x - px * p.half_width_m, y - py * p.half_width_m)
            }).collect();
            Some(left.chain(right.into_iter().rev()).collect())
        }
        _ => None,
    }
}

/// Points along the bearing's centre line (8 per segment): (lat, lon, hae, range).
fn centre_line(c: &Cue) -> Vec<(f64, f64, f64, f64)> {
    let pts = &c.ray.as_ref().expect("bearing").points;
    let mut out = vec![];
    for w in pts.windows(2) {
        let (p, q) = (&w[0], &w[1]);
        for k in 0..8 {
            let t = k as f64 / 8.0;
            out.push((p.lat + (q.lat - p.lat) * t, p.lon + (q.lon - p.lon) * t, p.hae + (q.hae - p.hae) * t, p.range_m + (q.range_m - p.range_m) * t));
        }
    }
    out
}

/// A fix, a bearing's plotted point, or the middle of its stretch inside the POI box.
fn aim_point(f: &Frame, c: &Cue, poi: Option<&[Xy]>) -> (f64, f64, f64) {
    if let Some(fx) = &c.fix {
        return (fx.lat, fx.lon, fx.hae);
    }
    let a = &c.ray.as_ref().expect("bearing").aim;
    let plotted = (a.lat, a.lon, a.hae);
    let Some(poly) = poi else { return plotted };
    let inside: Vec<_> = centre_line(c).into_iter().filter(|p| in_poly(f.xy(p.0, p.1), poly)).collect();
    inside.get(inside.len() / 2).map(|p| (p.0, p.1, p.2)).unwrap_or(plotted)
}

fn look(cam: &Camera, f: &Frame, x: f64, y: f64, hae: f64) -> (f64, f64, f64) {
    let (cx, cy) = f.xy(cam.lat, cam.lon);
    let (dx, dy, dz) = (x - cx, y - cy, hae - cam.hae);
    let h = dx.hypot(dy);
    (dx.atan2(dy).to_degrees().rem_euclid(360.0), dz.atan2(h).to_degrees(), h.hypot(dz))
}

/// The stretch r0..r1 of the bearing, +- its error cone, as the camera sees
/// it: (pan centre, tilt centre, width, height, centre-line samples).
fn band_box(cam: &Camera, f: &Frame, c: &Cue, r0: f64, r1: f64) -> (f64, f64, f64, f64, Vec<(f64, f64, f64)>) {
    let s = &c.sources[0];
    let ray = c.ray.as_ref().expect("bearing");
    let (sx, sy) = f.xy(s.sensor_lat, s.sensor_lon);
    let floor = s.sensor_ground_hae.unwrap_or(s.sensor_hae - 5.0);
    let (da, de) = (ray.sigma_multiplier * ray.az_sigma_deg, ray.sigma_multiplier * ray.el_sigma_deg);
    let n = 8;
    let rs: Vec<f64> = if r1 > r0 && r0 > 0.0 { (0..n).map(|i| r0 * (r1 / r0).powf(i as f64 / (n - 1) as f64)).collect() } else { vec![r0.max(1.0)] };
    let (mut corners, mut line) = (vec![], vec![]);
    for r in rs {
        for oa in [-da, 0.0, da] {
            for oe in [-de, 0.0, de] {
                let (a, e) = ((s.az_deg + oa).to_radians(), (s.el_deg + oe).to_radians());
                let (x, y) = (sx + r * e.cos() * a.sin(), sy + r * e.cos() * a.cos());
                let hae = s.sensor_hae + r * e.sin();
                if hae < floor {
                    continue; // below the ground
                }
                let l = look(cam, f, x, y, hae);
                corners.push(l);
                if oa == 0.0 && oe == 0.0 {
                    line.push(l);
                }
            }
        }
    }
    if line.is_empty() || corners.is_empty() {
        return (0.0, 0.0, 0.0, 0.0, line);
    }
    let rf = line[line.len() / 2].0;
    let pans: Vec<f64> = corners.iter().map(|c| wrap180(c.0 - rf)).collect();
    let tilts: Vec<f64> = corners.iter().map(|c| c.1).collect();
    let (pmin, pmax) = (pans.iter().cloned().fold(f64::INFINITY, f64::min), pans.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let (tmin, tmax) = (tilts.iter().cloned().fold(f64::INFINITY, f64::min), tilts.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    ((rf + (pmax + pmin) / 2.0).rem_euclid(360.0), (tmax + tmin) / 2.0, pmax - pmin, tmax - tmin, line)
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Where to point to see a bearing's altitude band and whether it fits: the
/// cue point and the framing, or None without a band.
fn band_framing(cam: &Camera, c: &Cue, poi: Option<&[Xy]>, now: f64) -> Option<((f64, f64, f64), Value)> {
    let band = c.ray.as_ref()?.band.as_ref().filter(|_| c.kind == "bearing")?;
    let f = Frame::new(cam.lat, cam.lon);
    let fov_h = if cam.fov_h_deg > 0.0 { cam.fov_h_deg } else { FOV_H_DEG };
    let fov_v = fov_h / if cam.aspect > 0.0 { cam.aspect } else { ASPECT };
    let dwell = if cam.dwell_s > 0.0 { cam.dwell_s } else { DWELL_S };
    let (mut r0, mut r1, mut in_poi) = (band.start.range_m, band.end.range_m, false);
    if let Some(poly) = poi {
        let inside: Vec<f64> = centre_line(c).into_iter().filter(|p| in_poly(f.xy(p.0, p.1), poly)).map(|p| p.3).collect();
        if !inside.is_empty() {
            let (a, b) = (inside.iter().cloned().fold(f64::INFINITY, f64::min), inside.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            if a <= r1 && b >= r0 {
                (r0, r1, in_poi) = (r0.max(a), r1.min(b), true);
            }
        }
    }
    let (pc, tc, need_h, need_v, _) = band_box(cam, &f, c, r0, r1);
    let fits = need_h * MARGIN <= fov_h && need_v * MARGIN <= fov_v;
    let nframes = if fits { 1 } else { 2.max((need_h * MARGIN / fov_h).max(need_v * MARGIN / fov_v).ceil() as usize) };
    // Frames along the band, split evenly in log range, visited middle first.
    let edges: Vec<f64> = (0..=nframes).map(|i| r0 * (r1 / r0).powf(i as f64 / nframes as f64)).collect();
    let mut order: Vec<usize> = (0..nframes).collect();
    let mid = (nframes as f64 - 1.0) / 2.0;
    order.sort_by(|a, b| ((*a as f64 - mid).abs(), *a).partial_cmp(&((*b as f64 - mid).abs(), *b)).expect("finite"));
    let idx = if nframes > 1 { order[(now / dwell).floor() as usize % nframes] } else { 0 };
    let (fp, ft, fw, fh, line) = band_box(cam, &f, c, edges[idx], edges[idx + 1]);
    // The cue: on the camera's line of sight to the frame centre, at the
    // distance of the band point nearest it.
    let near = line.iter().min_by(|a, b| wrap180(a.0 - fp).hypot(a.1 - ft).total_cmp(&wrap180(b.0 - fp).hypot(b.1 - ft)))?;
    let d = near.2;
    let (cx, cy) = f.xy(cam.lat, cam.lon);
    let (p, t) = (fp.to_radians(), ft.to_radians());
    let (lat, lon) = f.ll(cx + d * t.cos() * p.sin(), cy + d * t.cos() * p.cos());
    let framing = json!({
        "band_agl_m": [band.min_agl_m, band.max_agl_m],
        "band_range_m": [(r0 * 10.0).round() / 10.0, (r1 * 10.0).round() / 10.0], "in_poi": in_poi,
        "fov_h_deg": fov_h, "fov_v_deg": r2(fov_v),
        "need_h_deg": r2(need_h), "need_v_deg": r2(need_v),
        "fits": fits, "frames": nframes, "frame": idx + 1,
        "frame_h_deg": r2(fw), "frame_v_deg": r2(fh),
        "pan_deg": r2(fp), "tilt_deg": r2(ft),
        "pan_span_deg": [r2((pc - need_h / 2.0).rem_euclid(360.0)), r2((pc + need_h / 2.0).rem_euclid(360.0))],
        "tilt_span_deg": [r2(tc - need_v / 2.0), r2(tc + need_v / 2.0)],
        "dwell_s": dwell,
    });
    Some(((lat, lon, cam.hae + d * t.sin()), framing))
}

/// Pan, tilt and slant range from the camera to a point.
fn pointing(cam: &Camera, t: (f64, f64, f64)) -> Value {
    let f = Frame::new(cam.lat, cam.lon);
    let (x, y) = f.xy(t.0, t.1);
    let (dz, h) = (t.2 - cam.hae, x.hypot(y));
    json!({"pan_deg": x.atan2(y).to_degrees().rem_euclid(360.0), "tilt_deg": dz.atan2(h).to_degrees(),
           "range_m": h.hypot(dz), "lat": t.0, "lon": t.1, "hae": t.2})
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

impl Triage {
    pub fn update(&mut self, cues: &[Cue], pois: &[Value], cam: &Camera, now: f64) -> Value {
        let f = Frame::new(cam.lat, cam.lon);
        let cam_pt = vec![f.xy(cam.lat, cam.lon); 3];
        let polys: Vec<(&Value, Vec<Xy>)> = pois.iter().filter_map(|p| rect_poly(&f, p).map(|r| (p, r))).collect();
        struct Scored<'a> {
            c: &'a Cue,
            d: f64,
            d_cam: f64,
            poi: Option<(&'a Value, &'a Vec<Xy>)>,
        }
        let mut scored: Vec<Scored> = cues.iter().filter_map(|c| {
            let fp = footprint(&f, c)?;
            let d_cam = poly_dist(&fp, &cam_pt);
            let (d, poi) = match polys.iter().map(|(p, pp)| (poly_dist(&fp, pp), (*p, pp))).min_by(|a, b| a.0.total_cmp(&b.0)) {
                Some((d, poi)) => (d, Some(poi)),
                None => (d_cam, None),
            };
            Some(Scored { c, d, d_cam, poi })
        }).collect();
        let rank = |s: &Scored| (s.d, if s.c.kind == "fix" { 0 } else { 1 }, s.d_cam);
        scored.sort_by(|a, b| rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal));
        let cur = scored.iter().position(|s| Some(&s.c.track) == self.target.as_ref());
        let (chosen, reason) = match (scored.first(), cur) {
            (None, _) => (None, "no detections".to_string()),
            (Some(_), None) => (Some(0), if self.target.is_none() { "new target" } else { "previous target gone" }.to_string()),
            (Some(_), Some(0)) => (Some(0), "still the best".to_string()),
            (Some(b), Some(i)) if now - self.since >= HOLD_S && b.d + SWITCH_M <= scored[i].d => {
                (Some(0), format!("{:.0} m closer than the previous target", scored[i].d - b.d))
            }
            (Some(_), Some(i)) => (Some(i), "held (challenger not clearly better)".to_string()),
        };
        match chosen.map(|i| &scored[i]) {
            None => self.target = None,
            Some(s) if Some(&s.c.track) != self.target.as_ref() => {
                self.target = Some(s.c.track.clone());
                self.since = now;
            }
            _ => {}
        }
        let cand = |s: &Scored| json!({
            "track": s.c.track, "kind": s.c.kind, "nodes": s.c.sources.iter().map(|x| &x.node).collect::<Vec<_>>(),
            "dist_m": r1(s.d), "cam_dist_m": r1(s.d_cam), "poi": s.poi.and_then(|(p, _)| p.get("name").cloned()),
        });
        let mut out = json!({
            "time": now, "camera": cam, "pois": pois.len(), "reason": reason,
            "ranking": if pois.is_empty() { "distance to camera (no POI boxes)" } else { "distance to nearest POI box" },
            "candidates": scored.iter().map(cand).collect::<Vec<_>>(), "target": null,
        });
        if let Some(s) = chosen.map(|i| &scored[i]) {
            let poly = s.poi.map(|(_, pp)| pp.as_slice());
            let framed = band_framing(cam, s.c, poly, now);
            let tgt = framed.as_ref().map(|(p, _)| *p).unwrap_or_else(|| aim_point(&f, s.c, poly));
            let mut t = cand(s);
            let o = t.as_object_mut().expect("object");
            o.insert("since".into(), json!(self.since));
            o.insert("aim".into(), pointing(cam, tgt));
            let err_m = match (&s.c.fix, &s.c.ray) {
                (Some(fx), _) => fx.err_m,
                (_, Some(r)) => r.aim_err_m,
                _ => 0.0,
            };
            o.insert("err_m".into(), json!(err_m));
            o.insert("framing".into(), framed.map(|(_, fr)| fr).unwrap_or(Value::Null));
            out["target"] = t;
        }
        out
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn ts(t: chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// CoT for the camera system: one point of interest (b-m-p-s-p-i) at the
/// triaged aim point, or a delete when there is no target.
pub fn cot_spi(result: &Value) -> String {
    const UID: &str = "s2m-camera-cue";
    let now = chrono::Utc::now();
    let Some(t) = result.get("target").filter(|t| !t.is_null()) else {
        return format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{UID}-delete" type="t-x-d-d" how="h-g-i-g-o" time="{0}" start="{0}" stale="{1}"><point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{UID}" relation="none" type="none"/><__forcedelete/></detail></event>"#,
            ts(now), ts(now + chrono::Duration::seconds(20)));
    };
    let a = &t["aim"];
    let g = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let track = s(t, "track");
    let nodes: Vec<String> = t["nodes"].as_array().map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let poi = s(t, "poi");
    let mut remarks = format!("Camera cue: {} {} from {}; pan {:.1} tilt {:.1} range {:.0} m; {}: {:.0} m{}",
        s(t, "kind"), track, nodes.join(", "), g(a, "pan_deg"), g(a, "tilt_deg"), g(a, "range_m"),
        s(result, "ranking"), g(t, "dist_m"), if poi.is_empty() { String::new() } else { format!(" ({poi})") });
    let mut fattr = String::new();
    if let Some(fm) = t.get("framing").filter(|f| !f.is_null()) {
        let band = |i: usize| fm["band_agl_m"][i].as_f64().unwrap_or(0.0);
        let fits = fm["fits"].as_bool().unwrap_or(false);
        remarks += &format!("; altitude band {:.0}-{:.0} m AGL needs {:.1} x {:.1} deg of {:.0} x {:.1}{}",
            band(0), band(1), g(fm, "need_h_deg"), g(fm, "need_v_deg"), g(fm, "fov_h_deg"), g(fm, "fov_v_deg"),
            if fits { String::new() } else { format!(", frame {}/{}", fm["frame"], fm["frames"]) });
        fattr = format!(r#" fov_h="{:.1}" fov_v="{:.2}" need_h="{:.2}" need_v="{:.2}" fits="{}" frame="{}" frames="{}" band_lo="{:.0}" band_hi="{:.0}""#,
            g(fm, "fov_h_deg"), g(fm, "fov_v_deg"), g(fm, "need_h_deg"), g(fm, "need_v_deg"), fits, fm["frame"], fm["frames"], band(0), band(1));
    }
    format!(
        concat!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}" type="b-m-p-s-p-i" how="m-p" time="{now}" start="{now}" stale="{stale}">"#,
            r#"<point lat="{lat:.7}" lon="{lon:.7}" hae="{hae:.1}" ce="{ce:.1}" le="9999999"/><detail><contact callsign="CAM CUE {cs}"/><remarks>{remarks}</remarks>"#,
            r#"<__s2m_triage track="{track}" kind="{kind}" pan="{pan:.2}" tilt="{tilt:.2}" range="{range:.1}" poi="{poi}" dist="{dist:.1}"{fattr}/>"#,
            r#"<link uid="{track}" relation="p-p" type="a-u-A-M-F-Q"/></detail></event>"#),
        uid = UID, now = ts(now), stale = ts(now + chrono::Duration::seconds(5)),
        lat = g(a, "lat"), lon = g(a, "lon"), hae = g(a, "hae"), ce = g(t, "err_m").max(1.0),
        cs = esc(&track.replacen("s2m-", "", 1)), remarks = esc(&remarks), track = esc(&track), kind = s(t, "kind"),
        pan = g(a, "pan_deg"), tilt = g(a, "tilt_deg"), range = g(a, "range_m"), poi = esc(&poi), dist = g(t, "dist_m"), fattr = fattr,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cue::{Band, Fix, Point, Ray, Source};

    fn f(v: &Value, k: &str) -> f64 {
        v[k].as_f64().unwrap_or(0.0)
    }

    fn point(v: &Value) -> Point {
        Point { lat: f(v, "lat"), lon: f(v, "lon"), hae: f(v, "hae"), range_m: f(v, "range_m"), half_width_m: f(v, "half_width_m"),
                bottom_hae: f(v, "bottom_hae"), top_hae: f(v, "top_hae") }
    }

    /// A cue as recorded (JSON) back into s2m's type.
    fn cue(v: &Value) -> Cue {
        let stat = |s: &str| -> &'static str {
            match s { "bearing" => "bearing", "fix" => "fix", "band" => "band", "assumed" => "assumed", "estimate" => "estimate",
                      "last_fix" => "last_fix", "range_model" => "range_model", _ => "max_range" }
        };
        let ray = v.get("ray").filter(|r| !r.is_null()).map(|r| Ray {
            az_sigma_deg: f(r, "az_sigma_deg"), el_sigma_deg: f(r, "el_sigma_deg"), sigma_multiplier: f(r, "sigma_multiplier"),
            limited_by: stat(r["limited_by"].as_str().unwrap_or("")), range_source: stat(r["range_source"].as_str().unwrap_or("")),
            start: point(&r["start"]), end: point(&r["end"]), aim: point(&r["aim"]), aim_err_m: f(r, "aim_err_m"),
            aim_vert_err_m: f(r, "aim_vert_err_m"), points: r["points"].as_array().unwrap().iter().map(point).collect(),
            band: r.get("band").filter(|b| !b.is_null()).map(|b| Band { min_agl_m: f(b, "min_agl_m"), max_agl_m: f(b, "max_agl_m"),
                start: point(&b["start"]), mid: point(&b["mid"]), end: point(&b["end"]) }),
        });
        let fix = v.get("fix").filter(|x| !x.is_null()).map(|x| Fix { lat: f(x, "lat"), lon: f(x, "lon"), hae: f(x, "hae"),
            err_m: f(x, "err_m"), vert_err_m: f(x, "vert_err_m"), course_deg: x["course_deg"].as_f64(), speed_mps: x["speed_mps"].as_f64() });
        Cue {
            uid: v["uid"].as_str().unwrap().into(), track: v["track"].as_str().unwrap().into(), kind: stat(v["kind"].as_str().unwrap()),
            time: chrono::Utc::now(), stale: chrono::Utc::now(),
            sources: v["sources"].as_array().unwrap().iter().map(|s| Source {
                node: s["node"].as_str().unwrap().into(), candidate: s["candidate"].as_str().unwrap_or("").into(),
                sensor_lat: f(s, "sensor_lat"), sensor_lon: f(s, "sensor_lon"), sensor_hae: f(s, "sensor_hae"),
                sensor_ground_hae: s["sensor_ground_hae"].as_f64(), sensor_agl_m: s["sensor_agl_m"].as_f64(),
                az_deg: f(s, "az_deg"), el_deg: f(s, "el_deg") }).collect(),
            ray, fix,
        }
    }

    fn camera(v: &Value) -> Camera {
        Camera { name: v["name"].as_str().unwrap_or("").into(), lat: f(v, "lat"), lon: f(v, "lon"), mast_m: f(v, "mast_m"), hae: f(v, "hae"),
                 cot: None, sim: true, fov_h_deg: v["fov_h_deg"].as_f64().unwrap_or(FOV_H_DEG), aspect: v["aspect"].as_f64().unwrap_or(ASPECT),
                 dwell_s: v["dwell_s"].as_f64().unwrap_or(DWELL_S) }
    }

    /// The same answers as dashboard/triage.py on real recorded moments.
    #[test]
    fn matches_python_triage() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("testdata/triage_cases.json")).unwrap();
        let close = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol || wrap180(a - b).abs() <= tol;
        for (i, c) in cases.iter().enumerate() {
            let cues: Vec<Cue> = c["cues"].as_array().unwrap().iter().map(cue).collect();
            let got = Triage::default().update(&cues, c["pois"].as_array().unwrap(), &camera(&c["camera"]), f(c, "now"));
            let want = &c["expected"];
            assert_eq!(got["reason"], want["reason"], "case {i}: reason");
            assert_eq!(got["ranking"], want["ranking"], "case {i}: ranking");
            let ids = |r: &Value| r["candidates"].as_array().unwrap().iter().map(|x| (x["track"].clone(), x["dist_m"].clone())).collect::<Vec<_>>();
            assert_eq!(ids(&got), ids(&want), "case {i}: candidates, order and distances");
            let (g, w) = (&got["target"], &want["target"]);
            assert_eq!(g["track"], w["track"], "case {i}: target");
            if w.is_null() {
                continue;
            }
            for k in ["pan_deg", "tilt_deg"] {
                assert!(close(f(&g["aim"], k), f(&w["aim"], k), 1e-6), "case {i}: aim {k} {} vs {}", g["aim"][k], w["aim"][k]);
            }
            assert!(close(f(&g["aim"], "range_m"), f(&w["aim"], "range_m"), 1e-3), "case {i}: aim range");
            assert_eq!(g["framing"].is_null(), w["framing"].is_null(), "case {i}: framed or not");
            if !w["framing"].is_null() {
                for k in ["fits", "frames", "frame", "need_h_deg", "need_v_deg", "pan_deg", "tilt_deg", "band_range_m", "in_poi"] {
                    assert_eq!(g["framing"][k], w["framing"][k], "case {i}: framing {k}");
                }
            }
        }
    }
}

#[cfg(test)]
mod cot_tests {
    use super::*;

    fn without_times(x: &str) -> String {
        let re = regex::Regex::new(r#" (time|start|stale)="[^"]*""#).unwrap();
        re.replace_all(x, "").to_string()
    }

    /// The camera cue CoT, attribute for attribute, as triage.py writes it.
    #[test]
    fn camera_cue_cot_matches_python() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("testdata/triage_cases.json")).unwrap();
        let cots: Vec<Value> = serde_json::from_str(include_str!("testdata/triage_cot.json")).unwrap();
        for c in cots {
            let result = match c["case"].as_u64() {
                Some(i) => cases[i as usize]["expected"].clone(),
                None => json!({"target": null}),
            };
            assert_eq!(without_times(&cot_spi(&result)), without_times(c["cot"].as_str().unwrap()), "case {}", c["case"]);
        }
    }
}
