mod api;
mod arm;
mod config;
mod cot;
mod cue;
mod dash;
mod fuse;
mod geo;
mod ingest;
mod medusa;
mod output;
mod range;
mod registry;
mod squarehead;
mod terrain;
mod translate;

use anyhow::Result;
use clap::Parser;
use ingest::Frame;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};
use tracing::info;

/// SquareHead array server to MEDUSA C2 translator (MEDUSA REST, CoT, generic REST JSON).
#[derive(Parser)]
struct Args {
    /// TOML config file.
    #[arg(short, long, default_value = "s2m.toml")]
    config: PathBuf,
    /// Replay a recorded JSONL file instead of connecting to nodes.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// Replay speed multiplier (0 = as fast as possible).
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    /// Append every raw inbound frame to this JSONL file.
    #[arg(long)]
    record: Option<PathBuf>,
    /// Print each output event as JSON to stdout.
    #[arg(long)]
    print: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    let mut cfg = config::load(&args.config)?;
    // The range-model stream is heavy; only ask the arrays for it when used.
    cfg.sensors.range_estimate = cfg.range.use_estimate;

    let cot_fmt = cfg.cot.clone();
    let cot = match cfg.cot.take() {
        Some(c) => Some(output::CotOut::new(c).await?),
        None => None,
    };
    let rest = cfg.rest.take().map(output::RestOut::new);
    let medusa = match cfg.medusa.take() {
        Some(m) => Some(medusa::MedusaOut::new(m, cfg.cue.sigma_multiplier)?),
        None => None,
    };
    let mut record = match &args.record {
        Some(p) => Some(std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(p)?)),
        None => None,
    };

    // The dashboard's folder, and the ARM / DISARM switch kept there (no
    // dashboard: always armed).
    let dash_dir = match cfg.dashboard.dir.is_absolute() {
        true => cfg.dashboard.dir.clone(),
        false => args.config.parent().unwrap_or(std::path::Path::new(".")).join(&cfg.dashboard.dir),
    };
    let arm = arm::Arm::load(cfg.dashboard.enabled.then(|| dash_dir.join("arm.json")));

    let (tx, mut rx) = mpsc::channel::<Frame>(1024);
    // The dashboard's simulator feeds SIM arrays in here. Only taken with the
    // dashboard on: a replay ends when every sender is gone.
    let sim_tx = cfg.dashboard.enabled.then(|| tx.clone());
    let reg = match &args.replay {
        Some(path) => {
            // Replay: registry is listed but not connected, so give it its own
            // unused channel; the pipeline then ends when the replay ends.
            let (dummy_tx, _) = mpsc::channel(1);
            let reg = registry::Registry::new(false, dummy_tx);
            let path = path.clone();
            let speed = args.speed;
            tokio::spawn(async move {
                if let Err(e) = ingest::replay(&path, speed, tx).await {
                    tracing::error!("replay: {e:#}");
                }
            });
            reg
        }
        None => registry::Registry::new(true, tx),
    };
    // Disarmed: the arrays' websockets closed (set before the device list is read).
    {
        let (reg, mut rx) = (reg.clone(), arm.subscribe());
        reg.set_armed(*rx.borrow_and_update());
        tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                let on = *rx.borrow_and_update();
                reg.set_armed(on);
            }
        });
    }
    // Sensors come from the dashboard's device list, kept in step as it changes.
    {
        let path = match cfg.sensors.devices_file.is_absolute() {
            true => cfg.sensors.devices_file.clone(),
            false => args.config.parent().unwrap_or(std::path::Path::new(".")).join(&cfg.sensors.devices_file),
        };
        tokio::spawn(registry::watch(reg.clone(), path, cfg.sensors.clone()));
    }
    // Ground heights: each node's height above ground, and the altitude band.
    let terrain = {
        let path = match cfg.terrain.file.is_absolute() {
            true => cfg.terrain.file.clone(),
            false => args.config.parent().unwrap_or(std::path::Path::new(".")).join(&cfg.terrain.file),
        };
        match terrain::Terrain::load(&path) {
            Ok(t) => {
                info!(file = %path.display(), "terrain loaded: heights above ground from the grid");
                Some(Arc::new(t))
            }
            Err(e) => {
                tracing::warn!("no terrain ({e:#}); ground taken as [cue] floor_m below each sensor");
                None
            }
        }
    };
    let ground = terrain::Ground::new(terrain, cfg.cue.floor_m);
    let dash_ground = ground.clone();
    // Replayed flights (REPLAY- arrays) get a tracker of their own: they never
    // fuse with live detections.
    let mut replay_tr = translate::Translator::new(&cfg, reg.clone(), ground.clone());
    let mut translator = translate::Translator::new(&cfg, reg.clone(), ground);


    // Raw frames fan out to dashboard stream viewers.
    let (frames_tx, _) = broadcast::channel::<Arc<Frame>>(1024);
    let cues = api::Cues::default();
    // The dashboard (replacing dashboard/monitor.py), when enabled: it serves
    // s2m's API under /api/s2m, and s2m's track CoT goes straight to its
    // "All detections" outputs.
    let dashboard = match cfg.dashboard.enabled {
        true => Some(dash::spawn(cfg.dashboard.clone(), dash_dir.clone(), arm.clone(), api::routes(reg.clone(), frames_tx.clone(), cues.clone()), cues.clone(), dash_ground.clone(), sim_tx.clone().expect("taken when enabled"), frames_tx.clone()).await?),
        false => None,
    };
    let detections_fmt = detections_cot_cfg(cot_fmt);
    {
        let (bind, reg, frames_tx, cues) = (cfg.api.bind.clone(), reg.clone(), frames_tx.clone(), cues.clone());
        tokio::spawn(async move {
            if let Err(e) = api::serve(bind, reg, frames_tx, cues).await {
                tracing::error!("API: {e:#}");
            }
        });
    }

    // Live: time out tracks even when no frames arrive. Replay runs on the
    // recording's clock only.
    let live = args.replay.is_none();
    let mut out_pace = OutPace::new(cfg.fuse.output_interval_s);
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        let events = tokio::select! {
            f = rx.recv() => {
                let Some(frame) = f else { break };
                if let Some(w) = record.as_mut() {
                    serde_json::to_writer(&mut *w, &frame)?;
                    w.write_all(b"\n")?;
                    w.flush()?;
                }
                let events = if frame.node.starts_with(dash::replay::PREFIX) { replay_tr.handle(&frame) } else { translator.handle(&frame) };
                let _ = frames_tx.send(Arc::new(frame)); // Err only means no viewers
                events
            }
            _ = ticker.tick(), if live => {
                let now = chrono::Utc::now();
                let mut e = translator.tick(now);
                e.extend(replay_tr.tick(now));
                e
            }
            _ = tokio::signal::ctrl_c() => { info!("shutting down"); break }
        };
        for ev in events {
            if let translate::Event::Cue(c) = &ev {
                cues.put(c);
            }
            // Disarmed: the map only (a sim or re-track), nothing sent out.
            if !arm.armed() {
                continue;
            }
            // The dashboard has every update (via the cues); the outputs at
            // most one per track per output_interval_s.
            if !out_pace.pass(&ev) {
                continue;
            }
            // Replayed flights: map (cues) and event recorder only.
            let id = match &ev {
                translate::Event::Track(t) => t.uid.as_str(),
                translate::Event::Drop { uid } => uid.as_str(),
                translate::Event::Cue(c) => c.uid.as_str(),
            };
            if dash::replay::is_replay(id) {
                continue;
            }
            if args.print {
                println!("{}", output::rest_body(&ev));
            }
            if let Some(c) = &cot {
                c.send(&ev).await;
            }
            if let Some(d) = &dashboard {
                let now = chrono::Utc::now();
                let xml = match &ev {
                    translate::Event::Track(t) => Some(cot::track_event(t, &detections_fmt, now)),
                    translate::Event::Drop { uid } => Some(cot::delete_event(uid, now)),
                    translate::Event::Cue(_) => None,
                };
                if let Some(x) = xml {
                    d.outputs.send("detections", x.as_bytes());
                }
            }
            if let Some(r) = &rest {
                r.send(&ev);
            }
            if let Some(m) = &medusa {
                m.send(&ev);
            }
        }
    }
    Ok(())
}

