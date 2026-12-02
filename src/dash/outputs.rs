//! CoT outputs (port of dashboard/outputs.py), set on the S2M tab and kept in
//! outputs.json. Each output sends one kind of traffic to one destination:
//!
//!   content   "camera"      the triaged camera cue only
//!             "detections"  every s2m track, as s2m writes it
//!             "lobs"        a line per sensor per track (lobs.rs)
//!   transport "udp" (unicast, multicast with ttl, broadcast) or "tcp" (a
//!             client connection, reconnected on failure)
//!
//! Each output has its own task and bounded queue, so a slow or unreachable
//! destination never holds up the others: messages are dropped (and counted)
//! while it is down, and the connection is retried every RETRY.

use super::devices::now_s;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

const QUEUE: usize = 200;
const RETRY: Duration = Duration::from_secs(5);

pub const CONTENTS: [(&str, &str); 3] = [
    ("camera", "Camera cue (triaged target only)"),
    ("detections", "All detections (s2m tracks)"),
    ("lobs", "Lines of bearing (sensor to drone)"),
];

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OutCfg {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub content: String,
    pub transport: String,
    pub mode: String,
    pub host: String,
    pub port: u16,
    pub ttl: u32,
}

/// A clean output from the page's (or the file's) JSON, or the message for the page.
pub fn validate(o: &Value) -> Result<OutCfg, String> {
    let s = |k: &str| o.get(k).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })).unwrap_or_default();
    let name: String = s("name").trim().chars().take(60).collect();
    if name.is_empty() {
        return Err("Name is required".into());
    }
    let content = s("content");
    if !CONTENTS.iter().any(|(c, _)| *c == content) {
        return Err(format!("Content must be one of: {}", CONTENTS.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ")));
    }
    let transport = s("transport");
    if transport != "udp" && transport != "tcp" {
        return Err("Transport must be udp or tcp".into());
    }
    let mode = Some(s("mode")).filter(|m| !m.is_empty()).unwrap_or_else(|| "unicast".into());
    if !["unicast", "multicast", "broadcast"].contains(&mode.as_str()) {
        return Err("Mode must be unicast, multicast or broadcast".into());
    }
    if transport == "tcp" && mode != "unicast" {
        return Err("TCP is unicast only".into());
    }
    let host = s("host").trim().to_string();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err("Not a valid IP address or hostname".into());
    }
    let ip: Option<IpAddr> = host.parse().ok();
    if mode == "multicast" && !matches!(ip, Some(IpAddr::V4(a)) if a.is_multicast()) {
        return Err("Multicast needs an IPv4 group address, 224.0.0.0 to 239.255.255.255".into());
    }
    if mode == "unicast" && ip.is_some_and(|a| a.is_multicast()) {
        return Err(format!("{host} is a multicast group: choose multicast"));
    }
    let num = |k: &str, d: i64| match o.get(k) {
        None | Some(Value::Null) => Ok(d),
        Some(Value::Number(n)) => n.as_i64().ok_or(()),
        Some(Value::String(t)) if t.trim().is_empty() => Ok(d),
        Some(Value::String(t)) => t.trim().parse::<i64>().map_err(|_| ()),
        _ => Err(()),
    };
    let (Ok(port), Ok(ttl)) = (num("port", -1), num("ttl", 1)) else {
        return Err("Port and TTL must be numbers".into());
    };
    if !(1..=65535).contains(&port) {
        return Err("Port must be 1 to 65535".into());
    }
    if !(1..=255).contains(&ttl) {
        return Err("TTL must be 1 to 255".into());
    }
    let id = s("id");
    let id_ok = id.strip_prefix("out-").is_some_and(|r| (1..=32).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphanumeric()));
    let id = if id_ok { id } else { format!("out-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]) };
    let enabled = o.get("enabled").map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true);
    Ok(OutCfg { id, name, enabled, content, transport, mode, host, port: port as u16, ttl: ttl as u32 })
}

