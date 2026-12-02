//! Multi-node correlation and fusion of SquareHead bearings into tracks.
//!
//! Every target goes out as one track with one uid for as long as it lives:
//!
//! - **single**: one node's bearing. A bearing has no range, so the point sits
//!   at an assumed range (or the last fused range) along it.
//! - **fused**: bearings from two or more nodes, triangulated, then followed
//!   by a constant-velocity Kalman filter that takes each bearing as it
//!   arrives, corrected for the time sound takes to reach the node.
//!
//! What keeps ghosts out:
//!
//! - A candidate feeds at most one track, and a track takes at most one
//!   candidate per node.
//! - A bearing is matched against existing fused tracks first, in bearing
//!   space, against the filter's prediction. A bearing that fits a track whose
//!   slot for that node is taken is treated as a duplicate and not sent.
//! - Two unmatched candidates become a fused track only if each is the other's
//!   only plausible partner on its node (a third node can break a tie) and
//!   they keep agreeing for `confirm_s`. While pairing is ambiguous they stay
//!   single-node tracks: bearings, not invented points.
//! - A new candidate is held for `hold_s` before it goes out on its own, so a
//!   node joining a target another node already reports does not briefly
//!   create a second track (MEDUSA has no way to delete one).
//! - A track's uid does not depend on which candidates feed it. It is named
//!   after the candidate that started it and keeps that name from single to
//!   fused and back, and when a node re-detects the target under a new
//!   candidate id (a track whose candidates are gone lingers `coast_s` for
//!   that).
//! - Fused tracks that turn out to be the same target are merged.

use crate::config::{BearingCfg, CueCfg, FuseCfg, RangeCfg};
use crate::geo::{self, Llh};
use crate::translate::{Event, SensorPose, Source, Track, uid};
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

/// Speed of sound in air at about 20 C, m/s.
const SOUND_MPS: f64 = 343.0;
/// White acceleration noise of the constant-velocity filter, m^2/s^3.
const ACCEL_PSD: f64 = 4.0;
/// 99.9 % chi-square gates by degrees of freedom (1..=8).
const CHI2: [f64; 8] = [10.83, 13.82, 16.27, 18.47, 20.52, 22.46, 24.32, 26.12];
/// Unambiguous pairings needed, besides `confirm_s`, before two candidates fuse.
const MIN_HITS: u32 = 3;
/// When a candidate has several plausible partners on one node, the best must
/// fit this much better (chi-square) than the next: a likelihood ratio of 100.
const CLEAR_WIN: f64 = 9.2;
/// A third node's bearing backs a pairing only if all three fit within the
/// 95 % gate (3 degrees of freedom), stricter than the gate for pairing itself.
const BACKING_CHI2: f64 = 7.81;
/// Consecutive gate misses before a candidate is cut loose from its track.
const MAX_MISSES: u32 = 3;
/// A candidate with no update for this long is dropped (missed removal, lost node).
const CANDIDATE_TIMEOUT_S: f64 = 5.0;

type Key = (String, String);
type V3 = [f64; 3];
type M3 = [[f64; 3]; 3];
type M6 = [[f64; 6]; 6];

/// One node's bearing to one candidate.
#[derive(Debug, Clone)]
pub struct Bearing {
    pub node: String,
    pub detector: String,
    pub candidate: String,
    /// Detection time, node clock.
    pub time: DateTime<Utc>,
    /// Arrival time, local clock. Drives holds and timeouts.
    pub recv: DateTime<Utc>,
    pub sensor: Llh,
    /// True azimuth (clockwise from north) and elevation above horizon.
    pub az_deg: f64,
    pub el_deg: f64,
    pub rel_az_deg: f64,
    pub rel_el_deg: f64,
    pub confidence: f64,
    /// Present on CandidateAdded only.
    pub threshold: Option<f64>,
}

struct Cand {
    b: Bearing,
    /// Sensor position, ENU metres about the fuser origin.
    s: V3,
    track: Option<u64>,
    /// Fused track this candidate last fed, kept for re-forming it.
    prev: Option<u64>,
    /// Local time it last became free (not feeding a track), for `hold_s`.
    free_since: DateTime<Utc>,
    misses: u32,
}

#[derive(Clone)]
struct Kf {
    /// Node clock time of the state.
    t: DateTime<Utc>,
    /// ENU position (m) and velocity (m/s) about the fuser origin.
    x: [f64; 6],
    p: M6,
}

struct Trk {
    uid: String,
    /// Node name to the candidate it feeds this track with.
    members: BTreeMap<String, Key>,
    /// Present while fused.
    kf: Option<Kf>,
    /// Single tracks that were fused: slant range from the node at the last fix.
    range_hint: Option<f64>,
    /// Single tracks: the member's latest bearing, kept after the candidate
    /// goes so a re-detection on the same node can take the track over.
    last_bearing: Option<Bearing>,
    /// Local time each node last fed the track.
    heard: BTreeMap<String, DateTime<Utc>>,
    last_update: DateTime<Utc>,
    /// Last local time two or more nodes fed the track within `window_s`.
    last_multi: DateTime<Utc>,
    last_out: Option<DateTime<Utc>>,
    published: bool,
    /// Motion estimate (ENU position and velocity): the fused filter while
    /// fused; while single, a filter fed with the bearing placed at the
    /// carried altitude (or the band). Survives revert, so a track keeps its
    /// course and speed when it drops to one array.
    est: Option<Kf>,
    /// Single tracks: how `est` was last placed ("altitude" or "band") and
    /// the heights above ground (lo, hi) used.
    est_src: Option<(&'static str, [f64; 2])>,
    /// Height above ground from the last fix: (metres, 1-sigma, local time).
    alt: Option<(f64, f64, DateTime<Utc>)>,
}

/// A track that went out of view, kept `rejoin_s` so a new detection where
/// it should be by now (any array) continues it under the same uid.
struct Memory {
    uid: String,
    est: Kf,
    alt: Option<(f64, f64, DateTime<Utc>)>,
    gone: DateTime<Utc>,
}

struct Pair {
    first: DateTime<Utc>,
    last: DateTime<Utc>,
    hits: u32,
}

struct Tri {
    p: V3,
    cov: M3,
}

enum Join {
    Joined,
    /// Fits a fused track that already has a candidate from this node.
    Explained,
    None,
}

pub struct Fuser {
    cfg: FuseCfg,
    noise: BearingCfg,
    vol: CueCfg,
    assumed_m: f64,
    ce_m: f64,
    range: RangeCfg,
    /// The arrays' range models, for single-array range.
    models: crate::range::Models,
    /// Ground heights, for the altitude band.
    ground: crate::terrain::Ground,
    origin: Option<Llh>,
    cands: BTreeMap<Key, Cand>,
    tracks: BTreeMap<u64, Trk>,
    next_id: u64,
    pairs: BTreeMap<(Key, Key), Pair>,
    memory: Vec<Memory>,
}

fn secs(a: DateTime<Utc>, b: DateTime<Utc>) -> f64 {
    (a - b).as_seconds_f64()
}

impl Fuser {
    pub fn new(cfg: FuseCfg, noise: BearingCfg, vol: CueCfg, range: &RangeCfg, ground: crate::terrain::Ground) -> Self {
        Self {
            cfg,
            noise,
            vol,
            assumed_m: range.assumed_m,
            ce_m: range.ce_m,
            range: range.clone(),
            models: crate::range::Models::default(),
            ground,
            origin: None,
            cands: BTreeMap::new(),
            tracks: BTreeMap::new(),
            next_id: 0,
            pairs: BTreeMap::new(),
            memory: Vec::new(),
        }
    }

    /// The latest range model from one node's detector.
    pub fn set_range_model(&mut self, node: &str, detector: &str, recv: DateTime<Utc>, m: crate::range::Model) {
        self.models.set(node, detector, recv, m);
    }

    /// Take one candidate update. Returns track output (throttled per track)
    /// and drops of tracks it made redundant.
    pub fn bearing(&mut self, b: Bearing) -> Vec<Event> {
        let origin = *self.origin.get_or_insert(b.sensor);
        let now = b.recv;
        let key: Key = (b.node.clone(), b.candidate.clone());
        let s = geo::enu(origin, b.sensor);
        match self.cands.get_mut(&key) {
            Some(c) => {
                c.b = b;
                c.s = s;
            }
            None => {
                let c = Cand { b, s, track: None, prev: None, free_since: now, misses: 0 };
                self.cands.insert(key.clone(), c);
            }
        }

        let mut out = Vec::new();
        let mut force = false;
        if let Some(tid) = self.fused_track_of(&key) {
            self.update_member(tid, &key, now);
        }
        if self.fused_track_of(&key).is_none() {
            force = match self.join(&key, now, &mut out) {
                Join::Joined => true,
                Join::Explained => false,
                Join::None => self.pair(&key, now, &mut out) || self.adopt(&key, now) || self.single(&key, now),
            };
        }
        let c = &self.cands[&key];
        if let Some(tid) = c.track
            && let Some(trk) = self.tracks.get_mut(&tid)
        {
            if trk.kf.is_none() {
                trk.last_update = now;
                trk.heard.insert(key.0.clone(), now);
                trk.last_bearing = Some(c.b.clone());
            }
            self.motion(tid, &key, now);
            self.emit(tid, now, force, &mut out);
        }
        out
    }

    /// The node reported the candidate gone.
    pub fn remove(&mut self, node: &str, candidate: &str) -> Vec<Event> {
        let mut out = Vec::new();
        self.drop_candidate(&(node.to_string(), candidate.to_string()), &mut out);
        out
    }

    /// Time out candidates and tracks, revert fused tracks that only one node
    /// still hears, merge duplicates. `now` is the local clock.
    pub fn tick(&mut self, now: DateTime<Utc>) -> Vec<Event> {
        let mut out = Vec::new();
        let stale: Vec<Key> =
            self.cands.iter().filter(|(_, c)| secs(now, c.b.recv) > CANDIDATE_TIMEOUT_S).map(|(k, _)| k.clone()).collect();
        for k in stale {
            self.drop_candidate(&k, &mut out);
        }

        let ids: Vec<u64> = self.tracks.keys().copied().collect();
        for tid in ids {
            let Some(trk) = self.tracks.get(&tid) else { continue };
            let idle = secs(now, trk.last_update) > self.cfg.coast_s;
            if trk.kf.is_none() {
                if idle && trk.members.is_empty() {
                    self.remember(tid);
                    self.delete_track(tid, &mut out);
                }
            } else if idle {
                self.remember(tid);
                self.delete_track(tid, &mut out);
            } else if secs(now, trk.last_multi) > self.cfg.coast_s {
                self.revert(tid, now, &mut out);
            }
        }
        self.merge_duplicates(now, &mut out);
        let keep = self.cfg.rejoin_s;
        self.memory.retain(|m| secs(now, m.gone) <= keep);
        let window = self.cfg.window_s;
        self.pairs.retain(|_, p| secs(now, p.last) <= window);
        out
    }

