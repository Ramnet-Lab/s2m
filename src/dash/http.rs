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
        .route("/testkit.js", get(testkit))
        .route("/sop", get(sop))
        .route("/sop.html", get(sop))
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
        .route("/api/events", get(events).delete(events_del_all))
        .route("/api/arm", get(arm_status).post(arm_set))
        .route("/api/storage", get(storage))
        .route("/api/events/{id}", get(event).delete(event_del))
        .route("/api/replay/{name}", axum::routing::delete(replay_del))
        .route("/api/mark", axum::routing::post(mark_add))
        .route("/api/lobs/clear", axum::routing::post(lobs_clear))
        .route("/api/sim", get(sim_status).post(sim_start))
        .route("/api/sim/stop", axum::routing::post(sim_stop))
        .route("/api/replay", get(replay_status).post(replay_start))
        .route("/api/replay/stop", axum::routing::post(replay_stop))
        .route("/api/replay/control", axum::routing::post(replay_control))
        .route("/api/replay/{name}/raw", get(replay_raw))
        .route("/api/replay/{name}/truth", axum::routing::post(replay_truth_up))
        .route("/api/truth", axum::routing::post(truth_all))
        .route("/api/events/{id}/truth", get(event_truth).post(event_truth_up))
        .route("/api/record", get(record_status).post(record_start))
        .route("/api/record/stop", axum::routing::post(record_stop))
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
        // GPS logs (flight-log JSON) run to tens of MB.
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024))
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

/// The test-capture instructions (SOP).
async fn sop(State(d): S) -> Response {
    file_page(&d, "sop.html")
}

async fn testkit(State(d): S) -> Response {
    match std::fs::read(d.path("testkit.js")) {
        Ok(b) => ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], b).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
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
        "camera": d.camera_status(),
        "sim": d.sim.status(),
        "replay": d.replay.status(),
        "record": d.rawrec.status(),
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
    json_resp(StatusCode::OK, d.camera_status())
}

fn events_dir(d: &Dash) -> std::path::PathBuf {
    d.dir.join(&d.cfg.events_dir)
}

fn valid_event_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() >= 15 && b.len() <= 24 && b.iter().all(|c| c.is_ascii_digit() || *c == b'-') && b[8] == b'-'
}

async fn events(State(d): S) -> Response {
    let mut list = d.recorder.list();
    let dir = events_dir(&d);
    for m in list.as_array_mut().into_iter().flatten() {
        let has = m["id"].as_str().is_some_and(|id| valid_event_id(id) && dir.join(format!("{id}.truth.json")).is_file());
        m["truth"] = json!(has);
    }
    json_resp(StatusCode::OK, list)
}

/// The uploaded file's name: its source name in the truth files.
fn source_name(file: Option<&String>) -> String {
    file.cloned().filter(|f| !f.is_empty()).unwrap_or_else(|| "upload".into())
}

/// Add one uploaded GPS source to a truth file (same file name: replaced).
fn put_truth(path: &std::path::Path, file: Option<&String>, points: Vec<super::truth::Pt>) -> Response {
    let source = source_name(file);
    let n = points.len();
    let mut t = super::truth::load(path).unwrap_or_default();
    t.put(super::truth::Source { source, points });
    let sources: Vec<Value> = t.sources.iter().map(|s| json!({"source": s.source, "points": s.points.len()})).collect();
    if let Err(e) = super::truth::save(path, &t) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("could not save: {e}"));
    }
    json_resp(StatusCode::OK, json!({"ok": true, "points": n, "sources": sources}))
}

/// An event's GPS truth points.
async fn event_truth(State(d): S, axum::extract::Path(id): axum::extract::Path<String>) -> Response {
    if !valid_event_id(&id) {
        return err(StatusCode::BAD_REQUEST, "bad id");
    }
    match super::truth::load(&events_dir(&d).join(format!("{id}.truth.json"))) {
        Some(t) => json_resp(StatusCode::OK, json!({"points": t.all_points(),
            "sources": t.sources.iter().map(|s| json!({"source": s.source, "points": s.points.len()})).collect::<Vec<_>>()})),
        None => err(StatusCode::NOT_FOUND, "no GPS truth for this event"),
    }
}

