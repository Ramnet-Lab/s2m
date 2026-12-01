//! Detection event recorder for the map page (port of dashboard/recorder.py).
//!
//! A snapshot of what the map shows (s2m's cues, the friendly CoT units, the
//! triage, the camera and simulated truth) every PERIOD, the last PRE_S kept
//! in a ring. When a detection appears an event starts with that ring as its
//! pre-roll, records while any detection is active and ends POST_S after the
//! last one (or after MAX_S). Finished events go to `dir` as gzipped JSON
//! (<id>.json.gz plus <id>.meta.json); the oldest beyond `keep` are pruned.

use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub const PERIOD: std::time::Duration = std::time::Duration::from_millis(500);
const MAX_S: f64 = 600.0;

struct Active {
    id: String,
    frames: Vec<Value>,
    first_cue: f64,
    last_cue: f64,
    tracks: BTreeSet<String>,
    nodes: BTreeSet<String>,
    kinds: BTreeSet<String>,
}

pub struct Recorder {
    dir: PathBuf,
    pre_s: f64,
    post_s: f64,
    keep: usize,
    ring: Mutex<VecDeque<Value>>,
    active: Mutex<Option<Active>>,
    index: Mutex<Vec<Value>>,
}

fn meta(ev: &Active, recording: bool) -> Value {
    let t = |f: Option<&Value>| f.and_then(|f| f.get("t")).cloned().unwrap_or(Value::Null);
    json!({"id": ev.id, "start": t(ev.frames.first()), "end": t(ev.frames.last()),
           "detect_start": ev.first_cue, "detect_end": ev.last_cue,
           "tracks": ev.tracks, "nodes": ev.nodes, "kinds": ev.kinds,
           "frames": ev.frames.len(), "recording": recording})
}

fn gz(v: &Value) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(v.to_string().as_bytes());
    e.finish().unwrap_or_default()
}

fn valid_id(id: &str) -> bool {
    // 20261201-093345 or 20261201-093345-2
    let b = id.as_bytes();
    b.len() >= 15 && b[..8].iter().all(u8::is_ascii_digit) && b[8] == b'-' && b[9..15].iter().all(u8::is_ascii_digit)
        && (b.len() == 15 || (b[15] == b'-' && b.len() > 16 && b[16..].iter().all(u8::is_ascii_digit)))
}