    fn fused_track_of(&self, key: &Key) -> Option<u64> {
        let tid = self.cands.get(key)?.track?;
        self.tracks.get(&tid)?.kf.as_ref().map(|_| tid)
    }

    fn single_track_of(&self, key: &Key) -> Option<u64> {
        let tid = self.cands.get(key)?.track?;
        self.tracks.get(&tid)?.kf.is_none().then_some(tid)
    }

    /// Furthest a bearing's time may be from a track's and still update it.
    fn max_dt(&self) -> f64 {
        self.cfg.coast_s + self.cfg.window_s
    }

    /// Whether a fused track's position is within hearing of a node at `s`
    /// (the same 1.5 x max range bound as for a new fix). Far off, a bearing
    /// sweeps past many places and its angular gate means little: with 15 deg
    /// of elevation error a ray from 2 km away can pass through any track.
    fn reachable(&self, kf: &Kf, s: V3) -> bool {
        norm(sub([kf.x[0], kf.x[1], kf.x[2]], s)) <= self.vol.max_range_m * 1.5
    }

    fn is_live(&self, key: &Key, now: DateTime<Utc>) -> bool {
        self.cands.get(key).is_some_and(|c| secs(now, c.b.recv) <= self.cfg.window_s)
    }

    fn update_member(&mut self, tid: u64, key: &Key, now: DateTime<Utc>) {
        let max_dt = self.max_dt();
        let c = &self.cands[key];
        let reach = self.tracks[&tid].kf.as_ref().is_some_and(|kf| self.reachable(kf, c.s));
        let trk = self.tracks.get_mut(&tid).expect("member's track exists");
        let inn = trk.kf.as_ref().filter(|_| reach).and_then(|kf| innovate(kf, &c.b, c.s, &self.noise, max_dt));
        match inn {
            Some(inn) if inn.d2 <= CHI2[1] => {
                trk.kf = Some(inn.apply());
                heard(trk, &key.0, now, self.cfg.window_s);
                self.cands.get_mut(key).expect("candidate exists").misses = 0;
            }
            _ => {
                let c = self.cands.get_mut(key).expect("candidate exists");
                c.misses += 1;
                if c.misses >= MAX_MISSES {
                    c.track = None;
                    c.prev = Some(tid);
                    c.free_since = now;
                    c.misses = 0;
                    trk.members.remove(&key.0);
                }
            }
        }
    }

    /// Match a candidate not feeding a fused track against the fused tracks.
    fn join(&mut self, key: &Key, now: DateTime<Utc>, out: &mut Vec<Event>) -> Join {
        let c = &self.cands[key];
        let mut best: Option<(u64, Innov)> = None;
        let mut explained = false;
        for (&tid, trk) in &self.tracks {
            let Some(inn) = trk
                .kf
                .as_ref()
                .filter(|kf| self.reachable(kf, c.s))
                .and_then(|kf| innovate(kf, &c.b, c.s, &self.noise, self.max_dt()))
            else {
                continue;
            };
            if inn.d2 > CHI2[1] {
                continue;
            }
            explained = true;
            if trk.members.get(&key.0).is_some_and(|m| m != key && self.is_live(m, now)) {
                continue;
            }
            if best.as_ref().is_none_or(|(_, b)| inn.d2 < b.d2) {
                best = Some((tid, inn));
            }
        }
        if let Some((tid, inn)) = best {
            self.leave_single(key, out);
            let trk = self.tracks.get_mut(&tid).expect("track exists");
            if let Some(old) = trk.members.insert(key.0.clone(), key.clone())
                && let Some(oc) = self.cands.get_mut(&old)
            {
                oc.track = None;
                oc.free_since = now;
            }
            trk.kf = Some(inn.apply());
            heard(trk, &key.0, now, self.cfg.window_s);
            let c = self.cands.get_mut(key).expect("candidate exists");
            c.track = Some(tid);
            c.misses = 0;
            self.forget_pairs(key);
            return Join::Joined;
        }
        if explained {
            self.leave_single(key, out);
            self.cands.get_mut(key).expect("candidate exists").free_since = now;
            return Join::Explained;
        }
        Join::None
    }

    /// Gather pairing evidence for a candidate against other nodes' free
    /// candidates; fuse when a pair is confirmed. True if a track was fused.
    fn pair(&mut self, key: &Key, now: DateTime<Utc>, out: &mut Vec<Event>) -> bool {
        let mut nodes: Vec<String> = self.cands.keys().map(|k| k.0.clone()).filter(|n| *n != key.0).collect();
        nodes.dedup();
        let mut confirmed = None;
        for node in nodes {
            let hit = self.partner(key, &node, now).filter(|o| self.partner(o, &key.0, now).as_ref() == Some(key));
            self.pairs.retain(|(a, b), _| {
                let other = if a == key { b } else if b == key { a } else { return true };
                other.0 != node || Some(other) == hit.as_ref()
            });
            let Some(o) = hit else { continue };
            let p = self.pairs.entry(pair_key(key, &o)).or_insert(Pair { first: now, last: now, hits: 0 });
            if secs(now, p.last) > self.cfg.window_s {
                *p = Pair { first: now, last: now, hits: 0 };
            }
            p.hits += 1;
            p.last = now;
            if confirmed.is_none() && p.hits >= MIN_HITS && secs(p.last, p.first) >= self.cfg.confirm_s {
                confirmed = Some(o);
            }
        }
        match confirmed {
            Some(o) => self.fuse(key, &o, now, out),
            None => false,
        }
    }

    /// Free, live candidates on `node`: not feeding a fused track.
    fn eligible(&self, node: &str, now: DateTime<Utc>) -> Vec<&Key> {
        self.cands
            .keys()
            .filter(|k| k.0 == node && self.is_live(k, now) && self.fused_track_of(k).is_none())
            .collect()
    }

    /// The one candidate on `node` that `key` can pair with: the only plausible
    /// one, or one that clearly fits best. Fits backed by a third node's
    /// bearing rank above pairs without one.
    fn partner(&self, key: &Key, node: &str, now: DateTime<Utc>) -> Option<Key> {
        let mut thirds: Vec<&str> = self.cands.keys().map(|k| k.0.as_str()).filter(|n| *n != key.0 && *n != node).collect();
        thirds.dedup();
        let mut fits: Vec<(bool, f64, &Key)> = Vec::new();
        for o in self.eligible(node, now) {
            let Some((_, pair)) = self.triangulate(&[key, o]) else { continue };
            let backed = thirds
                .iter()
                .flat_map(|n| self.eligible(n, now))
                .filter_map(|c| self.triangulate(&[key, o, c]).map(|(_, chi2)| chi2))
                .filter(|chi2| *chi2 <= BACKING_CHI2)
                .fold(f64::INFINITY, f64::min);
            fits.push(if backed.is_finite() { (true, backed, o) } else { (false, pair, o) });
        }
        fits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
        match fits.as_slice() {
            [] => None,
            [(_, _, only)] => Some((*only).clone()),
            [best, next, ..] => {
                let clear = (best.0 && !next.0) || next.1 - best.1 >= CLEAR_WIN;
                clear.then(|| best.2.clone())
            }
        }
    }

    /// Make one fused track out of two confirmed candidates. Reuses a track one
    /// of them already went out under, so the target keeps its uid.
    fn fuse(&mut self, a: &Key, b: &Key, now: DateTime<Utc>, out: &mut Vec<Event>) -> bool {
        let Some((tri, _)) = self.triangulate(&[a, b]) else { return false };
        let mut options: Vec<u64> = [a, b].iter().filter_map(|k| self.single_track_of(k)).collect();
        let t = self.cands[a].b.time.max(self.cands[b].b.time);
        for k in [a, b] {
            let Some(prev) = self.cands[k].prev else { continue };
            let reusable = self.tracks.get(&prev).is_some_and(|tr| {
                tr.members.values().all(|m| m == a || m == b || !self.is_live(m, now))
                    && tr.kf.as_ref().is_some_and(|kf| {
                        let mut kf = kf.clone();
                        predict(&mut kf, t);
                        close(&kf, tri.p, tri.cov)
                    })
            });
            if reusable && !options.contains(&prev) {
                options.push(prev);
            }
        }
        options.sort_by_key(|id| (!self.tracks[id].published, *id));
        let tid = match options.first() {
            Some(&id) => id,
            None => {
                let first = if self.cands[b].free_since < self.cands[a].free_since { b } else { a };
                let uid = self.fresh_uid(uid(&first.0, &first.1));
                self.new_track(uid, now)
            }
        };
        for &other in options.iter().skip(1) {
            self.delete_track(other, out);
        }
        if let Some(old) = self.tracks.get(&tid) {
            for m in old.members.values().filter(|m| *m != a && *m != b) {
                if let Some(c) = self.cands.get_mut(m) {
                    c.track = None;
                    c.free_since = now;
                }
            }
        }

        let sv = self.cfg.target_speed_mps.powi(2);
        let mut p = [[0.0; 6]; 6];
        for i in 0..3 {
            for j in 0..3 {
                p[i][j] = tri.cov[i][j];
            }
            p[i + 3][i + 3] = sv;
        }
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        trk.kf = Some(Kf { t, x: [tri.p[0], tri.p[1], tri.p[2], 0.0, 0.0, 0.0], p });
        trk.range_hint = None;
        trk.members = [a, b].iter().map(|k| (k.0.clone(), (*k).clone())).collect();
        trk.heard = [a, b].iter().map(|k| (k.0.clone(), now)).collect();
        trk.last_update = now;
        trk.last_multi = now;
        for k in [a, b] {
            let c = self.cands.get_mut(k).expect("candidate exists");
            c.track = Some(tid);
            c.misses = 0;
            self.forget_pairs(k);
        }
        true
    }

    /// A node that loses a candidate often hears the target again under a new
    /// id. A free candidate takes over its node's orphaned single-node track if
    /// its bearing is where the old one pointed, allowing for movement since.
    fn adopt(&mut self, key: &Key, now: DateTime<Utc>) -> bool {
        let c = &self.cands[key];
        if c.track.is_some() {
            return false;
        }
        let mut best: Option<(f64, u64)> = None;
        for (&tid, trk) in &self.tracks {
            if trk.kf.is_some() || !trk.members.is_empty() {
                continue;
            }
            let Some(last) = trk.last_bearing.as_ref().filter(|l| l.node == key.0) else { continue };
            let d2 = self.bearing_gap(last, &c.b, trk.range_hint.unwrap_or(self.assumed_m));
            if d2 <= CHI2[1] && best.is_none_or(|(b, _)| d2 < b) {
                best = Some((d2, tid));
            }
        }
        let Some((_, tid)) = best else { return false };
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        trk.members.insert(key.0.clone(), key.clone());
        trk.last_update = now;
        self.cands.get_mut(key).expect("candidate exists").track = Some(tid);
        true
    }

