//! GPS truth for recorded flights and events: where the drone really was,
//! from an uploaded CSV (a TAK track export or any CSV with time, latitude,
//! longitude and altitude columns). Kept as JSON beside the recording
//! (replay-<stamp>.truth.json) or event (<id>.truth.json), cut to its time
//! window, with height above ground from the terrain.

use crate::terrain::Ground;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pt {
    /// Epoch seconds.
    pub t: f64,
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
    /// Height above the terrain under it (None off the terrain grid).
    pub agl: Option<f64>,
    pub speed: Option<f64>,
    pub course: Option<f64>,
    /// Callsign (or UID): one drone per name.
    pub name: String,
}

/// One GPS source (an uploaded file): its points.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Source {
    pub source: String,
    pub points: Vec<Pt>,
}

/// All the GPS sources for a recording or event, each drawn on its own so
/// they can be compared. (Files saved before sources existed hold one
/// source's `source` and `points` at the top level; they load as one.)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Truth {
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing)]
    source: Option<String>,
    #[serde(default, skip_serializing)]
    points: Vec<Pt>,
}

impl Truth {
    fn migrate(mut self) -> Self {
        if !self.points.is_empty() {
            let source = self.source.take().unwrap_or_else(|| "GPS".into());
            self.sources.insert(0, Source { source, points: std::mem::take(&mut self.points) });
        }
        self
    }

    /// Add a source, replacing one with the same name (a re-upload).
    pub fn put(&mut self, src: Source) {
        self.sources.retain(|s| s.source != src.source);
        self.sources.push(src);
    }

    /// Every point, each named "<source>: <callsign>" so the map draws one
    /// drone per source and callsign.
    pub fn all_points(&self) -> Vec<Pt> {
        self.sources.iter().flat_map(|s| {
            let short = short_source(&s.source);
            s.points.iter().map(move |p| Pt { name: format!("{}: {}", short, p.name), ..p.clone() })
        }).collect()
    }
}

/// A source's display name: the file name without its extension.
pub fn short_source(s: &str) -> String {
    let base = s.rsplit(['/', '\\']).next().unwrap_or(s);
    base.rsplit_once('.').map(|(b, _)| b).unwrap_or(base).chars().take(40).collect()
}

/// Parse an uploaded GPS file: a GUTMA flight log (JSON, as senseFly
/// eMotion and other autopilots export) or a CSV.
pub fn parse_any(text: &str, ground: &Ground) -> Result<Vec<Pt>, String> {
    if text.trim_start().starts_with('{') { parse_gutma(text, ground) } else { parse_csv(text, ground) }
}

