//! Dashboard HTTP routes (the port of monitor.py's Handler).
//!
//! Our pages and data are sent no-store; vendor libraries (Cesium is ~20 MB)
//! and versioned terrain (?v=<build time>) may be cached for a day.

use super::{Dash, store};
use axum::Router;
use axum::body::Body;
use axum::extract::{Query, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;

type S = State<Arc<Dash>>;

pub fn router(dash: Arc<Dash>) -> Router {
    let vendor = tower_http::services::ServeDir::new(dash.path("vendor"));
    Router::new()
        .route("/", get(index))
        .route("/index.html", get(index))
        .route("/3d", get(page3d))
        .route("/3d.html", get(page3d))
        .route("/terrain/{name}", get(terrain))
        .route("/api/status", get(status))
        .route("/api/live", get(live))
        .route("/api/overlays", get(overlays))
        .route("/api/tracks", get(tracks))
        .route("/api/3d-config", get(view3d))
        .route("/api/poi", get(poi_list).post(poi_add).delete(poi_del))
        .route("/api/devices", axum::routing::post(device_upsert).delete(device_del))
        .route("/api/sample-gps", axum::routing::post(sample_gps))
        .route("/api/outputs", get(outputs_list).post(output_upsert).delete(output_del))
        .route("/api/triage", get(triage))
        .route("/api/camera", get(camera))
        .route("/api/events", get(events))
        .route("/api/events/{id}", get(event))
        .route("/api/lobs/clear", axum::routing::post(lobs_clear))
        .route("/api/sim", get(sim_status).post(sim_start))
        .route("/api/sim/stop", axum::routing::post(sim_stop))
        .nest_service(
            "/vendor",
            tower::ServiceBuilder::new()
                .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("max-age=86400"),
                ))
                .service(vendor),
        )
        .layer(tower_http::set_header::SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        // gzip for browsers that take it (JSON shrinks ~5-10x); responses
        // already gzipped (terrain grids, recordings) are left as they are.
        .layer(tower_http::compression::CompressionLayer::new())
        .with_state(dash)
}