impl Recorder {
    pub fn new(dir: PathBuf, pre_s: f64, post_s: f64, keep: usize) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let mut metas: Vec<Value> = std::fs::read_dir(&dir).into_iter().flatten().flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".meta.json"))
            .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
            .collect();
        metas.sort_by(|a, b| b["start"].as_f64().unwrap_or(0.0).total_cmp(&a["start"].as_f64().unwrap_or(0.0)));
        Self { dir, pre_s, post_s, keep, ring: Mutex::new(VecDeque::new()), active: Mutex::new(None), index: Mutex::new(metas) }
    }

    fn path(&self, id: &str, ext: &str) -> PathBuf {
        self.dir.join(format!("{id}{ext}"))
    }

    fn new_id(&self, t: f64) -> String {
        let base = chrono::DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y%m%d-%H%M%S").to_string()).unwrap_or_default();
        let (mut id, mut n) = (base.clone(), 1);
        while self.path(&id, ".json.gz").exists() {
            n += 1;
            id = format!("{base}-{n}");
        }
        id
    }

    fn write(&self, ev: Active) {
        let m = meta(&ev, false);
        let body = gz(&json!({"meta": m, "frames": ev.frames}));
        for (ext, data) in [(".json.gz", body), (".meta.json", m.to_string().into_bytes())] {
            let tmp = self.path(&ev.id, &format!("{ext}.tmp"));
            if std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, self.path(&ev.id, ext))).is_err() {
                tracing::warn!("dashboard: recorder could not save {}", ev.id);
            }
        }
        let old: Vec<Value> = {
            let mut idx = self.index.lock().expect("index");
            idx.insert(0, m);
            if idx.len() > self.keep { idx.split_off(self.keep) } else { vec![] }
        };
        for m in old {
            if let Some(id) = m["id"].as_str() {
                let _ = std::fs::remove_file(self.path(id, ".json.gz"));
                let _ = std::fs::remove_file(self.path(id, ".meta.json"));
            }
        }
    }

    /// One snapshot: `tracks` and `cues` (JSON arrays) plus `extra` fields.
    pub fn step(&self, now: f64, tracks: Value, cues: Vec<Value>, extra: Map<String, Value>) {
        let mut frame = json!({"t": (now * 100.0).round() / 100.0, "tracks": tracks, "cues": cues});
        frame.as_object_mut().expect("object").extend(extra);
        {
            let mut ring = self.ring.lock().expect("ring");
            ring.push_back(frame.clone());
            while ring.front().and_then(|f| f["t"].as_f64()).is_some_and(|t| t < now - self.pre_s) {
                ring.pop_front();
            }
        }
        let mut done = None;
        {
            let mut act = self.active.lock().expect("active");
            let has_cues = !cues.is_empty();
            if act.is_none() && has_cues {
                *act = Some(Active { id: self.new_id(now), frames: self.ring.lock().expect("ring").iter().cloned().collect(),
                                     first_cue: now, last_cue: now, tracks: BTreeSet::new(), nodes: BTreeSet::new(), kinds: BTreeSet::new() });
            } else if let Some(ev) = act.as_mut() {
                ev.frames.push(frame);
            }
            if let Some(ev) = act.as_mut() {
                if has_cues {
                    ev.last_cue = now;
                    for c in &cues {
                        ev.tracks.insert(c.get("track").or_else(|| c.get("uid")).and_then(Value::as_str).unwrap_or("?").to_string());
                        ev.kinds.insert(c.get("kind").and_then(Value::as_str).unwrap_or("?").to_string());
                        for s in c.get("sources").and_then(Value::as_array).into_iter().flatten() {
                            ev.nodes.insert(s.get("node").and_then(Value::as_str).unwrap_or("?").to_string());
                        }
                    }
                }
                let start = ev.frames.first().and_then(|f| f["t"].as_f64()).unwrap_or(now);
                if now - ev.last_cue >= self.post_s || now - start >= MAX_S {
                    done = act.take();
                }
            }
        }
        if let Some(ev) = done {
            self.write(ev);
        }
    }

    pub fn list(&self) -> Value {
        let mut out = self.index.lock().expect("index").clone();
        if let Some(ev) = self.active.lock().expect("active").as_ref() {
            out.insert(0, meta(ev, true));
        }
        Value::Array(out)
    }

    /// Gzipped JSON of a finished event, or of the one recording now.
    pub fn get_gz(&self, id: &str) -> Option<Vec<u8>> {
        if !valid_id(id) {
            return None;
        }
        if let Some(ev) = self.active.lock().expect("active").as_ref().filter(|e| e.id == id) {
            return Some(gz(&json!({"meta": meta(ev, true), "frames": ev.frames})));
        }
        std::fs::read(self.path(id, ".json.gz")).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_with_pre_roll_and_post() {
        let dir = std::env::temp_dir().join(format!("s2m-rec-{}", std::process::id()));
        let r = Recorder::new(dir.clone(), 2.0, 1.0, 5);
        let cue = json!({"track": "s2m-A-sensor-1", "kind": "bearing", "sources": [{"node": "A-sensor"}]});
        for i in 0..6 {
            r.step(1000.0 + i as f64 * 0.5, json!([]), vec![], Map::new()); // quiet: pre-roll only
        }
        r.step(1003.0, json!([]), vec![cue.clone()], Map::new());
        assert_eq!(r.list()[0]["recording"], true);
        for i in 1..=3 {
            r.step(1003.0 + i as f64 * 0.5, json!([]), vec![], Map::new());
        }
        let l = r.list();
        assert_eq!((l[0]["recording"].as_bool(), l[0]["nodes"][0].as_str()), (Some(false), Some("A-sensor")));
        assert!(l[0]["start"].as_f64().unwrap() <= 1001.0, "pre-roll kept");
        assert!(r.get_gz(l[0]["id"].as_str().unwrap()).is_some() && r.get_gz("../etc").is_none());
        std::fs::remove_dir_all(dir).ok();
        assert!(valid_id("20261201-093345") && valid_id("20261201-093345-2") && !valid_id("2026-12-01"));
    }
}