/// GUTMA flight log: `flight_logging_keys` names the columns of
/// `flight_logging_items`; `timestamp` is seconds from `logging_start_dtg`.
pub fn parse_gutma(text: &str, ground: &Ground) -> Result<Vec<Pt>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let msg = v.pointer("/exchange/message").ok_or("not a GUTMA flight log (no exchange.message)")?;
    let fl = msg.get("flight_logging").ok_or("no flight_logging")?;
    let keys: Vec<&str> = fl["flight_logging_keys"].as_array().ok_or("no flight_logging_keys")?.iter().filter_map(Value::as_str).collect();
    let col = |k: &str| keys.iter().position(|x| *x == k);
    let start = fl["logging_start_dtg"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).ok_or("no logging_start_dtg")?;
    let t0 = start.timestamp_millis() as f64 / 1000.0;
    let (it, ilo, ila, ial) = (col("timestamp").ok_or("no timestamp key")?, col("gps_lon").ok_or("no gps_lon key")?,
                               col("gps_lat").ok_or("no gps_lat key")?, col("gps_altitude").ok_or("no gps_altitude key")?);
    let (isp, ivx, ivy) = (col("speed_m/s"), col("speed_vx"), col("speed_vy"));
    let a = &msg["flight_data"]["aircraft"];
    let name = [a["model"].as_str(), a["serial_number"].as_str()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let name = if name.is_empty() { "aircraft".to_string() } else { name };
    let mut out = vec![];
    for row in fl["flight_logging_items"].as_array().ok_or("no flight_logging_items")? {
        let g = |i: usize| row.get(i).and_then(Value::as_f64);
        let (Some(t), Some(lon), Some(lat), Some(hae)) = (g(it), g(ilo), g(ila), g(ial)) else { continue };
        if lat == 0.0 && lon == 0.0 {
            continue;
        }
        // speed_m/s is ground speed; speed_vx / speed_vy are east / north.
        let (vx, vy) = (ivx.and_then(g), ivy.and_then(g));
        let speed = isp.and_then(g).or(match (vx, vy) {
            (Some(x), Some(y)) => Some(x.hypot(y)),
            _ => None,
        });
        let course = match (vx, vy) {
            (Some(x), Some(y)) if x.hypot(y) > 0.5 => Some(x.atan2(y).to_degrees().rem_euclid(360.0)),
            _ => None,
        };
        out.push(Pt { t: t0 + t, lat, lon, hae, agl: ground.terrain_at(lat, lon).map(|g| hae - g), speed, course, name: name.clone() });
    }
    if out.is_empty() {
        return Err("no positions in the flight log".into());
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(out)
}

/// CSV fields, honouring double quotes.
fn fields(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q) = (vec![], String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if q && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => q = !q,
            ',' if !q => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Epoch seconds from a number (seconds or milliseconds) or an ISO 8601 time.
fn time_of(s: &str) -> Option<f64> {
    if let Ok(v) = s.parse::<f64>() {
        return Some(if v > 1e11 { v / 1000.0 } else { v });
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(d.timestamp_millis() as f64 / 1000.0);
    }
    s.replace(' ', "T").parse::<chrono::NaiveDateTime>().ok().map(|n| n.and_utc().timestamp_millis() as f64 / 1000.0)
}

/// Parse a GPS CSV. Columns are found by header name: time/timestamp,
/// lat/latitude, lon/lng/longitude, hae/alt/altitude/height, and optionally
/// speed, bearing/course/heading, callsign/name/uid.
pub fn parse_csv(text: &str, ground: &Ground) -> Result<Vec<Pt>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<String> = fields(lines.next().ok_or("empty file")?.trim_start_matches('\u{feff}')).iter().map(|h| h.to_lowercase()).collect();
    let find = |keys: &[&str], not: &[&str]| head.iter().position(|h| keys.iter().any(|k| h.contains(k)) && !not.iter().any(|n| h.contains(n)));
    let it = find(&["timestamp", "time", "date"], &[]).ok_or("no time column (time / timestamp)")?;
    let ila = find(&["lat"], &[]).ok_or("no latitude column")?;
    let ilo = find(&["lon", "lng"], &[]).ok_or("no longitude column")?;
    let ial = find(&["hae", "alt", "height", "elev"], &["vertical"]).ok_or("no altitude column (HAE / altitude)")?;
    let isp = find(&["speed"], &["vertical"]);
    let ico = find(&["bearing", "course", "heading", "track"], &[]);
    let inm = find(&["callsign", "name"], &[]).or_else(|| find(&["uid"], &[]));
    let mut out = vec![];
    for l in lines {
        let f = fields(l);
        let g = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        let num = |i: Option<usize>| i.and_then(|i| g(i).parse::<f64>().ok());
        let (Some(t), Some(lat), Some(lon), Some(hae)) = (time_of(g(it)), num(Some(ila)), num(Some(ilo)), num(Some(ial))) else { continue };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat == 0.0 && lon == 0.0) {
            continue;
        }
        out.push(Pt {
            t,
            lat,
            lon,
            hae,
            agl: ground.terrain_at(lat, lon).map(|g| hae - g),
            speed: num(isp),
            course: num(ico),
            name: inm.map(|i| g(i).to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "GPS".into()),
        });
    }
    if out.is_empty() {
        return Err("no rows with time, latitude, longitude and altitude".into());
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(out)
}

/// The points between `start` and `end` (epoch s, with `pad` either side),
/// moved by `shift` seconds (a replayed flight runs later than it flew).
pub fn cut(points: &[Pt], start: f64, end: f64, pad: f64, shift: f64) -> Vec<Pt> {
    points.iter().filter(|p| p.t >= start - pad && p.t <= end + pad).map(|p| Pt { t: p.t + shift, ..p.clone() }).collect()
}

/// A flight recording or detection event a GPS file can be split onto: its
/// truth file and time window (epoch s, kept with `pad` either side).
pub struct Target {
    pub kind: &'static str,
    pub id: String,
    pub label: String,
    pub path: std::path::PathBuf,
    pub start: f64,
    pub end: f64,
    pub pad: f64,
}

/// Split one GPS file (say a whole day's track, covering several tests) onto
/// every target it covers: each gets the points in its own window, added as
/// `source` (replacing an earlier upload of the same file), just as if it
/// had been uploaded to each one. What went where.
pub fn split_onto(points: &[Pt], source: &str, targets: &[Target]) -> std::io::Result<Vec<Value>> {
    let mut out = vec![];
    for t in targets {
        let c = cut(points, t.start, t.end, t.pad, 0.0);
        if c.is_empty() {
            continue;
        }
        let n = c.len();
        let mut tr = load(&t.path).unwrap_or_default();
        tr.put(Source { source: source.to_string(), points: c });
        save(&t.path, &tr)?;
        out.push(json!({"kind": t.kind, "id": t.id, "label": t.label, "start": t.start, "points": n}));
    }
    Ok(out)
}

pub fn save(path: &Path, t: &Truth) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(t)?)?;
    std::fs::rename(tmp, path)
}

