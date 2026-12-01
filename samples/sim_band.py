"""Flight path and geometry for the simulator (samples/sim_live.py): the arrays
near AS14 (AS14, AS15, AS12, AS11) with their real positions and GPS heights,
a local east/north/up frame round AS14, the single-drone route past them, a
smooth altitude profile, and generate(), which writes what those arrays would
hear as a replay JSONL for `s2m --replay`. Sends nothing anywhere.
"""

import json
import math
import os
import random
from datetime import datetime, timedelta, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
GROUND = -24.9                              # terrain round here (lidar DEM, HAE)
# Arrays: lat, lon, GPS height (HAE). AS14 and AS11 are on roofs (their own GPS);
# AS12 as it reported itself; AS15 unknown: taken as 3 m above ground.
NODES = {
    "AS14-sensor": (25.496548333, -80.400905, 11.9),
    "AS15-sensor": (25.49213, -80.39477, GROUND + 3.0),
    "AS12-sensor": (25.48632, -80.403481667, -7.1),
    "AS11-sensor": (25.4827736664, -80.404433333, 18.8),
}
HEAR_M = 400.0                              # the arrays' maximum detection distance
O = NODES["AS14-sensor"]                    # local frame origin

A, F = 6378137.0, 1 / 298.257223563
E2 = F * (2 - F)
S2 = math.sin(math.radians(O[0])) ** 2
M = A * (1 - E2) / (1 - E2 * S2) ** 1.5
N = A / math.sqrt(1 - E2 * S2)


def llh(e, n, u):
    """Local east/north/up metres round AS14 -> lat, lon, hae."""
    return (O[0] + math.degrees(n / (M + O[2])),
            O[1] + math.degrees(e / ((N + O[2]) * math.cos(math.radians(O[0])))),
            O[2] + u)


def enu(lat, lon, hae):
    return ((math.radians(lon - O[1])) * (N + O[2]) * math.cos(math.radians(O[0])),
            math.radians(lat - O[0]) * (M + O[2]), hae - O[2])


# Ground track, metres east/north of AS14: in from the north past AS14 (single
# array), out past AS15 (single), then round the gap between AS12 and AS11
# (both hear it: fused fixes) and back north. Constant speed.
PATH = [(-80, 330), (-20, 60), (250, -200), (430, -380), (200, -700), (-150, -1180),
        (-300, -1180), (-460, -1300), (-420, -1480), (-250, -1500), (-150, -1380), (-300, -1180),
        (-250, -900), (-150, -450), (-80, 330)]


def path_at(d):
    """Point d metres along PATH (wraps)."""
    segs = list(zip(PATH, PATH[1:]))
    total = sum(math.dist(a, b) for a, b in segs)
    d %= total
    for a, b in segs:
        L = math.dist(a, b)
        if d <= L:
            f = d / L
            return a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f
        d -= L
    return PATH[-1]


def path_len():
    return sum(math.dist(a, b) for a, b in zip(PATH, PATH[1:]))


def ts(t):
    return t.strftime("%Y-%m-%dT%H:%M:%S.%f") + "000Z"


def altitude(lo, hi):
    """Height above ground at time t: smooth, between lo and hi (equal: level)."""
    mid, amp = (lo + hi) / 2, (hi - lo) / 2
    # Two slow waves (75 s and 29 s), 80/20, never quite repeating.
    return lambda t: mid + amp * (0.8 * math.sin(2 * math.pi * t / 75.0) + 0.2 * math.sin(2 * math.pi * t / 29.0 + 1.3))


def generate(t0, alt_agl, speed, out, start_s=0.0, dur_s=None):
    """Write the replay JSONL; return the flight duration and position(t).
    alt_agl(t): drone height above ground, m. start_s: start this far into the
    flight; dur_s: fly only this long (default: the whole path)."""
    dur = path_len() / speed if dur_s is None else dur_s
    pos = lambda t: (*path_at(speed * (max(t, 0.0) + start_s)), GROUND + alt_agl(max(t, 0.0) + start_s) - O[2])
    rows = []
    for node, (lat, lon, hae) in NODES.items():
        rows.append({"node": node, "recv": ts(t0), "msg": {"ok": True, "command": "GetDetectorPosition", "id": 2, "data": {
            "detectorIdentifier": "d-" + node, "position": {"type": "WGS-84", "latDeg": lat, "longDeg": lon, "altitudeMeters": hae}}}})
    rng = random.Random(1)
    st = {n: {"p": enu(*NODES[n]), "na": 0.0, "ne": 0.0, "cand": None, "k": 0} for n in NODES}
    t = 2.0
    while t < dur + 2.0:
        at = t0 + timedelta(seconds=t)
        for node, s in st.items():
            p = s["p"]
            te = t - 2.0
            for _ in range(5):  # sound travel time
                te = (t - 2.0) - math.dist(p, pos(te)) / 343.0
            d = [a - b for a, b in zip(pos(te), p)]
            rng_m = math.hypot(*d)
            if rng_m > HEAR_M:
                if s["cand"]:
                    rows.append({"node": node, "recv": ts(at), "msg": {"ok": True, "stream": "CandidateRemoved",
                                 "streamId": "CandidateRemoved_d-" + node, "data": {"candidateIdentifier": s["cand"]}}})
                    s["cand"] = None
                continue
            az = math.degrees(math.atan2(d[0], d[1])) % 360
            el = math.degrees(math.atan2(d[2], math.hypot(d[0], d[1])))
            s["na"] = 0.8 * s["na"] + 0.2 * rng.gauss(0, 2.5)
            s["ne"] = 0.8 * s["ne"] + 0.2 * rng.gauss(0, max(2.0, 8.0 - el / 6))  # worse near the horizon
            stream = "CandidateUpdated"
            if not s["cand"]:
                s["k"] += 1
                s["cand"] = f"SIM-{node.split('-')[0]}-{s['k']}"
                stream = "CandidateAdded"
            rows.append({"node": node, "recv": ts(at + timedelta(milliseconds=10)), "msg": {
                "ok": True, "stream": stream, "streamId": f"{stream}_d-{node}", "data": {
                    "candidateIdentifier": s["cand"], "detectorIdentifier": "d-" + node, "timeStamp": "SqTimestamp:" + ts(at),
                    "azimuth": 0, "elevation": 0, "absoluteAzimuth": (az + s["na"]) % 360, "absoluteElevation": el + s["ne"],
                    "relativeAzimuth": 0, "relativeElevation": 0, "confidence": 0.9, "threshold": 0.5}}})
        t += 0.1
    end = t0 + timedelta(seconds=t)
    for node, s in st.items():
        if s["cand"]:
            rows.append({"node": node, "recv": ts(end), "msg": {"ok": True, "stream": "CandidateRemoved",
                         "streamId": "x", "data": {"candidateIdentifier": s["cand"]}}})
    with open(out, "w") as f:
        f.write("\n".join(json.dumps(r) for r in rows) + "\n")
    return dur, pos
