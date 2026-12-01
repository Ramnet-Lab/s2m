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
    run_info: Mutex<Run>,
    stopping: AtomicBool,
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

// ---- the simulator ----
//
// A swarm of simulated drones fed straight into s2m's ingest, as SIM copies
// of the arrays (same positions and GPS heights; tracks named
// s2m-SIM-AS14-sensor-...). Each drone flies its own random closed loop round
// the base until the camera takes it down or the run is stopped: an orbit of
// the base, an orbit of a point, a racetrack, a figure-8, a waypoint loop, a
// lawnmower survey, or an incursion (in from the perimeter to a point inside
// and back out, again and again), at its own speed, climbing and diving on
// its own cycle. Each array hears each drone out to a range set by how loud
// the drone is and how quiet it is round the array (about 200 m to a mile),
// with 10 Hz bearings with noise, pointing where the drone was when its sound
// left it.

use super::geom::Frame as Flat;
use crate::ingest::Frame;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;

pub const MAX_DRONES: usize = 200;
const MILE_M: f64 = 1609.0;
const HYST_M: f64 = 15.0;
const RATE_HZ: f64 = 10.0;
const SOUND_MPS: f64 = 343.0;
const ALT_MIN: f64 = 30.0;
const ALT_MAX: f64 = 150.0;
/// GPS heights (HAE) the arrays have reported; others are taken as 3 m above ground.
const KNOWN_HAE: [(&str, f64); 6] = [("AS14", 11.9), ("AS11", 18.8), ("AS12", -7.1), ("AS17", -17.8), ("AS18", -12.1), ("AS1", -12.2)];

#[derive(Default)]
pub struct Run {
    pub running: bool,
    pub drones: Option<usize>,
    pub started: Option<f64>,
    pub ended: Option<f64>,
    pub exit: Option<i32>,
    pub last: String,
}

/// Small deterministic random numbers (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.f() * n as f64) as usize % n.max(1)
    }
    fn gauss(&mut self, sd: f64) -> f64 {
        let (u, v) = (self.f().max(1e-12), self.f());
        sd * (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
    }
}

type Xy = (f64, f64);

