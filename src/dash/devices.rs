//! Devices (devices.json) and their ping status.
//!
//! Each device is pinged once a second (ICMP from this process: the Pi allows
//! unprivileged ping sockets) until it is removed:
//!   green  = steady, no recent packet loss
//!   yellow = up, but packets dropped in the recent window
//!   red    = no reply for more than OFFLINE_AFTER
//! Locations: a locked sensor GPS (sensor_gps.json) or a manual coordinate;
//! live radio GPS, radio power and sensor status come with the pollers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PING_INTERVAL: Duration = Duration::from_secs(1);
const PING_TIMEOUT: Duration = Duration::from_secs(1);
const OFFLINE_AFTER_S: f64 = 10.0;
const WINDOW: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub ip: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    /// Anything else in the file is kept as it is.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

struct PingState {
    history: VecDeque<bool>,
    last_ok: Option<f64>,
    latency_ms: Option<f64>,
    started: f64,
}

pub struct Devices {
    file: PathBuf,
    list: Mutex<Vec<Device>>,
    state: Mutex<HashMap<String, Arc<Mutex<PingState>>>>,
    pinger: Mutex<Option<surge_ping::Client>>,
}

pub fn now_s() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

impl Devices {
    pub fn load(file: &Path) -> anyhow::Result<Arc<Self>> {
        let list: Vec<Device> = super::store::load(file);
        Ok(Arc::new(Self { file: file.to_path_buf(), list: Mutex::new(list), state: Mutex::new(HashMap::new()), pinger: Mutex::new(None) }))
    }

    pub fn list(&self) -> Vec<Device> {
        self.list.lock().expect("devices").clone()
    }

    /// Start a ping loop for every device.
    pub async fn start_pinging(self: &Arc<Self>) {
        let cfg = surge_ping::Config::builder().kind(surge_ping::ICMP::V4).sock_type_hint(socket2::Type::DGRAM).build();
        match surge_ping::Client::new(&cfg) {
            Ok(c) => *self.pinger.lock().expect("pinger") = Some(c),
            Err(e) => tracing::warn!("dashboard: no ICMP socket ({e}); devices will show red"),
        }
        for d in self.list() {
            self.track(&d.ip);
        }
    }

    fn track(self: &Arc<Self>, ip: &str) {
        let mut st = self.state.lock().expect("ping state");
        if st.contains_key(ip) {
            return;
        }
        let s = Arc::new(Mutex::new(PingState { history: VecDeque::new(), last_ok: None, latency_ms: None, started: now_s() }));
        st.insert(ip.to_string(), s.clone());
        let Some(client) = self.pinger.lock().expect("pinger").clone() else { return };
        let ip = ip.to_string();
        let me = self.clone();
        tokio::spawn(async move {
            let id = surge_ping::PingIdentifier(rand_id(&ip));
            let mut seq = 0u16;
            loop {
                // Stop once the device is removed (or re-added: a new state).
                if !me.state.lock().expect("ping state").get(&ip).is_some_and(|x| Arc::ptr_eq(x, &s)) {
                    return;
                }
                let t0 = Instant::now();
                let rtt = ping_once(&client, &ip, id, seq).await;
                seq = seq.wrapping_add(1);
                {
                    let mut p = s.lock().expect("ping");
                    p.history.push_back(rtt.is_some());
                    while p.history.len() > WINDOW {
                        p.history.pop_front();
                    }
                    if let Some(ms) = rtt {
                        p.last_ok = Some(now_s());
                        p.latency_ms = Some(ms);
                    }
                }
                tokio::time::sleep(PING_INTERVAL.saturating_sub(t0.elapsed()).max(Duration::from_millis(200))).await;
            }
        });
    }

