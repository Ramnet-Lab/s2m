//! Replay a recorded flight (raw array frames, logs/live/replay-*.jsonl) into
//! s2m as if it were happening now: a new detection event on the map, tracked
//! by the current logic. Array names get the REPLAY- prefix and times are
//! shifted to now. s2m tracks REPLAY arrays in a tracker of their own (they
//! never fuse with live detections) and keeps their tracks off TAK, FAAD, the
//! camera and the line-of-bearing outputs: map and event recorder only.

use crate::ingest::Frame;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tracing::{info, warn};

pub const PREFIX: &str = "REPLAY-";

/// A track, cue or array that came from a replay.
pub fn is_replay(id: &str) -> bool {
    id.contains(PREFIX)
}

#[derive(Default)]
struct Run {
    running: bool,
    name: String,
    speed: f64,
    frames: usize,
    span_s: f64,
    at_s: f64,
    last: String,
}

#[derive(Default)]
pub struct Replay {
    run: Mutex<Run>,
    stop: AtomicBool,
    /// The flight's GPS truth (its own times), for the map.
    truth: Mutex<Vec<super::truth::Pt>>,
    ctl: Mutex<Ctl>,
    /// The recording's first frame time (epoch s).
    t0: Mutex<f64>,
    /// The recording's operator marks (their own times), and how far the
    /// recorder has been told about them (seconds into the recording).
    marks: Mutex<Vec<Value>>,
    marks_seen: Mutex<f64>,
}

/// Flight names are the recording stamp, e.g. 20261201-141248.
pub fn valid_name(n: &str) -> bool {
    n.len() == 15 && n.chars().enumerate().all(|(i, c)| if i == 8 { c == '-' } else { c.is_ascii_digit() })
}

/// The recorded flights that can be replayed.
pub fn list(dir: &Path) -> Vec<Value> {
    let mut v: Vec<Value> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let f = e.file_name().into_string().ok()?;
            let name = f.strip_prefix("replay-")?.strip_suffix(".jsonl")?.to_string();
            let size = e.metadata().ok()?.len();
            let meta = super::rawrec::read_meta(dir, &name);
            let label = meta["label"].as_str().map(str::to_string).unwrap_or_else(|| name.clone());
            let truth = dir.join(format!("replay-{name}.truth.json")).is_file();
            (valid_name(&name) && size > 0 && meta["recording"] != true)
                .then(|| json!({"name": name, "label": label, "mb": (size as f64 / 1e6 * 100.0).round() / 100.0,
                                "start": meta["start"], "end": meta["end"], "truth": truth, "frames": meta["frames"],
                                "marks": meta.get("marks").cloned().unwrap_or(json!([]))}))
        })
        .collect();
    v.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    v
}

/// When the recording starts: the first frame's arrival time (epoch s).
pub fn first_recv(path: &Path) -> Option<f64> {
    use std::io::BufRead;
    let mut l = String::new();
    std::io::BufReader::new(std::fs::File::open(path).ok()?).read_line(&mut l).ok()?;
    let f: Frame = serde_json::from_str(&l).ok()?;
    Some(f.recv.timestamp_millis() as f64 / 1000.0)
}

/// Shift the node's own timestamp ("SqTimestamp:2026-...Z" or plain RFC 3339) by `off`.
fn shift_stamp(msg: &mut Value, off: Duration) {
    let Some(s) = msg.pointer_mut("/data/timeStamp") else { return };
    let Some(t) = s.as_str() else { return };
    let (pre, rest) = t.strip_prefix("SqTimestamp:").map(|r| ("SqTimestamp:", r)).unwrap_or(("", t));
    let parsed = DateTime::parse_from_rfc3339(rest).map(|d| d.with_timezone(&Utc)).or_else(|_| rest.parse::<chrono::NaiveDateTime>().map(|n| n.and_utc()));
    if let Ok(d) = parsed {
        *s = Value::String(format!("{pre}{}", (d + off).format("%Y-%m-%dT%H:%M:%S%.9fZ")));
    }
}

