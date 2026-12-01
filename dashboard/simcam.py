"""Simulated PTZ camera driven by CoT, as a real camera system would be.

Listens on a UDP port for the camera cue CoT that triage.py sends (one sensor
point of interest, type b-m-p-s-p-i, uid s2m-camera-cue) and slews towards it
at the configured pan/tilt rates. A t-x-d-d delete, or no cue for stale_s,
releases it: it stops where it is. Everything it knows comes from the CoT, so
the triage -> CoT -> camera chain is exercised end to end; pointing the real
camera system at the same CoT replaces it.

Acquisition and lock (an assumed camera feature): the camera "sees" the
objects get_objects() returns (in simulation, the TRUTH track: where the drone
really is). Once one has been inside the field of view (camera fov_h_deg x
fov_h_deg / aspect, round where the camera points now) for acquire_s, the
camera has identified it and locks on: it follows the object itself and
ignores cues. The lock drops when the object leaves the field of view or is no
longer seen, and the camera goes back to the cue.

Takedown (simulation only): with takedown_s, an object held that long is
handed to on_takedown (the dashboard takes the simulated drone down), the lock
is released and the camera goes back to the cues, so triage moves it on to
the next target.
"""

import math
import socket
import threading
import time
import xml.etree.ElementTree as ET

M_PER_DEG = 111320.0


def wrap180(a):
    return (a + 180.0) % 360.0 - 180.0


