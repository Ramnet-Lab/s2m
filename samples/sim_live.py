"""Fly a swarm of simulated drones through the LIVE system until each is taken
down by the camera or the run is stopped.

The simulated arrays pretend to be SquareHead arrays: one small WebSocket
server per real array (same position and GPS height), each on its own
loopback address (127.0.0.11, .12, ...) at port 8888, added to the
dashboard's device list as "SIM AS14 sensor" etc. The live s2m picks them up
from the device list, connects, and treats them like any other array: tracks,
fixes, cues, camera triage and CoT outputs all run for real. Their tracks are
named s2m-SIM-AS14-sensor-...

Drones: each flies its own random closed-loop path round the base, forever:
an orbit of the base, an orbit of a point, a racetrack, a figure-8, a
waypoint loop, a lawnmower survey, or an incursion (in from the perimeter to a
point inside and back out, again and again), at its own speed, climbing and
diving on its own cycle. Detection: each array hears each drone out to a range
that depends on how loud the drone is and how noisy it is round the array:
from about 200 m up to a mile. Bearings at 10 Hz with noise, pointing where
the drone was when its sound left it.

Truth (where the drones really are) is NOT sent as CoT: it is posted to the
dashboard (--truth-url, local only), which draws it and lets the sim camera
lock onto it. The dashboard answers with the drones the camera has taken down;
they stop being heard. The run ends when all are down, on SIGTERM (the
dashboard's Stop button) or Ctrl-C; the SIM devices are then taken out of the
device list again (only them: other edits made meanwhile are kept).

  dashboard/.venv/bin/python samples/sim_live.py --drones 10 [--truth-url URL] [--seed N]
"""

import argparse
import array
import asyncio
import bisect
import gzip
import json
import math
import os
import random
import signal
import sys
import threading
import urllib.request
from datetime import datetime, timedelta, timezone

import websockets

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import sim_band  # noqa: E402  (AS14-centred local frame)

DASH = os.path.join(ROOT, "dashboard")
DEVICES = os.path.join(DASH, "devices.json")
PORT = 8888
MILE_M = 1609.0
HYST_M = 15.0        # lost again only beyond its range + this (no flapping at the edge)
RATE_HZ = 10.0
# GPS heights (HAE) the arrays have reported; others are taken as 3 m above ground.
KNOWN_HAE = {"AS14": 11.9, "AS11": 18.8, "AS12": -7.1, "AS17": -17.8, "AS18": -12.1, "AS1": -12.2}


# ---- the base: arrays and ground ----

def ground_at():
    """Bare-earth height (HAE) lookup from the dashboard's terrain grid."""
    try:
        with open(os.path.join(DASH, "terrain", "site.json")) as f:
            h = json.load(f)
        a = array.array("h")
        with gzip.open(os.path.join(DASH, "terrain", "site.bin.gz")) as f:
            a.frombytes(f.read())
    except (OSError, ValueError):
        return lambda lat, lon: sim_band.GROUND

    def at(lat, lon):
        if not (h["south"] <= lat <= h["north"] and h["west"] <= lon <= h["east"]):
            return sim_band.GROUND
        c = round((lon - h["west"]) / (h["east"] - h["west"]) * (h["nx"] - 1))
        r = round((h["north"] - lat) / (h["north"] - h["south"]) * (h["ny"] - 1))
        return a[r * h["nx"] + c] * h["scale"]
    return at


def base_arrays(ground):
    """Every array on the device list with a known position: {"AS14": (lat, lon, hae)}."""
    with open(DEVICES) as f:
        devs = json.load(f)
    try:
        with open(os.path.join(DASH, "sensor_gps.json")) as f:
            gps = json.load(f)
    except (OSError, ValueError):
        gps = {}
    out = {}
    for d in devs:
        name = str(d.get("name", ""))
        if not str(d.get("group", "")).lower().startswith("sensor") or name.startswith("SIM "):
            continue
        p = gps.get(d.get("ip")) or ({"lat": d["lat"], "lon": d["lon"]} if d.get("lat") is not None else None)
        if not p:
            continue
        short = name.split()[0]
        out[short] = (p["lat"], p["lon"], KNOWN_HAE.get(short, ground(p["lat"], p["lon"]) + 3.0))
    return out