    /// Chi-square distance between two bearings from one node, `range_m` away,
    /// allowing for the target moving at `target_speed_mps` in between.
    fn bearing_gap(&self, a: &Bearing, b: &Bearing, range_m: f64) -> f64 {
        let el = b.el_deg;
        let drift = (self.cfg.target_speed_mps * secs(b.time, a.time).abs() / range_m.max(1.0)).atan();
        let az_var = 2.0 * self.noise.azimuth_sigma.at(el).to_radians().powi(2) + (drift / el.to_radians().cos().max(0.1)).powi(2);
        let el_var = 2.0 * self.noise.elevation_sigma.at(el).to_radians().powi(2) + drift.powi(2);
        wrap_pi((b.az_deg - a.az_deg).to_radians()).powi(2) / az_var + (b.el_deg - a.el_deg).to_radians().powi(2) / el_var
    }

    /// Give a candidate nobody explained its own single-node track once it has
    /// waited `hold_s`. True if one was made.
    fn single(&mut self, key: &Key, now: DateTime<Utc>) -> bool {
        let c = &self.cands[key];
        if c.track.is_some() || secs(now, c.free_since) < self.cfg.hold_s {
            return false;
        }
        // The array reporting a drone it already has a track for a second time.
        if self.duplicate_on_node(key) || self.explained_elsewhere(key, now) {
            return false;
        }
        // Hand-off: a single track nobody hears any more, on any array, whose
        // predicted position this bearing passes through.
        if let Some(tid) = self.handoff(key) {
            let trk = self.tracks.get_mut(&tid).expect("track exists");
            trk.members.insert(key.0.clone(), key.clone());
            trk.last_update = now;
            self.cands.get_mut(key).expect("candidate exists").track = Some(tid);
            return true;
        }
        let mem = self.recall(key);
        let base = mem.as_ref().map(|m| m.uid.clone()).unwrap_or_else(|| uid(&key.0, &key.1));
        let uid = self.fresh_uid(base);
        let tid = self.new_track(uid, now);
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        trk.members.insert(key.0.clone(), key.clone());
        if let Some(m) = mem {
            trk.est = Some(m.est);
            trk.alt = m.alt;
        }
        self.cands.get_mut(key).expect("candidate exists").track = Some(tid);
        true
    }

    /// A lost track's motion, kept for `rejoin_s` (see Memory).
    fn remember(&mut self, tid: u64) {
        let trk = &self.tracks[&tid];
        if let (true, Some(est)) = (trk.published, trk.est.clone()) {
            self.memory.push(Memory { uid: trk.uid.clone(), est, alt: trk.alt, gone: trk.last_update });
        }
    }

    /// Chi-square distance between a bearing and where a motion estimate puts
    /// the target at the bearing's time, its uncertainty grown since.
    fn predicted_gap(&self, est: &Kf, c: &Cand) -> (f64, Kf) {
        let mut kf = est.clone();
        predict(&mut kf, c.b.time);
        let d = sub([kf.x[0], kf.x[1], kf.x[2]], c.s);
        let r = norm(d).max(1.0);
        let az = d[0].atan2(d[1]);
        let el = d[2].atan2(d[0].hypot(d[1]));
        let sigma = ((kf.p[0][0] + kf.p[1][1] + kf.p[2][2]) / 3.0).max(0.0).sqrt();
        let ang = (sigma / r).atan();
        let az_var = self.noise.azimuth_sigma.at(c.b.el_deg).to_radians().powi(2) + (ang / el.cos().max(0.1)).powi(2);
        let el_var = self.noise.elevation_sigma.at(c.b.el_deg).to_radians().powi(2) + ang.powi(2);
        let d2 = wrap_pi(c.b.az_deg.to_radians() - az).powi(2) / az_var + (c.b.el_deg.to_radians() - el).powi(2) / el_var;
        (d2, kf)
    }

    fn duplicate_on_node(&self, key: &Key) -> bool {
        let c = &self.cands[key];
        self.tracks.values().any(|t| {
            t.members.get(&key.0).filter(|m| *m != key).and_then(|m| self.cands.get(m)).is_some_and(|o| {
                let r = t.est.as_ref().map(|kf| norm(sub([kf.x[0], kf.x[1], kf.x[2]], o.s))).unwrap_or(self.assumed_m);
                self.bearing_gap(&o.b, &c.b, r) <= CHI2[1]
            })
        })
    }

    /// A live track with no candidate from this node whose predicted position
    /// this bearing passes through: the same target, not a new one (another
    /// array's view, or this array dropping out of a fix it was part of). It
    /// stays free and can pair back into a fix.
    fn explained_elsewhere(&self, key: &Key, now: DateTime<Utc>) -> bool {
        let c = &self.cands[key];
        self.tracks.values().any(|t| {
            secs(now, t.last_update) <= self.cfg.coast_s
                && !t.members.get(&key.0).is_some_and(|m| self.cands.contains_key(m))
                && !t.members.is_empty()
                && t.est.as_ref().is_some_and(|e| self.predicted_gap(e, c).0 <= CHI2[1])
        })
    }

