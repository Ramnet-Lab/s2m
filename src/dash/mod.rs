//! The dashboard (port of dashboard/monitor.py), served by s2m itself.
//!
//! Device status (pings), the map and 3D pages, POI boxes, overlays, local
//! settings; more parts arrive stage by stage (see the branch notes). Files
//! live in `[dashboard] dir` (the old dashboard folder), so pages, terrain,
//! vendor libraries and the JSON stores are shared with the Python dashboard
//! while both exist.

pub mod devices;
pub mod http;
pub mod store;

use crate::config::DashCfg;
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// Shared dashboard state.
pub struct Dash {
    pub cfg: DashCfg,
    pub dir: PathBuf,
    pub devices: Arc<devices::Devices>,
}

impl Dash {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// Start the dashboard: device pings and the web server.
pub async fn spawn(cfg: DashCfg, dir: PathBuf) -> Result<Arc<Dash>> {
    let devices = devices::Devices::load(&dir.join("devices.json"))?;
    let dash = Arc::new(Dash { cfg, dir, devices });
    dash.devices.start_pinging().await;
    let d = dash.clone();
    let bind = format!("{}:{}", dash.cfg.bind, dash.cfg.port);
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    info!(%bind, dir = %dash.dir.display(), "dashboard listening");
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, http::router(d)).await {
            tracing::error!("dashboard: {e:#}");
        }
    });
    Ok(dash)
}