/// Upload a GPS CSV to an event: the points in its time window are kept
/// (moved to replay time for a re-tracked flight).
async fn event_truth_up(State(d): S, axum::extract::Path(id): axum::extract::Path<String>, Query(q): Query<HashMap<String, String>>, body: axum::body::Bytes) -> Response {
    if !valid_event_id(&id) {
        return err(StatusCode::BAD_REQUEST, "bad id");
    }
    let Some(m) = d.recorder.list().as_array().into_iter().flatten().find(|m| m["id"] == id.as_str()).cloned() else {
        return err(StatusCode::NOT_FOUND, "no such event");
    };
    let pts = match super::truth::parse_any(&String::from_utf8_lossy(&body), &d.ground) {
        Ok(p) => p,
        Err(e) => return err(StatusCode::BAD_REQUEST, &format!("GPS CSV: {e}")),
    };
    let dir = events_dir(&d);
    if dir.join(format!("{id}.replay.json")).is_file() {
        return err(StatusCode::BAD_REQUEST, "this is a re-tracked flight: upload GPS to its flight recording instead (re-track it again to see it)");
    }
    let (start, end) = (m["start"].as_f64().unwrap_or(0.0), m["end"].as_f64().unwrap_or(0.0));
    let cut = super::truth::cut(&pts, start, end, 30.0, 0.0);
    if cut.is_empty() {
        return err(StatusCode::BAD_REQUEST, "none of the GPS points fall in this event's time window");
    }
    put_truth(&dir.join(format!("{id}.truth.json")), q.get("file"), cut)
}

/// Upload a GPS CSV to a flight recording (kept for its time window; shown
/// on the map whenever it is re-tracked).
async fn replay_truth_up(State(d): S, axum::extract::Path(name): axum::extract::Path<String>, Query(q): Query<HashMap<String, String>>, body: axum::body::Bytes) -> Response {
    if !super::replay::valid_name(&name) {
        return err(StatusCode::BAD_REQUEST, "bad name");
    }
    let dir = replay_dir(&d);
    let path = dir.join(format!("replay-{name}.jsonl"));
    let meta = super::rawrec::read_meta(&dir, &name);
    let Some(start) = meta["start"].as_f64().or_else(|| super::replay::first_recv(&path)) else {
        return err(StatusCode::NOT_FOUND, "no such recording");
    };
    let end = meta["end"].as_f64().unwrap_or(start + 7200.0);
    let pts = match super::truth::parse_any(&String::from_utf8_lossy(&body), &d.ground) {
        Ok(p) => p,
        Err(e) => return err(StatusCode::BAD_REQUEST, &format!("GPS CSV: {e}")),
    };
    let cut = super::truth::cut(&pts, start, end, 60.0, 0.0);
    if cut.is_empty() {
        return err(StatusCode::BAD_REQUEST, "none of the GPS points fall in this recording's time window");
    }
    put_truth(&dir.join(format!("replay-{name}.truth.json")), q.get("file"), cut)
}

/// Every flight recording and detection event a GPS file can be split onto,
/// with the same windows as uploading to each one (recordings 60 s either
/// side, events 30 s). Not one still recording, nor a re-tracked flight's
/// event (its GPS comes from its recording when it is re-tracked).
fn truth_targets(d: &Dash) -> Vec<super::truth::Target> {
    let mut v = vec![];
    let rdir = replay_dir(d);
    for f in super::replay::list(&rdir) {
        let Some(name) = f["name"].as_str() else { continue };
        let Some(start) = f["start"].as_f64().or_else(|| super::replay::first_recv(&rdir.join(format!("replay-{name}.jsonl")))) else { continue };
        v.push(super::truth::Target { kind: "recording", id: name.into(), label: f["label"].as_str().unwrap_or(name).into(),
            path: rdir.join(format!("replay-{name}.truth.json")), start, end: f["end"].as_f64().unwrap_or(start + 7200.0), pad: 60.0 });
    }
    let edir = events_dir(d);
    for m in d.recorder.list().as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str().filter(|id| valid_event_id(id)) else { continue };
        if m["recording"] == true || edir.join(format!("{id}.replay.json")).is_file() {
            continue;
        }
        let (Some(start), Some(end)) = (m["start"].as_f64(), m["end"].as_f64()) else { continue };
        v.push(super::truth::Target { kind: "event", id: id.into(), label: m["label"].as_str().unwrap_or("").into(),
            path: edir.join(format!("{id}.truth.json")), start, end, pad: 30.0 });
    }
    v
}