    fn handoff(&self, key: &Key) -> Option<u64> {
        let c = &self.cands[key];
        self.tracks
            .iter()
            .filter(|(_, t)| t.kf.is_none() && t.members.is_empty() && t.published)
            .filter_map(|(&tid, t)| Some((self.predicted_gap(t.est.as_ref()?, c).0, tid)))
            .filter(|(d2, _)| *d2 <= CHI2[1])
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, tid)| tid)
    }

    fn recall(&mut self, key: &Key) -> Option<Memory> {
        let c = &self.cands[key];
        let best = self
            .memory
            .iter()
            .enumerate()
            .filter(|(_, m)| !self.tracks.values().any(|t| t.uid == m.uid))
            .map(|(i, m)| (self.predicted_gap(&m.est, c).0, i))
            .filter(|(d2, _)| *d2 <= CHI2[1])
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let mut m = self.memory.swap_remove(best.1);
        m.est = self.predicted_gap(&m.est, c).1;
        self.memory.retain(|o| o.uid != m.uid);
        Some(m)
    }

    /// Heights above ground a single-array target is taken to be between:
    /// the last fix's altitude while recent (widening with time), else the band.
    fn alt_window(&self, trk: &Trk, now: DateTime<Utc>) -> Option<(&'static str, f64, f64)> {
        let band = self.vol.band_agl_m;
        if let Some((agl, sig, t)) = trk.alt {
            let age = secs(now, t).max(0.0);
            let s = sig + self.cfg.alt_drift_mps * age;
            let (lo, hi) = ((agl - 2.0 * s).max(1.0), agl + 2.0 * s);
            let narrower = band.is_none_or(|[blo, bhi]| hi - lo < bhi - blo);
            if age <= self.cfg.alt_carry_s && narrower {
                return Some(("altitude", lo, hi));
            }
        }
        band.map(|[lo, hi]| ("band", lo, hi))
    }

    /// Keep the track's motion estimate up to date: the fused filter while
    /// fused (and its altitude, to carry); while single, the bearing placed
    /// in the altitude window, as a 3D point with a long error along the
    /// bearing and a short one across it.
    fn motion(&mut self, tid: u64, key: &Key, now: DateTime<Utc>) {
        let Some(origin) = self.origin else { return };
        let trk = &self.tracks[&tid];
        if let Some(kf) = trk.kf.clone() {
            let (lat, lon, hae) = geo::from_enu(origin, [kf.x[0], kf.x[1], kf.x[2]]);
            let g = self.ground.terrain_at(lat, lon);
            let trk = self.tracks.get_mut(&tid).expect("track exists");
            if let Some(g) = g {
                trk.alt = Some((hae - g, kf.p[2][2].max(0.0).sqrt().max(5.0), now));
            }
            trk.est = Some(kf);
            trk.est_src = None;
            return;
        }
        let Some(c) = self.cands.get(key) else { return };
        let b = c.b.clone();
        let Some((src, lo, hi)) = self.alt_window(trk, now) else { return };
        let Some((r0, rm, r1)) =
            crate::terrain::band(&self.ground, b.sensor, b.az_deg, b.el_deg, self.vol.min_range_m, self.vol.max_range_m, lo, hi)
        else {
            return;
        };
        let z = geo::enu(origin, geo::project(b.sensor.0, b.sensor.1, b.sensor.2, b.az_deg, b.el_deg, rm));
        let d = sub(z, c.s);
        let n = norm(d).max(1.0);
        let u = [d[0] / n, d[1] / n, d[2] / n];
        let el = b.el_deg.to_radians();
        let az_s = self.noise.azimuth_sigma.at(b.el_deg).to_radians();
        let el_s = self.noise.elevation_sigma.at(b.el_deg).to_radians();
        let along = ((r1 - r0) / 4.0).hypot(rm * el_s / el.tan().abs().max(0.05)).max(5.0);
        let across = (rm * az_s).max(2.0);
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                let uu = u[i] * u[j];
                r[i][j] = along * along * uu + across * across * (if i == j { 1.0 } else { 0.0 } - uu);
            }
        }
        let vmax = self.cfg.max_speed_mps;
        let rejoin = self.cfg.rejoin_s;
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        match &mut trk.est {
            Some(kf) if secs(b.time, kf.t) < rejoin => {
                predict(kf, b.time);
                pos_update(kf, z, r);
            }
            _ => {
                let mut p = [[0.0; 6]; 6];
                for i in 0..3 {
                    for j in 0..3 {
                        p[i][j] = r[i][j];
                    }
                    p[i + 3][i + 3] = (vmax / 3.0).powi(2);
                }
                trk.est = Some(Kf { t: b.time, x: [z[0], z[1], z[2], 0.0, 0.0, 0.0], p });
            }
        }
        if let Some(kf) = &mut trk.est {
            let v = norm([kf.x[3], kf.x[4], kf.x[5]]);
            if v > vmax {
                for i in 3..6 {
                    kf.x[i] *= vmax / v;
                }
            }
        }
        trk.est_src = Some((src, [lo, hi]));
    }

    /// Fused track only one node still hears: back to a single-node track on
    /// that node's candidate, same uid, pointing at the last fused range.
    fn revert(&mut self, tid: u64, now: DateTime<Utc>, out: &mut Vec<Event>) {
        let trk = &self.tracks[&tid];
        let keep = trk.members.values().filter(|m| self.cands.contains_key(*m)).max_by_key(|m| self.cands[*m].b.recv).cloned();
        let Some(keep) = keep else { return };
        let range = trk.kf.as_ref().map(|kf| norm(sub([kf.x[0], kf.x[1], kf.x[2]], self.cands[&keep].s)));
        for m in trk.members.values().filter(|m| **m != keep).cloned().collect::<Vec<_>>() {
            if let Some(c) = self.cands.get_mut(&m) {
                c.track = None;
                c.prev = Some(tid);
                c.free_since = now;
            }
        }
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        trk.members = BTreeMap::from([(keep.0.clone(), keep.clone())]);
        trk.kf = None;
        trk.range_hint = range;
        self.cands.get_mut(&keep).expect("candidate exists").prev = Some(tid);
        self.emit(tid, now, true, out);
    }

    /// Two fused tracks whose positions agree, with no node hearing them as
    /// two candidates, are one target: keep the one already sent.
    fn merge_duplicates(&mut self, now: DateTime<Utc>, out: &mut Vec<Event>) {
        let ids: Vec<u64> = self.tracks.iter().filter(|(_, t)| t.kf.is_some()).map(|(id, _)| *id).collect();
        for (i, &a) in ids.iter().enumerate() {
            for &b in &ids[i + 1..] {
                let (Some(ta), Some(tb)) = (self.tracks.get(&a), self.tracks.get(&b)) else { continue };
                let clash = ta.members.iter().any(|(n, m)| {
                    self.is_live(m, now) && tb.members.get(n).is_some_and(|o| o != m && self.is_live(o, now))
                });
                if clash || !same_place(ta.kf.as_ref().expect("fused"), tb.kf.as_ref().expect("fused")) {
                    continue;
                }
                let (keep, gone) = if !ta.published && tb.published { (b, a) } else { (a, b) };
                let gone_trk = self.tracks.get_mut(&gone).expect("track exists");
                let moved = std::mem::take(&mut gone_trk.members);
                let gone_heard = gone_trk.heard.clone();
                for (n, m) in moved {
                    let holder = self.tracks[&keep].members.get(&n).cloned();
                    let (loser, winner) = match holder {
                        Some(o) if o != m && self.is_live(&o, now) => (Some(m), None),
                        Some(o) if o != m => (Some(o), Some(m)),
                        _ => (None, Some(m)),
                    };
                    if let Some(c) = loser.and_then(|l| self.cands.get_mut(&l)) {
                        c.track = None;
                        c.free_since = now;
                    }
                    if let Some(m) = winner {
                        let k = self.tracks.get_mut(&keep).expect("track exists");
                        k.members.insert(n.clone(), m.clone());
                        if let Some(&t) = gone_heard.get(&n) {
                            k.heard.insert(n.clone(), t);
                        }
                        if let Some(c) = self.cands.get_mut(&m) {
                            c.track = Some(keep);
                        }
                    }
                }
                self.delete_track(gone, out);
            }
        }
    }

    fn emit(&mut self, tid: u64, now: DateTime<Utc>, force: bool, out: &mut Vec<Event>) {
        let Some(trk) = self.tracks.get(&tid) else { return };
        if !force && trk.last_out.is_some_and(|t| secs(now, t) < self.cfg.interval_s) {
            return;
        }
        let Some(track) = self.render(trk) else { return };
        out.push(Event::Track(Box::new(track)));
        let trk = self.tracks.get_mut(&tid).expect("track exists");
        trk.last_out = Some(now);
        trk.published = true;
    }

    fn render(&self, trk: &Trk) -> Option<Track> {
        let origin = self.origin?;
        let members: Vec<&Cand> = trk.members.values().filter_map(|k| self.cands.get(k)).collect();
        let first = members.first()?;
        Some(match &trk.kf {
            Some(kf) => {
                let p = [kf.x[0], kf.x[1], kf.x[2]];
                let (lat, lon, hae) = geo::from_enu(origin, p);
                let (a, b, d) = (kf.p[0][0], kf.p[0][1], kf.p[1][1]);
                let major = (a + d) / 2.0 + (((a - d) / 2.0).powi(2) + b * b).sqrt();
                let (ve, vn) = (kf.x[3], kf.x[4]);
                Track {
                    uid: trk.uid.clone(),
                    kind: "fused",
                    time: kf.t,
                    lat,
                    lon,
                    hae,
                    ce_m: major.sqrt(),
                    le_m: kf.p[2][2].sqrt(),
                    course_deg: Some(ve.atan2(vn).to_degrees().rem_euclid(360.0)),
                    speed_mps: Some(ve.hypot(vn)),
                    range_source: "triangulated",
                    range_max_m: None,
                    band_agl_m: None,
                    confidence: members.iter().map(|c| c.b.confidence).fold(0.0, f64::max),
                    sources: members.iter().map(|c| self.source(c, norm(sub(p, c.s)))).collect(),
                }
            }
            None if trk.est.is_some() && trk.est_src.is_some() => {
                let kf = trk.est.as_ref().expect("est");
                let (src, agl) = trk.est_src.expect("est_src");
                let p = [kf.x[0], kf.x[1], kf.x[2]];
                let (lat, lon, hae) = geo::from_enu(origin, p);
                let (a, b, d) = (kf.p[0][0], kf.p[0][1], kf.p[1][1]);
                let major = (a + d) / 2.0 + (((a - d) / 2.0).powi(2) + b * b).sqrt();
                let (ve, vn) = (kf.x[3], kf.x[4]);
                Track {
                    uid: trk.uid.clone(),
                    kind: "single",
                    time: first.b.time,
                    lat,
                    lon,
                    hae,
                    ce_m: major.max(0.0).sqrt(),
                    le_m: kf.p[2][2].max(0.0).sqrt(),
                    course_deg: Some(ve.atan2(vn).to_degrees().rem_euclid(360.0)),
                    speed_mps: Some(ve.hypot(vn)),
                    range_source: src,
                    range_max_m: None,
                    band_agl_m: (src == "altitude").then_some(agl),
                    confidence: first.b.confidence,
                    sources: vec![self.source(first, norm(sub(p, first.s)))],
                }
            }
            None => {
                let b = &first.b;
                let el = b.el_deg.to_radians();
                // Range error is along the ray; its vertical share scales with sin(el).
                let assumed_le = |ce: f64| (ce * el.sin().abs()).max(10.0);
                // Altitude band: halfway up the stretch of bearing between the
                // band's heights above ground. Error: half the stretch along
                // the ray, and the bearing errors across it.
                let band = match (trk.range_hint, self.vol.band_agl_m) {
                    (None, Some([lo, hi])) => crate::terrain::band(
                        &self.ground,
                        b.sensor,
                        b.az_deg,
                        b.el_deg,
                        self.vol.min_range_m,
                        self.vol.max_range_m,
                        lo,
                        hi,
                    ),
                    _ => None,
                };
                let est = match trk.range_hint {
                    None if band.is_none() && self.range.use_estimate => {
                        self.models.lookup(&b.node, &b.detector, b.rel_az_deg, b.rel_el_deg, b.recv, self.range.max_age_s)
                    }
                    _ => None,
                };
                let (range, range_source, ce_m, le_m, range_max_m) = match (trk.range_hint, est) {
                    (Some(r), _) => (r, "last_fix", self.ce_m, assumed_le(self.ce_m), None),
                    (None, _) if band.is_some() => {
                        let (r0, r, r1) = band.expect("band");
                        let sr = ((r1 - r0) / 2.0).max(1.0);
                        let az_s = self.noise.azimuth_sigma.at(b.el_deg).to_radians();
                        let el_s = self.noise.elevation_sigma.at(b.el_deg).to_radians();
                        let ce = (sr * el.cos()).hypot(r * az_s).hypot(r * el.sin().abs() * el_s);
                        let le = (sr * el.sin()).hypot(r * el.cos() * el_s);
                        (r, "band", ce, le, None)
                    }
                    (None, Some(c)) => {
                        let r = c.distance_at(self.range.point_p);
                        let [hi, lo] = self.range.spread_p;
                        let sr = ((c.distance_at(lo) - c.distance_at(hi)).abs() / 2.0).max(1.0);
                        let az_s = self.noise.azimuth_sigma.at(b.el_deg).to_radians();
                        let el_s = self.noise.elevation_sigma.at(b.el_deg).to_radians();
                        // Range spread along the ray, azimuth error across it, and
                        // elevation error, split into horizontal and vertical. Near
                        // the horizon the elevation error dominates the altitude.
                        let ce = (sr * el.cos()).hypot(r * az_s).hypot(r * el.sin().abs() * el_s);
                        let le = (sr * el.sin()).hypot(r * el.cos() * el_s);
                        (r, "estimate", ce, le, Some(c.distance_at(self.range.max_p)))
                    }
                    (None, None) => (self.assumed_m, "assumed", self.ce_m, assumed_le(self.ce_m), None),
                };
                let (lat, lon, hae) = geo::project(b.sensor.0, b.sensor.1, b.sensor.2, b.az_deg, b.el_deg, range);
                Track {
                    uid: trk.uid.clone(),
                    kind: "single",
                    time: b.time,
                    lat,
                    lon,
                    hae,
                    ce_m,
                    le_m,
                    course_deg: None,
                    speed_mps: None,
                    range_source,
                    range_max_m,
                    band_agl_m: None,
                    confidence: b.confidence,
                    sources: vec![self.source(first, range)],
                }
            }
        })
    }

    fn source(&self, c: &Cand, range_m: f64) -> Source {
        let b = &c.b;
        Source {
            node: b.node.clone(),
            detector: b.detector.clone(),
            candidate: b.candidate.clone(),
            time: b.time,
            sensor: SensorPose { lat: b.sensor.0, lon: b.sensor.1, hae: b.sensor.2 },
            abs_azimuth_deg: b.az_deg,
            abs_elevation_deg: b.el_deg,
            rel_azimuth_deg: b.rel_az_deg,
            rel_elevation_deg: b.rel_el_deg,
            azimuth_sigma_deg: self.noise.azimuth_sigma.at(b.el_deg),
            elevation_sigma_deg: self.noise.elevation_sigma.at(b.el_deg),
            confidence: b.confidence,
            threshold: b.threshold,
            range_m,
        }
    }

    fn new_track(&mut self, uid: String, now: DateTime<Utc>) -> u64 {
        self.next_id += 1;
        let trk = Trk {
            uid,
            members: BTreeMap::new(),
            kf: None,
            range_hint: None,
            last_bearing: None,
            heard: BTreeMap::new(),
            last_update: now,
            last_multi: now,
            last_out: None,
            published: false,
            est: None,
            est_src: None,
            alt: None,
        };
        self.tracks.insert(self.next_id, trk);
        self.next_id
    }

    /// `base`, or `base-2`, `base-3`... if a live track already has it.
    fn fresh_uid(&self, base: String) -> String {
        let taken = |u: &str| self.tracks.values().any(|t| t.uid == u);
        if !taken(&base) {
            return base;
        }
        (2..).map(|n| format!("{base}-{n}")).find(|u| !taken(u)).expect("unbounded")
    }

    fn delete_track(&mut self, tid: u64, out: &mut Vec<Event>) {
        let Some(trk) = self.tracks.remove(&tid) else { return };
        for m in trk.members.values() {
            if let Some(c) = self.cands.get_mut(m)
                && c.track == Some(tid)
            {
                c.track = None;
            }
        }
        if trk.published {
            out.push(Event::Drop { uid: trk.uid });
        }
    }

    fn leave_single(&mut self, key: &Key, out: &mut Vec<Event>) {
        if let Some(tid) = self.single_track_of(key) {
            self.delete_track(tid, out);
        }
    }

    fn drop_candidate(&mut self, key: &Key, out: &mut Vec<Event>) {
        let Some(c) = self.cands.remove(key) else { return };
        self.forget_pairs(key);
        let Some(tid) = c.track else { return };
        let Some(trk) = self.tracks.get_mut(&tid) else { return };
        if trk.members.get(&key.0) == Some(key) {
            trk.members.remove(&key.0);
        }
        if trk.kf.is_none() && !trk.published {
            self.delete_track(tid, out);
        }
    }

    fn forget_pairs(&mut self, key: &Key) {
        self.pairs.retain(|(a, b), _| a != key && b != key);
    }

    /// Weighted least-squares fix from candidates on different nodes, with its
    /// chi-square, or None if their bearings disagree beyond the gate or the
    /// fix is implausible.
    fn triangulate(&self, keys: &[&Key]) -> Option<(Tri, f64)> {
        let cs: Vec<&Cand> = keys.iter().map(|k| self.cands.get(*k)).collect::<Option<_>>()?;
        let t0 = cs.iter().map(|c| c.b.time).min()?;
        let t1 = cs.iter().map(|c| c.b.time).max()?;
        if secs(t1, t0) > self.cfg.window_s {
            return None;
        }
        let rays: Vec<(V3, V3)> = cs.iter().map(|c| (c.s, geo::dir(c.b.az_deg, c.b.el_deg))).collect();
        let mut p = intersect(&rays)?;

        // A moving target is somewhere else for each node: the looks differ in
        // time, and sound from farther away is older. Widen the errors for it.
        let ranges: Vec<f64> = cs.iter().map(|c| norm(sub(p, c.s)).max(1.0)).collect();
        let spread = secs(t1, t0) + (ranges.iter().cloned().fold(0.0, f64::max) - ranges.iter().cloned().fold(f64::INFINITY, f64::min)) / SOUND_MPS;
        let slop_m = self.cfg.target_speed_mps * spread;
        let sig: Vec<[f64; 2]> = cs
            .iter()
            .zip(&ranges)
            .map(|(c, r)| {
                let extra = (slop_m / r).atan();
                let el = c.b.el_deg;
                [
                    self.noise.azimuth_sigma.at(el).to_radians().hypot(extra / el.to_radians().cos().max(0.1)),
                    self.noise.elevation_sigma.at(el).to_radians().hypot(extra),
                ]
            })
            .collect();

        for _ in 0..10 {
            let (a, g, _) = normal_equations(p, &cs, &sig)?;
            let dp = solve3(a, g)?;
            p = add(p, dp);
            if norm(dp) < 1e-3 {
                break;
            }
        }
        let (a, _, chi2) = normal_equations(p, &cs, &sig)?;
        let dof = 2 * cs.len() - 3;
        if chi2 > CHI2[dof.min(CHI2.len()) - 1] || !self.plausible(p, &cs) {
            return None;
        }
        Some((Tri { p, cov: inv3(a)? }, chi2))
    }

    fn plausible(&self, p: V3, cs: &[&Cand]) -> bool {
        cs.iter().all(|c| {
            let d = sub(p, c.s);
            let r = norm(d);
            dot(d, geo::dir(c.b.az_deg, c.b.el_deg)) > 0.0
                && r >= self.vol.min_range_m.min(10.0)
                && r <= self.vol.max_range_m * 1.5
                && d[2] <= self.vol.ceiling_m * 1.25
                && d[2] >= -self.vol.floor_m - 10.0
        })
    }
}