/// Live controls for a running replay.
#[derive(Default)]
struct Ctl {
    paused: bool,
    speed: f64,
    seek: Option<f64>,
}

impl Replay {
    /// Where the replay is in the recording, as GPS truth (original times).
    fn truth_at_pos(&self, r: &Run) -> Vec<Value> {
        if !r.running {
            return vec![];
        }
        super::truth::at(&self.truth.lock().expect("truth"), *self.t0.lock().expect("t0") + r.at_s)
    }

    /// The GPS truth drone(s) where the replay is now (for the map and recorder).
    pub fn truth_now(&self) -> Vec<Value> {
        let r = self.run.lock().expect("replay");
        self.truth_at_pos(&r)
    }

    pub fn status(&self) -> Value {
        let r = self.run.lock().expect("replay");
        let c = self.ctl.lock().expect("ctl");
        let t0 = *self.t0.lock().expect("t0");
        // Marks with their place in the recording (s), for the slider and notes.
        let marks: Vec<Value> = if r.running {
            self.marks.lock().expect("marks").iter().map(|m| {
                let mut m = m.clone();
                m["at_s"] = json!(m["t"].as_f64().unwrap_or(t0) - t0);
                m
            }).collect()
        } else {
            vec![]
        };
        json!({"running": r.running, "name": r.name, "speed": if r.running { c.speed } else { r.speed }, "paused": r.running && c.paused,
               "frames": r.frames, "span_s": r.span_s, "at_s": r.at_s, "last": r.last, "truth": self.truth_at_pos(&r), "marks": marks})
    }

    /// Marks the replay has just played past (since the last call), for the
    /// re-track's event. A jump forward skips the marks it passes.
    pub fn marks_due(&self) -> Vec<Value> {
        let r = self.run.lock().expect("replay");
        let mut seen = self.marks_seen.lock().expect("seen");
        if !r.running {
            return vec![];
        }
        let (from, to) = (*seen, r.at_s);
        *seen = to;
        if to < from || to - from > 5.0 {
            return vec![];
        }
        let t0 = *self.t0.lock().expect("t0");
        self.marks.lock().expect("marks").iter()
            .filter(|m| m["t"].as_f64().is_some_and(|t| t - t0 > from && t - t0 <= to))
            .cloned()
            .collect()
    }

    pub fn stop(&self) -> bool {
        let running = self.run.lock().expect("replay").running;
        if running {
            self.stop.store(true, Ordering::SeqCst);
        }
        running
    }

    /// Pause or resume, change speed, or jump to `seek_s` into the recording.
    pub fn control(&self, paused: Option<bool>, speed: Option<f64>, seek_s: Option<f64>) -> bool {
        if !self.run.lock().expect("replay").running {
            return false;
        }
        let mut c = self.ctl.lock().expect("ctl");
        if let Some(p) = paused {
            c.paused = p;
        }
        if let Some(sp) = speed.filter(|s| (0.1..=20.0).contains(s)) {
            c.speed = sp;
        }
        if let Some(s) = seek_s {
            c.seek = Some(s.max(0.0));
        }
        true
    }

    /// Start replaying `path` at `speed` (1 = real time). `truth`: the
    /// flight's GPS points (their own times). False if one is running.
    pub fn start(self: &Arc<Self>, name: &str, path: PathBuf, speed: f64, tx: mpsc::Sender<Frame>, truth: Vec<super::truth::Pt>, marks: Vec<Value>) -> bool {
        {
            let mut r = self.run.lock().expect("replay");
            if r.running {
                return false;
            }
            *r = Run { running: true, name: name.to_string(), speed, last: r.last.clone(), ..Run::default() };
        }
        self.stop.store(false, Ordering::SeqCst);
        *self.ctl.lock().expect("ctl") = Ctl { paused: false, speed, seek: None };
        *self.truth.lock().expect("truth") = truth;
        *self.marks.lock().expect("marks") = marks;
        *self.marks_seen.lock().expect("seen") = 0.0;
        // Known before the feed starts, so the first status places the marks right.
        *self.t0.lock().expect("t0") = first_recv(&path).unwrap_or(0.0);
        let me = self.clone();
        let name = name.to_string();
        tokio::spawn(async move {
            let result = me.feed(&path, tx).await;
            let mut r = me.run.lock().expect("replay");
            r.running = false;
            r.last = match result {
                Ok(true) => format!("{name}: stopped at {:.0} s", r.at_s),
                Ok(false) => format!("{name}: finished ({:.0} s)", r.at_s),
                Err(e) => {
                    warn!("replay {name}: {e:#}");
                    format!("{name}: failed: {e}")
                }
            };
            info!(last = %r.last, "replay ended");
        });
        true
    }

