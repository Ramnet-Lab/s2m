"""Lines of bearing for TAK (WinTAK, ATAK): one CoT drawing line per sensor per
s2m track, from the array to s2m's position for the drone.

  single-array track  array -> its plotted point (halfway up the altitude
                      band, or s2m's assumed range), orange
  fused track         each array behind the fix -> the fix, red

Each line is a u-d-f drawing (two link points) with a stable uid per track
and array, re-sent every update with a short stale time. TAK does not reliably
age drawings out, so a line whose track or array is gone (drone down, out of
range, track ended) is deleted with t-x-d-d, repeated for DELETE_REPEATS
updates in case a datagram is lost. The uids of lines sent are kept on disk,
so lines left over from before a dashboard restart are deleted too. Sent to
every output whose content is "lobs" (S2M tab -> Outputs: "Lines of bearing").
"""

import json
import os

from datetime import datetime, timedelta, timezone

STALE_S = 5
WEIGHT = 3
DELETE_REPEATS = 5  # updates (about 1 s apart) a delete is sent for


def _argb(hex_rgb, alpha=0xFF):
    """TAK colour: ARGB as a signed 32-bit integer."""
    v = (alpha << 24) | int(hex_rgb.lstrip("#"), 16)
    return v - (1 << 32) if v >= 1 << 31 else v


BEARING = _argb("#f97316")   # orange, as on the dashboard map
FIX = _argb("#dc2626")       # red


def _ts(t):
    return t.strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


def _esc(s):
    return str(s).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def _short(track):
    """Short label for a track: the drone for a sim track (T3-1), else the end of its candidate id."""
    cand = track.split("-sensor-", 1)[-1]
    return cand.split("-", 2)[-1] if cand.startswith("SIM-") else cand[-6:]


def lines(cues):
    """{uid: (sensor (lat, lon, hae), end (lat, lon, hae), colour, callsign, remarks)} for s2m's cues."""
    out = {}
    for c in cues:
        track = c.get("track", "")
        name = track.replace("s2m-", "")
        if c.get("kind") == "fix" and c.get("fix"):
            f = c["fix"]
            end, colour, what = (f["lat"], f["lon"], f["hae"]), FIX, f"fix ±{f.get('err_m', 0):.0f} m"
        elif c.get("kind") == "bearing" and c.get("ray"):
            a = c["ray"]["aim"]
            end, colour = (a["lat"], a["lon"], a["hae"]), BEARING
            what = f"bearing, range {c['ray'].get('range_source', '?')} ({a['range_m']:.0f} m)"
        else:
            continue
        for s in c.get("sources", []):
            node = s["node"]
            out[f"s2m-lob-{name}-{node}"] = (
                (s["sensor_lat"], s["sensor_lon"], s["sensor_hae"]), end, colour,
                f"LOB {node.replace('-sensor', '')} → {_short(track)}",
                f"s2m line of bearing: {node} to {track} ({what}); az {s['az_deg']:.1f} el {s['el_deg']:.1f}")
    return out


def cot_line(uid, sensor, end, colour, callsign, remarks):
    now = datetime.now(timezone.utc)
    pt = lambda p: f'{p[0]:.7f},{p[1]:.7f},{p[2]:.1f}'
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{_esc(uid)}" type="u-d-f" '
            f'how="m-g" time="{_ts(now)}" start="{_ts(now)}" stale="{_ts(now + timedelta(seconds=STALE_S))}">'
            f'<point lat="{sensor[0]:.7f}" lon="{sensor[1]:.7f}" hae="{sensor[2]:.1f}" ce="9999999" le="9999999"/>'
            f'<detail><link point="{pt(sensor)}"/><link point="{pt(end)}"/>'
            f'<strokeColor value="{colour}"/><strokeWeight value="{WEIGHT}"/><labels_on value="false"/>'
            f'<contact callsign="{_esc(callsign)}"/><remarks>{_esc(remarks)}</remarks></detail></event>')


def cot_delete(uid):
    now = datetime.now(timezone.utc)
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{_esc(uid)}-delete" '
            f'type="t-x-d-d" how="h-g-i-g-o" time="{_ts(now)}" start="{_ts(now)}" stale="{_ts(now + timedelta(seconds=20))}">'
            f'<point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{_esc(uid)}" relation="none" '
            f'type="u-d-f"/><__forcedelete/></detail></event>')


class LobSender:
    """Turns s2m's cues into line CoT each update, and deletes lines that went
    away (repeatedly), including ones sent before a restart (state_file)."""

    def __init__(self, state_file=None):
        self.state_file = state_file
        self.sent = set()
        self.deleting = {}  # uid -> deletes still to send
        try:
            with open(state_file) as f:
                self.deleting = {uid: DELETE_REPEATS for uid in json.load(f)}  # left over: delete
        except (OSError, ValueError, TypeError):
            pass

    def clear_all(self):
        """Delete every line sent (or still being deleted)."""
        for uid in self.sent | set(self.deleting):
            self.deleting[uid] = DELETE_REPEATS
        self.sent = set()

    def messages(self, cues):
        now = lines(cues)
        for uid in self.sent - now.keys():
            self.deleting[uid] = DELETE_REPEATS
        for uid in now:
            self.deleting.pop(uid, None)
        msgs = [cot_line(uid, *v) for uid, v in now.items()]
        for uid in list(self.deleting):
            msgs.append(cot_delete(uid))
            self.deleting[uid] -= 1
            if self.deleting[uid] <= 0:
                del self.deleting[uid]
        self._save(set(now) | set(self.deleting))
        self.sent = set(now)
        return msgs

    def _save(self, keep):
        if not self.state_file or keep == getattr(self, "_saved", None):
            return
        try:
            tmp = self.state_file + ".tmp"
            with open(tmp, "w") as f:
                json.dump(sorted(keep), f)
            os.replace(tmp, self.state_file)
            self._saved = keep
        except OSError:
            pass
