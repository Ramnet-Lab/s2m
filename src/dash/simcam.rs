//! Simulated PTZ camera (port of dashboard/simcam.py), driven by CoT as a
//! real camera system would be: it listens on a UDP port for the camera cue
//! (b-m-p-s-p-i, uid s2m-camera-cue) and slews towards it at its pan/tilt
//! rates. A t-x-d-d delete, or no cue for STALE_S, releases it.
//!
//! Acquisition and lock (an assumed camera feature): it "sees" the objects
//! `objects` returns (in simulation, the truth drones). One that has been in
//! the field of view for ACQUIRE_S is identified and locked on: the camera
//! follows it and ignores cues. The lock drops when it leaves the view or is
//! no longer seen. With a takedown time, an object held that long is handed
//! to `on_takedown`, the lock released and the camera goes back to the cues.

use super::devices::now_s;
use super::geom::{M_PER_DEG, wrap180};
use super::triage::Camera;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PAN_RATE: f64 = 120.0;
const TILT_RATE: f64 = 60.0;
const ON_TARGET_DEG: f64 = 0.5;
const STALE_S: f64 = 6.0;
const ACQUIRE_S: f64 = 0.5;
const STEP: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
pub struct Obj {
    pub uid: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub hae: f64,
}

#[derive(Clone)]
struct CueIn {
    uid: String,
    lat: f64,
    lon: f64,
    hae: f64,
    ce: f64,
    track: Option<String>,
    callsign: String,
    rx: f64,
}

#[derive(Default)]
struct State {
    pan: f64,
    tilt: f64,
    cue: Option<CueIn>,
    cues_rx: u64,
    last_rx: Option<f64>,
    lock_on: Option<(String, String, f64)>, // uid, name, since
    in_view: HashMap<String, f64>,
    locks: u64,
    takedowns: u64,
}

type ObjFn = Box<dyn Fn() -> Vec<Obj> + Send + Sync>;
type CamFn = Box<dyn Fn() -> Option<Camera> + Send + Sync>;
type TakedownFn = Box<dyn Fn(&Obj) + Send + Sync>;

pub struct SimCam {
    listen: std::net::SocketAddr,
    camera: CamFn,
    objects: ObjFn,
    takedown_s: Option<f64>,
    on_takedown: Option<TakedownFn>,
    st: Mutex<State>,
}

fn wanted(cam: &Camera, lat: f64, lon: f64, hae: f64) -> (f64, f64, f64) {
    let x = (lon - cam.lon) * M_PER_DEG * cam.lat.to_radians().cos();
    let y = (lat - cam.lat) * M_PER_DEG;
    let (h, dz) = (x.hypot(y), hae - cam.hae);
    (x.atan2(y).to_degrees().rem_euclid(360.0), dz.atan2(h).to_degrees(), h.hypot(dz))
}

fn fov(cam: &Camera) -> (f64, f64) {
    let h = if cam.fov_h_deg > 0.0 { cam.fov_h_deg } else { 15.0 };
    (h, h / if cam.aspect > 0.0 { cam.aspect } else { 16.0 / 9.0 })
}

impl SimCam {
    pub fn new(listen: std::net::SocketAddr, camera: CamFn, objects: ObjFn, takedown_s: Option<f64>, on_takedown: Option<TakedownFn>) -> Arc<Self> {
        Arc::new(Self { listen, camera, objects, takedown_s, on_takedown, st: Mutex::new(State::default()) })
    }

    /// One CoT message, as if it arrived on the UDP port.
    pub fn handle(&self, data: &[u8]) {
        let text = String::from_utf8_lossy(data);
        let Ok(doc) = roxmltree::Document::parse(&text) else { return };
        let ev = doc.root_element();
        let (typ, uid) = (ev.attribute("type").unwrap_or(""), ev.attribute("uid").unwrap_or(""));
        let detail = ev.children().find(|n| n.has_tag_name("detail"));
        let mut st = self.st.lock().expect("simcam");
        st.last_rx = Some(now_s());
        if typ == "t-x-d-d" {
            let link = detail.and_then(|d| d.children().find(|n| n.has_tag_name("link"))).and_then(|l| l.attribute("uid"));
            if link.is_some() && st.cue.as_ref().map(|c| c.uid.as_str()) == link {
                st.cue = None;
            }
            return;
        }
        if !typ.starts_with("b-m-p-s-p-i") {
            return;
        }
        let Some(pt) = ev.children().find(|n| n.has_tag_name("point")) else { return };
        let f = |k: &str| pt.attribute(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(lat), Some(lon), Some(hae)) = (f("lat"), f("lon"), f("hae")) else { return };
        let tri = detail.and_then(|d| d.children().find(|n| n.has_tag_name("__s2m_triage")));
        let contact = detail.and_then(|d| d.children().find(|n| n.has_tag_name("contact")));
        st.cue = Some(CueIn {
            uid: uid.to_string(), lat, lon, hae, ce: f("ce").unwrap_or(0.0),
            track: tri.and_then(|t| t.attribute("track")).map(str::to_string),
            callsign: contact.and_then(|c| c.attribute("callsign")).unwrap_or(uid).to_string(),
            rx: now_s(),
        });
        st.cues_rx += 1;
    }

    /// Objects in the field of view where the camera points now.
    fn visible(&self, cam: &Camera, st: &State) -> Vec<(Obj, f64, f64, f64)> {
        let (fh, fv) = fov(cam);
        (self.objects)().into_iter().filter_map(|o| {
            let (p, t, r) = wanted(cam, o.lat, o.lon, o.hae);
            (wrap180(p - st.pan).abs() <= fh / 2.0 && (t - st.tilt).abs() <= fv / 2.0).then_some((o, p, t, r))
        }).collect()
    }

