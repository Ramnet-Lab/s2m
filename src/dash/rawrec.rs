//! Record button: every frame from the real arrays (not SIM or REPLAY ones)
//! to `<replay_dir>/replay-<stamp>.jsonl`, the format `--replay` and the
//! dashboard's replay read, with `replay-<stamp>.meta.json` holding the name.
//! Written in s2m itself, so it survives nothing but s2m stopping.

use crate::ingest::Frame;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tracing::{info, warn};

#[derive(Default)]
struct Run {
    stamp: String,
    label: String,
    started: f64,
    /// The map event recorded alongside (recorder id).
    event: String,
    /// Operator marks: {"t", "kind", "note"}.
    marks: Vec<Value>,
}

#[derive(Default)]
pub struct RawRec {
    run: Mutex<Option<Run>>,
    stop: AtomicBool,
    frames: AtomicUsize,
    last: Mutex<String>,
}

fn now_s() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

/// A recording's name, cleaned for display and file metadata.
pub fn clean_label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string()
}

pub fn write_meta(dir: &std::path::Path, stamp: &str, meta: &Value) {
    let p = dir.join(format!("replay-{stamp}.meta.json"));
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, meta.to_string()).and_then(|_| std::fs::rename(&tmp, &p)).is_err() {
        warn!(stamp, "could not write recording metadata");
    }
}

pub fn read_meta(dir: &std::path::Path, stamp: &str) -> Value {
    std::fs::read_to_string(dir.join(format!("replay-{stamp}.meta.json"))).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

impl RawRec {
    pub fn status(&self) -> Value {
        let r = self.run.lock().expect("rawrec");
        match r.as_ref() {
            Some(r) => json!({"recording": true, "stamp": r.stamp, "label": r.label, "event": r.event,
                              "elapsed_s": now_s() - r.started, "frames": self.frames.load(Ordering::Relaxed), "marks": r.marks}),
            None => json!({"recording": false, "last": *self.last.lock().expect("last")}),
        }
    }

    pub fn running(&self) -> Option<(String, String)> {
        self.run.lock().expect("rawrec").as_ref().map(|r| (r.stamp.clone(), r.event.clone()))
    }

    /// Start recording to `dir`. None if one is running.
    pub fn start(self: &Arc<Self>, dir: PathBuf, label: &str, frames: broadcast::Receiver<Arc<Frame>>) -> Option<String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        {
            let mut r = self.run.lock().expect("rawrec");
            if r.is_some() {
                return None;
            }
            *r = Some(Run { stamp: stamp.clone(), label: label.to_string(), started: now_s(), event: String::new(), marks: vec![] });
        }
        self.stop.store(false, Ordering::SeqCst);
        self.frames.store(0, Ordering::SeqCst);
        let _ = std::fs::create_dir_all(&dir);
        write_meta(&dir, &stamp, &json!({"label": label, "start": now_s(), "recording": true}));
        let me = self.clone();
        let st = stamp.clone();
        tokio::spawn(async move {
            let res = me.write_loop(&dir, &st, frames).await;
            let (label, started, marks) = me.run.lock().expect("rawrec").as_ref().map(|r| (r.label.clone(), r.started, r.marks.clone())).unwrap_or_default();
            let n = me.frames.load(Ordering::SeqCst);
            write_meta(&dir, &st, &json!({"label": label, "start": started, "end": now_s(), "frames": n, "recording": false, "marks": marks}));
            *me.last.lock().expect("last") = match res {
                Ok(()) => format!("{label}: {n} frames, {:.0} s", now_s() - started),
                Err(e) => format!("{label}: stopped by an error: {e}"),
            };
            *me.run.lock().expect("rawrec") = None;
            info!(stamp = %st, frames = n, "raw recording ended");
        });
        Some(stamp)
    }

    /// Add an operator mark to the recording (saved in its meta straight away).
    /// The recording's stamp, if one is running.
    pub fn mark(&self, dir: &std::path::Path, m: Value) -> Option<String> {
        let mut r = self.run.lock().expect("rawrec");
        let r = r.as_mut()?;
        r.marks.push(m);
        write_meta(dir, &r.stamp, &json!({"label": r.label, "start": r.started, "recording": true, "marks": r.marks}));
        Some(r.stamp.clone())
    }

    pub fn set_event(&self, id: &str) {
        if let Some(r) = self.run.lock().expect("rawrec").as_mut() {
            r.event = id.to_string();
        }
    }

    pub fn stop(&self) -> bool {
        let on = self.run.lock().expect("rawrec").is_some();
        if on {
            self.stop.store(true, Ordering::SeqCst);
        }
        on
    }

    async fn write_loop(&self, dir: &std::path::Path, stamp: &str, mut rx: broadcast::Receiver<Arc<Frame>>) -> anyhow::Result<()> {
        let mut w = std::io::BufWriter::new(std::fs::File::create(dir.join(format!("replay-{stamp}.jsonl")))?);
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            tokio::select! {
                f = rx.recv() => match f {
                    Ok(f) => {
                        if f.node.starts_with("SIM-") || f.node.starts_with(super::replay::PREFIX) {
                            continue;
                        }
                        serde_json::to_writer(&mut w, &*f)?;
                        w.write_all(b"\n")?;
                        self.frames.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => warn!(missed = n, "raw recording fell behind"),
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = tick.tick() => {
                    w.flush()?;
                    if self.stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
            }
        }
        w.flush()?;
        Ok(())
    }
}