fn json_resp(code: StatusCode, v: Value) -> Response {
    (code, [(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response()
}

fn err(code: StatusCode, msg: &str) -> Response {
    json_resp(code, json!({ "error": msg }))
}

fn file_page(dash: &Dash, name: &str) -> Response {
    match std::fs::read(dash.path(name)) {
        Ok(b) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], b).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn index(State(d): S) -> Response {
    file_page(&d, "index.html")
}

async fn page3d(State(d): S) -> Response {
    file_page(&d, "3d.html")
}

/// The 3D view's terrain (tools/build_terrain.py); grids sent gzipped as stored.
async fn terrain(State(d): S, axum::extract::Path(name): axum::extract::Path<String>, RawQuery(q): RawQuery) -> Response {
    if !matches!(name.as_str(), "site.json" | "site.bin.gz" | "surface.json" | "surface.bin.gz") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(body) = std::fs::read(d.path("terrain").join(&name)) else {
        return err(StatusCode::NOT_FOUND, "no terrain built");
    };
    let mut r = Response::new(Body::from(body));
    let h = r.headers_mut();
    if name.ends_with(".gz") {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        if q.is_some_and(|q| q.starts_with("v=")) {
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=86400"));
        }
    } else {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    }
    r
}

/// Everything the map shows that changes, in one request: devices, CoT
/// tracks, s2m's detections (cues), triage, the camera and the sim.
async fn live(State(d): S) -> Response {
    let cues = super::Dash::cues_json(&d.cues.live());
    let v = json!({
        "status": d.devices.snapshot(&d.pollers),
        "tracks": d.cot.snapshot(),
        "cues": cues,
        "triage": d.triage_latest.lock().expect("triage").clone(),
        "camera": d.simcam.status(),
        "sim": d.sim.status(),
    });
    json_resp(StatusCode::OK, v)
}

async fn status(State(d): S) -> Response {
    json_resp(StatusCode::OK, Value::Array(d.devices.snapshot(&d.pollers)))
}

/// Re-sample every array's GPS and lock it (the map's Refresh sensor GPS).
async fn sample_gps(State(d): S) -> Response {
    let r = super::pollers::refresh_sensor_gps(&d.pollers, &d.devices, d.cfg.sensor_api_port).await;
    json_resp(StatusCode::OK, r)
}

async fn tracks(State(d): S) -> Response {
    json_resp(StatusCode::OK, Value::Array(d.cot.snapshot()))
}

async fn overlays(State(d): S) -> Response {
    let v: Vec<Value> = store::load(&d.path("overlays.json"));
    json_resp(StatusCode::OK, Value::Array(v))
}

/// The Google key for photorealistic 3D tiles: env GOOGLE_MAPS_API_KEY, else settings.
async fn view3d(State(d): S) -> Response {
    let s: Map<String, Value> = store::load(&d.path("settings.local.json"));
    let key = std::env::var("GOOGLE_MAPS_API_KEY").ok().filter(|k| !k.is_empty()).map(Value::String)
        .or_else(|| s.get("google_maps_api_key").filter(|k| k.as_str().is_some_and(|k| !k.is_empty())).cloned())
        .unwrap_or(Value::Null);
    json_resp(StatusCode::OK, json!({ "google_maps_api_key": key }))
}

/// Optional latitude/longitude: blank -> None, out of range or not a number -> Err.
fn coord(v: Option<&Value>, lo: f64, hi: f64) -> Result<Option<f64>, ()> {
    let f = match v {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => return Ok(None),
        Some(Value::String(s)) => s.trim().parse::<f64>().map_err(|_| ())?,
        Some(Value::Number(n)) => n.as_f64().ok_or(())?,
        _ => return Err(()),
    };
    (lo..=hi).contains(&f).then_some(Some(f)).ok_or(())
}

static POI_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

async fn poi_list(State(d): S) -> Response {
    let _g = POI_LOCK.lock().expect("poi");
    json_resp(StatusCode::OK, Value::Array(store::load(&d.path("poi.json"))))
}

async fn poi_add(State(d): S, body: axum::body::Bytes) -> Response {
    let parsed = (|| {
        let v: Value = serde_json::from_slice(&body).map_err(|_| ())?;
        let b = v.get("bounds").and_then(Value::as_array).ok_or(())?;
        let pair = |i: usize| b.get(i).and_then(Value::as_array).filter(|a| a.len() == 2).ok_or(());
        let (sw, ne) = (pair(0)?, pair(1)?);
        let s = coord(sw.first(), -90.0, 90.0)?.ok_or(())?;
        let w = coord(sw.get(1), -180.0, 180.0)?.ok_or(())?;
        let n = coord(ne.first(), -90.0, 90.0)?.ok_or(())?;
        let e = coord(ne.get(1), -180.0, 180.0)?.ok_or(())?;
        if !(s < n && w < e) {
            return Err(());
        }
        let name: String = v.get("name").and_then(Value::as_str).unwrap_or("POI").trim().chars().take(40).collect();
        Ok((if name.is_empty() { "POI".to_string() } else { name }, [[s, w], [n, e]]))
    })();
    let Ok((name, bounds)) = parsed else {
        return err(StatusCode::BAD_REQUEST, "need name and bounds [[south, west], [north, east]]");
    };
    let _g = POI_LOCK.lock().expect("poi");
    let mut pois: Vec<Value> = store::load(&d.path("poi.json"));
    let poi = json!({ "id": format!("poi-{}", (super::devices::now_s() * 1000.0) as u64), "name": name, "bounds": bounds });
    pois.push(poi.clone());
    if let Err(e) = store::save(&d.path("poi.json"), &pois) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string());
    }
    json_resp(StatusCode::OK, poi)
}

#[derive(Deserialize)]
struct IdQ {
    #[serde(default)]
    id: String,
}

async fn poi_del(State(d): S, Query(q): Query<IdQ>) -> Response {
    let _g = POI_LOCK.lock().expect("poi");
    let pois: Vec<Value> = store::load(&d.path("poi.json"));
    let keep: Vec<Value> = pois.into_iter().filter(|p| p.get("id").and_then(Value::as_str) != Some(q.id.as_str())).collect();
    match store::save(&d.path("poi.json"), &keep) {
        Ok(()) => json_resp(StatusCode::OK, json!({ "ok": true })),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn device_upsert(State(d): S, body: axum::body::Bytes) -> Response {
    let Ok(v) = serde_json::from_slice::<Value>(&body) else { return err(StatusCode::BAD_REQUEST, "bad request") };
    let s = |k: &str| v.get(k).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| if x.is_null() { String::new() } else { x.to_string() })).unwrap_or_default();
    let name: String = s("name").trim().chars().take(60).collect();
    let ip = s("ip").trim().to_string();
    let group = { let g: String = s("group").trim().chars().take(40).collect(); if g.is_empty() { "Other".into() } else { g } };
    let orig_ip = Some(s("orig_ip").trim().to_string()).filter(|o| !o.is_empty());
    let (Ok(lat), Ok(lon)) = (coord(v.get("lat"), -90.0, 90.0), coord(v.get("lon"), -180.0, 180.0)) else {
        return err(StatusCode::BAD_REQUEST, "bad request");
    };
    if name.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Name is required");
    }
    if !super::devices::valid_address(&ip) {
        return err(StatusCode::BAD_REQUEST, "Not a valid IP address or hostname");
    }
    if lat.is_none() != lon.is_none() {
        return err(StatusCode::BAD_REQUEST, "Enter both latitude and longitude, or neither");
    }
    match d.devices.upsert(name, ip, group, orig_ip, lat, lon) {
        Ok(()) => json_resp(StatusCode::OK, json!({ "ok": true })),
        Err(e) => err(StatusCode::BAD_REQUEST, &e),
    }
}