class SimCamera:
    def __init__(self, get_config, listen=("127.0.0.1", 18999), pan_rate=120.0, tilt_rate=60.0,
                 on_target_deg=0.5, stale_s=6.0, get_objects=None, acquire_s=0.5, takedown_s=None, on_takedown=None):
        self.get_config = get_config  # () -> {"name", "lat", "lon", "hae", "fov_h_deg", "aspect"} or None
        self.get_objects = get_objects or (lambda: [])  # () -> [{"uid", "name", "lat", "lon", "hae"}] it can see
        self.acquire_s = acquire_s
        self.takedown_s, self.on_takedown = takedown_s, on_takedown
        self.takedowns = 0
        self.lock_on = None      # {"uid", "name", "since"} while locked
        self.in_view = {}        # uid -> time it came into view (not yet locked)
        self.locks = 0
        self.listen = listen
        self.pan_rate, self.tilt_rate = pan_rate, tilt_rate
        self.on_target_deg, self.stale_s = on_target_deg, stale_s
        self.lock = threading.Lock()
        self.pan, self.tilt = 0.0, 0.0
        self.cue = None          # latest cue from CoT
        self.cues_rx = 0
        self.last_rx = None

    # ---- CoT in ----
    def _handle(self, data):
        try:
            ev = ET.fromstring(data)
        except ET.ParseError:
            return
        typ, uid = ev.get("type", ""), ev.get("uid", "")
        with self.lock:
            self.last_rx = time.time()
            if typ == "t-x-d-d":
                link = ev.find("detail/link")
                if link is not None and self.cue and link.get("uid") == self.cue["uid"]:
                    self.cue = None
                return
            if not typ.startswith("b-m-p-s-p-i"):
                return
            pt = ev.find("point")
            if pt is None:
                return
            tri = ev.find("detail/__s2m_triage")
            contact = ev.find("detail/contact")
            self.cue = {
                "uid": uid,
                "lat": float(pt.get("lat")), "lon": float(pt.get("lon")), "hae": float(pt.get("hae")),
                "ce": float(pt.get("ce", 0) or 0),
                "track": tri.get("track") if tri is not None else None,
                "callsign": contact.get("callsign") if contact is not None else uid,
                "rx": time.time(),
            }
            self.cues_rx += 1

    def _rx_loop(self):
        while True:
            try:
                s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                s.bind(self.listen)
                print(f"sim camera: listening for CoT on udp://{self.listen[0]}:{self.listen[1]}", flush=True)
                while True:
                    data, _ = s.recvfrom(65535)
                    self._handle(data)
            except OSError as e:
                print(f"sim camera: {e}; retrying", flush=True)
                time.sleep(5)

    # ---- slewing ----
    def _wanted(self, cam, cue):
        kx = M_PER_DEG * math.cos(math.radians(cam["lat"]))
        x = (cue["lon"] - cam["lon"]) * kx
        y = (cue["lat"] - cam["lat"]) * M_PER_DEG
        horiz = math.hypot(x, y)
        dz = cue["hae"] - cam["hae"]
        return math.degrees(math.atan2(x, y)) % 360.0, math.degrees(math.atan2(dz, horiz)), math.hypot(horiz, dz)

    def _fov(self, cam):
        h = float(cam.get("fov_h_deg") or 15.0)
        return h, h / float(cam.get("aspect") or 16 / 9)

    def _visible(self, cam):
        """Objects inside the field of view where the camera points now:
        [(object, pan, tilt, range)]."""
        fh, fv = self._fov(cam)
        out = []
        for o in self.get_objects():
            pan, tilt, rng = self._wanted(cam, o)
            if abs(wrap180(pan - self.pan)) <= fh / 2 and abs(tilt - self.tilt) <= fv / 2:
                out.append((o, pan, tilt, rng))
        return out

    def _acquire(self, cam, now):
        """Update the lock from what is in view."""
        seen = {o["uid"]: (o, p, t, r) for o, p, t, r in self._visible(cam)}
        if self.lock_on:
            if self.lock_on["uid"] in seen:
                if self.takedown_s and self.on_takedown and now - self.lock_on["since"] >= self.takedown_s:
                    self.on_takedown(seen[self.lock_on["uid"]][0])  # held long enough: taken down
                    self.takedowns += 1
                    self.lock_on, self.in_view = None, {}
                    return None
                return seen[self.lock_on["uid"]]
            self.lock_on = None  # lost it: back to the cue
        self.in_view = {u: self.in_view.get(u, now) for u in seen}
        ready = [u for u, t0 in self.in_view.items() if now - t0 >= self.acquire_s]
        if ready:
            u = min(ready, key=lambda u: seen[u][3])  # nearest
            self.lock_on = {"uid": u, "name": seen[u][0].get("name", u), "since": now}
            self.locks += 1
            self.in_view = {}
            return seen[u]
        return None

    def step(self, dt):
        """Advance the slew by dt seconds (the live loop calls it every 0.1 s;
        a simulation can call it on its own clock)."""
        cam = self.get_config()
        if not cam:
            return
        with self.lock:
            now = time.time()
            locked = self._acquire(cam, now)
            if self.cue and now - self.cue["rx"] > self.stale_s:
                self.cue = None  # cue went stale: hold position
            if locked:
                pan_w, tilt_w = locked[1], locked[2]  # follow the object itself
            elif self.cue:
                pan_w, tilt_w, _ = self._wanted(cam, self.cue)
            else:
                return
            dp = wrap180(pan_w - self.pan)
            self.pan = (self.pan + max(-self.pan_rate * dt, min(self.pan_rate * dt, dp))) % 360.0
            dtl = tilt_w - self.tilt
            self.tilt += max(-self.tilt_rate * dt, min(self.tilt_rate * dt, dtl))

    def handle_cot(self, data):
        """Take one CoT message, as if it arrived on the UDP port."""
        self._handle(data)

    def _step_loop(self, dt=0.1):
        while True:
            time.sleep(dt)
            self.step(dt)

    def start(self):
        threading.Thread(target=self._rx_loop, daemon=True).start()
        threading.Thread(target=self._step_loop, daemon=True).start()

    # ---- status ----
    def status(self):
        cam = self.get_config()
        with self.lock:
            out = {"camera": cam, "pan_deg": round(self.pan, 2), "tilt_deg": round(self.tilt, 2),
                   "cues_received": self.cues_rx,
                   "last_cot_age_s": None if self.last_rx is None else round(time.time() - self.last_rx, 1),
                   "listen": f"udp://{self.listen[0]}:{self.listen[1]}", "cue": None, "state": "idle"}
            if cam and self.cue:
                pan_w, tilt_w, rng = self._wanted(cam, self.cue)
                err = math.hypot(wrap180(pan_w - self.pan), tilt_w - self.tilt)
                out["cue"] = {**{k: self.cue[k] for k in ("uid", "lat", "lon", "hae", "ce", "track", "callsign")},
                              "pan_deg": round(pan_w, 2), "tilt_deg": round(tilt_w, 2), "range_m": round(rng, 1),
                              "age_s": round(time.time() - self.cue["rx"], 1)}
                out["state"] = "on target" if err <= self.on_target_deg else "slewing"
                out["error_deg"] = round(err, 2)
            if cam:
                fh, fv = self._fov(cam)
                out["fov_h_deg"], out["fov_v_deg"] = fh, round(fv, 2)
                out["locks"] = self.locks
                out["takedowns"], out["takedown_s"] = self.takedowns, self.takedown_s
                out["locked"] = None
                if self.lock_on:
                    o = next((o for o in self.get_objects() if o["uid"] == self.lock_on["uid"]), None)
                    if o:
                        pan, tilt, rng = self._wanted(cam, o)
                        out["locked"] = {"uid": o["uid"], "name": o.get("name") or self.lock_on["name"], "lat": o["lat"], "lon": o["lon"],
                                         "hae": o["hae"], "pan_deg": round(pan, 2), "tilt_deg": round(tilt, 2),
                                         "range_m": round(rng, 1), "for_s": round(time.time() - self.lock_on["since"], 1)}
                        out["state"] = "locked"
                # What the frame covers at the distance it is looking.
                d = out["locked"]["range_m"] if out["locked"] else (out["cue"] or {}).get("range_m")
                if d:
                    out["footprint_m"] = [round(2 * d * math.tan(math.radians(fh / 2))), round(2 * d * math.tan(math.radians(fv / 2)))]
        return out