#[cfg(test)]
impl Fuser {
    /// Panics if candidates and tracks disagree about who feeds what.
    fn check(&self) {
        for (k, c) in &self.cands {
            if let Some(tid) = c.track {
                let t = self.tracks.get(&tid).unwrap_or_else(|| panic!("{k:?} points at missing track {tid}"));
                assert_eq!(t.members.get(&k.0), Some(k), "{k:?} is not a member of its track {}", t.uid);
            }
        }
        for (tid, t) in &self.tracks {
            for (n, k) in &t.members {
                assert_eq!(&k.0, n);
                let c = self.cands.get(k).unwrap_or_else(|| panic!("track {} holds missing {k:?}", t.uid));
                assert_eq!(c.track, Some(*tid), "track {} holds {k:?}, which points elsewhere", t.uid);
            }
            assert!(t.kf.is_some() || t.members.len() <= 1, "single track {} has {} members", t.uid, t.members.len());
        }
        let uids: std::collections::BTreeSet<&str> = self.tracks.values().map(|t| t.uid.as_str()).collect();
        assert_eq!(uids.len(), self.tracks.len(), "duplicate uids");
    }
}

fn pair_key(a: &Key, b: &Key) -> (Key, Key) {
    if a < b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }
}

fn heard(trk: &mut Trk, node: &str, now: DateTime<Utc>, window_s: f64) {
    trk.heard.insert(node.to_string(), now);
    trk.last_update = now;
    let members = &trk.members;
    if trk.heard.iter().filter(|(n, t)| members.contains_key(*n) && secs(now, **t) <= window_s).count() >= 2 {
        trk.last_multi = now;
    }
}

/// Two tracks' positions agree within the 99.9 % gate.
fn same_place(a: &Kf, b: &Kf) -> bool {
    let t = a.t.max(b.t);
    let (mut a, mut b) = (a.clone(), b.clone());
    predict(&mut a, t);
    predict(&mut b, t);
    let cov = [[b.p[0][0], b.p[0][1], b.p[0][2]], [b.p[1][0], b.p[1][1], b.p[1][2]], [b.p[2][0], b.p[2][1], b.p[2][2]]];
    close(&a, [b.x[0], b.x[1], b.x[2]], cov)
}

/// A track's position and a point with covariance `cov` agree within the
/// 99.9 % gate of their combined covariance.
fn close(kf: &Kf, p: V3, cov: M3) -> bool {
    let d = [kf.x[0] - p[0], kf.x[1] - p[1], kf.x[2] - p[2]];
    let mut s = cov;
    for (i, row) in s.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v += kf.p[i][j];
        }
    }
    solve3(s, d).is_some_and(|x| dot(d, x) <= CHI2[2])
}

/// Least-squares point closest to all rays (origin, unit direction). None
/// when they are near parallel.
fn intersect(rays: &[(V3, V3)]) -> Option<V3> {
    let mut a = [[0.0; 3]; 3];
    let mut v = [0.0; 3];
    for (o, d) in rays {
        for i in 0..3 {
            for j in 0..3 {
                let m = if i == j { 1.0 } else { 0.0 } - d[i] * d[j];
                a[i][j] += m;
                v[i] += m * o[j];
            }
        }
    }
    solve3(a, v)
}

/// Gauss-Newton normal equations of the angle residuals at `p`: (J'WJ, J'Wy, chi2).
fn normal_equations(p: V3, cs: &[&Cand], sig: &[[f64; 2]]) -> Option<(M3, V3, f64)> {
    let (mut a, mut g, mut chi2) = ([[0.0; 3]; 3], [0.0; 3], 0.0);
    for (c, s) in cs.iter().zip(sig) {
        let (az, el, j) = look_jacobian(sub(p, c.s))?;
        let y = [wrap_pi(c.b.az_deg.to_radians() - az), c.b.el_deg.to_radians() - el];
        for r in 0..2 {
            let w = 1.0 / (s[r] * s[r]);
            chi2 += w * y[r] * y[r];
            for m in 0..3 {
                g[m] += j[r][m] * w * y[r];
                for n in 0..3 {
                    a[m][n] += j[r][m] * w * j[r][n];
                }
            }
        }
    }
    Some((a, g, chi2))
}

/// Azimuth and elevation (radians) of ENU vector `d`, with their Jacobian.
fn look_jacobian(d: V3) -> Option<(f64, f64, [[f64; 3]; 2])> {
    let rho2 = d[0] * d[0] + d[1] * d[1];
    let rho = rho2.sqrt();
    let r2 = rho2 + d[2] * d[2];
    if rho < 1e-3 {
        return None;
    }
    let j = [
        [d[1] / rho2, -d[0] / rho2, 0.0],
        [-d[0] * d[2] / (r2 * rho), -d[1] * d[2] / (r2 * rho), rho / r2],
    ];
    Some((d[0].atan2(d[1]), d[2].atan2(rho), j))
}

fn wrap_pi(a: f64) -> f64 {
    use std::f64::consts::PI;
    (a + PI).rem_euclid(2.0 * PI) - PI
}

fn predict(kf: &mut Kf, t: DateTime<Utc>) {
    let dt = secs(t, kf.t);
    if dt <= 0.0 {
        return;
    }
    for i in 0..3 {
        kf.x[i] += dt * kf.x[i + 3];
    }
    let mut f = eye6();
    for i in 0..3 {
        f[i][i + 3] = dt;
    }
    let mut p = mul6(&mul6(&f, &kf.p), &transpose6(&f));
    let q = ACCEL_PSD;
    for i in 0..3 {
        p[i][i] += q * dt.powi(3) / 3.0;
        p[i][i + 3] += q * dt.powi(2) / 2.0;
        p[i + 3][i] += q * dt.powi(2) / 2.0;
        p[i + 3][i + 3] += q * dt;
    }
    kf.p = p;
    kf.t = t;
}

/// Kalman update with a 3D position measurement `z`, covariance `r`.
fn pos_update(kf: &mut Kf, z: V3, r: M3) {
    let p = kf.p;
    let mut s = r;
    for i in 0..3 {
        for j in 0..3 {
            s[i][j] += p[i][j];
        }
    }
    let Some(si) = inv3(s) else { return };
    let mut k = [[0.0; 3]; 6];
    for i in 0..6 {
        for j in 0..3 {
            k[i][j] = (0..3).map(|m| p[i][m] * si[m][j]).sum();
        }
    }
    let y = sub(z, [kf.x[0], kf.x[1], kf.x[2]]);
    for i in 0..6 {
        kf.x[i] += (0..3).map(|j| k[i][j] * y[j]).sum::<f64>();
    }
    let mut np = p;
    for i in 0..6 {
        for j in 0..6 {
            np[i][j] -= (0..3).map(|m| k[i][m] * p[m][j]).sum::<f64>();
        }
    }
    kf.p = np;
}

/// A bearing checked against a track's prediction, ready to apply.
struct Innov {
    kf: Kf,
    y: [f64; 2],
    h: [[f64; 6]; 2],
    r: [f64; 2],
    ph: [[f64; 2]; 6],
    si: [[f64; 2]; 2],
    d2: f64,
}

