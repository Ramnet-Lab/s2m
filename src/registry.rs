//! Sensor registry: which SquareHead nodes s2m pulls from. Persisted as JSON,
//! changed at runtime through the HTTP API. Each live node runs its own task.

use crate::config::{NodeCfg, PositionCfg};
use crate::ingest::{self, Frame};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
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
    path: PathBuf,
    /// false in replay mode: nodes are listed but not connected.
    live: bool,
    tx: mpsc::Sender<Frame>,
    nodes: Mutex<BTreeMap<String, Entry>>,
}

impl Registry {
    pub fn load(path: PathBuf, live: bool, tx: mpsc::Sender<Frame>) -> Result<Arc<Self>> {
        let cfgs: Vec<NodeCfg> = if path.exists() {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?
        } else {
            vec![]
        };
        let reg = Arc::new(Self { path, live, tx, nodes: Mutex::new(BTreeMap::new()) });
        for cfg in cfgs {
            if let Err(e) = reg.add(cfg, false) {
                warn!("skipping node from registry file: {e}");
            }
        }
        Ok(reg)
    }

    /// Register a node and start pulling from it. `persist` writes the file.
    pub fn add(self: &Arc<Self>, cfg: NodeCfg, persist: bool) -> Result<(), String> {
        validate(&cfg)?;
        let mut nodes = self.nodes.lock().unwrap();
        if nodes.contains_key(&cfg.name) {
            return Err(format!("node '{}' already registered", cfg.name));
        }
        let task = self.live.then(|| tokio::spawn(ingest::run_node(cfg.clone(), self.tx.clone(), self.clone())).abort_handle());
        info!(node = %cfg.name, url = %cfg.url, "registered");
        nodes.insert(cfg.name.clone(), Entry { cfg, status: NodeStatus::default(), task });
        if persist {
            self.save(&nodes).map_err(|e| format!("saving registry: {e:#}"))?;
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<bool, String> {
        let mut nodes = self.nodes.lock().unwrap();
        let Some(entry) = nodes.remove(name) else { return Ok(false) };
        if let Some(t) = entry.task {
            t.abort();
        }
        info!(node = %name, "unregistered");
        self.save(&nodes).map_err(|e| format!("saving registry: {e:#}"))?;
        Ok(true)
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

    pub fn update_status(&self, name: &str, f: impl FnOnce(&mut NodeStatus)) {
        if let Some(e) = self.nodes.lock().unwrap().get_mut(name) {
            f(&mut e.status);
        }
    }

    fn save(&self, nodes: &BTreeMap<String, Entry>) -> Result<()> {
        let cfgs: Vec<&NodeCfg> = nodes.values().map(|e| &e.cfg).collect();
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&cfgs)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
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