# ---- closed-loop flight paths (metres east/north of AS14) ----

def smooth_loop(pts, step=4.0):
    """Closed Catmull-Rom curve through pts, sampled about every `step` m."""
    out = []
    n = len(pts)
    for i in range(n):
        p0, p1, p2, p3 = pts[i - 1], pts[i], pts[(i + 1) % n], pts[(i + 2) % n]
        seg = max(2, int(math.dist(p1, p2) / step))
        for k in range(seg):
            t = k / seg
            t2, t3 = t * t, t * t * t
            out.append(tuple(0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3)
                             for a, b, c, d in zip(p0, p1, p2, p3)))
    return out


class Loop:
    """A closed path: position at any distance along it, wrapping."""

    def __init__(self, pts, ground):
        self.pts = pts + [pts[0]]
        self.s = [0.0]
        for a, b in zip(self.pts, self.pts[1:]):
            self.s.append(self.s[-1] + math.dist(a, b))
        self.length = self.s[-1]
        self.g = [ground(*sim_band.llh(x, y, 0)[:2]) for x, y in self.pts]

    def at(self, d):
        d %= self.length
        i = min(bisect.bisect_right(self.s, d) - 1, len(self.pts) - 2)
        f = (d - self.s[i]) / max(self.s[i + 1] - self.s[i], 1e-9)
        (x0, y0), (x1, y1) = self.pts[i], self.pts[i + 1]
        return x0 + (x1 - x0) * f, y0 + (y1 - y0) * f, self.g[i] + (self.g[i + 1] - self.g[i]) * f


PATTERNS = ["orbit_base", "orbit_point", "racetrack", "figure8", "waypoints", "lawnmower", "incursion"]


def random_loop(kind, base, rng):
    """Points of a closed path of the given kind, within the base and its perimeter."""
    (cx, cy), R = base
    inside = lambda: (cx + rng.uniform(-0.8, 0.8) * R, cy + rng.uniform(-0.8, 0.8) * R)
    if kind == "orbit_base":
        r, sgn = rng.uniform(0.5, 1.1) * R, rng.choice((1, -1))
        return [(cx + r * math.sin(sgn * a), cy + r * math.cos(sgn * a)) for a in [2 * math.pi * k / 72 for k in range(72)]]
    if kind == "orbit_point":
        (px, py), r, sgn = inside(), rng.uniform(150, 500), rng.choice((1, -1))
        return [(px + r * math.sin(sgn * a), py + r * math.cos(sgn * a)) for a in [2 * math.pi * k / 48 for k in range(48)]]
    if kind == "racetrack":
        (ax, ay), L, b, r = inside(), rng.uniform(500, 1500), rng.uniform(0, 2 * math.pi), rng.uniform(120, 250)
        ux, uy = math.sin(b), math.cos(b)
        bx, by = ax + L * ux, ay + L * uy
        pts = []
        for (ex, ey), a0 in (((bx, by), b + math.pi / 2), ((ax, ay), b - math.pi / 2)):
            pts += [(ex + r * math.sin(a0 - math.pi * k / 16), ey + r * math.cos(a0 - math.pi * k / 16)) for k in range(17)]
        return pts
    if kind == "figure8":
        (px, py), size, b = inside(), rng.uniform(300, 800), rng.uniform(0, math.pi)
        pts = []
        for k in range(64):
            a = 2 * math.pi * k / 64
            x, y = size * math.sin(a), size * math.sin(a) * math.cos(a)
            pts.append((px + x * math.cos(b) - y * math.sin(b), py + x * math.sin(b) + y * math.cos(b)))
        return smooth_loop(pts)
    if kind == "waypoints":
        return smooth_loop([inside() for _ in range(rng.randint(4, 7))])
    if kind == "lawnmower":
        (px, py), w, h = inside(), rng.uniform(500, 1000), rng.uniform(400, 800)
        legs = max(2, int(h / 150))
        pts = []
        for i in range(legs + 1):
            y = py - h / 2 + h * i / legs
            pts += [(px - w / 2, y), (px + w / 2, y)] if i % 2 == 0 else [(px + w / 2, y), (px - w / 2, y)]
        return smooth_loop(pts + [(px - w / 2 - 150, py + h / 2), (px - w / 2 - 150, py - h / 2)])
    # incursion: from the perimeter in to a point inside, out again a different way
    a = rng.uniform(0, 2 * math.pi)
    edge = R * rng.uniform(1.15, 1.4)
    start = (cx + edge * math.sin(a), cy + edge * math.cos(a))
    target = (cx + rng.uniform(-0.5, 0.5) * R, cy + rng.uniform(-0.5, 0.5) * R)
    a2 = a + rng.choice((1, -1)) * rng.uniform(0.4, 1.0)
    exit_ = (cx + edge * math.sin(a2), cy + edge * math.cos(a2))
    mid_in = tuple(s + (t - s) * 0.5 + rng.uniform(-150, 150) for s, t in zip(start, target))
    mid_out = tuple(t + (e - t) * 0.5 + rng.uniform(-150, 150) for t, e in zip(target, exit_))
    back = (cx + (start[0] + exit_[0] - 2 * cx) / 2 * 1.1, cy + (start[1] + exit_[1] - 2 * cy) / 2 * 1.1)  # outside, between the two
    return smooth_loop([start, mid_in, target, mid_out, exit_, back])