pub fn load(path: &Path) -> Option<Truth> {
    serde_json::from_slice::<Truth>(&std::fs::read(path).ok()?).ok().map(Truth::migrate)
}

/// Each drone's position at `t` (interpolated; none across a gap over 5 s),
/// as the map's truth objects.
pub fn at(points: &[Pt], t: f64) -> Vec<Value> {
    let mut names: Vec<&str> = points.iter().map(|p| p.name.as_str()).collect();
    names.sort();
    names.dedup();
    let mut out = vec![];
    for n in names {
        let ps: Vec<&Pt> = points.iter().filter(|p| p.name == n).collect();
        let i = ps.partition_point(|p| p.t <= t);
        if i == 0 || i == ps.len() {
            continue;
        }
        let (a, b) = (ps[i - 1], ps[i]);
        if b.t - a.t > 5.0 {
            continue;
        }
        let f = (t - a.t) / (b.t - a.t);
        let lerp = |x: f64, y: f64| x + f * (y - x);
        let agl = match (a.agl, b.agl) {
            (Some(x), Some(y)) => lerp(x, y),
            _ => lerp(a.hae, b.hae),
        };
        out.push(json!({"uid": format!("GPS {n}"), "name": format!("{n} (GPS truth)"), "lat": lerp(a.lat, b.lat), "lon": lerp(a.lon, b.lon),
                        "hae": lerp(a.hae, b.hae), "agl": agl, "speed_mps": b.speed.unwrap_or(0.0), "gps": true, "color": out.len()}));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tak_export_parses_and_cuts() {
        let csv = "UID,Callsign,TimeStamp (unix epoch),Latitude (dec deg),Longitude (dec deg),HAE Altitude (m),Circular Error (m),Linear Error (m),Bearing,Speed (m/s),Vertical Speed (m/s)\n\
                   u1,AFRC EB,1796152400000,25.49,-80.37,30.5,1.3,2.0,90.0,10.0,0.0\n\
                   u1,AFRC EB,1796152401000,25.4901,-80.37,31.5,1.3,2.0,90.0,10.0,0.5\n\
                   u1,AFRC EB,1796160000000,25.4901,-80.37,31.5,1.3,2.0,90.0,10.0,0.5\n";
        let p = parse_csv(csv, &Ground::new(None, 5.0)).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].t, p[0].hae, p[0].speed, p[0].course, p[0].name.as_str()), (1796152400.0, 30.5, Some(10.0), Some(90.0), "AFRC EB"));
        let mut tr: Truth = serde_json::from_str(r#"{"source":"old.csv","points":[]}"#).unwrap();
        tr.points = p.clone();
        let mut tr = tr.migrate();
        assert_eq!((tr.sources.len(), tr.sources[0].source.as_str()), (1, "old.csv"));
        tr.put(Source { source: "b.json".into(), points: p.clone() });
        tr.put(Source { source: "old.csv".into(), points: p[..1].to_vec() });
        assert_eq!(tr.sources.len(), 2);
        assert_eq!(tr.all_points().iter().filter(|x| x.name == "old: AFRC EB").count(), 1);
        let c = cut(&p, 1796152390.0, 1796152410.0, 0.0, 100.0);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].t, 1796152500.0);
        let now = at(&c, 1796152500.5);
        assert_eq!(now.len(), 1);
        assert!((now[0]["hae"].as_f64().unwrap() - 31.0).abs() < 1e-9);
        assert!(parse_csv("a,b\n1,2\n", &Ground::new(None, 5.0)).is_err());
        let g = r#"{"exchange":{"message":{"flight_data":{"aircraft":{"model":"eBee X","serial_number":"IX-1"}},
            "flight_logging":{"logging_start_dtg":"2026-12-01T19:00:30.400Z","flight_logging_keys":["timestamp","gps_lon","gps_lat","gps_altitude","speed_vx","speed_vy"],
            "flight_logging_items":[[0,-80.37,25.49,-25.4,3.0,4.0],[1,-80.3701,25.4901,-20.0,0,0]]}}}}"#;
        let q = parse_any(g, &Ground::new(None, 5.0)).unwrap();
        assert_eq!((q.len(), q[0].name.as_str(), q[0].speed), (2, "eBee X IX-1", Some(5.0)));
        assert!((q[0].course.unwrap() - 36.87).abs() < 0.01, "vx east 3, vy north 4: heading 37 deg");
        assert!((q[1].t - 1796151631.4).abs() < 1e-3);
    }

    /// Two tests flown, the GPS only after both: two CSVs (one with two
    /// callsigns) and the drone's own log, each one file for the whole day.
    /// Each recording gets its own part of every file, and all of them are
    /// drawn together, one object per source and callsign.
    #[test]
    fn whole_day_files_split_onto_each_test() {
        let g = Ground::new(None, 5.0);
        let dir = std::env::temp_dir().join(format!("s2m-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t0 = 1796152000.0;
        let head = "UID,Callsign,TimeStamp (unix epoch),Latitude (dec deg),Longitude (dec deg),HAE Altitude (m)\n";
        // A fix a second from t0 to t0 + 3600 (both tests and the gap between).
        let csv = |calls: &[&str], lat: f64| -> String {
            let mut s = head.to_string();
            for i in 0..3600 {
                for (k, c) in calls.iter().enumerate() {
                    s += &format!("u{k},{c},{},{},-80.37,{}\n", ((t0 + i as f64) * 1000.0) as i64, lat + k as f64 * 0.001, 30 + i % 50);
                }
            }
            s
        };
        let a = parse_any(&csv(&["AFRC EB", "PAX 14"], 25.49), &g).unwrap();
        let b = parse_any(&csv(&["RED 1"], 25.50), &g).unwrap();
        let items: Vec<String> = (0..3600).map(|i| format!("[{i},-80.37,25.51,-20.0,3.0,4.0]")).collect();
        let drone = format!(r#"{{"exchange":{{"message":{{"flight_data":{{"aircraft":{{"model":"eBee X","serial_number":"IX-1"}}}},
            "flight_logging":{{"logging_start_dtg":"2026-12-01T19:06:40Z","flight_logging_keys":["timestamp","gps_lon","gps_lat","gps_altitude","speed_vx","speed_vy"],
            "flight_logging_items":[{}]}}}}}}}}"#, items.join(","));
        let c = parse_any(&drone, &g).unwrap();
        assert_eq!((a.len(), b.len(), c.len(), c[0].t), (7200, 3600, 3600, t0));
        let target = |id: &str, kind, start: f64, end: f64, pad| Target { kind, id: id.into(), label: id.into(), path: dir.join(format!("{id}.truth.json")), start, end, pad };
        let ts = [
            target("test1", "recording", t0 + 600.0, t0 + 1200.0, 60.0),
            target("test2", "recording", t0 + 2400.0, t0 + 3000.0, 60.0),
            target("ev", "event", t0 + 700.0, t0 + 760.0, 30.0),
            target("later", "event", t0 + 9000.0, t0 + 9100.0, 30.0),
        ];
        for (src, pts) in [("AFRC day.csv", &a), ("RED tracker.csv", &b), ("drone.json", &c)] {
            let went = split_onto(pts, src, &ts).unwrap();
            assert_eq!(went.iter().map(|w| w["id"].as_str().unwrap()).collect::<Vec<_>>(), ["test1", "test2", "ev"], "{src}: not 'later'");
        }
        // Uploading a file again replaces it; the others stay.
        split_onto(&a, "AFRC day.csv", &ts).unwrap();
        assert!(!dir.join("later.truth.json").exists());
        for (id, start, end, pad) in [("test1", 600.0, 1200.0, 60.0), ("test2", 2400.0, 3000.0, 60.0), ("ev", 700.0, 760.0, 30.0)] {
            let tr = load(&dir.join(format!("{id}.truth.json"))).unwrap();
            assert_eq!(tr.sources.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["RED tracker.csv", "drone.json", "AFRC day.csv"]);
            let all = tr.all_points();
            assert!(all.iter().all(|p| p.t >= t0 + start - pad && p.t <= t0 + end + pad), "{id}: only its own window");
            let now = at(&all, t0 + start + 10.5);
            let mut names: Vec<&str> = now.iter().map(|o| o["name"].as_str().unwrap()).collect();
            names.sort();
            assert_eq!(names, ["AFRC day: AFRC EB (GPS truth)", "AFRC day: PAX 14 (GPS truth)", "RED tracker: RED 1 (GPS truth)", "drone: eBee X IX-1 (GPS truth)"]);
            assert!(now.iter().all(|o| o["gps"] == true && o["lat"].as_f64().unwrap() > 25.0));
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