/// Upload one GPS file to everything it covers: a whole day's CSV or flight
/// log is cut onto each flight recording and detection event in its time
/// span, as if uploaded to each one. For GPS that only arrives after all the
/// tests: one upload per file, whichever order.
async fn truth_all(State(d): S, Query(q): Query<HashMap<String, String>>, body: axum::body::Bytes) -> Response {
    let pts = match super::truth::parse_any(&String::from_utf8_lossy(&body), &d.ground) {
        Ok(p) => p,
        Err(e) => return err(StatusCode::BAD_REQUEST, &format!("GPS file: {e}")),
    };
    let utc = |t: f64| chrono::DateTime::from_timestamp_millis((t * 1000.0) as i64).map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string()).unwrap_or_default();
    let (first, last) = (pts[0].t, pts[pts.len() - 1].t);
    let went = match super::truth::split_onto(&pts, &source_name(q.get("file")), &truth_targets(&d)) {
        Ok(w) => w,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("could not save: {e}")),
    };
    if went.is_empty() {
        return err(StatusCode::BAD_REQUEST, &format!("none of its {} GPS points ({} to {}) fall in any flight recording or detection event", pts.len(), utc(first), utc(last)));
    }
    let of = |k: &str| went.iter().filter(|w| w["kind"] == k).cloned().collect::<Vec<_>>();
    json_resp(StatusCode::OK, json!({"ok": true, "file": source_name(q.get("file")), "points": pts.len(), "first": first, "last": last,
                                     "recordings": of("recording"), "events": of("event")}))
}

/// A file name from a label: letters, digits, dash and underscore only.
fn file_name(label: &str) -> String {
    let s: String = label.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    s.trim_matches('_').chars().take(60).collect()
}

/// An event's JSON; with ?download=1 as a .json.gz file to save.
async fn event(State(d): S, axum::extract::Path(id): axum::extract::Path<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(b) = d.recorder.get_gz(&id) else { return err(StatusCode::NOT_FOUND, "no such event") };
    if q.contains_key("download") {
        let label = d.recorder.list().as_array().into_iter().flatten().find(|m| m["id"] == id.as_str())
            .and_then(|m| m["label"].as_str().map(file_name)).filter(|l| !l.is_empty());
        let name = match label { Some(l) => format!("event-{id}-{l}.json.gz"), None => format!("event-{id}.json.gz") };
        let disp = format!("attachment; filename=\"{name}\"");
        return ([(header::CONTENT_TYPE, "application/gzip".to_string()), (header::CONTENT_DISPOSITION, disp)], b).into_response();
    }
    ([(header::CONTENT_TYPE, "application/json"), (header::CONTENT_ENCODING, "gzip")], b).into_response()
}

/// A recorded flight's raw array frames (replay-<name>.jsonl), to save.
/// Delete a finished event (its snapshots, GPS and metadata).
async fn event_del(State(d): S, axum::extract::Path(id): axum::extract::Path<String>) -> Response {
    match d.recorder.delete(&id) {
        Ok(()) => {
            tracing::info!(id, "event deleted");
            json_resp(StatusCode::OK, json!({"ok": true}))
        }
        Err(e) => err(if e.starts_with("no such") { StatusCode::NOT_FOUND } else { StatusCode::CONFLICT }, e),
    }
}

/// Delete all: every finished detection event (one still recording is
/// kept). Flight recordings are not touched.
async fn events_del_all(State(d): S) -> Response {
    let n = d.recorder.delete_all();
    tracing::info!(deleted = n, "all detection events deleted");
    json_resp(StatusCode::OK, json!({"ok": true, "deleted": n}))
}

/// Where flight recordings and detection events are kept: each folder, the
/// drive it is on and its free space (from df). A folder that is missing (the
/// drive not mounted) can't be written: nothing would be saved.
async fn storage(State(d): S) -> Response {
    let mut out = serde_json::Map::new();
    for (k, dir) in [("recordings", replay_dir(&d)), ("events", events_dir(&d))] {
        let df = tokio::process::Command::new("df").args(["-B1", "--output=source,size,avail,target"]).arg(&dir).output().await.ok()
            .filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).lines().nth(1).unwrap_or("").to_string()).unwrap_or_default();
        let f: Vec<&str> = df.split_whitespace().collect();
        let n = |i: usize| f.get(i).and_then(|x| x.parse::<u64>().ok());
        out.insert(k.into(), json!({"dir": dir, "ok": dir.is_dir(), "device": f.first(), "mount": (f.len() > 3).then(|| f[3..].join(" ")),
                                    "size": n(1), "free": n(2)}));
    }
    json_resp(StatusCode::OK, Value::Object(out))
}