async fn device_del(State(d): S, Query(q): Query<HashMap<String, String>>) -> Response {
    let ip = q.get("ip").cloned().unwrap_or_default();
    match d.devices.remove(&ip) {
        Ok(()) => json_resp(StatusCode::OK, json!({ "ok": true })),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn outputs_list(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.outputs.snapshot())
}

async fn output_upsert(State(d): S, body: axum::body::Bytes) -> Response {
    let Ok(v) = serde_json::from_slice::<Value>(&body) else { return err(StatusCode::BAD_REQUEST, "bad request") };
    if !v.is_object() {
        return err(StatusCode::BAD_REQUEST, "bad request");
    }
    match d.outputs.upsert(&v) {
        Ok(c) => json_resp(StatusCode::OK, serde_json::to_value(c).unwrap_or_default()),
        Err(e) => err(StatusCode::BAD_REQUEST, &e),
    }
}

async fn output_del(State(d): S, Query(q): Query<IdQ>) -> Response {
    match d.outputs.remove(&q.id) {
        Ok(()) => json_resp(StatusCode::OK, json!({ "ok": true })),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn triage(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.triage_latest.lock().expect("triage").clone())
}

async fn camera(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.simcam.status())
}

async fn events(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.recorder.list())
}

async fn event(State(d): S, axum::extract::Path(id): axum::extract::Path<String>) -> Response {
    match d.recorder.get_gz(&id) {
        Some(b) => ([(header::CONTENT_TYPE, "application/json"), (header::CONTENT_ENCODING, "gzip")], b).into_response(),
        None => err(StatusCode::NOT_FOUND, "no such event"),
    }
}

async fn lobs_clear(State(d): S) -> Response {
    let n = d.lobs.lock().expect("lobs").clear_all();
    json_resp(StatusCode::OK, json!({ "ok": true, "deleting": n }))
}

async fn sim_status(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.sim.status())
}

/// Start a swarm of {"drones": n} simulated drones.
async fn sim_start(State(d): S, body: axum::body::Bytes) -> Response {
    let v: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
    let n = match v.get("drones") {
        None => 10,
        Some(x) => x.as_u64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).map(|n| n as usize).unwrap_or(0),
    };
    if !(1..=super::sim::MAX_DRONES).contains(&n) {
        return err(StatusCode::BAD_REQUEST, &format!("drones must be 1 to {}", super::sim::MAX_DRONES));
    }
    let gps = d.pollers.sensor_gps.lock().expect("sensor gps").clone();
    let arrays = super::sim::base_arrays(&d.devices.list(), &gps, &d.ground);
    let started = super::sim::start(&d.sim, d.sim_tx.clone(), arrays, d.ground.clone(), n);
    let mut s = d.sim.status();
    s["started_now"] = json!(started);
    json_resp(if started { StatusCode::OK } else { StatusCode::CONFLICT }, s)
}

async fn sim_stop(State(d): S) -> Response {
    let stopping = d.sim.stop();
    let mut s = d.sim.status();
    s["stopping"] = json!(stopping);
    json_resp(if stopping { StatusCode::OK } else { StatusCode::CONFLICT }, s)
}
