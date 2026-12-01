//! Simulated drones' truth (where they really are) and the ones the camera
//! has taken down. Never CoT: the maps draw the truth, and the sim camera
//! sees it to acquire, lock and take drones down.

use super::devices::now_s;
use super::simcam::Obj;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// A drone the camera holds this long is taken down.
pub const TAKEDOWN_S: f64 = 2.0;
/// Truth older than this is not shown (the simulator has stopped).
const FRESH_S: f64 = 2.0;

#[derive(Default)]
pub struct SimState {
    /// (when, [{uid, name, lat, lon, hae, agl, speed_mps, pattern}])
    truth: Mutex<(f64, Vec<Value>)>,
    /// This run: [{uid, name, lat, lon, hae, t}]
    kills: Mutex<Vec<Value>>,
}

impl SimState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn set_truth(&self, drones: Vec<Value>) {
        *self.truth.lock().expect("truth") = (now_s(), drones);
    }

    pub fn clear(&self) {
        *self.truth.lock().expect("truth") = (0.0, vec![]);
        self.kills.lock().expect("kills").clear();
    }

    pub fn is_down(&self, uid: &str) -> bool {
        self.kills.lock().expect("kills").iter().any(|k| k["uid"] == uid)
    }

    pub fn kills(&self) -> Vec<Value> {
        self.kills.lock().expect("kills").clone()
    }

    /// Live drones not taken down.
    pub fn truth_now(&self) -> Vec<Value> {
        let t = self.truth.lock().expect("truth");
        if now_s() - t.0 > FRESH_S {
            return vec![];
        }
        let kills = self.kills.lock().expect("kills");
        t.1.iter().filter(|d| !kills.iter().any(|k| k["uid"] == d["uid"])).cloned().collect()
    }

    /// What the sim camera can see.
    pub fn objects(&self) -> Vec<Obj> {
        self.truth_now().iter().filter_map(|d| {
            Some(Obj {
                uid: format!("SIM-{}", d["uid"].as_str()?),
                name: format!("{} {:.0}m AGL", d["name"].as_str().unwrap_or(""), d["agl"].as_f64().unwrap_or(0.0)),
                lat: d["lat"].as_f64()?,
                lon: d["lon"].as_f64()?,
                hae: d["hae"].as_f64()?,
            })
        }).collect()
    }

    /// The sim camera held a simulated drone long enough: take it down.
    pub fn take_down(&self, o: &Obj) {
        let uid = o.uid.strip_prefix("SIM-").unwrap_or(&o.uid).to_string();
        let mut k = self.kills.lock().expect("kills");
        if k.iter().any(|x| x["uid"] == uid.as_str()) {
            return;
        }
        tracing::info!(%uid, "sim: taken down by the camera");
        k.push(json!({"uid": uid, "name": o.name, "lat": o.lat, "lon": o.lon, "hae": o.hae, "t": now_s()}));
    }
}