class Drone:
    def __init__(self, i, base, ground, rng, a):
        self.uid, self.name = f"T{i + 1}", f"Truth {i + 1}"
        self.kind = rng.choice(PATTERNS)
        self.loop = Loop(random_loop(self.kind, base, rng), ground)
        self.speed = rng.uniform(8, 30)
        self.s0 = rng.uniform(0, self.loop.length)
        self.loud = rng.uniform(0.25, 1.0)  # how far it can be heard (x a mile, x the array's quietness)
        lo = rng.uniform(a.alt_min, (a.alt_min + a.alt_max) / 2)
        hi = rng.uniform((a.alt_min + a.alt_max) / 2, a.alt_max)
        self.alt = (lo, hi, rng.uniform(30, 120), rng.uniform(0, 6.3), rng.uniform(10, 25), rng.uniform(0, 6.3))
        self.ground = ground

    def agl(self, t):
        lo, hi, p1, f1, p2, f2 = self.alt
        m, amp = (lo + hi) / 2, (hi - lo) / 2
        return m + amp * (0.75 * math.sin(2 * math.pi * t / p1 + f1) + 0.25 * math.sin(2 * math.pi * t / p2 + f2))

    def pos(self, t):
        """(east, north, up) of AS14's frame; up includes the ground under it."""
        x, y, g = self.loop.at(self.s0 + self.speed * max(t, 0.0))
        return x, y, g + self.agl(max(t, 0.0)) - sim_band.O[2]


# ---- the device list and the fake arrays ----

def edit_devices(sim, add):
    """Add the SIM devices, or remove them (and only them)."""
    with open(DEVICES) as f:
        rows = json.load(f)
    rows = [r for r in rows if not str(r.get("name", "")).startswith("SIM ")]
    if add:
        rows += [{"name": name, "ip": ip, "group": "sensor"} for name, ip in sim.values()]
    tmp = DEVICES + ".sim.tmp"
    with open(tmp, "w") as f:
        json.dump(rows, f, indent=2)
    os.replace(tmp, DEVICES)