    /// Feed the frames on a virtual clock (`pos`, seconds into the recording)
    /// that runs at the chosen speed, stops while paused and jumps on seek.
    /// Each frame goes in stamped now, so the tracker sees time run forward
    /// whatever the clock does; tracks left behind by a jump time out.
    /// Ok(true) if stopped early.
    /// True if `name` is the replay running now.
    pub fn is_running(&self, name: &str) -> bool {
        let r = self.run.lock().expect("replay");
        r.running && r.name == name
    }

    async fn feed(&self, path: &Path, tx: mpsc::Sender<Frame>) -> anyhow::Result<bool> {
        #[derive(serde::Deserialize)]
        struct Recv {
            recv: DateTime<Utc>,
        }
        let text = tokio::fs::read_to_string(path).await?;
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let times: Vec<DateTime<Utc>> = lines.iter().map(|l| serde_json::from_str::<Recv>(l).map(|r| r.recv)).collect::<Result<_, _>>()?;
        let Some(&t0) = times.first() else { return Ok(false) };
        let at: Vec<f64> = times.iter().map(|t| (*t - t0).num_milliseconds() as f64 / 1000.0).collect();
        let span = *at.last().unwrap_or(&0.0);
        *self.t0.lock().expect("t0") = t0.timestamp_millis() as f64 / 1000.0;
        self.run.lock().expect("replay").span_s = span;
        let (mut pos, mut idx, mut n) = (0.0f64, 0usize, 0usize);
        let mut last = tokio::time::Instant::now();
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(20));
        loop {
            tick.tick().await;
            if self.stop.load(Ordering::SeqCst) {
                return Ok(true);
            }
            let now_i = tokio::time::Instant::now();
            let dt = (now_i - last).as_secs_f64();
            last = now_i;
            let (paused, speed, seek) = {
                let mut c = self.ctl.lock().expect("ctl");
                (c.paused, c.speed, c.seek.take())
            };
            if let Some(s) = seek {
                pos = s.min(span);
                idx = at.partition_point(|a| *a < pos);
            }
            if !paused {
                pos += dt * speed;
            }
            while idx < lines.len() && at[idx] <= pos {
                if let Ok(mut f) = serde_json::from_str::<Frame>(lines[idx]) {
                    let stamped = Utc::now() + Duration::milliseconds(((at[idx] - pos) * 1000.0) as i64);
                    let off = stamped - f.recv;
                    f.node = format!("{PREFIX}{}", f.node);
                    f.recv = stamped;
                    shift_stamp(&mut f.msg, off);
                    if tx.send(f).await.is_err() {
                        anyhow::bail!("s2m is not taking frames");
                    }
                    n += 1;
                }
                idx += 1;
            }
            {
                let mut r = self.run.lock().expect("replay");
                r.frames = n;
                r.at_s = pos.min(span);
            }
            if idx >= lines.len() && !paused {
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_stamps() {
        assert!(valid_name("20261201-141248"));
        assert!(!valid_name("../../etc/passwd"));
        assert!(!valid_name("20261201_141248"));
        let mut m = json!({"data": {"timeStamp": "SqTimestamp:2026-12-01T19:13:52.439521973Z"}});
        shift_stamp(&mut m, Duration::seconds(3600));
        assert_eq!(m["data"]["timeStamp"], "SqTimestamp:2026-12-01T20:13:52.439521973Z");
        assert!(is_replay("s2m-cue-REPLAY-AS2-sensor-01ABC"));
        assert!(!is_replay("s2m-AS2-sensor-01ABC"));
    }
}