    fn acquire(&self, cam: &Camera, st: &mut State, now: f64) -> Option<(f64, f64)> {
        let seen: HashMap<String, (Obj, f64, f64, f64)> = self.visible(cam, st).into_iter().map(|v| (v.0.uid.clone(), v)).collect();
        if let Some((uid, _, since)) = st.lock_on.clone() {
            if let Some((o, p, t, _)) = seen.get(&uid) {
                if let (Some(td), Some(cb)) = (self.takedown_s, &self.on_takedown)
                    && now - since >= td
                {
                    cb(o); // held long enough: taken down
                    st.takedowns += 1;
                    st.lock_on = None;
                    st.in_view.clear();
                    return None;
                }
                return Some((*p, *t));
            }
            st.lock_on = None; // lost it: back to the cue
        }
        st.in_view = seen.keys().map(|u| (u.clone(), st.in_view.get(u).copied().unwrap_or(now))).collect();
        let ready = st.in_view.iter().filter(|(_, t0)| now - **t0 >= ACQUIRE_S).map(|(u, _)| u.clone())
            .min_by(|a, b| seen[a].3.total_cmp(&seen[b].3)); // nearest
        let u = ready?;
        let (o, p, t, _) = &seen[&u];
        st.lock_on = Some((u, o.name.clone(), now));
        st.locks += 1;
        st.in_view.clear();
        Some((*p, *t))
    }

    fn step(&self, dt: f64) {
        let Some(cam) = (self.camera)() else { return };
        let mut st = self.st.lock().expect("simcam");
        let now = now_s();
        let locked = self.acquire(&cam, &mut st, now);
        if st.cue.as_ref().is_some_and(|c| now - c.rx > STALE_S) {
            st.cue = None; // cue went stale: hold position
        }
        let (pw, tw) = match (locked, &st.cue) {
            (Some(pt), _) => pt,
            (None, Some(c)) => {
                let (p, t, _) = wanted(&cam, c.lat, c.lon, c.hae);
                (p, t)
            }
            _ => return,
        };
        let dp = wrap180(pw - st.pan);
        st.pan = (st.pan + dp.clamp(-PAN_RATE * dt, PAN_RATE * dt)).rem_euclid(360.0);
        st.tilt += (tw - st.tilt).clamp(-TILT_RATE * dt, TILT_RATE * dt);
    }

    /// Receive cues on the UDP port and slew every STEP.
    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                match tokio::net::UdpSocket::bind(me.listen).await {
                    Ok(sock) => {
                        tracing::info!(listen = %me.listen, "dashboard: sim camera listening for CoT");
                        let mut buf = vec![0u8; 65535];
                        while let Ok((n, _)) = sock.recv_from(&mut buf).await {
                            me.handle(&buf[..n]);
                        }
                    }
                    Err(e) => tracing::warn!("dashboard: sim camera on {}: {e}; retrying", me.listen),
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });
        let me = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(STEP);
            loop {
                tick.tick().await;
                me.step(STEP.as_secs_f64());
            }
        });
    }

    pub fn status(&self) -> Value {
        let cam = (self.camera)();
        let st = self.st.lock().expect("simcam");
        let now = now_s();
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let r1 = |x: f64| (x * 10.0).round() / 10.0;
        let mut out = json!({"camera": cam, "pan_deg": r2(st.pan), "tilt_deg": r2(st.tilt), "cues_received": st.cues_rx,
                             "last_cot_age_s": st.last_rx.map(|t| r1(now - t)), "listen": format!("udp://{}", self.listen),
                             "cue": null, "state": "idle"});
        let Some(cam) = cam else { return out };
        if let Some(c) = &st.cue {
            let (p, t, r) = wanted(&cam, c.lat, c.lon, c.hae);
            let err = wrap180(p - st.pan).hypot(t - st.tilt);
            out["cue"] = json!({"uid": c.uid, "lat": c.lat, "lon": c.lon, "hae": c.hae, "ce": c.ce, "track": c.track, "callsign": c.callsign,
                                "pan_deg": r2(p), "tilt_deg": r2(t), "range_m": r1(r), "age_s": r1(now - c.rx)});
            out["state"] = json!(if err <= ON_TARGET_DEG { "on target" } else { "slewing" });
            out["error_deg"] = json!(r2(err));
        }
        let (fh, fv) = fov(&cam);
        out["fov_h_deg"] = json!(fh);
        out["fov_v_deg"] = json!(r2(fv));
        out["locks"] = json!(st.locks);
        out["takedowns"] = json!(st.takedowns);
        out["takedown_s"] = json!(self.takedown_s);
        out["locked"] = Value::Null;
        if let Some((uid, name, since)) = &st.lock_on
            && let Some(o) = (self.objects)().into_iter().find(|o| &o.uid == uid)
        {
            let (p, t, r) = wanted(&cam, o.lat, o.lon, o.hae);
            let name = if o.name.is_empty() { name.clone() } else { o.name.clone() };
            out["locked"] = json!({"uid": o.uid, "name": name, "lat": o.lat, "lon": o.lon, "hae": o.hae,
                                   "pan_deg": r2(p), "tilt_deg": r2(t), "range_m": r1(r), "for_s": r1(now - since)});
            out["state"] = json!("locked");
        }
        let d = out["locked"].get("range_m").or_else(|| out["cue"].get("range_m")).and_then(Value::as_f64);
        if let Some(d) = d {
            out["footprint_m"] = json!([(2.0 * d * (fh / 2.0).to_radians().tan()).round(), (2.0 * d * (fv / 2.0).to_radians().tan()).round()]);
        }
        out
    }
}
