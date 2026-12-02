//! Sensor registry: which SquareHead nodes s2m pulls from. The list is the
//! dashboard's device list (`devices.json`, sensor group); `watch` re-reads it
//! when it changes and connects to or drops nodes to match. Each live node
//! runs its own task.

use crate::config::{NodeCfg, PositionCfg, SensorsCfg};
use crate::ingest::{self, Frame};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tracing::{info, warn};

#[derive(Debug, Clone, Default, Serialize)]
pub struct NodeStatus {
    pub connected: bool,
    pub connected_since: Option<DateTime<Utc>>,
    pub last_frame: Option<DateTime<Utc>>,
    pub frames: u64,
    pub detectors: Vec<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeView {
    #[serde(flatten)]
    pub cfg: NodeCfg,
    pub status: NodeStatus,
}

struct Entry {
    cfg: NodeCfg,
    status: NodeStatus,
    task: Option<AbortHandle>,
}

pub struct Registry {
    /// false in replay mode: nodes are listed but not connected.
    live: bool,
    /// false (disarmed): no node is connected (crate::arm).
    armed: AtomicBool,
    tx: mpsc::Sender<Frame>,
    nodes: Mutex<BTreeMap<String, Entry>>,
}

impl Registry {
    pub fn new(live: bool, tx: mpsc::Sender<Frame>) -> Arc<Self> {
        Arc::new(Self { live, armed: AtomicBool::new(true), tx, nodes: Mutex::new(BTreeMap::new()) })
    }

    /// A node's connection task, if nodes are connected (live and armed).
    fn connect(self: &Arc<Self>, cfg: &NodeCfg) -> Option<AbortHandle> {
        (self.live && self.armed.load(Ordering::SeqCst)).then(|| tokio::spawn(ingest::run_node(cfg.clone(), self.tx.clone(), self.clone())).abort_handle())
    }

    /// Armed: connect every node (and ones added later). Disarmed: close
    /// every node's websocket, and connect none until armed again.
    pub fn set_armed(self: &Arc<Self>, on: bool) {
        self.armed.store(on, Ordering::SeqCst);
        let mut nodes = self.nodes.lock().unwrap();
        for (name, e) in nodes.iter_mut() {
            if on {
                if e.task.is_none() {
                    e.task = self.connect(&e.cfg);
                }
                if e.status.last_error.as_deref() == Some("disarmed") {
                    e.status.last_error = None;
                }
            } else if let Some(t) = e.task.take() {
                t.abort();
                info!(node = %name, "disarmed: websocket closed");
                e.status.connected = false;
                e.status.connected_since = None;
                e.status.last_error = Some("disarmed".into());
            }
        }
    }

    /// Make the registered nodes match `want`: start new ones, stop ones that
    /// are gone, restart ones whose settings changed. Others are left running.
    pub fn sync(self: &Arc<Self>, want: Vec<NodeCfg>) {
        let mut nodes = self.nodes.lock().unwrap();
        let want: BTreeMap<String, NodeCfg> = want.into_iter().map(|c| (c.name.clone(), c)).collect();
        nodes.retain(|name, e| {
            let keep = want.get(name) == Some(&e.cfg);
            if !keep {
                if let Some(t) = e.task.take() {
                    t.abort();
                }
                info!(node = %name, "unregistered");
            }
            keep
        });
        for (name, cfg) in want {
            if nodes.contains_key(&name) {
                continue;
            }
            if let Err(e) = validate(&cfg) {
                warn!(node = %name, "skipping sensor: {e}");
                continue;
            }
            let task = self.connect(&cfg);
            info!(node = %cfg.name, url = %cfg.url, "registered");
            let status = NodeStatus { last_error: (self.live && task.is_none()).then(|| "disarmed".into()), ..Default::default() };
            nodes.insert(name, Entry { cfg, status, task });
        }
    }

    pub fn list(&self) -> Vec<NodeView> {
        let nodes = self.nodes.lock().unwrap();
        nodes.values().map(|e| NodeView { cfg: e.cfg.clone(), status: e.status.clone() }).collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.nodes.lock().unwrap().contains_key(name)
    }

    pub fn position(&self, name: &str) -> Option<PositionCfg> {
        self.nodes.lock().unwrap().get(name).and_then(|e| e.cfg.position)
    }