class FakeArray:
    """One simulated array: answers s2m's commands, then sends its bearings."""

    def __init__(self, short, pos, quiet):
        self.short, self.pos, self.det, self.quiet = short, pos, "d-" + short, quiet
        self.clients = set()
        self.subscribed = asyncio.Event()

    async def handler(self, ws, path=None):
        self.clients.add(ws)
        try:
            async for raw in ws:
                try:
                    m = json.loads(raw)
                except ValueError:
                    continue
                cmd, mid = m.get("command"), m.get("id")
                data = {}
                if cmd == "ListDetectors":
                    data = {"detectorIdentifiers": [self.det]}
                elif cmd == "GetDetectorPosition":
                    data = {"detectorIdentifier": self.det, "position": {"type": "WGS-84", "latDeg": self.pos[0],
                                                                          "longDeg": self.pos[1], "altitudeMeters": self.pos[2]}}
                elif cmd == "InitStream" and m.get("stream") == "CandidateUpdated":
                    self.subscribed.set()
                await ws.send(json.dumps({"ok": True, "command": cmd, "id": mid, "data": data}))
        except websockets.ConnectionClosed:
            pass
        finally:
            self.clients.discard(ws)

    async def send(self, msg):
        for ws in list(self.clients):
            try:
                await ws.send(json.dumps(msg))
            except websockets.ConnectionClosed:
                self.clients.discard(ws)


def ts(t):
    return t.strftime("%Y-%m-%dT%H:%M:%S.%f") + "000Z"


def truth_loop(url, t0, drones, alive, killed, stop):
    """Post where the live drones really are to the dashboard, 2 Hz (no CoT);
    its answer lists the ones the camera has taken down."""
    def post(body):
        try:
            req = urllib.request.Request(url, data=json.dumps(body).encode(), method="POST",
                                         headers={"Content-Type": "application/json"})
            with urllib.request.urlopen(req, timeout=1) as r:
                return json.loads(r.read())
        except (OSError, ValueError):
            return {}
    while not stop.is_set():
        t = (datetime.now(timezone.utc) - t0).total_seconds()
        out = []
        for d in drones:
            if d.uid not in alive:
                continue
            e, n, u = d.pos(t)
            lat, lon, hae = sim_band.llh(e, n, u)
            out.append({"uid": d.uid, "name": d.name, "lat": round(lat, 7), "lon": round(lon, 7), "hae": round(hae, 1),
                        "agl": round(d.agl(t), 1), "speed_mps": round(d.speed, 1), "pattern": d.kind})
        r = post({"drones": out})
        for uid in r.get("killed", []):
            killed.add(uid)
        stop.wait(0.5)
    post({"drones": []})


