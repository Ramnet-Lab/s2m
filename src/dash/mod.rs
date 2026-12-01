//! The dashboard (port of dashboard/monitor.py), served by s2m itself.
//!
//! Device status (pings), radio power and array status (pollers), the map and
//! 3D pages, POI boxes, overlays, CoT ingest for the map, CoT outputs, camera
//! triage, the sim camera, lines of bearing for TAK and the detection event
//! recorder. Files live in `[dashboard] dir` (the old dashboard folder), so
//! pages, terrain, vendor libraries and the JSON stores are shared with the
//! Python dashboard while both exist.

pub mod cot_in;
pub mod devices;
pub mod geom;
pub mod http;
pub mod lobs;
pub mod outputs;
pub mod pollers;
pub mod recorder;
pub mod sim;
pub mod simcam;
pub mod store;
pub mod triage;

use crate::api::Cues;
use crate::config::DashCfg;
use crate::terrain::Ground;
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tracing::info;

/// Sea level here (geoid, about -26.7 m HAE): the ground where there is no terrain.
const NO_TERRAIN_HAE: f64 = -26.7;

/// Shared dashboard state.
pub struct Dash {
    pub cfg: DashCfg,
    pub dir: PathBuf,
    pub devices: Arc<devices::Devices>,
    pub pollers: Arc<pollers::Pollers>,
    pub cot: Arc<cot_in::CotIn>,
    pub outputs: Arc<outputs::Outputs>,
    pub cues: Cues,
    pub ground: Ground,
    pub sim: Arc<sim::SimState>,
    pub simcam: Arc<simcam::SimCam>,
    pub recorder: recorder::Recorder,
    pub triage_latest: Mutex<Value>,
    pub lobs: Mutex<lobs::LobSender>,
    /// Into s2m's ingest, for the simulator's SIM arrays.
    pub sim_tx: tokio::sync::mpsc::Sender<crate::ingest::Frame>,
    camera_cache: Mutex<(f64, Option<triage::Camera>)>,
}

impl Dash {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn settings(&self) -> Map<String, Value> {
        store::load(&self.path("settings.local.json"))
    }

    /// The camera from settings (cached 2 s; the sim camera asks 10 times a second).
    pub fn camera(&self) -> Option<triage::Camera> {
        let now = devices::now_s();
        let mut c = self.camera_cache.lock().expect("camera");
        if now - c.0 >= 2.0 {
            *c = (now, camera_from(&self.settings(), &self.ground));
        }
        c.1.clone()
    }

    /// The live cues as JSON, as the pages and recordings have them.
    pub fn cues_json(cues: &[crate::cue::Cue]) -> Vec<Value> {
        cues.iter().filter_map(|c| serde_json::to_value(c).ok()).collect()
    }
}

fn camera_from(s: &Map<String, Value>, ground: &Ground) -> Option<triage::Camera> {
    let c = s.get("camera")?.as_object()?;
    let num = |k: &str, d: f64| c.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(d);
    let (lat, lon) = (c.get("lat").and_then(Value::as_f64)?, c.get("lon").and_then(Value::as_f64)?);
    let mast = num("mast_m", 6.0);
    Some(triage::Camera {
        name: c.get("name").and_then(Value::as_str).unwrap_or("Camera").to_string(),
        lat,
        lon,
        mast_m: mast,
        hae: ground.terrain_at(lat, lon).unwrap_or(NO_TERRAIN_HAE) + mast,
        cot: c.get("cot").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
        sim: c.get("sim").and_then(Value::as_bool).unwrap_or(false),
        fov_h_deg: num("fov_h_deg", triage::FOV_H_DEG),
        aspect: num("aspect", triage::ASPECT),
        dwell_s: num("dwell_s", triage::DWELL_S),
    })
}

/// First run: outputs from the camera's old `cot` setting, plus the TAK SA multicast.
fn seed_outputs(dir: &std::path::Path) -> Vec<Value> {
    let s: Map<String, Value> = store::load(&dir.join("settings.local.json"));
    let mut seed = vec![];
    if let Some(cot) = s.get("camera").and_then(|c| c.get("cot")).and_then(|c| c.as_str())
        && let Some((scheme, rest)) = cot.split_once("://")
        && let Some((host, port)) = rest.trim_end_matches('/').rsplit_once(':')
    {
        let name = if host == "127.0.0.1" { "Sim camera" } else { "Camera" };
        let transport = if scheme == "tcp" { "tcp" } else { "udp" };
        seed.push(json!({"name": name, "content": "camera", "transport": transport, "mode": "unicast", "host": host, "port": port}));
    }
    seed.push(json!({"name": "TAK SA multicast", "content": "detections", "transport": "udp", "mode": "multicast", "host": "239.2.3.1", "port": 6969, "ttl": 1}));
    seed
}

/// Camera triage TRIAGE_HZ times a second: pick the camera's target and send
/// it (only it) to the "camera" outputs. Lines of bearing to the "lobs"
/// outputs once a second.
const TRIAGE_HZ: u32 = 4;

