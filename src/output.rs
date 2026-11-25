//! Output sinks: CoT over UDP (multicast or unicast) and REST JSON POST.

use crate::config::{CotCfg, RestCfg};
use crate::cot;
use crate::translate::Event;
use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::json;
use std::net::SocketAddr;
use tokio::net::UdpSocket;
use tracing::warn;

pub struct CotOut {
    cfg: CotCfg,
    sock: UdpSocket,
    dest: SocketAddr,
}

impl CotOut {
    pub async fn new(cfg: CotCfg) -> Result<Self> {
        let dest: SocketAddr = tokio::net::lookup_host(&cfg.addr)
            .await?
            .next()
            .with_context(|| format!("resolve {}", cfg.addr))?;
        let sock = UdpSocket::bind("0.0.0.0:0").await?;
        if dest.ip().is_multicast() {
            sock.set_multicast_ttl_v4(cfg.multicast_ttl)?;
        }
        Ok(Self { cfg, sock, dest })
    }

    pub async fn send(&self, ev: &Event) {
        let now = Utc::now();
        let xml = match ev {
            Event::Track(t) => cot::track_event(t, &self.cfg, now),
            Event::Drop { uid } => cot::delete_event(uid, now),
            // Cues go to REST and the API only, until MEDUSA's cue format is known.
            Event::Cue(_) => return,
        };
        if let Err(e) = self.sock.send_to(xml.as_bytes(), self.dest).await {
            warn!("CoT send to {}: {e}", self.dest);
        }
    }
}

pub struct RestOut {
    cfg: RestCfg,
    client: reqwest::Client,
}

impl RestOut {
    pub fn new(cfg: RestCfg) -> Self {
        Self { cfg, client: reqwest::Client::new() }
    }

    /// Fire-and-forget POST so a slow endpoint never stalls ingest.
    pub fn send(&self, ev: &Event) {
        let body = rest_body(ev);
        let mut req = self.client.post(&self.cfg.url).json(&body);
        if let Some(tok) = &self.cfg.bearer_token {
            req = req.bearer_auth(tok);
        }
        tokio::spawn(async move {
            match req.send().await {
                Ok(r) if !r.status().is_success() => warn!("REST POST status {}", r.status()),
                Ok(_) => {}
                Err(e) => warn!("REST POST: {e}"),
            }
        });
    }
}

/// Generic JSON shape until MEDUSA's schema is known.
pub fn rest_body(ev: &Event) -> serde_json::Value {
    match ev {
        Event::Track(t) => json!({ "type": "track", "track": t }),
        Event::Drop { uid } => json!({ "type": "drop", "uid": uid, "time": Utc::now() }),
        Event::Cue(c) => json!({ "type": "cue", "cue": c }),
    }
}
