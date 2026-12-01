//! Frame sources: live WebSocket per node, or replay of a recorded JSONL file.

use crate::config::NodeCfg;
use crate::registry::Registry;
use crate::squarehead::{self, Inbound};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{info, warn};

/// One raw inbound message, tagged with node and arrival time. This is also
/// the JSONL record format.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub node: String,
    pub recv: DateTime<Utc>,
    pub msg: Value,
}

/// Run one node forever, reconnecting on failure.
pub async fn run_node(node: NodeCfg, tx: mpsc::Sender<Frame>, reg: Arc<Registry>) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let result = session(&node, &tx, &reg).await;
        let error = match result {
            Ok(()) => {
                warn!(node = %node.name, "connection closed");
                backoff = Duration::from_secs(1);
                "connection closed".to_string()
            }
            Err(e) => {
                warn!(node = %node.name, "connection error: {e:#}");
                format!("{e:#}")
            }
        };
        reg.update_status(&node.name, |s| {
            s.connected = false;
            s.connected_since = None;
            s.last_error = Some(error);
        });
        if tx.is_closed() {
            return;
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

async fn session(node: &NodeCfg, tx: &mpsc::Sender<Frame>, reg: &Registry) -> Result<()> {
    let (ws, _) = connect_async(node.url.as_str()).await.with_context(|| format!("connect {}", node.url))?;
    info!(node = %node.name, url = %node.url, "connected");
    reg.update_status(&node.name, |s| {
        s.connected = true;
        s.connected_since = Some(Utc::now());
        s.detectors.clear();
    });
    let (mut sink, mut stream) = ws.split();

    let mut id = 0u64;
    let mut next_id = || {
        id += 1;
        id
    };
    sink.send(Message::Text(squarehead::list_detectors(next_id()).to_string().into())).await?;

    let mut subscribed = HashSet::new();
    while let Some(msg) = stream.next().await {
        let text = match msg? {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        let v: Value = match serde_json::from_str(text.as_str()) {
            Ok(v) => v,
            Err(e) => {
                warn!(node = %node.name, "non-JSON frame: {e}");
                continue;
            }
        };

        let new_detectors = match squarehead::parse(&v) {
            Inbound::DetectorList(ds) => ds,
            Inbound::DetectorAdded(d) => vec![d],
            Inbound::Error { what, error } => {
                warn!(node = %node.name, %what, %error, "server error");
                vec![]
            }
            _ => vec![],
        };
        for d in new_detectors {
            let wanted = node.detectors.is_empty() || node.detectors.contains(&d);
            if wanted && subscribed.insert(d.clone()) {
                info!(node = %node.name, detector = %d, "subscribing");
                reg.update_status(&node.name, |s| s.detectors.push(d.clone()));
                for cmd in squarehead::detector_subscriptions(&d, node.filtered, node.range_estimate, &mut next_id) {
                    sink.send(Message::Text(cmd.to_string().into())).await?;
                }
            }
        }

        let frame = Frame { node: node.name.clone(), recv: Utc::now(), msg: v };
        reg.update_status(&node.name, |s| {
            s.frames += 1;
            s.last_frame = Some(frame.recv);
        });
        if tx.send(frame).await.is_err() {
            return Ok(());
        }
    }
    Ok(())
}

/// Replay a JSONL recording, preserving original inter-frame timing scaled by
/// `speed` (0 = as fast as possible).
pub async fn replay(path: &Path, speed: f64, tx: mpsc::Sender<Frame>) -> Result<()> {
    let file = tokio::fs::File::open(path).await.with_context(|| format!("open {}", path.display()))?;
    let mut lines = BufReader::new(file).lines();
    let mut prev: Option<DateTime<Utc>> = None;
    let mut n = 0usize;
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let frame: Frame = serde_json::from_str(&line).with_context(|| format!("line {}", n + 1))?;
        if let (Some(p), true) = (prev, speed > 0.0) {
            let gap = (frame.recv - p).to_std().unwrap_or_default();
            tokio::time::sleep(gap.div_f64(speed)).await;
        }
        prev = Some(frame.recv);
        n += 1;
        if tx.send(frame).await.is_err() {
            break;
        }
    }
    info!(frames = n, "replay finished");
    Ok(())
}