async fn triage_loop(d: Arc<Dash>) {
    let mut tri = triage::Triage::default();
    let mut had_target = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1) / TRIAGE_HZ);
    let mut n: u32 = 0;
    let mut sim_was_running = false;
    loop {
        tick.tick().await;
        n = n.wrapping_add(1);
        let cues = d.cues.live();
        // A sim run just ended: clean every line it drew off TAK.
        let sim_running = d.sim.run().running;
        if sim_was_running && !sim_running {
            let k = d.lobs.lock().expect("lobs").clear_sim();
            info!(lines = k, "sim ended: removing its lines of bearing from TAK");
        }
        sim_was_running = sim_running;
        if n % TRIAGE_HZ == 0 && d.outputs.has("lobs") {
            let msgs = d.lobs.lock().expect("lobs").messages(&cues);
            for m in msgs {
                d.outputs.send("lobs", m.as_bytes());
            }
        }
        let Some(cam) = d.camera() else {
            *d.triage_latest.lock().expect("triage") = json!({"target": null, "camera": null, "reason": "no camera configured"});
            continue;
        };
        let pois: Vec<Value> = store::load(&d.path("poi.json"));
        let mut res = tri.update(&cues, &pois, &cam, devices::now_s());
        let dests: Vec<String> = d.outputs.snapshot()["outputs"].as_array().into_iter().flatten()
            .filter(|o| o["content"] == "camera" && !o["status"].is_null()).filter_map(|o| o["dest"].as_str().map(str::to_string)).collect();
        res["cot_dest"] = if dests.is_empty() { Value::Null } else { json!(dests.join(", ")) };
        let has = !res["target"].is_null();
        if has || had_target {
            d.outputs.send("camera", triage::cot_spi(&res).as_bytes());
        }
        had_target = has;
        *d.triage_latest.lock().expect("triage") = res;
    }
}

/// Every recorder::PERIOD: a snapshot of what the map shows, for event replay.
async fn recorder_loop(d: Arc<Dash>) {
    let mut tick = tokio::time::interval(recorder::PERIOD);
    loop {
        tick.tick().await;
        let cues = Dash::cues_json(&d.cues.live());
        let mut extra = Map::new();
        let mut tri = d.triage_latest.lock().expect("triage").clone();
        if let Some(o) = tri.as_object_mut() {
            o.remove("candidates");
        }
        extra.insert("triage".into(), tri);
        extra.insert("simcam".into(), d.simcam.status());
        extra.insert("truth".into(), Value::Array(d.sim.truth_now()));
        d.recorder.step(devices::now_s(), Value::Array(d.cot.snapshot()), cues, extra);
    }
}

/// Start the dashboard. `s2m_api`: s2m's own API routes, served under
/// /api/s2m; `cues`: s2m's live cues; `ground`: s2m's terrain.
pub async fn spawn(cfg: DashCfg, dir: PathBuf, s2m_api: axum::Router, cues: Cues, ground: Ground, sim_tx: tokio::sync::mpsc::Sender<crate::ingest::Frame>) -> Result<Arc<Dash>> {
    let devices = devices::Devices::load(&dir.join("devices.json"))?;
    let pollers = pollers::Pollers::new(dir.join("sensor_gps.json"));
    let cot = cot_in::CotIn::new(cfg.cot_stale_s);
    let outputs = outputs::Outputs::load(dir.join("outputs.json"), seed_outputs(&dir));
    let recorder = recorder::Recorder::new(dir.join(&cfg.events_dir), cfg.event_pre_s, cfg.event_post_s, cfg.events_keep);
    let lobs = Mutex::new(lobs::LobSender::new(dir.join("lobs_sent.json")));
    let sim = sim::SimState::new();
    // The sim camera sees the simulated truth and takes drones down after a 2 s lock.
    let simcam = {
        let (cam_dir, cam_ground) = (dir.clone(), ground.clone());
        let cache: Arc<Mutex<(f64, Option<triage::Camera>)>> = Arc::new(Mutex::new((0.0, None)));
        let (s1, s2) = (sim.clone(), sim.clone());
        simcam::SimCam::new(
            ([127, 0, 0, 1], cfg.simcam_port).into(),
            Box::new(move || {
                let now = devices::now_s();
                let mut c = cache.lock().expect("camera");
                if now - c.0 >= 2.0 {
                    *c = (now, camera_from(&store::load(&cam_dir.join("settings.local.json")), &cam_ground));
                }
                c.1.clone()
            }),
            Box::new(move || s1.objects()),
            Some(sim::TAKEDOWN_S),
            Some(Box::new(move |o: &simcam::Obj| s2.take_down(o))),
        )
    };
    let dash = Arc::new(Dash {
        cfg, dir, devices, pollers, cot, outputs, cues, ground, sim, simcam, recorder, lobs, sim_tx,
        triage_latest: Mutex::new(json!({"target": null, "camera": null, "reason": "not started"})),
        camera_cache: Mutex::new((0.0, None)),
    });
    if dash.cfg.cot_listen {
        let iface = dash.cfg.cot_iface.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
        tokio::spawn(cot_in::listen(dash.cot.clone(), dash.cfg.cot_group, dash.cfg.cot_port, iface));
    }
    dash.devices.start_pinging().await;
    if dash.cfg.pollers {
        let c = &dash.cfg;
        tokio::spawn(pollers::power_loop(dash.pollers.clone(), dash.devices.clone(), c.power_gateways.clone(), c.radio_user.clone(), c.radio_password.clone()));
        tokio::spawn(pollers::sensor_loop(dash.pollers.clone(), dash.devices.clone(), c.sensor_api_port));
        if c.sample_gps_at_start {
            // One GPS sample at startup so the map isn't empty; after that only on Refresh.
            let d = dash.clone();
            tokio::spawn(async move {
                let r = pollers::refresh_sensor_gps(&d.pollers, &d.devices, d.cfg.sensor_api_port).await;
                info!(result = %r, "dashboard: sensor GPS sampled");
            });
        }
    }
    if dash.camera().is_some_and(|c| c.sim) {
        dash.simcam.start();
    }
    tokio::spawn(triage_loop(dash.clone()));
    tokio::spawn(recorder_loop(dash.clone()));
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