    /// The device list with live status, as /api/status sends it.
    pub fn snapshot(&self, sensor_gps: &Map<String, Value>) -> Vec<Value> {
        let now = now_s();
        let list = self.list();
        let st = self.state.lock().expect("ping state");
        list.iter()
            .map(|d| {
                let (status, loss, latency, ago) = match st.get(&d.ip) {
                    Some(s) => {
                        let p = s.lock().expect("ping");
                        let since_ok = now - p.last_ok.unwrap_or(p.started);
                        let status = if p.history.is_empty() {
                            "pending"
                        } else if since_ok > OFFLINE_AFTER_S {
                            "red"
                        } else if p.history.iter().any(|ok| !ok) {
                            "yellow"
                        } else {
                            "green"
                        };
                        let loss = (!p.history.is_empty())
                            .then(|| (100.0 * p.history.iter().filter(|ok| !**ok).count() as f64 / p.history.len() as f64).round());
                        (status, loss, if since_ok <= OFFLINE_AFTER_S { p.latency_ms } else { None }, p.last_ok.map(|t| (now - t).round()))
                    }
                    None => ("pending", None, None, None),
                };
                let mut v = serde_json::to_value(d).unwrap_or_else(|_| json!({}));
                let o = v.as_object_mut().expect("device is an object");
                o.insert("status".into(), json!(status));
                o.insert("loss_pct".into(), json!(loss));
                o.insert("latency_ms".into(), json!(latency));
                o.insert("last_ok_ago".into(), json!(ago));
                o.insert("power".into(), Value::Null);
                o.insert("location".into(), location(d, sensor_gps));
                o.insert("sensor".into(), Value::Null);
                v
            })
            .collect()
    }

    /// Add a device, or update the one at `orig_ip`. Err: message for the page.
    pub fn upsert(self: &Arc<Self>, name: String, ip: String, group: String, orig_ip: Option<String>, lat: Option<f64>, lon: Option<f64>) -> Result<(), String> {
        let key = orig_ip.clone().unwrap_or_else(|| ip.clone());
        let mut list = self.list.lock().expect("devices");
        if orig_ip.as_ref().is_some_and(|o| *o != ip) && list.iter().any(|d| d.ip == ip) {
            return Err(format!("{ip} is already being tracked"));
        }
        let mut start = None;
        match list.iter_mut().find(|d| d.ip == key) {
            Some(d) => {
                if d.ip != ip {
                    self.state.lock().expect("ping state").remove(&d.ip);
                    start = Some(ip.clone());
                }
                d.name = name;
                d.ip = ip;
                d.group = group;
                d.lat = lat;
                d.lon = lon;
            }
            None => {
                start = Some(ip.clone());
                list.push(Device { name, ip, group, lat, lon, extra: Map::new() });
            }
        }
        super::store::save(&self.file, &*list).map_err(|e| e.to_string())?;
        drop(list);
        if let Some(ip) = start {
            self.track(&ip);
        }
        Ok(())
    }

    pub fn remove(&self, ip: &str) -> std::io::Result<()> {
        let mut list = self.list.lock().expect("devices");
        list.retain(|d| d.ip != ip);
        self.state.lock().expect("ping state").remove(ip);
        super::store::save(&self.file, &*list)
    }
}

/// Locked sensor GPS, then a manual coordinate.
fn location(d: &Device, sensor_gps: &Map<String, Value>) -> Value {
    if let Some(g) = sensor_gps.get(&d.ip)
        && let (Some(lat), Some(lon)) = (g.get("lat").and_then(Value::as_f64), g.get("lon").and_then(Value::as_f64))
    {
        return json!({"lat": lat, "lon": lon, "source": "sensor"});
    }
    match (d.lat, d.lon) {
        (Some(lat), Some(lon)) => json!({"lat": lat, "lon": lon, "source": "manual"}),
        _ => Value::Null,
    }
}

fn rand_id(ip: &str) -> u16 {
    ip.bytes().fold(0x5a5au16, |h, b| h.rotate_left(5) ^ b as u16)
}

/// Round-trip time in ms, or None. Hostnames are resolved each time.
async fn ping_once(client: &surge_ping::Client, host: &str, id: surge_ping::PingIdentifier, seq: u16) -> Option<f64> {
    let addr: IpAddr = match host.parse() {
        Ok(a) => a,
        Err(_) => tokio::net::lookup_host(format!("{host}:0")).await.ok()?.find(|a| a.is_ipv4())?.ip(),
    };
    let mut p = client.pinger(addr, id).await;
    p.timeout(PING_TIMEOUT);
    p.ping(surge_ping::PingSequence(seq), &[0u8; 16]).await.ok().map(|(_, rtt)| rtt.as_secs_f64() * 1000.0)
}

/// IPv4/IPv6 address or a hostname.
pub fn valid_address(a: &str) -> bool {
    if a.parse::<IpAddr>().is_ok() {
        return true;
    }
    let ok_chars = a.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    !a.is_empty() && a.len() <= 253 && ok_chars && a.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && a.chars().last().is_some_and(|c| c.is_ascii_alphanumeric())
}