impl OutCfg {
    /// To this machine itself (the sim camera): still sent while disarmed.
    pub fn local(&self) -> bool {
        self.host == "localhost" || self.host.parse::<IpAddr>().is_ok_and(|a| a.is_loopback())
    }
}

pub fn describe(c: &OutCfg) -> String {
    if c.transport == "tcp" {
        return format!("tcp://{}:{}", c.host, c.port);
    }
    let extra = if c.mode == "multicast" { format!(", ttl {}", c.ttl) } else { String::new() };
    format!("udp {} {}:{}{extra}", c.mode, c.host, c.port)
}

#[derive(Default)]
struct Stats {
    sent: u64,
    dropped: u64,
    last_sent: Option<f64>,
    last_error: Option<String>,
    last_error_t: Option<f64>,
    connected: bool,
}

struct Sender {
    cfg: OutCfg,
    tx: mpsc::Sender<Arc<[u8]>>,
    stats: Arc<Mutex<Stats>>,
}

enum Sock {
    Udp(tokio::net::UdpSocket, SocketAddr),
    Tcp(tokio::net::TcpStream),
}

async fn open(c: &OutCfg) -> std::io::Result<Sock> {
    let addr = tokio::net::lookup_host((c.host.as_str(), c.port)).await?.find(|a| a.is_ipv4()).ok_or_else(|| std::io::Error::other("no IPv4 address"))?;
    if c.transport == "tcp" {
        let s = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(addr)).await.map_err(|_| std::io::Error::other("timed out"))??;
        return Ok(Sock::Tcp(s));
    }
    let s = std::net::UdpSocket::bind("0.0.0.0:0")?;
    if c.mode == "multicast" {
        s.set_multicast_ttl_v4(c.ttl)?;
    } else if c.mode == "broadcast" {
        s.set_broadcast(true)?;
    }
    s.set_nonblocking(true)?;
    Ok(Sock::Udp(tokio::net::UdpSocket::from_std(s)?, addr))
}

impl Sender {
    fn start(cfg: OutCfg) -> Self {
        let (tx, mut rx) = mpsc::channel::<Arc<[u8]>>(QUEUE);
        let stats = Arc::new(Mutex::new(Stats::default()));
        let (c, st) = (cfg.clone(), stats.clone());
        tokio::spawn(async move {
            let mut sock: Option<Sock> = None;
            let mut retry_at: Option<Instant> = None;
            while let Some(data) = rx.recv().await {
                if sock.is_none() && retry_at.is_some_and(|t| Instant::now() < t) {
                    st.lock().expect("stats").dropped += 1; // destination down: drop until the retry
                    continue;
                }
                let res = async {
                    if sock.is_none() {
                        sock = Some(open(&c).await?);
                        st.lock().expect("stats").connected = true;
                    }
                    match sock.as_mut().expect("open") {
                        Sock::Udp(s, a) => s.send_to(&data, *a).await.map(|_| ()),
                        Sock::Tcp(s) => tokio::time::timeout(Duration::from_secs(5), s.write_all(&data)).await.map_err(|_| std::io::Error::other("timed out"))?,
                    }
                }
                .await;
                let mut s = st.lock().expect("stats");
                match res {
                    Ok(()) => {
                        s.sent += 1;
                        s.last_sent = Some(now_s());
                    }
                    Err(e) => {
                        s.dropped += 1;
                        s.last_error = Some(e.to_string());
                        s.last_error_t = Some(now_s());
                        s.connected = false;
                        sock = None;
                        retry_at = Some(Instant::now() + RETRY);
                    }
                }
            }
        });
        Self { cfg, tx, stats }
    }

    fn put(&self, data: Arc<[u8]>) {
        if self.tx.try_send(data).is_err() {
            self.stats.lock().expect("stats").dropped += 1;
        }
    }

    fn status(&self) -> Value {
        let s = self.stats.lock().expect("stats");
        json!({"sent": s.sent, "dropped": s.dropped, "last_sent": s.last_sent, "last_error": s.last_error,
               "last_error_t": s.last_error_t, "connected": s.connected})
    }
}