/// Predict the track to the bearing's time and compare. The node hears where
/// the target was when the sound left it, `range / c` earlier, so the
/// measurement is the bearing to `position - velocity * range / c`. Bearings
/// more than `max_dt` from the track's time (a node clock far off) are refused.
fn innovate(kf: &Kf, b: &Bearing, s: V3, noise: &BearingCfg, max_dt: f64) -> Option<Innov> {
    if secs(b.time, kf.t).abs() > max_dt {
        return None;
    }
    let mut k = kf.clone();
    predict(&mut k, b.time);
    let w = sub([k.x[0], k.x[1], k.x[2]], s);
    let range = norm(w).max(1e-3);
    let tau = range / SOUND_MPS;
    let v = [k.x[3], k.x[4], k.x[5]];
    let e = [w[0] - tau * v[0], w[1] - tau * v[1], w[2] - tau * v[2]];
    let (az, el, j) = look_jacobian(e)?;
    // de/dx = I - v u'/c (tau grows with range along u), de/dv = -tau I.
    let u = [w[0] / range, w[1] / range, w[2] / range];
    let mut h = [[0.0; 6]; 2];
    for r in 0..2 {
        let jv = (0..3).map(|q| j[r][q] * v[q]).sum::<f64>() / SOUND_MPS;
        for m in 0..3 {
            h[r][m] = j[r][m] - jv * u[m];
            h[r][m + 3] = -tau * j[r][m];
        }
    }
    let y = [wrap_pi(b.az_deg.to_radians() - az), b.el_deg.to_radians() - el];
    let r = [noise.azimuth_sigma.at(b.el_deg).to_radians().powi(2), noise.elevation_sigma.at(b.el_deg).to_radians().powi(2)];
    let mut ph = [[0.0; 2]; 6];
    for m in 0..6 {
        for c in 0..2 {
            ph[m][c] = (0..6).map(|n| k.p[m][n] * h[c][n]).sum();
        }
    }
    let mut sm = [[0.0; 2]; 2];
    for a in 0..2 {
        for c in 0..2 {
            sm[a][c] = (0..6).map(|m| h[a][m] * ph[m][c]).sum::<f64>() + if a == c { r[a] } else { 0.0 };
        }
    }
    let det = sm[0][0] * sm[1][1] - sm[0][1] * sm[1][0];
    if det <= 0.0 {
        return None;
    }
    let si = [[sm[1][1] / det, -sm[0][1] / det], [-sm[1][0] / det, sm[0][0] / det]];
    let d2 = y[0] * (si[0][0] * y[0] + si[0][1] * y[1]) + y[1] * (si[1][0] * y[0] + si[1][1] * y[1]);
    Some(Innov { kf: k, y, h, r, ph, si, d2 })
}

impl Innov {
    /// Kalman update, Joseph form.
    fn apply(self) -> Kf {
        let mut k = self.kf;
        let mut g = [[0.0; 2]; 6];
        for m in 0..6 {
            for c in 0..2 {
                g[m][c] = self.ph[m][0] * self.si[0][c] + self.ph[m][1] * self.si[1][c];
            }
        }
        for m in 0..6 {
            k.x[m] += g[m][0] * self.y[0] + g[m][1] * self.y[1];
        }
        let mut ikh = eye6();
        for m in 0..6 {
            for n in 0..6 {
                ikh[m][n] -= g[m][0] * self.h[0][n] + g[m][1] * self.h[1][n];
            }
        }
        let mut p = mul6(&mul6(&ikh, &k.p), &transpose6(&ikh));
        for m in 0..6 {
            for n in 0..6 {
                p[m][n] += g[m][0] * self.r[0] * g[n][0] + g[m][1] * self.r[1] * g[n][1];
            }
        }
        for m in 0..6 {
            for n in 0..m {
                let v = (p[m][n] + p[n][m]) / 2.0;
                p[m][n] = v;
                p[n][m] = v;
            }
        }
        k.p = p;
        k
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn det3(m: &M3) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// Solve a 3x3 system by Cramer's rule; None when near singular.
fn solve3(a: M3, b: V3) -> Option<V3> {
    let d = det3(&a);
    let scale = a.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs())).powi(3);
    if d.is_nan() || d.abs() <= 1e-12 * scale.max(1e-300) {
        return None;
    }
    let mut x = [0.0; 3];
    for (k, xk) in x.iter_mut().enumerate() {
        let mut m = a;
        for i in 0..3 {
            m[i][k] = b[i];
        }
        *xk = det3(&m) / d;
    }
    Some(x)
}

fn inv3(a: M3) -> Option<M3> {
    let mut inv = [[0.0; 3]; 3];
    for j in 0..3 {
        let mut e = [0.0; 3];
        e[j] = 1.0;
        let col = solve3(a, e)?;
        for i in 0..3 {
            inv[i][j] = col[i];
        }
    }
    Some(inv)
}

fn eye6() -> M6 {
    let mut m = [[0.0; 6]; 6];
    for (i, row) in m.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    m
}