async def run(a):
    rng = random.Random(a.seed)
    ground = ground_at()
    arrays = base_arrays(ground)
    pts = [sim_band.enu(*p)[:2] for p in arrays.values()]
    cx, cy = sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts)
    base = ((cx, cy), max(math.dist((cx, cy), p) for p in pts))
    sim = {short: (f"SIM {short} sensor", f"127.0.0.{11 + i}") for i, short in enumerate(arrays)}
    fakes = {s: FakeArray(s, arrays[s], rng.uniform(0.5, 1.0)) for s in arrays}
    stop = threading.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(sig, stop.set)
    servers = [await websockets.serve(fakes[s].handler, ip, PORT) for s, (_, ip) in sim.items()]
    try:
        edit_devices(sim, add=True)
        print(f"{len(sim)} SIM arrays added to the device list; waiting for s2m to connect...", flush=True)
        try:
            await asyncio.wait_for(asyncio.gather(*(f.subscribed.wait() for f in fakes.values())), timeout=30)
        except asyncio.TimeoutError:
            print("s2m did not connect to all SIM arrays within 30 s; giving up", flush=True)
            return 1
        drones = [Drone(i, base, ground, rng, a) for i in range(a.drones)]
        alive, killed = {d.uid for d in drones}, set()
        at_s = {s: sim_band.enu(*p) for s, p in arrays.items()}
        st = {}
        t0 = datetime.now(timezone.utc)
        if a.truth_url:
            threading.Thread(target=truth_loop, args=(a.truth_url, t0, drones, alive, killed, stop), daemon=True).start()
        kinds = {}
        for d in drones:
            kinds[d.kind] = kinds.get(d.kind, 0) + 1
        print(f"flying {len(drones)} drones past {len(arrays)} arrays until taken down or stopped: "
              + ", ".join(f"{n} {k}" for k, n in sorted(kinds.items())), flush=True)
        k = 0
        while not stop.is_set() and alive:
            t = k / RATE_HZ
            when = t0 + timedelta(seconds=t)
            wait = (when - datetime.now(timezone.utc)).total_seconds()
            if wait > 0:
                await asyncio.sleep(wait)
            for uid in list(killed & alive):  # taken down: no longer heard
                alive.discard(uid)
                print(f"{uid} taken down; {len(alive)} left", flush=True)
            for d in drones:
                now_p = d.pos(t)
                for s, p in at_s.items():
                    pair = st.setdefault((s, d.uid), {"cand": None, "na": 0.0, "ne": 0.0, "k": 0,
                                                      "range": MILE_M * d.loud * fakes[s].quiet})
                    gone = d.uid not in alive
                    heard_r = pair["range"] + (HYST_M if pair["cand"] else 0.0)
                    if gone or math.dist(now_p, p) > heard_r + 40:
                        far = True
                    else:
                        te = t
                        for _ in range(3):  # sound travel time
                            te = t - math.dist(p, d.pos(te)) / 343.0
                        v = [q - r for q, r in zip(d.pos(te), p)]
                        far = math.hypot(*v) > heard_r
                    if far:
                        if pair["cand"]:
                            await fakes[s].send({"ok": True, "stream": "CandidateRemoved", "streamId": f"CandidateRemoved_d-{s}",
                                                 "data": {"candidateIdentifier": pair["cand"]}})
                            pair["cand"] = None
                        continue
                    az = math.degrees(math.atan2(v[0], v[1])) % 360
                    el = math.degrees(math.atan2(v[2], math.hypot(v[0], v[1])))
                    pair["na"] = 0.8 * pair["na"] + 0.2 * rng.gauss(0, 2.5)
                    pair["ne"] = 0.8 * pair["ne"] + 0.2 * rng.gauss(0, max(2.0, 8.0 - el / 6))  # worse near the horizon
                    stream = "CandidateUpdated"
                    if not pair["cand"]:
                        pair["k"] += 1
                        pair["cand"] = f"SIM-{s}-{d.uid}-{pair['k']}"
                        stream = "CandidateAdded"
                    await fakes[s].send({"ok": True, "stream": stream, "streamId": f"{stream}_d-{s}", "data": {
                        "candidateIdentifier": pair["cand"], "detectorIdentifier": "d-" + s, "timeStamp": "SqTimestamp:" + ts(when),
                        "azimuth": 0, "elevation": 0, "absoluteAzimuth": (az + pair["na"]) % 360, "absoluteElevation": el + pair["ne"],
                        "relativeAzimuth": 0, "relativeElevation": 0, "confidence": 0.9, "threshold": 0.5}})
            k += 1
        print("all drones taken down" if not alive else "stopped", flush=True)
        for (s, _), pair in st.items():
            if pair["cand"]:
                await fakes[s].send({"ok": True, "stream": "CandidateRemoved", "streamId": "x", "data": {"candidateIdentifier": pair["cand"]}})
        stop.set()
        await asyncio.sleep(1)
        return 0
    finally:
        edit_devices(sim, add=False)
        print("SIM arrays removed from the device list", flush=True)
        for s in servers:
            s.close()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--drones", type=int, default=10)
    ap.add_argument("--alt-min", type=float, default=30.0, help="lowest height above ground, m")
    ap.add_argument("--alt-max", type=float, default=150.0, help="highest height above ground, m")
    ap.add_argument("--seed", type=int, default=None, help="same seed, same swarm")
    ap.add_argument("--truth-url", default=None, help="dashboard endpoint for truth positions (no CoT)")
    a = ap.parse_args()
    return asyncio.run(run(a))


if __name__ == "__main__":
    sys.exit(main())