/// How the dashboard's "All detections" CoT looks: [cot]'s type, how and stale
/// time if set, else the defaults.
fn detections_cot_cfg(c: Option<config::CotCfg>) -> config::CotCfg {
    c.unwrap_or_else(|| toml::from_str("addr = \"\"").expect("default [cot]"))
}

/// Paces track updates to the outputs: at most one per track per `every`
/// seconds (track drops always pass, and forget the track).
struct OutPace {
    every: std::time::Duration,
    last: std::collections::HashMap<String, std::time::Instant>,
}

impl OutPace {
    fn new(every_s: f64) -> Self {
        Self { every: std::time::Duration::from_secs_f64(every_s.max(0.0)), last: Default::default() }
    }

    fn pass(&mut self, ev: &translate::Event) -> bool {
        let key = match ev {
            translate::Event::Track(t) => t.uid.clone(),
            translate::Event::Cue(c) => c.uid.clone(), // s2m-cue-...: paced on its own
            translate::Event::Drop { uid } => {
                self.last.remove(uid);
                self.last.remove(&uid.replacen("s2m-", "s2m-cue-", 1));
                return true;
            }
        };
        let now = std::time::Instant::now();
        match self.last.get(&key) {
            Some(at) if now.duration_since(*at) < self.every => false,
            _ => {
                self.last.insert(key, now);
                true
            }
        }
    }
}