async fn arm_status(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.arm.status())
}

/// {"armed": true} to ARM, {"armed": false} to DISARM (crate::arm).
async fn arm_set(State(d): S, body: axum::body::Bytes) -> Response {
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let Some(on) = v["armed"].as_bool() else {
        return err(StatusCode::BAD_REQUEST, "send {\"armed\": true} or {\"armed\": false}");
    };
    if let Err(e) = d.arm.set(on) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("could not save the arm state: {e}"));
    }
    json_resp(StatusCode::OK, d.arm.status())
}

/// Delete a flight recording (raw data, name, GPS). Not while it records or replays.
async fn replay_del(State(d): S, axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    if !super::replay::valid_name(&name) {
        return err(StatusCode::BAD_REQUEST, "bad name");
    }
    if d.rawrec.running().is_some_and(|(stamp, _)| stamp == name) {
        return err(StatusCode::CONFLICT, "that recording is still running: stop it first");
    }
    if d.replay.is_running(&name) {
        return err(StatusCode::CONFLICT, "that recording is being re-tracked: stop the re-track first");
    }
    let dir = replay_dir(&d);
    if !dir.join(format!("replay-{name}.jsonl")).is_file() {
        return err(StatusCode::NOT_FOUND, "no such recording");
    }
    for ext in ["jsonl", "meta.json", "truth.json"] {
        let _ = std::fs::remove_file(dir.join(format!("replay-{name}.{ext}")));
    }
    tracing::info!(name, "flight recording deleted");
    json_resp(StatusCode::OK, json!({"ok": true}))
}

/// An operator mark: {"kind": "takeoff"|"land"|"event", "note": "..."}. Goes
/// on the running recording and the event recording now, and always into
/// <replay_dir>/marks.jsonl. Played back as a note at its time.
async fn mark_add(State(d): S, body: axum::body::Bytes) -> Response {
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let kind = v["kind"].as_str().unwrap_or("event");
    if !["takeoff", "land", "event"].contains(&kind) {
        return err(StatusCode::BAD_REQUEST, "kind must be takeoff, land or event");
    }
    let note: String = v["note"].as_str().unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(500).collect();
    let t = super::devices::now_s();
    let m = json!({"t": (t * 1000.0).round() / 1000.0, "kind": kind, "note": note.trim()});
    let dir = replay_dir(&d);
    let recording = d.rawrec.mark(&dir, m.clone());
    let event = d.recorder.mark(m.clone());
    let mut log = m.clone();
    log["recording"] = json!(recording);
    log["event"] = json!(event);
    {
        use std::io::Write;
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("marks.jsonl")) {
            let _ = writeln!(f, "{log}");
        }
    }
    tracing::info!(kind, note = %note.trim(), "operator mark");
    json_resp(StatusCode::OK, log)
}

async fn replay_raw(State(d): S, axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    if !super::replay::valid_name(&name) {
        return err(StatusCode::BAD_REQUEST, "bad name");
    }
    let dir = replay_dir(&d);
    let Ok(b) = tokio::fs::read(dir.join(format!("replay-{name}.jsonl"))).await else { return err(StatusCode::NOT_FOUND, "no such recording") };
    let label = super::rawrec::read_meta(&dir, &name)["label"].as_str().map(file_name).filter(|l| !l.is_empty());
    let fname = match label { Some(l) => format!("recording-{name}-{l}.jsonl"), None => format!("recording-{name}.jsonl") };
    let disp = format!("attachment; filename=\"{fname}\"");
    ([(header::CONTENT_TYPE, "application/x-ndjson".to_string()), (header::CONTENT_DISPOSITION, disp)], b).into_response()
}

async fn record_status(State(d): S) -> Response {
    json_resp(StatusCode::OK, d.rawrec.status())
}

/// Record button: {"label": "..."} starts recording every real array's raw
/// data (for replay through the tracker) plus one named map event.
async fn record_start(State(d): S, body: axum::body::Bytes) -> Response {
    if !d.arm.armed() {
        return err(StatusCode::LOCKED, "s2m is disarmed: the arrays are not connected, so there is nothing to record. ARM first.");
    }
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let label = super::rawrec::clean_label(v["label"].as_str().unwrap_or(""));
    let label = if label.is_empty() { chrono::Local::now().format("Recording %Y-%m-%d %H:%M").to_string() } else { label };
    let Some(stamp) = d.rawrec.start(replay_dir(&d), &label, d.frames.subscribe()) else {
        return json_resp(StatusCode::CONFLICT, d.rawrec.status());
    };
    let id = d.recorder.begin(super::devices::now_s(), &label, Some(stamp));
    d.rawrec.set_event(&id);
    json_resp(StatusCode::OK, d.rawrec.status())
}

