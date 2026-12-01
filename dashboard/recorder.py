"""Detection event recorder for the map page.

Takes a snapshot of what the map shows (s2m's processed detections, i.e. its
cues, plus the friendly CoT units) every `period_s` and keeps the last
`pre_s` seconds in a rolling buffer. When a detection appears, an event starts
with that buffer as its pre-roll, records while any detection is active, and
ends `post_s` seconds after the last one. Finished events are saved to
`directory` as gzipped JSON (`<id>.json.gz`, plus a small `<id>.meta.json`)
and the oldest are pruned beyond `keep`.
"""

import collections
import gzip
import json
import os
import re
import threading
import time

ID_RE = re.compile(r"^\d{8}-\d{6}(?:-\d+)?$")


class Recorder:
    def __init__(self, directory, get_tracks, get_cues, pre_s=15.0, post_s=15.0,
                 period_s=0.5, keep=500, max_s=600.0, get_extra=None):
        self.dir = directory
        self.get_tracks = get_tracks  # now -> [track]
        self.get_cues = get_cues      # () -> [cue]
        self.get_extra = get_extra    # () -> dict merged into each frame (e.g. triage)
        self.pre_s, self.post_s, self.period_s = pre_s, post_s, period_s
        self.keep, self.max_s = keep, max_s
        self.ring = collections.deque()
        self.active = None
        self.index = []  # finished events' metadata, newest first
        self.lock = threading.Lock()

    # ---- persistence ----
    def load(self):
        os.makedirs(self.dir, exist_ok=True)
        metas = []
        for name in os.listdir(self.dir):
            if name.endswith(".meta.json"):
                try:
                    with open(os.path.join(self.dir, name)) as f:
                        metas.append(json.load(f))
                except (OSError, ValueError):
                    pass
        metas.sort(key=lambda m: m["start"], reverse=True)
        with self.lock:
            self.index = metas

    def _path(self, eid, ext):
        return os.path.join(self.dir, eid + ext)

    def _write(self, ev):
        meta = self._meta(ev, recording=False)
        body = gzip.compress(json.dumps({"meta": meta, "frames": ev["frames"]},
                                        separators=(",", ":")).encode())
        for ext, data in ((".json.gz", body), (".meta.json", json.dumps(meta).encode())):
            tmp = self._path(ev["id"], ext + ".tmp")
            with open(tmp, "wb") as f:
                f.write(data)
            os.replace(tmp, self._path(ev["id"], ext))
        with self.lock:
            self.index.insert(0, meta)
            old = self.index[self.keep:]
            del self.index[self.keep:]
        for m in old:
            for ext in (".json.gz", ".meta.json"):
                try:
                    os.remove(self._path(m["id"], ext))
                except OSError:
                    pass

    # ---- recording ----
    @staticmethod
    def _meta(ev, recording):
        return {
            "id": ev["id"],
            "start": ev["frames"][0]["t"],
            "end": ev["frames"][-1]["t"],
            "detect_start": ev["first_cue"],
            "detect_end": ev["last_cue"],
            "tracks": sorted(ev["tracks"]),
            "nodes": sorted(ev["nodes"]),
            "kinds": sorted(ev["kinds"]),
            "frames": len(ev["frames"]),
            "recording": recording,
        }

    def _new_id(self, t):
        base = time.strftime("%Y%m%d-%H%M%S", time.localtime(t))
        eid, n = base, 1
        while os.path.exists(self._path(eid, ".json.gz")):
            n += 1
            eid = f"{base}-{n}"
        return eid

    def step(self, now):
        try:
            cues = self.get_cues() or []
        except Exception:
            cues = []
        frame = {"t": round(now, 2), "tracks": self.get_tracks(now), "cues": cues}
        if self.get_extra:
            try:
                frame.update(self.get_extra() or {})
            except Exception:
                pass
        self.ring.append(frame)
        while self.ring and self.ring[0]["t"] < now - self.pre_s:
            self.ring.popleft()
        done = None
        with self.lock:
            ev = self.active
            if cues and ev is None:
                ev = self.active = {"id": self._new_id(now), "frames": list(self.ring),
                                    "first_cue": now, "last_cue": now,
                                    "tracks": set(), "nodes": set(), "kinds": set()}
            elif ev is not None:
                ev["frames"].append(frame)
            if ev is not None:
                if cues:
                    ev["last_cue"] = now
                    for c in cues:
                        ev["tracks"].add(c.get("track", c.get("uid", "?")))
                        ev["kinds"].add(c.get("kind", "?"))
                        for s in c.get("sources", []):
                            ev["nodes"].add(s.get("node", "?"))
                quiet = now - ev["last_cue"] >= self.post_s
                too_long = now - ev["frames"][0]["t"] >= self.max_s
                if quiet or too_long:
                    done, self.active = ev, None
        if done:
            self._write(done)

    def run(self):
        self.load()
        while True:
            t0 = time.time()
            try:
                self.step(t0)
            except Exception as e:  # keep recording through a bad frame
                print(f"recorder: {e}", flush=True)
            time.sleep(max(0.05, self.period_s - (time.time() - t0)))

    # ---- API ----
    def list(self):
        with self.lock:
            out = list(self.index)
            if self.active:
                out.insert(0, self._meta(self.active, recording=True))
        return out

    def get_gz(self, eid):
        """Gzipped JSON of a finished event, or of the one recording now."""
        if not ID_RE.match(eid or ""):
            return None
        with self.lock:
            if self.active and self.active["id"] == eid:
                ev = self.active
                data = {"meta": self._meta(ev, recording=True), "frames": list(ev["frames"])}
                return gzip.compress(json.dumps(data, separators=(",", ":")).encode())
        try:
            with open(self._path(eid, ".json.gz"), "rb") as f:
                return f.read()
        except OSError:
            return None