pub struct Outputs {
    file: PathBuf,
    inner: Mutex<(Vec<OutCfg>, Vec<Sender>)>,
    /// false (disarmed): only outputs to this machine send (crate::arm).
    armed: AtomicBool,
}

impl Outputs {
    /// outputs.json; if it is missing, start from `seed`.
    pub fn load(file: PathBuf, seed: Vec<Value>) -> Arc<Self> {
        let cfgs: Vec<OutCfg> = match std::fs::read_to_string(&file) {
            Ok(t) => match serde_json::from_str::<Vec<Value>>(&t) {
                Ok(v) => {
                    let mut seen = std::collections::HashSet::new();
                    v.iter().filter_map(|o| validate(o).ok()).map(|mut c| {
                        if !seen.insert(c.id.clone()) {
                            c.id = format!("out-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]); // repair duplicate ids
                        }
                        c
                    }).collect()
                }
                Err(e) => {
                    tracing::warn!("dashboard: cannot read {}: {e}; no outputs", file.display());
                    vec![]
                }
            },
            Err(_) => {
                let c: Vec<OutCfg> = seed.iter().filter_map(|o| validate(o).ok()).collect();
                let _ = super::store::save(&file, &c);
                c
            }
        };
        let o = Arc::new(Self { file, inner: Mutex::new((vec![], vec![])), armed: AtomicBool::new(true) });
        o.apply(cfgs);
        o
    }

    /// Swap in a new list; restart only the senders whose settings changed.
    fn apply(&self, cfgs: Vec<OutCfg>) {
        let mut g = self.inner.lock().expect("outputs");
        let mut old = std::mem::take(&mut g.1);
        let mut senders = Vec::new();
        for c in &cfgs {
            if let Some(i) = old.iter().position(|s| s.cfg == *c) {
                senders.push(old.swap_remove(i));
            } else if c.enabled {
                senders.push(Sender::start(c.clone()));
            }
        }
        // Dropping the old senders closes their queues; their tasks end.
        *g = (cfgs, senders);
    }

    pub fn upsert(&self, o: &Value) -> Result<OutCfg, String> {
        let c = validate(o)?;
        let mut cfgs = self.inner.lock().expect("outputs").0.clone();
        match cfgs.iter().position(|x| x.id == c.id) {
            Some(i) => cfgs[i] = c.clone(),
            None => cfgs.push(c.clone()),
        }
        super::store::save(&self.file, &cfgs).map_err(|e| e.to_string())?;
        self.apply(cfgs);
        Ok(c)
    }

    pub fn remove(&self, id: &str) -> std::io::Result<()> {
        let cfgs: Vec<OutCfg> = self.inner.lock().expect("outputs").0.iter().filter(|c| c.id != id).cloned().collect();
        super::store::save(&self.file, &cfgs)?;
        self.apply(cfgs);
        Ok(())
    }

    /// Armed: send as set. Disarmed: nothing leaves this machine.
    pub fn set_armed(&self, on: bool) {
        self.armed.store(on, Ordering::SeqCst);
    }

    /// Whether this output sends now (armed, or to this machine).
    fn sending(&self, c: &OutCfg) -> bool {
        self.armed.load(Ordering::SeqCst) || c.local()
    }

    /// Queue `data` to every enabled output of this content; how many.
    pub fn send(&self, content: &str, data: &[u8]) -> usize {
        let g = self.inner.lock().expect("outputs");
        let data: Arc<[u8]> = Arc::from(data);
        let mut n = 0;
        for s in g.1.iter().filter(|s| s.cfg.content == content && self.sending(&s.cfg)) {
            s.put(data.clone());
            n += 1;
        }
        n
    }

    pub fn has(&self, content: &str) -> bool {
        self.inner.lock().expect("outputs").1.iter().any(|s| s.cfg.content == content && self.sending(&s.cfg))
    }

    pub fn snapshot(&self) -> Value {
        let g = self.inner.lock().expect("outputs");
        let outs: Vec<Value> = g.0.iter().map(|c| {
            let mut v = serde_json::to_value(c).unwrap_or_default();
            let o = v.as_object_mut().expect("object");
            o.insert("dest".into(), json!(describe(c)));
            o.insert("content_label".into(), json!(CONTENTS.iter().find(|(k, _)| *k == c.content).map(|(_, l)| *l).unwrap_or("")));
            o.insert("status".into(), g.1.iter().find(|s| s.cfg.id == c.id).map(|s| s.status()).unwrap_or(Value::Null));
            o.insert("muted".into(), json!(c.enabled && !self.sending(c)));
            v
        }).collect();
        json!({"outputs": outs, "armed": self.armed.load(Ordering::SeqCst),
               "contents": CONTENTS.iter().map(|(k, l)| (k.to_string(), json!(l))).collect::<serde_json::Map<_, _>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_matches_the_page() {
        let ok = validate(&json!({"name": "TAK", "content": "detections", "transport": "udp", "mode": "multicast", "host": "239.2.3.1", "port": 6969, "ttl": 1})).unwrap();
        assert!(ok.id.starts_with("out-") && ok.enabled && describe(&ok) == "udp multicast 239.2.3.1:6969, ttl 1");
        let e = |o: Value| validate(&o).unwrap_err();
        assert_eq!(e(json!({"content": "camera"})), "Name is required");
        assert_eq!(e(json!({"name": "x", "content": "camera", "transport": "udp", "mode": "multicast", "host": "10.0.0.1", "port": 1})),
                   "Multicast needs an IPv4 group address, 224.0.0.0 to 239.255.255.255");
        assert_eq!(e(json!({"name": "x", "content": "camera", "transport": "tcp", "mode": "multicast", "host": "239.1.1.1", "port": 1})), "TCP is unicast only");
        assert_eq!(e(json!({"name": "x", "content": "camera", "transport": "udp", "host": "10.0.0.1", "port": "x"})), "Port and TTL must be numbers");
        assert_eq!(validate(&json!({"id": "out-abc", "name": "x", "content": "lobs", "transport": "udp", "host": "h", "port": "4242"})).unwrap().id, "out-abc");
    }

    #[tokio::test]
    async fn udp_output_delivers() {
        let rx = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = rx.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("s2m-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let o = Outputs::load(dir.join("outputs.json"), vec![json!({"name": "t", "content": "camera", "transport": "udp", "host": "127.0.0.1", "port": port})]);
        assert!(o.has("camera") && !o.has("lobs"));
        assert_eq!(o.send("camera", b"<event/>"), 1);
        let mut buf = [0u8; 64];
        let n = tokio::time::timeout(Duration::from_secs(2), rx.recv(&mut buf)).await.unwrap().unwrap();
        assert_eq!(&buf[..n], b"<event/>");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn disarmed_sends_only_to_this_machine() {
        let dir = std::env::temp_dir().join(format!("s2m-out-arm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 192.0.2.1 (documentation range): nothing is sent to it here, armed or not.
        let o = Outputs::load(dir.join("outputs.json"), vec![
            json!({"name": "Sim camera", "content": "camera", "transport": "udp", "host": "127.0.0.1", "port": 9}),
            json!({"name": "FAAD", "content": "detections", "transport": "udp", "host": "192.0.2.1", "port": 22500}),
        ]);
        assert!(o.has("camera") && o.has("detections"));
        o.set_armed(false);
        assert!(o.has("camera") && !o.has("detections"));
        assert_eq!(o.send("detections", b"<event/>"), 0, "muted while disarmed");
        let snap = o.snapshot();
        let muted: Vec<bool> = snap["outputs"].as_array().unwrap().iter().map(|x| x["muted"].as_bool().unwrap()).collect();
        assert_eq!((snap["armed"].as_bool(), muted), (Some(false), vec![false, true]));
        o.set_armed(true);
        assert!(o.has("detections"));
        std::fs::remove_dir_all(dir).ok();
    }
}