    /// From a node's connection task. Ignored once disarmed: a task being
    /// stopped can still report once before it ends.
    pub fn update_status(&self, name: &str, f: impl FnOnce(&mut NodeStatus)) {
        if !self.armed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(e) = self.nodes.lock().unwrap().get_mut(name) {
            f(&mut e.status);
        }
    }
}

fn validate(cfg: &NodeCfg) -> Result<(), String> {
    let name_ok = !cfg.name.is_empty()
        && cfg.name.len() <= 40
        && cfg.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !name_ok {
        return Err("name must be 1-40 characters: letters, digits, '-' or '_'".into());
    }
    if !(cfg.url.starts_with("ws://") || cfg.url.starts_with("wss://")) {
        return Err("url must start with ws:// or wss://".into());
    }
    if let Some(p) = cfg.position
        && (!(-90.0..=90.0).contains(&p.lat) || !(-180.0..=180.0).contains(&p.lon))
    {
        return Err("position lat/lon out of range".into());
    }
    Ok(())
}

/// One row of the dashboard's devices.json. Other fields are ignored.
#[derive(Deserialize)]
struct Device {
    name: String,
    ip: String,
    #[serde(default)]
    group: String,
}

/// Node name from a device name: "AS6 sensor" -> "AS6-sensor".
fn node_name(device: &str) -> String {
    let mut out = String::new();
    for c in device.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(40).collect()
}

/// The sensors listed in the dashboard's device file.
pub fn read_devices(path: &Path, cfg: &SensorsCfg) -> Result<Vec<NodeCfg>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let devices: Vec<Device> = serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    let group = cfg.group.to_ascii_lowercase();
    let mut out: Vec<NodeCfg> = Vec::new();
    for d in devices.into_iter().filter(|d| d.group.to_ascii_lowercase().starts_with(&group)) {
        let name = node_name(&d.name);
        if name.is_empty() || out.iter().any(|n| n.name == name) {
            warn!(device = %d.name, ip = %d.ip, "skipping sensor: empty or duplicate name");
            continue;
        }
        let host = if d.ip.contains(':') { format!("[{}]", d.ip) } else { d.ip };
        out.push(NodeCfg {
            name,
            url: format!("ws://{host}:{}{}", cfg.port, cfg.path),
            detectors: vec![],
            filtered: cfg.filtered,
            range_estimate: cfg.range_estimate,
            position: None,
        });
    }
    Ok(out)
}

/// Load the sensors once, then keep the registry in step with the file.
/// A file that fails to read or parse leaves the current nodes running.
pub async fn watch(reg: Arc<Registry>, path: PathBuf, cfg: SensorsCfg) {
    let mut seen: Option<SystemTime> = None;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs_f64(cfg.poll_s.max(1.0)));
    loop {
        tick.tick().await;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime.is_some() && mtime == seen {
            continue;
        }
        match read_devices(&path, &cfg) {
            Ok(nodes) => {
                if seen.is_none() {
                    info!(file = %path.display(), sensors = nodes.len(), "sensors from device list");
                }
                reg.sync(nodes);
                seen = mtime;
            }
            Err(e) => {
                if seen.is_some() || mtime.is_some() {
                    warn!("sensor list: {e:#}");
                }
                seen = mtime;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_device_names() {
        assert_eq!(node_name("AS6 sensor"), "AS6-sensor");
        assert_eq!(node_name("AS9 (crashgate 24)"), "AS9-crashgate-24");
        assert_eq!(node_name("  AS17 "), "AS17");
    }

    #[test]
    fn reads_only_the_sensor_group() {
        let dir = std::env::temp_dir().join(format!("s2m-devices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("devices.json");
        std::fs::write(
            &f,
            r#"[{"name":"AS6 sensor","ip":"10.2.60.226","group":"sensor"},
                {"name":"AS6 on bat","ip":"10.2.60.211","group":"Radios"},
                {"name":"AS17","ip":"10.2.60.237","group":"Sensors","lat":null,"lon":null},
                {"name":"AS17","ip":"10.2.60.240","group":"sensor"}]"#,
        )
        .unwrap();
        let n = read_devices(&f, &SensorsCfg::default()).unwrap();
        let got: Vec<(&str, &str)> = n.iter().map(|n| (n.name.as_str(), n.url.as_str())).collect();
        assert_eq!(got, [("AS6-sensor", "ws://10.2.60.226:8888/api/v2"), ("AS17", "ws://10.2.60.237:8888/api/v2")]);
        assert!(n.iter().all(|n| n.filtered));
        std::fs::remove_dir_all(&dir).ok();
    }
}
