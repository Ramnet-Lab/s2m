//! The dashboard (port of dashboard/monitor.py), served by s2m itself.
//!
//! Device status (pings), the map and 3D pages, POI boxes, overlays, local
//! settings; more parts arrive stage by stage (see the branch notes). Files
//! live in `[dashboard] dir` (the old dashboard folder), so pages, terrain,
//! vendor libraries and the JSON stores are shared with the Python dashboard
//! while both exist.

pub mod cot_in;
pub mod devices;
pub mod http;
pub mod outputs;
pub mod pollers;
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
    pub pollers: Arc<pollers::Pollers>,
    pub cot: Arc<cot_in::CotIn>,
    pub outputs: Arc<outputs::Outputs>,
}

impl Dash {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// First run: outputs from the camera's old `cot` setting, plus the TAK SA multicast.
fn seed_outputs(dir: &std::path::Path) -> Vec<serde_json::Value> {
    let s: serde_json::Map<String, serde_json::Value> = store::load(&dir.join("settings.local.json"));
    let mut seed = vec![];
    if let Some(cot) = s.get("camera").and_then(|c| c.get("cot")).and_then(|c| c.as_str())
        && let Some((scheme, rest)) = cot.split_once("://")
        && let Some((host, port)) = rest.trim_end_matches('/').rsplit_once(':')
    {
        let name = if host == "127.0.0.1" { "Sim camera" } else { "Camera" };
        let transport = if scheme == "tcp" { "tcp" } else { "udp" };
        seed.push(serde_json::json!({"name": name, "content": "camera", "transport": transport, "mode": "unicast", "host": host, "port": port}));
    }
    seed.push(serde_json::json!({"name": "TAK SA multicast", "content": "detections", "transport": "udp", "mode": "multicast",
                                 "host": "239.2.3.1", "port": 6969, "ttl": 1}));
    seed
}

/// Start the dashboard: device pings, pollers, CoT ingest, outputs and the
/// web server. `s2m_api`: s2m's own API routes, served under /api/s2m.
pub async fn spawn(cfg: DashCfg, dir: PathBuf, s2m_api: axum::Router) -> Result<Arc<Dash>> {
    let devices = devices::Devices::load(&dir.join("devices.json"))?;
    let pollers = pollers::Pollers::new(dir.join("sensor_gps.json"));
    let cot = cot_in::CotIn::new(cfg.cot_stale_s);
    let outputs = outputs::Outputs::load(dir.join("outputs.json"), seed_outputs(&dir));
    let dash = Arc::new(Dash { cfg, dir, devices, pollers, cot, outputs });
    if dash.cfg.cot_listen {
        let iface = dash.cfg.cot_iface.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
        tokio::spawn(cot_in::listen(dash.cot.clone(), dash.cfg.cot_group, dash.cfg.cot_port, iface));
    }
    dash.devices.start_pinging().await;
    if dash.cfg.pollers {
        let c = &dash.cfg;
        tokio::spawn(pollers::power_loop(dash.pollers.clone(), dash.devices.clone(), c.power_gateways.clone(), c.radio_user.clone(), c.radio_password.clone()));
        tokio::spawn(pollers::sensor_loop(dash.pollers.clone(), dash.devices.clone(), c.sensor_api_port));
        // One GPS sample at startup so the map isn't empty; after that only on Refresh.
        let d = dash.clone();
        if dash.cfg.sample_gps_at_start { tokio::spawn(async move {
            let r = pollers::refresh_sensor_gps(&d.pollers, &d.devices, d.cfg.sensor_api_port).await;
            info!(result = %r, "dashboard: sensor GPS sampled");
        }); }
    }
    let d = dash.clone();
    let bind = format!("{}:{}", dash.cfg.bind, dash.cfg.port);
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    info!(%bind, dir = %dash.dir.display(), "dashboard listening");
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, http::router(d).nest("/api/s2m", s2m_api)).await {
            tracing::error!("dashboard: {e:#}");
        }
    });
    Ok(dash)
}