/// Closed Catmull-Rom curve through pts, sampled about every `step` m.
fn smooth_loop(pts: &[Xy], step: f64) -> Vec<Xy> {
    let n = pts.len();
    let mut out = vec![];
    for i in 0..n {
        let (p0, p1, p2, p3) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        let seg = 2.max(((p2.0 - p1.0).hypot(p2.1 - p1.1) / step) as usize);
        for k in 0..seg {
            let t = k as f64 / seg as f64;
            let (t2, t3) = (t * t, t * t * t);
            let cr = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
            out.push((cr(p0.0, p1.0, p2.0, p3.0), cr(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out
}

/// A closed path: position (and the ground under it) at any distance along it.
struct Loop {
    pts: Vec<Xy>,
    s: Vec<f64>,
    g: Vec<f64>,
    length: f64,
}

impl Loop {
    fn new(mut pts: Vec<Xy>, ground: &dyn Fn(Xy) -> f64) -> Self {
        pts.push(pts[0]);
        let mut s = vec![0.0];
        for w in pts.windows(2) {
            s.push(s.last().unwrap() + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        let g = pts.iter().map(|p| ground(*p)).collect();
        let length = *s.last().unwrap();
        Self { pts, s, g, length }
    }

    fn at(&self, d: f64) -> (f64, f64, f64) {
        let d = d.rem_euclid(self.length.max(1e-9));
        let i = (self.s.partition_point(|x| *x <= d).max(1) - 1).min(self.pts.len() - 2);
        let f = (d - self.s[i]) / (self.s[i + 1] - self.s[i]).max(1e-9);
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, self.g[i] + (self.g[i + 1] - self.g[i]) * f)
    }
}

const PATTERNS: [&str; 7] = ["orbit_base", "orbit_point", "racetrack", "figure8", "waypoints", "lawnmower", "incursion"];

/// Points of a closed path of the given kind, within the base (centre, radius) and its perimeter.
fn random_loop(kind: &str, (cx, cy): Xy, r: f64, rng: &mut Rng) -> Vec<Xy> {
    use std::f64::consts::PI;
    let inside = |rng: &mut Rng| (cx + rng.uniform(-0.8, 0.8) * r, cy + rng.uniform(-0.8, 0.8) * r);
    let circle = |(px, py): Xy, rad: f64, sgn: f64, n: usize| -> Vec<Xy> {
        (0..n).map(|k| { let a = 2.0 * PI * k as f64 / n as f64; (px + rad * (sgn * a).sin(), py + rad * (sgn * a).cos()) }).collect()
    };
    let sign = |rng: &mut Rng| if rng.f() < 0.5 { 1.0 } else { -1.0 };
    match kind {
        "orbit_base" => { let rad = rng.uniform(0.5, 1.1) * r; let s = sign(rng); circle((cx, cy), rad, s, 72) }
        "orbit_point" => { let c = inside(rng); let rad = rng.uniform(150.0, 500.0); let s = sign(rng); circle(c, rad, s, 48) }
        "racetrack" => {
            let (a, l, b, rad) = (inside(rng), rng.uniform(500.0, 1500.0), rng.uniform(0.0, 2.0 * PI), rng.uniform(120.0, 250.0));
            let e = (a.0 + l * b.sin(), a.1 + l * b.cos());
            let mut pts = vec![];
            for (c, a0) in [(e, b + PI / 2.0), (a, b - PI / 2.0)] {
                pts.extend((0..17).map(|k| { let t = a0 - PI * k as f64 / 16.0; (c.0 + rad * t.sin(), c.1 + rad * t.cos()) }));
            }
            pts
        }
        "figure8" => {
            let (c, size, b) = (inside(rng), rng.uniform(300.0, 800.0), rng.uniform(0.0, PI));
            let pts: Vec<Xy> = (0..64).map(|k| {
                let a = 2.0 * PI * k as f64 / 64.0;
                let (x, y) = (size * a.sin(), size * a.sin() * a.cos());
                (c.0 + x * b.cos() - y * b.sin(), c.1 + x * b.sin() + y * b.cos())
            }).collect();
            smooth_loop(&pts, 4.0)
        }
        "waypoints" => { let n = 4 + rng.below(4); let pts: Vec<Xy> = (0..n).map(|_| inside(rng)).collect(); smooth_loop(&pts, 4.0) }
        "lawnmower" => {
            let (c, w, h) = (inside(rng), rng.uniform(500.0, 1000.0), rng.uniform(400.0, 800.0));
            let legs = 2.max((h / 150.0) as usize);
            let mut pts = vec![];
            for i in 0..=legs {
                let y = c.1 - h / 2.0 + h * i as f64 / legs as f64;
                let (l, rr) = ((c.0 - w / 2.0, y), (c.0 + w / 2.0, y));
                if i % 2 == 0 { pts.extend([l, rr]) } else { pts.extend([rr, l]) }
            }
            pts.extend([(c.0 - w / 2.0 - 150.0, c.1 + h / 2.0), (c.0 - w / 2.0 - 150.0, c.1 - h / 2.0)]);
            smooth_loop(&pts, 4.0)
        }
        _ => {
            // incursion: from the perimeter in to a point inside, out again a different way
            let a = rng.uniform(0.0, 2.0 * PI);
            let edge = r * rng.uniform(1.15, 1.4);
            let start = (cx + edge * a.sin(), cy + edge * a.cos());
            let target = (cx + rng.uniform(-0.5, 0.5) * r, cy + rng.uniform(-0.5, 0.5) * r);
            let a2 = a + sign(rng) * rng.uniform(0.4, 1.0);
            let exit = (cx + edge * a2.sin(), cy + edge * a2.cos());
            let j = |rng: &mut Rng| rng.uniform(-150.0, 150.0);
            let mid_in = (start.0 + (target.0 - start.0) * 0.5 + j(rng), start.1 + (target.1 - start.1) * 0.5 + j(rng));
            let mid_out = (target.0 + (exit.0 - target.0) * 0.5 + j(rng), target.1 + (exit.1 - target.1) * 0.5 + j(rng));
            let back = (cx + (start.0 + exit.0 - 2.0 * cx) / 2.0 * 1.1, cy + (start.1 + exit.1 - 2.0 * cy) / 2.0 * 1.1);
            smooth_loop(&[start, mid_in, target, mid_out, exit, back], 4.0)
        }
    }
}

struct Drone {
    uid: String,
    name: String,
    kind: &'static str,
    path: Loop,
    speed: f64,
    s0: f64,
    loud: f64,
    alt: (f64, f64, f64, f64, f64, f64),
}

impl Drone {
    fn agl(&self, t: f64) -> f64 {
        let (lo, hi, p1, f1, p2, f2) = self.alt;
        let (m, amp) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        let tau = 2.0 * std::f64::consts::PI;
        m + amp * (0.75 * (tau * t / p1 + f1).sin() + 0.25 * (tau * t / p2 + f2).sin())
    }

    /// (east, north, height above the ellipsoid) at time t.
    fn pos(&self, t: f64) -> (f64, f64, f64) {
        let t = t.max(0.0);
        let (x, y, g) = self.path.at(self.s0 + self.speed * t);
        (x, y, g + self.agl(t))
    }
}

struct SimArray {
    short: String,
    node: String,
    lat: f64,
    lon: f64,
    hae: f64,
    xy: Xy,
    quiet: f64,
}

#[derive(Default)]
struct Pair {
    cand: Option<String>,
    na: f64,
    ne: f64,
    k: u32,
}

fn ts(t: chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.9fZ").to_string()
}

impl SimState {
    pub fn run(&self) -> std::sync::MutexGuard<'_, Run> {
        self.run_info.lock().expect("run")
    }

    pub fn status(&self) -> Value {
        let r = self.run();
        let truth = if r.running { self.truth_now() } else { vec![] };
        let kills = self.kills();
        let now = now_s();
        json!({"running": r.running, "drones": r.drones, "alive": truth.len(), "down": kills.len(),
               "kills": kills.iter().rev().take(50).rev().cloned().collect::<Vec<_>>(), "truth": truth,
               "started": r.started, "elapsed_s": if r.running { r.started.map(|s| ((now - s) * 10.0).round() / 10.0) } else { None },
               "ended": r.ended, "exit": r.exit, "last": r.last, "max_drones": MAX_DRONES})
    }

    fn say(&self, msg: String) {
        tracing::info!("sim: {msg}");
        self.run().last = msg;
    }

    pub fn stop(&self) -> bool {
        if !self.run().running {
            return false;
        }
        self.stopping.store(true, Ordering::SeqCst);
        true
    }
}

/// Start a run of `n` drones past SIM copies of `arrays` ((short name, lat, lon, hae)).
/// False if one is already running.
pub fn start(state: &Arc<SimState>, tx: mpsc::Sender<Frame>, arrays: Vec<(String, f64, f64, f64)>, ground: crate::terrain::Ground, n: usize) -> bool {
    {
        let mut r = state.run();
        if r.running {
            return false;
        }
        *r = Run { running: true, drones: Some(n), started: Some(now_s()), ended: None, exit: None, last: "starting".into() };
    }
    state.stopping.store(false, Ordering::SeqCst);
    state.clear();
    let st = state.clone();
    tokio::spawn(async move {
        let code = fly(&st, tx, arrays, ground, n).await;
        let mut r = st.run();
        r.running = false;
        r.ended = Some(now_s());
        r.exit = Some(code);
        drop(r);
        st.truth.lock().expect("truth").1.clear();
    });
    true
}

async fn fly(st: &Arc<SimState>, tx: mpsc::Sender<Frame>, arrays: Vec<(String, f64, f64, f64)>, ground: crate::terrain::Ground, n: usize) -> i32 {
    if arrays.is_empty() {
        st.say("no arrays with known positions".into());
        return 1;
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    let mut rng = Rng(seed);
    let (clat, clon) = (arrays.iter().map(|a| a.1).sum::<f64>() / arrays.len() as f64, arrays.iter().map(|a| a.2).sum::<f64>() / arrays.len() as f64);
    let flat = Flat::new(clat, clon);
    let gnd = |p: Xy| { let (lat, lon) = flat.ll(p.0, p.1); ground.terrain_at(lat, lon).unwrap_or(-24.9) };
    let sims: Vec<SimArray> = arrays.iter().map(|(short, lat, lon, hae)| SimArray {
        short: short.clone(), node: format!("SIM-{short}-sensor"), lat: *lat, lon: *lon, hae: *hae, xy: flat.xy(*lat, *lon), quiet: rng.uniform(0.5, 1.0),
    }).collect();
    let radius = sims.iter().map(|a| a.xy.0.hypot(a.xy.1)).fold(0.0, f64::max);
    // The SIM arrays' positions first, as an array reports itself.
    for a in &sims {
        let msg = json!({"ok": true, "command": "GetDetectorPosition", "id": 0, "data": {"detectorIdentifier": format!("d-{}", a.short),
                         "position": {"type": "WGS-84", "latDeg": a.lat, "longDeg": a.lon, "altitudeMeters": a.hae}}});
        if tx.send(Frame { node: a.node.clone(), recv: chrono::Utc::now(), msg }).await.is_err() {
            return 1;
        }
    }
    let drones: Vec<Drone> = (0..n).map(|i| {
        let kind = PATTERNS[rng.below(PATTERNS.len())];
        let path = Loop::new(random_loop(kind, (0.0, 0.0), radius, &mut rng), &gnd);
        let (lo, hi) = (rng.uniform(ALT_MIN, (ALT_MIN + ALT_MAX) / 2.0), rng.uniform((ALT_MIN + ALT_MAX) / 2.0, ALT_MAX));
        let s0 = rng.uniform(0.0, path.length);
        Drone { uid: format!("T{}", i + 1), name: format!("Truth {}", i + 1), kind, speed: rng.uniform(8.0, 30.0), s0, loud: rng.uniform(0.25, 1.0),
                alt: (lo, hi, rng.uniform(30.0, 120.0), rng.uniform(0.0, 6.3), rng.uniform(10.0, 25.0), rng.uniform(0.0, 6.3)), path }
    }).collect();
    let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
    for d in &drones {
        *kinds.entry(d.kind).or_default() += 1;
    }
    st.say(format!("flying {} drones past {} arrays until taken down or stopped: {}", n, sims.len(),
                   kinds.iter().map(|(k, c)| format!("{c} {k}")).collect::<Vec<_>>().join(", ")));
    let mut pairs: Vec<Vec<Pair>> = sims.iter().map(|_| drones.iter().map(|_| Pair::default()).collect()).collect();
    let mut alive: Vec<bool> = vec![true; n];
    let t0 = std::time::Instant::now();
    let wall0 = chrono::Utc::now();
    let mut k: u64 = 0;
    let mut truth_at = -1.0;
    while !st.stopping.load(Ordering::SeqCst) && alive.iter().any(|a| *a) {
        let t = k as f64 / RATE_HZ;
        let due = std::time::Duration::from_secs_f64(t);
        if let Some(w) = due.checked_sub(t0.elapsed()) {
            tokio::time::sleep(w).await;
        }
        let when = wall0 + chrono::Duration::milliseconds((t * 1000.0) as i64);
        for (i, d) in drones.iter().enumerate() {
            if alive[i] && st.is_down(&d.uid) {
                alive[i] = false;
                st.say(format!("{} taken down; {} left", d.uid, alive.iter().filter(|a| **a).count()));
            }
        }
        if t - truth_at >= 0.1 - 1e-9 {  // truth 10 times a second, so drones glide on the map
            truth_at = t;
            st.set_truth(drones.iter().zip(&alive).filter(|(_, a)| **a).map(|(d, _)| {
                let (x, y, hae) = d.pos(t);
                let (lat, lon) = flat.ll(x, y);
                json!({"uid": d.uid, "name": d.name, "lat": (lat * 1e7).round() / 1e7, "lon": (lon * 1e7).round() / 1e7, "hae": (hae * 10.0).round() / 10.0,
                       "agl": (d.agl(t) * 10.0).round() / 10.0, "speed_mps": (d.speed * 10.0).round() / 10.0, "pattern": d.kind})
            }).collect());
        }
        for (ai, a) in sims.iter().enumerate() {
            for (di, d) in drones.iter().enumerate() {
                let pair = &mut pairs[ai][di];
                let range = MILE_M * d.loud * a.quiet + if pair.cand.is_some() { HYST_M } else { 0.0 };
                let now_p = d.pos(t);
                let horiz = |p: (f64, f64, f64)| ((p.0 - a.xy.0).hypot(p.1 - a.xy.1), p.2 - a.hae);
                let (h0, v0) = horiz(now_p);
                let mut heard = None;
                if alive[di] && h0.hypot(v0) <= range + 40.0 {
                    let mut te = t;
                    for _ in 0..3 {
                        let (h, v) = horiz(d.pos(te));
                        te = t - h.hypot(v) / SOUND_MPS; // sound travel time
                    }
                    let p = d.pos(te);
                    let (dx, dy, dz) = (p.0 - a.xy.0, p.1 - a.xy.1, p.2 - a.hae);
                    if dx.hypot(dy).hypot(dz) <= range {
                        heard = Some((dx.atan2(dy).to_degrees().rem_euclid(360.0), dz.atan2(dx.hypot(dy)).to_degrees()));
                    }
                }
                let det = format!("d-{}", a.short);
                let msg = match heard {
                    None => match pair.cand.take() {
                        Some(c) => json!({"ok": true, "stream": "CandidateRemoved", "streamId": format!("CandidateRemoved_{det}"), "data": {"candidateIdentifier": c}}),
                        None => continue,
                    },
                    Some((az, el)) => {
                        pair.na = 0.8 * pair.na + 0.2 * rng.gauss(2.5);
                        pair.ne = 0.8 * pair.ne + 0.2 * rng.gauss((8.0 - el / 6.0).max(2.0)); // worse near the horizon
                        let mut stream = "CandidateUpdated";
                        if pair.cand.is_none() {
                            pair.k += 1;
                            pair.cand = Some(format!("SIM-{}-{}-{}", a.short, d.uid, pair.k));
                            stream = "CandidateAdded";
                        }
                        json!({"ok": true, "stream": stream, "streamId": format!("{stream}_{det}"), "data": {
                            "candidateIdentifier": pair.cand, "detectorIdentifier": det, "timeStamp": format!("SqTimestamp:{}", ts(when)),
                            "azimuth": 0, "elevation": 0, "absoluteAzimuth": (az + pair.na).rem_euclid(360.0), "absoluteElevation": el + pair.ne,
                            "relativeAzimuth": 0, "relativeElevation": 0, "confidence": 0.9, "threshold": 0.5}})
                    }
                };
                if tx.send(Frame { node: a.node.clone(), recv: chrono::Utc::now(), msg }).await.is_err() {
                    return 1;
                }
            }
        }
        k += 1;
    }
    st.say(if alive.iter().any(|a| *a) { "stopped".into() } else { "all drones taken down".into() });
    for (ai, a) in sims.iter().enumerate() {
        for p in pairs[ai].iter_mut() {
            if let Some(c) = p.cand.take() {
                let _ = tx.send(Frame { node: a.node.clone(), recv: chrono::Utc::now(),
                    msg: json!({"ok": true, "stream": "CandidateRemoved", "streamId": "x", "data": {"candidateIdentifier": c}}) }).await;
            }
        }
    }
    0
}

/// The arrays on the device list with a known position: (short name, lat, lon, GPS height).
pub fn base_arrays(devices: &[super::devices::Device], gps: &serde_json::Map<String, Value>, ground: &crate::terrain::Ground) -> Vec<(String, f64, f64, f64)> {
    devices.iter().filter(|d| d.group.to_lowercase().starts_with("sensor") && !d.name.starts_with("SIM ")).filter_map(|d| {
        let (lat, lon) = match gps.get(&d.ip) {
            Some(g) => (g["lat"].as_f64()?, g["lon"].as_f64()?),
            None => (d.lat?, d.lon?),
        };
        let short = d.name.split_whitespace().next()?.to_string();
        let hae = KNOWN_HAE.iter().find(|(n, _)| *n == short).map(|(_, h)| *h).unwrap_or_else(|| ground.terrain_at(lat, lon).unwrap_or(-24.9) + 3.0);
        Some((short, lat, lon, hae))
    }).collect()
}

#[cfg(test)]
mod sim_tests {
    use super::*;

    #[test]
    fn loops_are_closed_and_drones_move_smoothly() {
        let mut rng = Rng(7);
        for kind in PATTERNS {
            let l = Loop::new(random_loop(kind, (0.0, 0.0), 2000.0, &mut rng), &|_| -25.0);
            assert!(l.length > 300.0, "{kind} length {}", l.length);
            let (a, b) = (l.at(0.0), l.at(l.length));
            assert!((a.0 - b.0).hypot(a.1 - b.1) < 1.0, "{kind} closed");
            let d = Drone { uid: "T1".into(), name: "T".into(), kind, speed: 20.0, s0: 0.0, loud: 1.0, alt: (40.0, 140.0, 60.0, 0.0, 20.0, 0.0), path: l };
            for i in 0..200 {
                let (p, q) = (d.pos(i as f64 * 0.1), d.pos(i as f64 * 0.1 + 0.1));
                assert!((p.0 - q.0).hypot(p.1 - q.1) < 2.5 + 1e-6, "{kind}: no jumps");
                let agl = d.agl(i as f64 * 0.1);
                assert!((ALT_MIN - 1.0..=ALT_MAX + 1.0).contains(&agl), "{kind}: altitude {agl}");
            }
        }
    }
}
