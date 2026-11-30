"""Generate samples/two_node.jsonl: two SquareHead nodes 600 m apart hear a
drone flying east at 15 m/s, 120 m above node "north". Node "east" only
hears it from t=3 s. 10 Hz candidate updates, as live nodes send. Each
bearing points where the drone was when the sound left it (343 m/s).

Run: python3 samples/gen_two_node.py
"""
import json
import math

O = (25.4783, -80.3894, 2.6)  # node "north"
A = 6378137.0
F = 1 / 298.257223563
E2 = F * (2 - F)
S2 = math.sin(math.radians(O[0])) ** 2
M = A * (1 - E2) / (1 - E2 * S2) ** 1.5
N = A / math.sqrt(1 - E2 * S2)


def llh(e, n, u):
    return (O[0] + math.degrees(n / (M + O[2])),
            O[1] + math.degrees(e / ((N + O[2]) * math.cos(math.radians(O[0])))),
            O[2] + u)


def look(a, b):
    d = [y - x for x, y in zip(a, b)]
    return math.degrees(math.atan2(d[0], d[1])) % 360, math.degrees(math.atan2(d[2], math.hypot(d[0], d[1])))


def target(t):
    return (100 + 15 * (t - 1), 400, 120)


def heard(p, t):
    """Where the drone was when the sound a node at p hears at time t left it."""
    te = t
    for _ in range(5):
        te = t - math.dist(p, target(te)) / 343.0
    return target(te)


def ts(t):
    return f"2026-11-25T14:00:{t:09.6f}Z"


nodes = {"north": (0, 0, 0), "east": (600, 0, -1.6)}
out = []
for n, p in nodes.items():
    la, lo, h = llh(*p)
    out.append({"node": n, "recv": ts(0), "msg": {"ok": True, "command": "GetDetectorPosition", "id": 2, "data": {
        "detectorIdentifier": "d-" + n, "position": {"type": "WGS-84", "latDeg": la, "longDeg": lo, "altitudeMeters": h}}}})
seen = set()
for i in range(81):  # 8 s at 10 Hz
    t = 1 + i / 10
    for n, p in nodes.items():
        if n == "east" and t < 3:
            continue
        az, el = look(p, heard(p, t))
        stream = "CandidateUpdated" if n in seen else "CandidateAdded"
        seen.add(n)
        out.append({"node": n, "recv": ts(t + 0.01), "msg": {"ok": True, "stream": stream, "streamId": stream + "_d-" + n, "data": {
            "candidateIdentifier": "c-" + n, "detectorIdentifier": "d-" + n, "timeStamp": "SqTimestamp:" + ts(t),
            "azimuth": 0, "elevation": 0, "absoluteAzimuth": az, "absoluteElevation": el,
            "relativeAzimuth": az, "relativeElevation": el, "confidence": 0.9, "threshold": 0.5}}})
for n in nodes:
    out.append({"node": n, "recv": ts(10), "msg": {"ok": True, "stream": "CandidateRemoved", "streamId": "x",
                                                    "data": {"candidateIdentifier": "c-" + n}}})
with open("samples/two_node.jsonl", "w") as f:
    f.write("\n".join(json.dumps(x) for x in out) + "\n")
print("camera 200 m south of north, 5 m up:", llh(0, -200, 5))
