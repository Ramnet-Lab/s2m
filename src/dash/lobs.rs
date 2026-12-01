//! Lines of bearing for TAK (port of dashboard/lobs.py): one CoT drawing line
//! (u-d-f) per sensor per s2m track, from the array to s2m's position for the
//! drone: orange for a single-array bearing (to its plotted point), red from
//! each array behind a fix. Re-sent every update, good for STALE_S (long
//! enough for a TAK device whose clock is off by several seconds: lines that
//! arrive already stale are dropped); a
//! line whose track or array is gone is deleted (t-x-d-d), repeated for
//! DELETE_REPEATS updates in case a datagram is lost. The uids sent are kept
//! on disk, so lines left over from before a restart are deleted too.

use crate::cue::Cue;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

const STALE_S: i64 = 30;
const WEIGHT: u32 = 3;
const DELETE_REPEATS: u32 = 5;

/// TAK colour: ARGB as a signed 32-bit integer.
const fn argb(rgb: u32) -> i32 {
    (0xFF00_0000 | rgb) as i32
}
const BEARING: i32 = argb(0xf97316);
const FIX: i32 = argb(0xdc2626);

type Pt = (f64, f64, f64);

struct Line {
    sensor: Pt,
    end: Pt,
    colour: i32,
    callsign: String,
    remarks: String,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn ts(t: chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// The drone for a sim track (T3-1), else the end of the candidate id.
fn short(track: &str) -> String {
    let cand = track.split_once("-sensor-").map(|x| x.1).unwrap_or(track);
    if cand.starts_with("SIM-") {
        cand.splitn(3, '-').nth(2).unwrap_or(cand).to_string()
    } else {
        cand.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect()
    }
}

fn lines(cues: &[Cue]) -> BTreeMap<String, Line> {
    let mut out = BTreeMap::new();
    for c in cues {
        let name = c.track.replacen("s2m-", "", 1);
        let (end, colour, what) = match (c.kind, &c.fix, &c.ray) {
            ("fix", Some(f), _) => ((f.lat, f.lon, f.hae), FIX, format!("fix ±{:.0} m", f.err_m)),
            ("bearing", _, Some(r)) => ((r.aim.lat, r.aim.lon, r.aim.hae), BEARING, format!("bearing, range {} ({:.0} m)", r.range_source, r.aim.range_m)),
            _ => continue,
        };
        for s in &c.sources {
            out.insert(format!("s2m-lob-{name}-{}", s.node), Line {
                sensor: (s.sensor_lat, s.sensor_lon, s.sensor_hae),
                end,
                colour,
                callsign: format!("LOB {} to {}", s.node.replace("-sensor", ""), short(&c.track)), // plain ASCII for TAK
                remarks: format!("s2m line of bearing: {} to {} ({what}); az {:.1} el {:.1}", s.node, c.track, s.az_deg, s.el_deg),
            });
        }
    }
    out
}

fn cot_line(uid: &str, l: &Line) -> String {
    let now = chrono::Utc::now();
    let pt = |p: Pt| format!("{:.7},{:.7},{:.1}", p.0, p.1, p.2);
    format!(
        concat!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}" type="u-d-f" how="m-g" time="{now}" start="{now}" stale="{stale}">"#,
            r#"<point lat="{lat:.7}" lon="{lon:.7}" hae="{hae:.1}" ce="9999999" le="9999999"/>"#,
            r#"<detail><link point="{a}"/><link point="{b}"/><strokeColor value="{col}"/><strokeWeight value="{w}"/><labels_on value="false"/>"#,
            r#"<contact callsign="{cs}"/><remarks>{rem}</remarks></detail></event>"#),
        uid = esc(uid), now = ts(now), stale = ts(now + chrono::Duration::seconds(STALE_S)),
        lat = l.sensor.0, lon = l.sensor.1, hae = l.sensor.2, a = pt(l.sensor), b = pt(l.end), col = l.colour, w = WEIGHT,
        cs = esc(&l.callsign), rem = esc(&l.remarks),
    )
}

/// Ending a line, every way TAK might honour: an expired zero-length copy of
/// it (overwrites the line, already stale), then the delete in both common
/// forms. `start`: the line's start and colour, if known.
fn cot_delete(uid: &str, start: Option<(Pt, i32)>) -> Vec<String> {
    let now = chrono::Utc::now();
    let past = now - chrono::Duration::seconds(1);
    let (u, n, s) = (esc(uid), ts(now), ts(now + chrono::Duration::seconds(20)));
    let mut out = vec![];
    if let Some((p, col)) = start {
        let pt = format!("{:.7},{:.7},{:.1}", p.0, p.1, p.2);
        out.push(format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{u}" type="u-d-f" how="m-g" time="{t}" start="{t}" stale="{t}"><point lat="{:.7}" lon="{:.7}" hae="{:.1}" ce="9999999" le="9999999"/><detail><link point="{pt}"/><link point="{pt}"/><strokeColor value="{col}"/><strokeWeight value="1"/></detail></event>"#,
            p.0, p.1, p.2, t = ts(past)));
    }
    out.push(format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{u}-delete" type="t-x-d-d" how="h-g-i-g-o" time="{n}" start="{n}" stale="{s}"><point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{u}" relation="none" type="u-d-f"/><__forcedelete/></detail></event>"#));
    out.push(format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{u}" type="t-x-d-d" how="h-g-i-g-o" time="{n}" start="{n}" stale="{s}"><point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{u}" relation="none" type="none"/><__forcedelete/></detail></event>"#));
    out
}

pub struct LobSender {
    file: PathBuf,
    /// uid -> (start point, colour) of each line sent last update
    sent: BTreeMap<String, (Pt, i32)>,
    /// uid -> (deletes still to send, start point and colour if known)
    deleting: HashMap<String, (u32, Option<(Pt, i32)>)>,
    saved: Option<BTreeSet<String>>,
    /// Every line drawn for a SIM track since the last clean-up, for the full
    /// clean-up when a sim run ends.
    sim_seen: BTreeMap<String, (Pt, i32)>,
}

impl LobSender {
    /// Lines listed in `file` are left over from before: delete them.
    pub fn new(file: PathBuf) -> Self {
        let left: Vec<String> = super::store::load(&file);
        Self { file, sent: BTreeMap::new(), deleting: left.into_iter().map(|u| (u, (DELETE_REPEATS, None))).collect(), saved: None,
               sim_seen: BTreeMap::new() }
    }

    /// Delete every line sent (or still being deleted).
    pub fn clear_all(&mut self) -> usize {
        for (u, s) in std::mem::take(&mut self.sent) {
            self.deleting.insert(u, (DELETE_REPEATS, Some(s)));
        }
        for v in self.deleting.values_mut() {
            v.0 = DELETE_REPEATS;
        }
        self.deleting.len()
    }

    /// A sim run ended: remove every line drawn for its tracks, including ones
    /// already ended during the run (DELETE_REPEATS times again).
    pub fn clear_sim(&mut self) -> usize {
        let seen = std::mem::take(&mut self.sim_seen);
        for (u, s) in &seen {
            self.sent.remove(u);
            self.deleting.insert(u.clone(), (DELETE_REPEATS, Some(*s)));
        }
        seen.len()
    }

    /// This update's messages: the current lines, and deletes for gone ones.
    pub fn messages(&mut self, cues: &[Cue]) -> Vec<String> {
        let now = lines(cues);
        for (u, s) in self.sent.iter().filter(|(u, _)| !now.contains_key(*u)) {
            self.deleting.insert(u.clone(), (DELETE_REPEATS, Some(*s)));
        }
        for u in now.keys() {
            self.deleting.remove(u);
        }
        let mut msgs: Vec<String> = now.iter().map(|(u, l)| cot_line(u, l)).collect();
        self.deleting.retain(|u, (n, start)| {
            msgs.extend(cot_delete(u, *start));
            *n -= 1;
            *n > 0
        });
        let keep: BTreeSet<String> = now.keys().cloned().chain(self.deleting.keys().cloned()).collect();
        if self.saved.as_ref() != Some(&keep) && super::store::save(&self.file, &keep).is_ok() {
            self.saved = Some(keep);
        }
        self.sent = now.into_iter().map(|(u, l)| (u, (l.sensor, l.colour))).collect();
        for (u, s) in &self.sent {
            if u.contains("-SIM-") {
                self.sim_seen.insert(u.clone(), *s);
            }
        }
        msgs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_colours() {
        assert_eq!(short("s2m-SIM-AS15-sensor-SIM-AS15-T3-1"), "T3-1");
        assert_eq!(short("s2m-AS14-sensor-01M8QBRAEAWZE6AEJTGZA1MF3Z"), "A1MF3Z");
        assert_eq!((BEARING, FIX), (-429290, -2349530)); // same as lobs.py
    }

    #[test]
    fn sim_end_removes_every_sim_line() {
        use crate::cue::{Point, Ray, Source};
        let pt = Point { lat: 25.5, lon: -80.4, hae: 50.0, range_m: 300.0, half_width_m: 1.0, bottom_hae: 0.0, top_hae: 0.0 };
        let cue = |track: &str| Cue {
            uid: format!("cue-{track}"), track: track.into(), kind: "bearing", time: chrono::Utc::now(), stale: chrono::Utc::now(),
            sources: vec![Source { node: "SIM-AS1-sensor".into(), candidate: "c".into(), sensor_lat: 25.49, sensor_lon: -80.40, sensor_hae: 5.0,
                                   sensor_ground_hae: None, sensor_agl_m: None, az_deg: 10.0, el_deg: 5.0 }],
            ray: Some(Ray { az_sigma_deg: 2.0, el_sigma_deg: 3.0, sigma_multiplier: 2.0, limited_by: "max_range", range_source: "band",
                            start: pt, end: pt, aim: pt, aim_err_m: 1.0, aim_vert_err_m: 1.0, points: vec![pt, pt], band: None }),
            fix: None,
        };
        let f = std::env::temp_dir().join(format!("s2m-lobs-sim-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut l = LobSender::new(f.clone());
        l.messages(&[cue("s2m-SIM-AS1-sensor-SIM-AS1-T1-1"), cue("s2m-SIM-AS1-sensor-SIM-AS1-T2-1")]);
        for _ in 0..DELETE_REPEATS + 1 {
            l.messages(&[cue("s2m-SIM-AS1-sensor-SIM-AS1-T2-1")]); // T1's line ends and is fully deleted
        }
        assert_eq!(l.clear_sim(), 2, "both lines, including the one already ended");
        let m = l.messages(&[]);
        assert_eq!(m.iter().filter(|x| x.contains("t-x-d-d")).count(), 4, "both delete forms for both lines");
        std::fs::remove_file(f).ok();
    }

    #[test]
    fn deletes_repeat_and_survive_restart() {
        let f = std::env::temp_dir().join(format!("s2m-lobs-{}.json", std::process::id()));
        super::super::store::save(&f, &vec!["s2m-lob-old-AS1-sensor"]).unwrap();
        let mut l = LobSender::new(f.clone());
        // A line left over from before a restart: both delete forms, DELETE_REPEATS times.
        let dels: Vec<usize> = (0..DELETE_REPEATS + 1).map(|_| l.messages(&[]).len()).collect();
        assert_eq!(dels, vec![2, 2, 2, 2, 2, 0]);
        assert_eq!(super::super::store::load::<Vec<String>>(&f), Vec::<String>::new());
        std::fs::remove_file(f).ok();
    }
}
