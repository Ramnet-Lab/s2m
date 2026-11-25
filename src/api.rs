//! Local HTTP API used by the dashboard: sensor registration and a live
//! Server-Sent Events view of each node's raw WebSocket frames.

use crate::config::NodeCfg;
use crate::cue::Cue;
use crate::ingest::Frame;
use crate::registry::Registry;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde_json::json;
use std::convert::Infallible;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

/// Latest cue per uid, for the dashboard.
#[derive(Clone, Default)]
pub struct Cues(Arc<Mutex<BTreeMap<String, Cue>>>);

impl Cues {
    pub fn put(&self, c: &Cue) {
        let mut m = self.0.lock().unwrap();
        m.insert(c.uid.clone(), c.clone());
        let now = chrono::Utc::now();
        m.retain(|_, c| c.stale > now - chrono::Duration::seconds(60));
    }
}

#[derive(Clone)]
struct AppState {
    reg: Arc<Registry>,
    frames: broadcast::Sender<Arc<Frame>>,
    cues: Cues,
}

pub async fn serve(
    bind: String,
    reg: Arc<Registry>,
    frames: broadcast::Sender<Arc<Frame>>,
    cues: Cues,
) -> anyhow::Result<()> {
    let app = Router::new()
        .route("/api/cues", get(list_cues))
        .route("/api/nodes", get(list).post(add))
        .route("/api/nodes/{name}", delete(remove))
        .route("/api/nodes/{name}/stream", get(stream))
        .with_state(AppState { reg, frames, cues });
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("API listening on http://{bind}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

async fn list(State(s): State<AppState>) -> Response {
    Json(s.reg.list()).into_response()
}

/// Cues not yet stale; `?all=1` also returns ones that went stale in the last minute.
async fn list_cues(
    State(s): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let now = chrono::Utc::now();
    let all = q.contains_key("all");
    let m = s.cues.0.lock().unwrap();
    let v: Vec<&Cue> = m.values().filter(|c| all || c.stale > now).collect();
    Json(v).into_response()
}

async fn add(State(s): State<AppState>, Json(cfg): Json<NodeCfg>) -> Response {
    match s.reg.add(cfg, true) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn remove(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    match s.reg.remove(&name) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, format!("no node '{name}'")),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stream(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    if !s.reg.contains(&name) {
        return err(StatusCode::NOT_FOUND, format!("no node '{name}'"));
    }
    let frames = BroadcastStream::new(s.frames.subscribe()).filter_map(move |r| {
        let name = name.clone();
        async move { to_event(r, &name) }
    });
    Sse::new(frames).keep_alive(KeepAlive::default()).into_response()
}

fn to_event(r: Result<Arc<Frame>, BroadcastStreamRecvError>, name: &str) -> Option<Result<Event, Infallible>> {
    match r {
        Ok(f) if f.node == name => Some(Ok(Event::default()
            .json_data(json!({ "recv": f.recv, "msg": f.msg }))
            .unwrap_or_else(|_| Event::default().comment("encode error")))),
        Ok(_) => None,
        // Slow viewer fell behind; tell it rather than silently skipping.
        Err(BroadcastStreamRecvError::Lagged(n)) => Some(Ok(Event::default().event("lagged").data(n.to_string()))),
    }
}