async fn record_stop(State(d): S) -> Response {
    let running = d.rawrec.running();
    let stopping = d.rawrec.stop();
    if let Some((_, event)) = running {
        d.recorder.end(&event);
    }
    json_resp(if stopping { StatusCode::OK } else { StatusCode::CONFLICT }, d.rawrec.status())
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

fn replay_dir(d: &Dash) -> std::path::PathBuf {
    let r = &d.cfg.replay_dir;
    if r.is_absolute() { r.clone() } else { std::env::current_dir().unwrap_or_default().join(r) }
}

/// The replay's state and the flights that can be replayed.
async fn replay_status(State(d): S) -> Response {
    let mut s = d.replay.status();
    s["flights"] = json!(super::replay::list(&replay_dir(&d)));
    json_resp(StatusCode::OK, s)
}

/// Replay {"name": "20261201-141248", "speed": 1} into s2m (map only).
async fn replay_start(State(d): S, body: axum::body::Bytes) -> Response {
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let name = v["name"].as_str().unwrap_or("").to_string();
    let speed = v["speed"].as_f64().unwrap_or(1.0);
    if !super::replay::valid_name(&name) {
        return err(StatusCode::BAD_REQUEST, "name must be a recording stamp like 20261201-141248");
    }
    if !(0.1..=20.0).contains(&speed) {
        return err(StatusCode::BAD_REQUEST, "speed must be 0.1 to 20");
    }
    let path = replay_dir(&d).join(format!("replay-{name}.jsonl"));
    if !path.is_file() {
        return err(StatusCode::NOT_FOUND, &format!("no recorded flight {name}"));
    }
    // GPS truth in its own times: the replay shows it where the recording is.
    let dir = replay_dir(&d);
    let truth: Vec<super::truth::Pt> = super::truth::load(&dir.join(format!("replay-{name}.truth.json"))).map(|t| t.all_points()).unwrap_or_default();
    let marks: Vec<Value> = super::rawrec::read_meta(&dir, &name)["marks"].as_array().cloned().unwrap_or_default();
    let started = d.replay.start(&name, path, speed, d.sim_tx.clone(), truth, marks);
    if started {
        // The replay is recorded as one named event of its own.
        let label = super::rawrec::read_meta(&replay_dir(&d), &name)["label"].as_str().map(str::to_string).unwrap_or(name.clone());
        let speed_note = if speed == 1.0 { String::new() } else { format!(", {speed}x") };
        let id = d.recorder.begin(super::devices::now_s(), &format!("{label} (re-tracked{speed_note})"), None);
        // Marks it re-tracked: its GPS truth is recorded in its frames (from the recording's).
        let _ = std::fs::write(events_dir(&d).join(format!("{id}.replay.json")), json!({"name": name}).to_string());
        let d2 = d.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                if d2.replay.status()["running"] != true {
                    // Let the last tracks time out into the event.
                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                    d2.recorder.end(&id);
                    break;
                }
            }
        });
    }
    json_resp(if started { StatusCode::OK } else { StatusCode::CONFLICT }, d.replay.status())
}

/// {"paused": bool, "speed": x, "seek_s": s}: any of them, for the running replay.
async fn replay_control(State(d): S, body: axum::body::Bytes) -> Response {
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let ok = d.replay.control(v["paused"].as_bool(), v["speed"].as_f64(), v["seek_s"].as_f64());
    json_resp(if ok { StatusCode::OK } else { StatusCode::CONFLICT }, d.replay.status())
}

async fn replay_stop(State(d): S) -> Response {
    let stopping = d.replay.stop();
    json_resp(if stopping { StatusCode::OK } else { StatusCode::CONFLICT }, d.replay.status())
}

async fn sim_stop(State(d): S) -> Response {
    let stopping = d.sim.stop();
    let mut s = d.sim.status();
    s["stopping"] = json!(stopping);
    json_resp(if stopping { StatusCode::OK } else { StatusCode::CONFLICT }, s)
}