fn mul6(a: &M6, b: &M6) -> M6 {
    let mut m = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            m[i][j] = (0..6).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

fn transpose6(a: &M6) -> M6 {
    let mut m = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            m[i][j] = a[j][i];
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use std::collections::BTreeSet;

    const O: Llh = (25.4783, -80.3894, 2.6);

    fn fuser() -> Fuser {
        Fuser::new(FuseCfg::default(), BearingCfg::default(), CueCfg::default(), &RangeCfg::default(), crate::terrain::Ground::flat(5.0))
    }

    fn at(t: f64) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-25T14:00:00Z").unwrap().with_timezone(&Utc)
            + Duration::microseconds((t * 1e6) as i64)
    }

    /// Bearing at node clock `t` from `sensor` (ENU) to a target moving along
    /// `path`, as heard: where the target was when the sound left it.
    fn heard_at(node: &str, cand: &str, sensor: V3, path: &dyn Fn(f64) -> V3, t: f64) -> Bearing {
        let mut te = t;
        for _ in 0..5 {
            te = t - norm(sub(path(te), sensor)) / SOUND_MPS;
        }
        let d = sub(path(te), sensor);
        let az = d[0].atan2(d[1]).to_degrees().rem_euclid(360.0);
        let el = d[2].atan2(d[0].hypot(d[1])).to_degrees();
        Bearing {
            node: node.into(),
            detector: format!("d-{node}"),
            candidate: cand.into(),
            time: at(t),
            recv: at(t + 0.01),
            sensor: geo::from_enu(O, sensor),
            az_deg: az,
            el_deg: el,
            rel_az_deg: az,
            rel_el_deg: el,
            confidence: 0.9,
            threshold: None,
        }
    }

    #[test]
    fn far_node_bearing_through_a_fused_track_does_not_join_it() {
        // A drone heard by two nodes is fused. A node 2.5 km away hears a
        // different drone whose bearing passes right through the fused
        // track: out of reach (1.5 x max range), so it must stay its own.
        let a = [150.0, 200.0, 80.0];
        let drone = move |_t: f64| a;
        let far_s = [-2500.0, 200.0, 0.0];
        let other = move |_t: f64| add(far_s, [0.1 * (a[0] - far_s[0]), 0.1 * (a[1] - far_s[1]), 0.1 * (a[2] - far_s[2])]);
        let mut f = fuser();
        let mut tracks = Vec::new();
        for i in 0..30 {
            let t = i as f64 * 0.2;
            let mut ev = f.bearing(heard_at("north", "c1", [0.0, 0.0, 0.0], &drone, t));
            ev.extend(f.bearing(heard_at("east", "c2", [300.0, 0.0, 0.0], &drone, t + 0.05)));
            if t > 2.0 {
                ev.extend(f.bearing(heard_at("far", "c3", far_s, &other, t + 0.1)));
            }
            ev.extend(f.tick(at(t + 0.15)));
            tracks.extend(ev.into_iter().filter_map(|e| if let Event::Track(t) = e { Some(t) } else { None }));
        }
        assert!(tracks.iter().any(|t| t.kind == "fused"), "north and east fuse");
        for t in &tracks {
            if t.kind == "fused" {
                assert!(t.sources.iter().all(|s| s.node != "far"), "far node joined a fused track 2.5 km away");
            }
        }
        f.check();
    }

    #[test]
    fn single_node_range_from_the_arrays_model() {
        let drone = |_t: f64| [100.0, 200.0, 120.0];
        let b0 = heard_at("north", "c1", [0.0, 0.0, 0.0], &drone, 0.0);
        let model = serde_json::json!({"entries":[{"direction":{"azimuthInDeg":b0.rel_az_deg,"elevationInDeg":b0.rel_el_deg},
            "probabilityToDistanceInMeters":[[1,90],[0.8,120],[0.5,180],[0.2,260],[0,600]]}]});
        let mut f = fuser();
        f.set_range_model("north", "d-north", at(0.0), crate::range::Model::parse(&model).unwrap());
        let mut tracks = Vec::new();
        for i in 0..8 {
            let t = i as f64 * 0.5;
            let mut ev = f.bearing(heard_at("north", "c1", [0.0, 0.0, 0.0], &drone, t));
            ev.extend(f.tick(at(t + 0.02)));
            tracks.extend(ev.into_iter().filter_map(|e| if let Event::Track(t) = e { Some(t) } else { None }));
        }
        let t = tracks.last().expect("a single-node track");
        assert_eq!((t.kind, t.range_source), ("single", "estimate"));
        assert!((t.sources[0].range_m - 180.0).abs() < 1e-6, "point at the 50% distance");
        assert_eq!(t.range_max_m, Some(600.0));
        // Altitude follows the elevation at that range; errors are from the model, not the fixed 300 m.
        let el = b0.el_deg.to_radians();
        assert!((t.hae - (O.2 + 180.0 * el.sin())).abs() < 1.0, "hae {}", t.hae);
        assert!(t.ce_m > 40.0 && t.ce_m < 150.0, "ce {}", t.ce_m);
        assert!(t.le_m > 10.0 && t.le_m < 150.0, "le {}", t.le_m);

        // No model for the node: back to the fixed assumed range.
        let mut f = fuser();
        let mut last = None;
        for i in 0..8 {
            let t = i as f64 * 0.5;
            let mut ev = f.bearing(heard_at("north", "c1", [0.0, 0.0, 0.0], &drone, t));
            ev.extend(f.tick(at(t + 0.02)));
            for e in ev { if let Event::Track(t) = e { last = Some(t) } }
        }
        assert_eq!(last.unwrap().range_source, "assumed");
    }

    #[test]
    fn single_node_point_halfway_up_the_altitude_band() {
        // Sensor on flat ground 5 m up; band 20-155 m above ground: the point
        // goes where the bearing is 87.5 m above ground, whatever the range model.
        let drone = |_t: f64| [100.0, 200.0, 120.0];
        let vol = CueCfg { band_agl_m: Some([20.0, 155.0]), ..CueCfg::default() };
        let mut f = Fuser::new(FuseCfg::default(), BearingCfg::default(), vol, &RangeCfg::default(), crate::terrain::Ground::flat(5.0));
        let mut last = None;
        for i in 0..8 {
            let t = i as f64 * 0.5;
            let mut ev = f.bearing(heard_at("north", "c1", [0.0, 0.0, 0.0], &drone, t));
            ev.extend(f.tick(at(t + 0.02)));
            for e in ev { if let Event::Track(t) = e { last = Some(t) } }
        }
        let t = last.expect("a single-node track");
        assert_eq!((t.kind, t.range_source), ("single", "band"));
        assert!((t.hae - (O.2 - 5.0 + 87.5)).abs() < 2.0, "hae {}", t.hae);
    }

    struct Run {
        f: Fuser,
        events: Vec<(f64, Event)>,
        live: BTreeSet<String>,
    }

    impl Run {
        fn new() -> Self {
            Self { f: fuser(), events: vec![], live: BTreeSet::new() }
        }
        /// Record events, checking state and that each Drop is for a uid
        /// that went out and was not dropped since.
        fn record(&mut self, t: f64, ev: Vec<Event>) {
            self.f.check();
            for e in ev {
                match &e {
                    Event::Track(tr) => {
                        self.live.insert(tr.uid.clone());
                    }
                    Event::Drop { uid } => assert!(self.live.remove(uid), "drop of {uid}, which is not out"),
                    Event::Cue(_) => {}
                }
                self.events.push((t, e));
            }
        }
        fn feed(&mut self, t: f64, b: Bearing) {
            let mut ev = self.f.bearing(b);
            ev.extend(self.f.tick(at(t + 0.01)));
            self.record(t, ev);
        }
        fn remove(&mut self, t: f64, node: &str, cand: &str) {
            let mut ev = self.f.remove(node, cand);
            ev.extend(self.f.tick(at(t)));
            self.record(t, ev);
        }
        fn tick(&mut self, t: f64) {
            let ev = self.f.tick(at(t));
            self.record(t, ev);
        }
        fn tracks(&self) -> Vec<(f64, &Track)> {
            self.events
                .iter()
                .filter_map(|(t, e)| match e {
                    Event::Track(tr) => Some((*t, tr.as_ref())),
                    _ => None,
                })
                .collect()
        }
        fn uids(&self) -> BTreeSet<String> {
            self.tracks().iter().map(|(_, t)| t.uid.clone()).collect()
        }
        fn drops(&self) -> Vec<String> {
            self.events
                .iter()
                .filter_map(|(_, e)| match e {
                    Event::Drop { uid } => Some(uid.clone()),
                    _ => None,
                })
                .collect()
        }
    }

    fn enu_of(t: &Track) -> V3 {
        geo::enu(O, (t.lat, t.lon, t.hae))
    }

    #[test]
    fn one_target_two_nodes_is_one_track() {
        let north = [0.0, 0.0, 0.0];
        let east = [600.0, 0.0, -1.6];
        let path = |t: f64| [100.0 + 15.0 * t, 400.0, 120.0];
        let mut run = Run::new();
        for i in 0..100 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "c-north", north, &path, t));
            if t >= 3.0 {
                run.feed(t + 0.03, heard_at("east", "c-east", east, &path, t + 0.03));
            }
        }
        assert_eq!(run.uids(), BTreeSet::from(["s2m-north-c-north".to_string()]));
        assert!(run.drops().is_empty());
        let tracks = run.tracks();
        let (_, first_fused) = tracks.iter().find(|(_, t)| t.kind == "fused").expect("fused");
        assert_eq!(first_fused.sources.len(), 2);
        let (_, last) = tracks.last().unwrap();
        assert_eq!(last.kind, "fused");
        let truth = path(last.time.signed_duration_since(at(0.0)).as_seconds_f64());
        let e = enu_of(last);
        assert!(norm(sub(e, truth)) < 3.0, "fused {e:?} truth {truth:?}");
        assert!((last.speed_mps.unwrap() - 15.0).abs() < 1.5, "speed {:?}", last.speed_mps);
        assert!((last.course_deg.unwrap() - 90.0).abs() < 5.0, "course {:?}", last.course_deg);
    }

    #[test]
    fn sound_delay_is_compensated() {
        let nodes = [("a", [0.0, 0.0, 0.0]), ("b", [700.0, 0.0, 0.0]), ("c", [350.0, 650.0, 0.0])];
        let path = |t: f64| [-200.0 + 20.0 * t, 350.0, 80.0];
        let mut run = Run::new();
        for i in 0..150 {
            let t = i as f64 / 10.0;
            for (k, (n, s)) in nodes.iter().enumerate() {
                let tk = t + 0.02 * k as f64;
                run.feed(tk, heard_at(n, &format!("c-{n}"), *s, &path, tk));
            }
        }
        let (_, last) = *run.tracks().last().unwrap();
        assert_eq!(last.kind, "fused");
        assert_eq!(last.sources.len(), 3);
        let truth = path(last.time.signed_duration_since(at(0.0)).as_seconds_f64());
        // Uncompensated, the fix lags the target by about speed x range / c (25+ m here).
        assert!(norm(sub(enu_of(last), truth)) < 4.0, "fused {:?} truth {truth:?}", enu_of(last));
    }

    /// Two targets placed so that both pairings of two nodes' bearings meet in
    /// 3D: exactly ambiguous. No fused track may appear.
    #[test]
    fn ambiguous_pairs_do_not_fuse() {
        let a = [0.0, 0.0, 0.0];
        let b = [600.0, 0.0, 0.0];
        let t1 = |_: f64| [200.0, 400.0, 50.0];
        let t2 = |_: f64| [400.0, 400.0, 50.0];
        let mut run = Run::new();
        for i in 0..60 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("a", "a1", a, &t1, t));
            run.feed(t + 0.01, heard_at("a", "a2", a, &t2, t + 0.01));
            run.feed(t + 0.02, heard_at("b", "b1", b, &t1, t + 0.02));
            run.feed(t + 0.03, heard_at("b", "b2", b, &t2, t + 0.03));
        }
        let tracks = run.tracks();
        assert!(tracks.iter().all(|(_, t)| t.kind == "single"), "a pairing was guessed");
        assert_eq!(run.uids().len(), 4);
    }

    /// Same two targets; a third node backs only the true pairings.
    #[test]
    fn third_node_resolves_ambiguity_without_ghosts() {
        let nodes = [("a", [0.0, 0.0, 0.0]), ("b", [600.0, 0.0, 0.0]), ("c", [300.0, -300.0, 0.0])];
        let targets = [[200.0, 400.0, 50.0], [400.0, 400.0, 50.0]];
        let mut run = Run::new();
        for i in 0..60 {
            let t = i as f64 / 10.0;
            for (k, (n, s)) in nodes.iter().enumerate() {
                for (j, tg) in targets.iter().enumerate() {
                    let tk = t + 0.01 * (2 * k + j) as f64;
                    let tg = *tg;
                    run.feed(tk, heard_at(n, &format!("{n}{}", j + 1), *s, &move |_| tg, tk));
                }
            }
        }
        let fused: Vec<&Track> = run.tracks().into_iter().map(|(_, t)| t).filter(|t| t.kind == "fused").collect();
        assert!(!fused.is_empty());
        for t in &fused {
            let e = enu_of(t);
            let near = targets.iter().map(|g| norm(sub(e, *g))).fold(f64::INFINITY, f64::min);
            assert!(near < 30.0, "ghost fused track at {e:?}");
        }
        let fused_uids: BTreeSet<&str> = fused.iter().map(|t| t.uid.as_str()).collect();
        assert_eq!(fused_uids.len(), 2, "{fused_uids:?}");
        let (_, last) = run.tracks().into_iter().last().unwrap();
        assert_eq!(last.sources.len(), 3);
    }

    #[test]
    fn new_candidate_ids_keep_the_track() {
        let north = [0.0, 0.0, 0.0];
        let east = [600.0, 0.0, 0.0];
        let path = |t: f64| [100.0 + 10.0 * t, 400.0, 120.0];
        let mut run = Run::new();
        for i in 0..40 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", north, &path, t));
            run.feed(t + 0.02, heard_at("east", "e1", east, &path, t + 0.02));
        }
        run.remove(4.0, "north", "n1");
        run.remove(4.0, "east", "e1");
        for i in 50..80 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n2", north, &path, t));
            run.feed(t + 0.02, heard_at("east", "e2", east, &path, t + 0.02));
        }
        assert_eq!(run.uids(), BTreeSet::from(["s2m-north-n1".to_string()]));
        assert!(run.drops().is_empty());
        let (_, last) = *run.tracks().last().unwrap();
        assert_eq!(last.kind, "fused");
        assert_eq!(last.sources.iter().map(|s| s.candidate.as_str()).collect::<Vec<_>>(), ["e2", "n2"]);
    }

    #[test]
    fn fused_track_reverts_to_single_then_drops() {
        let north = [0.0, 0.0, 0.0];
        let east = [600.0, 0.0, 0.0];
        let path = |_: f64| [300.0, 400.0, 100.0];
        let mut run = Run::new();
        for i in 0..30 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", north, &path, t));
            run.feed(t + 0.02, heard_at("east", "e1", east, &path, t + 0.02));
        }
        run.remove(3.0, "east", "e1");
        for i in 30..110 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", north, &path, t));
        }
        let tracks = run.tracks();
        let (_, last) = tracks.last().unwrap();
        assert_eq!(last.uid, "s2m-north-n1");
        assert_eq!(last.kind, "single");
        assert_eq!(last.range_source, "last_fix");
        assert!((last.sources[0].range_m - norm(path(0.0))).abs() < 5.0);
        assert!(tracks.iter().any(|(t, tr)| tr.kind == "fused" && *t > 5.0), "kept fused while coasting");
        run.remove(11.0, "north", "n1");
        assert!(run.drops().is_empty(), "lingers for a re-detection");
        run.tick(17.0);
        assert_eq!(run.drops(), ["s2m-north-n1"]);
    }

    #[test]
    fn single_track_survives_redetection_under_new_id() {
        let path = |t: f64| [5.0 * t, 500.0, 60.0];
        let mut run = Run::new();
        for i in 0..30 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", [0.0; 3], &path, t));
        }
        run.remove(3.0, "north", "n1");
        for i in 40..60 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n2", [0.0; 3], &path, t));
        }
        assert_eq!(run.uids(), BTreeSet::from(["s2m-north-n1".to_string()]));
        assert!(run.drops().is_empty());
        let (_, last) = *run.tracks().last().unwrap();
        assert_eq!(last.sources[0].candidate, "n2");
        let first_n2 = run.tracks().into_iter().find(|(_, t)| t.sources[0].candidate == "n2").unwrap().0;
        assert!(first_n2 < 4.05, "taken over at once, not held");
    }

    #[test]
    fn redetection_elsewhere_is_a_new_track() {
        let mut run = Run::new();
        for i in 0..30 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", [0.0; 3], &|_| [0.0, 500.0, 60.0], t));
        }
        run.remove(3.0, "north", "n1");
        for i in 35..60 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n2", [0.0; 3], &|_| [500.0, -100.0, 60.0], t));
        }
        run.tick(20.0);
        assert_eq!(run.uids(), BTreeSet::from(["s2m-north-n1".to_string(), "s2m-north-n2".to_string()]));
        assert_eq!(run.drops(), ["s2m-north-n1", "s2m-north-n2"]);
    }

    /// Duplicate fused tracks for one target merge into the one already out,
    /// including when the kept track's slot for a node is live and the other
    /// track's is stale.
    #[test]
    fn duplicate_fused_tracks_merge_cleanly() {
        let target = |_: f64| [300.0, 400.0, 100.0];
        let nodes = [("a", [0.0, 0.0, 0.0]), ("b", [600.0, 0.0, 0.0]), ("c", [300.0, -300.0, 0.0]), ("d", [-200.0, 600.0, 0.0])];
        let mut run = Run::new();
        let feed_all = |run: &mut Run, t: f64, names: &[(&str, &str)]| {
            for (n, c) in names {
                let s = nodes.iter().find(|(m, _)| m == n).unwrap().1;
                let b = heard_at(n, c, s, &target, t);
                let key = (b.node.clone(), b.candidate.clone());
                let s_enu = s;
                match run.f.cands.get_mut(&key) {
                    Some(cand) => {
                        cand.b = b;
                        cand.s = s_enu;
                    }
                    None => {
                        run.f.origin.get_or_insert(O);
                        let free_since = b.recv;
                        run.f.cands.insert(key, Cand { b, s: s_enu, track: None, prev: None, free_since, misses: 0 });
                    }
                }
            }
        };
        feed_all(&mut run, 0.0, &[("a", "a1"), ("b", "b1"), ("c", "c1"), ("d", "d1"), ("b", "b2")]);
        let k = |n: &str, c: &str| (n.to_string(), c.to_string());
        let mut out = vec![];
        assert!(run.f.fuse(&k("a", "a1"), &k("b", "b1"), at(0.01), &mut out));
        run.f.emit(run.f.cands[&k("a", "a1")].track.unwrap(), at(0.01), true, &mut out);
        assert!(run.f.fuse(&k("c", "c1"), &k("d", "d1"), at(0.01), &mut out));
        run.record(0.0, out);
        // Second track also takes b2 on node b; b2 then goes quiet while b1 stays live.
        let t2 = run.f.cands[&k("c", "c1")].track.unwrap();
        run.f.tracks.get_mut(&t2).unwrap().members.insert("b".into(), k("b", "b2"));
        run.f.cands.get_mut(&k("b", "b2")).unwrap().track = Some(t2);
        feed_all(&mut run, 3.0, &[("a", "a1"), ("b", "b1"), ("c", "c1"), ("d", "d1")]);
        run.tick(3.01);
        let tracks: BTreeSet<Option<u64>> = ["a1", "b1", "c1", "d1"].iter().map(|c| run.f.cands[&k(&c[..1], c)].track).collect();
        assert_eq!(tracks.len(), 1, "all four feed one track");
        assert_eq!(run.f.tracks.len(), 1);
        assert_eq!(run.f.cands[&k("b", "b2")].track, None, "stale duplicate slot released");
        run.feed(3.1, heard_at("b", "b2", [600.0, 0.0, 0.0], &target, 3.1));
        assert_eq!(run.f.cands[&k("b", "b2")].track, None, "duplicate on a taken slot stays out");
        run.feed(3.6, heard_at("a", "a1", [0.0, 0.0, 0.0], &target, 3.6));
        let (_, last) = *run.tracks().last().unwrap();
        assert_eq!(last.uid, "s2m-a-a1");
        assert_eq!(last.sources.len(), 4);
    }

    #[test]
    fn lone_node_holds_then_goes_out_single() {
        let path = |_: f64| [0.0, 500.0, 60.0];
        let mut run = Run::new();
        for i in 0..20 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", [0.0; 3], &path, t));
        }
        let tracks = run.tracks();
        assert!(tracks.first().unwrap().0 >= 1.0, "held for hold_s");
        assert!(tracks.iter().all(|(_, t)| t.kind == "single" && t.range_source == "assumed"));
        run.tick(20.0);
        assert_eq!(run.drops(), ["s2m-north-n1"]);
    }

    /// Deterministic Gaussian noise (xorshift64* and Box-Muller).
    struct Noise(u64);

    impl Noise {
        fn uniform(&mut self) -> f64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        }
        fn gauss(&mut self) -> f64 {
            (-2.0 * self.uniform().ln()).sqrt() * (2.0 * std::f64::consts::PI * self.uniform()).cos()
        }
        /// Corrupt a bearing with the default accuracy tables.
        fn apply(&mut self, mut b: Bearing) -> Bearing {
            let n = BearingCfg::default();
            let el = b.el_deg;
            b.az_deg = (b.az_deg + self.gauss() * n.azimuth_sigma.at(el)).rem_euclid(360.0);
            b.el_deg = (el + self.gauss() * n.elevation_sigma.at(el)).clamp(-89.0, 89.0);
            b
        }
    }

    #[test]
    fn noisy_single_target_fuses_into_one_track() {
        let nodes = [("north", [0.0, 0.0, 0.0]), ("east", [600.0, 0.0, 0.0])];
        let path = |t: f64| [100.0 + 12.0 * t, 450.0, 90.0];
        for seed in 1..=20u64 {
            let mut noise = Noise(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut run = Run::new();
            for i in 0..200 {
                let t = i as f64 / 10.0;
                for (k, (n, s)) in nodes.iter().enumerate() {
                    let tk = t + 0.03 * k as f64;
                    run.feed(tk, noise.apply(heard_at(n, &format!("c-{n}"), *s, &path, tk)));
                }
            }
            assert_eq!(run.uids().len(), 1, "seed {seed}: {:?}", run.uids());
            let tracks = run.tracks();
            let fused: Vec<&Track> = tracks.iter().map(|(_, t)| *t).filter(|t| t.kind == "fused").collect();
            assert!(fused.len() * 10 >= tracks.len() * 8, "seed {seed}: fused {} of {}", fused.len(), tracks.len());
            for t in fused.iter().skip(fused.len() / 4) {
                let truth = path(t.time.signed_duration_since(at(0.0)).as_seconds_f64());
                let d = sub(enu_of(t), truth);
                assert!(d[0].hypot(d[1]) < 4.0 * t.ce_m.max(5.0), "seed {seed}: horizontal miss {d:?}, ce {}", t.ce_m);
            }
        }
    }

    #[test]
    fn noisy_two_targets_three_nodes_no_ghosts() {
        let nodes = [("a", [0.0, 0.0, 0.0]), ("b", [700.0, 0.0, 0.0]), ("c", [350.0, -400.0, 0.0])];
        let paths: [&dyn Fn(f64) -> V3; 2] =
            [&|t| [150.0 + 8.0 * t, 450.0, 60.0], &|t| [550.0 - 6.0 * t, 380.0 + 4.0 * t, 80.0]];
        let mut fused_tracks = 0;
        for seed in 1..=20u64 {
            let mut noise = Noise(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
            let mut run = Run::new();
            for i in 0..150 {
                let t = i as f64 / 10.0;
                for (k, (n, s)) in nodes.iter().enumerate() {
                    for (j, path) in paths.iter().enumerate() {
                        let tk = t + 0.01 * (2 * k + j) as f64;
                        run.feed(tk, noise.apply(heard_at(n, &format!("{n}{j}"), *s, *path, tk)));
                    }
                }
            }
            let mut uids = BTreeSet::new();
            for (_, t) in run.tracks().into_iter().filter(|(_, t)| t.kind == "fused") {
                fused_tracks += 1;
                uids.insert(t.uid.clone());
                // Candidate names end in the index of the target they hear.
                let target = |s: &Source| s.candidate.chars().last().unwrap().to_digit(10).unwrap() as usize;
                let j = target(&t.sources[0]);
                assert!(t.sources.iter().all(|s| target(s) == j), "seed {seed}: ghost from {:?}", t.sources);
                let now = t.time.signed_duration_since(at(0.0)).as_seconds_f64();
                let d = sub(enu_of(t), paths[j](now));
                assert!(d[0].hypot(d[1]) < 4.0 * t.ce_m.max(10.0), "seed {seed}: miss {d:?}, ce {}", t.ce_m);
            }
            assert_eq!(uids.len(), 2, "seed {seed}: {uids:?}");
        }
        assert!(fused_tracks > 0);
    }

    /// Two nodes, two targets: with this elevation accuracy both pairings are
    /// usually plausible. Whatever fuses must never mix the two targets.
    #[test]
    fn noisy_two_targets_two_nodes_never_cross_pair() {
        let nodes = [("a", [0.0, 0.0, 0.0]), ("b", [700.0, 0.0, 0.0])];
        let layouts: [[[f64; 4]; 2]; 2] =
            [[[150.0, 450.0, 60.0, 8.0], [550.0, 380.0, 80.0, -6.0]], [[100.0, 300.0, 250.0, 10.0], [600.0, 250.0, 30.0, 0.0]]];
        for lay in &layouts {
            for seed in 1..=20u64 {
                let mut noise = Noise(seed.wrapping_mul(0xA24B_AED4_963E_E407));
                let mut run = Run::new();
                for i in 0..150 {
                    let t = i as f64 / 10.0;
                    for (k, (n, s)) in nodes.iter().enumerate() {
                        for (j, g) in lay.iter().enumerate() {
                            let g = *g;
                            let path = move |t: f64| [g[0] + g[3] * t, g[1], g[2]];
                            let tk = t + 0.01 * (2 * k + j) as f64;
                            run.feed(tk, noise.apply(heard_at(n, &format!("{n}{j}"), *s, &path, tk)));
                        }
                    }
                }
                for (_, t) in run.tracks() {
                    let last = |s: &Source| s.candidate.chars().last();
                    assert!(t.sources.iter().all(|s| last(s) == last(&t.sources[0])), "seed {seed}: ghost {:?}", t.sources);
                }
            }
        }
    }

    #[test]
    fn bearing_from_a_node_clock_far_off_is_not_used() {
        let north = [0.0, 0.0, 0.0];
        let east = [600.0, 0.0, 0.0];
        let path = |_: f64| [300.0, 400.0, 100.0];
        let mut run = Run::new();
        for i in 0..20 {
            let t = i as f64 / 10.0;
            run.feed(t, heard_at("north", "n1", north, &path, t));
            run.feed(t + 0.02, heard_at("east", "e1", east, &path, t + 0.02));
        }
        let mut late = heard_at("west", "w1", [-500.0, 0.0, 0.0], &path, 2.0);
        late.time = at(3600.0);
        late.az_deg += 20.0;
        run.feed(2.0, late);
        let (_, last) = *run.tracks().last().unwrap();
        assert!(last.sources.iter().all(|s| s.node != "west"), "{:?}", last.sources);
    }

    #[test]
    fn measurement_jacobian_matches_finite_difference() {
        let d = [123.0, -456.0, 78.0];
        let (az, el, j) = look_jacobian(d).unwrap();
        for m in 0..3 {
            let mut e = d;
            e[m] += 1e-4;
            let (az2, el2, _) = look_jacobian(e).unwrap();
            assert!(((az2 - az) / 1e-4 - j[0][m]).abs() < 1e-7);
            assert!(((el2 - el) / 1e-4 - j[1][m]).abs() < 1e-7);
        }
    }
}

