"""Camera triage: of all live s2m detections, pick one for the camera.

Inputs, once a second: s2m's cues (bearing wedges and fixes), the POI boxes
drawn on the map, and the camera's position. Output: the one detection the
camera should look at, where to point (pan/tilt/range from the camera), and
why. Only that target is sent to the camera system, so it never gets
conflicting cues.

Ranking (smaller is better):
  1. Distance from the detection to the nearest POI box. A bearing-only
     detection counts with its whole search wedge, so a bearing through a box
     scores 0 although its range is unknown; a fix counts with its error
     circle. With no POI boxes, the distance to the camera instead.
  2. Ties (e.g. several inside boxes): a fix before a bearing, then nearer the
     camera.
The current target is kept unless a challenger is clearly better (SWITCH_M
closer) and it has held for HOLD_S, so the camera does not flip between
detections. A target that disappears is dropped at once.

Aim: a fix is aimed at. A bearing with an altitude band (s2m's ray.band: the
stretch of bearing 20-155 m above the ground, say) is framed: the band, +- the
bearing's error cone, is projected into the camera's view and the camera is
aimed at the middle of what it sees, so the whole band sits in the frame. If
the bearing also passes through the POI box, only the part of the band inside
the box is framed. If the band is taller or wider than the camera's field of
view (fov_h_deg, aspect, with 20 % margin), it is split into frames along the
band, nearest the middle first, and the camera steps through them every
dwell_s. A bearing without a band is aimed at its plotted point, or at the
middle of the stretch inside the POI box. The cue is always a point on the
camera's line of sight, at the band's distance (for focus).

Geometry is flat (local east/north metres round the camera), fine over a few km.
"""

import math
import time

SWITCH_M = 50.0   # a challenger must be this much closer to take over
HOLD_S = 3.0      # minimum time on a target before switching
FOV_H_DEG = 15.0  # camera horizontal field of view, unless the camera config says
ASPECT = 16 / 9   # width / height of the picture
DWELL_S = 2.0     # time on each frame when a band needs several
MARGIN = 1.2      # the band must fit the field of view with this much to spare
M_PER_DEG = 111320.0


class Frame:
    """Local flat east/north metres round an origin."""

    def __init__(self, lat0, lon0):
        self.lat0, self.lon0 = lat0, lon0
        self.kx = M_PER_DEG * math.cos(math.radians(lat0))

    def xy(self, lat, lon):
        return ((lon - self.lon0) * self.kx, (lat - self.lat0) * M_PER_DEG)

    def ll(self, x, y):
        return (self.lat0 + y / M_PER_DEG, self.lon0 + x / self.kx)


def _seg_pt(p, a, b):
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    L = dx * dx + dy * dy
    t = 0.0 if L == 0 else max(0.0, min(1.0, ((p[0] - ax) * dx + (p[1] - ay) * dy) / L))
    return math.hypot(p[0] - (ax + t * dx), p[1] - (ay + t * dy))


def _cross(o, a, b):
    return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])


def _segs_cross(a, b, c, d):
    d1, d2, d3, d4 = _cross(c, d, a), _cross(c, d, b), _cross(a, b, c), _cross(a, b, d)
    return (d1 > 0) != (d2 > 0) and (d3 > 0) != (d4 > 0)


def _in_poly(p, poly):
    inside = False
    n = len(poly)
    for i in range(n):
        (x1, y1), (x2, y2) = poly[i], poly[(i + 1) % n]
        if (y1 > p[1]) != (y2 > p[1]) and p[0] < x1 + (p[1] - y1) * (x2 - x1) / (y2 - y1):
            inside = not inside
    return inside


def poly_dist(a, b):
    """Distance between two polygons (lists of (x, y)); 0 if they overlap."""
    if any(_in_poly(p, b) for p in a) or any(_in_poly(p, a) for p in b):
        return 0.0
    ea = list(zip(a, a[1:] + a[:1]))
    eb = list(zip(b, b[1:] + b[:1]))
    if any(_segs_cross(p, q, r, s) for p, q in ea for r, s in eb):
        return 0.0
    return min(min(_seg_pt(p, r, s) for p in a for r, s in eb),
               min(_seg_pt(p, r, s) for p in b for r, s in ea))


def rect_poly(fr, poi):
    (s, w), (n, e) = poi["bounds"]
    return [fr.xy(s, w), fr.xy(s, e), fr.xy(n, e), fr.xy(n, w)]


def wedge_poly(fr, cue):
    """Ground footprint of a bearing cue: the ray points +- half width across."""
    az = math.radians(cue["sources"][0]["az_deg"])
    px, py = math.cos(az), -math.sin(az)  # across the bearing
    pts = cue["ray"]["points"]
    left = [(x + px * p["half_width_m"], y + py * p["half_width_m"]) for p in pts for x, y in [fr.xy(p["lat"], p["lon"])]]
    right = [(x - px * p["half_width_m"], y - py * p["half_width_m"]) for p in pts for x, y in [fr.xy(p["lat"], p["lon"])]]
    return left + right[::-1]


def circle_poly(fr, lat, lon, r, n=16):
    cx, cy = fr.xy(lat, lon)
    r = max(r, 1.0)
    return [(cx + r * math.cos(2 * math.pi * k / n), cy + r * math.sin(2 * math.pi * k / n)) for k in range(n)]


def footprint(fr, cue):
    if cue.get("kind") == "fix" and cue.get("fix"):
        f = cue["fix"]
        return circle_poly(fr, f["lat"], f["lon"], f.get("err_m", 0.0))
    if cue.get("kind") == "bearing" and cue.get("ray") and cue.get("sources"):
        return wedge_poly(fr, cue)
    return None


def aim_point(fr, cue, poi_poly):
    """(lat, lon, hae) to point the camera at."""
    if cue["kind"] == "fix":
        f = cue["fix"]
        return f["lat"], f["lon"], f["hae"]
    pts = cue["ray"]["points"]
    a = cue["ray"]["aim"]
    plotted = (a["lat"], a["lon"], a["hae"])
    if poi_poly is None:
        return plotted
    # Walk the centre line finely; if it runs through the box, aim at the
    # middle of the stretch inside. Otherwise the plotted point.
    inside = []
    for i in range(len(pts) - 1):
        p, q = pts[i], pts[i + 1]
        for k in range(8):
            t = k / 8
            lat = p["lat"] + (q["lat"] - p["lat"]) * t
            lon = p["lon"] + (q["lon"] - p["lon"]) * t
            if _in_poly(fr.xy(lat, lon), poi_poly):
                inside.append((lat, lon, p["hae"] + (q["hae"] - p["hae"]) * t))
    return inside[len(inside) // 2] if inside else plotted


def _ray_ranges_in_poly(fr, cue, poly):
    """Slant ranges (first, last) where the bearing's centre line is inside
    the polygon, or None."""
    pts = cue["ray"]["points"]
    inside = []
    for i in range(len(pts) - 1):
        p, q = pts[i], pts[i + 1]
        for k in range(8):
            t = k / 8
            if _in_poly(fr.xy(p["lat"] + (q["lat"] - p["lat"]) * t, p["lon"] + (q["lon"] - p["lon"]) * t), poly):
                inside.append(p["range_m"] + (q["range_m"] - p["range_m"]) * t)
    return (min(inside), max(inside)) if inside else None


def _look(cam, fr, x, y, hae):
    """Pan (deg true), tilt (deg) and slant range from the camera to local (x, y, hae)."""
    cx, cy = fr.xy(cam["lat"], cam["lon"])
    dx, dy, dz = x - cx, y - cy, hae - cam["hae"]
    h = math.hypot(dx, dy)
    return math.degrees(math.atan2(dx, dy)) % 360.0, math.degrees(math.atan2(dz, h)), math.hypot(h, dz)


def _wrap(a):
    return (a + 180.0) % 360.0 - 180.0


def _band_box(cam, fr, cue, r0, r1):
    """The stretch r0..r1 of the bearing, +- its error cone, as the camera sees
    it: (pan centre, tilt centre, width deg, height deg, centre-line samples
    [(pan, tilt, range from camera)])."""
    s, ray = cue["sources"][0], cue["ray"]
    sx, sy = fr.xy(s["sensor_lat"], s["sensor_lon"])
    floor = s.get("sensor_ground_hae", s["sensor_hae"] - 5.0)
    k = ray.get("sigma_multiplier", 2.0)
    da, de = k * ray["az_sigma_deg"], k * ray["el_sigma_deg"]
    n = 8
    rs = [r0 * (r1 / r0) ** (i / (n - 1)) for i in range(n)] if r1 > r0 > 0 else [max(r0, 1.0)]
    corners, line = [], []
    for r in rs:
        for oa in (-da, 0.0, da):
            for oe in (-de, 0.0, de):
                a, e = math.radians(s["az_deg"] + oa), math.radians(s["el_deg"] + oe)
                x, y = sx + r * math.cos(e) * math.sin(a), sy + r * math.cos(e) * math.cos(a)
                hae = s["sensor_hae"] + r * math.sin(e)
                if hae < floor:
                    continue  # below the ground
                look = _look(cam, fr, x, y, hae)
                corners.append(look)
                if oa == 0.0 and oe == 0.0:
                    line.append(look)
    ref = line[len(line) // 2][0]
    pans = [_wrap(c[0] - ref) for c in corners]
    tilts = [c[1] for c in corners]
    pc = (ref + (max(pans) + min(pans)) / 2) % 360.0
    return pc, (max(tilts) + min(tilts)) / 2, max(pans) - min(pans), max(tilts) - min(tilts), line


def band_framing(cam, cue, poi_poly, now):
    """Where to point the camera to see a bearing's altitude band, and whether
    it fits the field of view. None if the cue has no band."""
    band = (cue.get("ray") or {}).get("band")
    if cue.get("kind") != "bearing" or not band:
        return None
    fr = Frame(cam["lat"], cam["lon"])
    fov_h = float(cam.get("fov_h_deg") or FOV_H_DEG)
    fov_v = fov_h / float(cam.get("aspect") or ASPECT)
    dwell = float(cam.get("dwell_s") or DWELL_S)
    r0, r1 = band["start"]["range_m"], band["end"]["range_m"]
    in_poi = False
    if poi_poly is not None:
        stretch = _ray_ranges_in_poly(fr, cue, poi_poly)
        if stretch and stretch[0] <= r1 and stretch[1] >= r0:
            r0, r1, in_poi = max(r0, stretch[0]), min(r1, stretch[1]), True
    pc, tc, need_h, need_v, _ = _band_box(cam, fr, cue, r0, r1)
    fits = need_h * MARGIN <= fov_h and need_v * MARGIN <= fov_v
    nframes = 1 if fits else max(2, math.ceil(max(need_h * MARGIN / fov_h, need_v * MARGIN / fov_v)))
    # Frames along the band, split evenly in log range (as the camera sees
    # it, the near part is bigger), visited middle first.
    edges = [r0 * (r1 / r0) ** (i / nframes) for i in range(nframes + 1)]
    order = sorted(range(nframes), key=lambda i: (abs(i - (nframes - 1) / 2), i))
    idx = order[int(now // dwell) % nframes] if nframes > 1 else 0
    fp, ft, fw, fh, line = _band_box(cam, fr, cue, edges[idx], edges[idx + 1])
    # The cue: on the camera's line of sight to the frame centre, at the
    # distance of the band point nearest it.
    near = min(line, key=lambda l: math.hypot(_wrap(l[0] - fp), l[1] - ft))
    d = near[2]
    cx, cy = fr.xy(cam["lat"], cam["lon"])
    p, t = math.radians(fp), math.radians(ft)
    lat, lon = fr.ll(cx + d * math.cos(t) * math.sin(p), cy + d * math.cos(t) * math.cos(p))
    return {
        "point": (lat, lon, cam["hae"] + d * math.sin(t)),
        "framing": {
            "band_agl_m": [band["min_agl_m"], band["max_agl_m"]],
            "band_range_m": [round(r0, 1), round(r1, 1)], "in_poi": in_poi,
            "fov_h_deg": fov_h, "fov_v_deg": round(fov_v, 2),
            "need_h_deg": round(need_h, 2), "need_v_deg": round(need_v, 2),
            "fits": fits, "frames": nframes, "frame": idx + 1,
            "frame_h_deg": round(fw, 2), "frame_v_deg": round(fh, 2),
            "pan_deg": round(fp, 2), "tilt_deg": round(ft, 2),
            "pan_span_deg": [round((pc - need_h / 2) % 360.0, 2), round((pc + need_h / 2) % 360.0, 2)],
            "tilt_span_deg": [round(tc - need_v / 2, 2), round(tc + need_v / 2, 2)],
            "dwell_s": dwell,
        },
    }


def pointing(cam, tgt):
    """Pan (deg true), tilt (deg up) and slant range (m) from camera to target."""
    fr = Frame(cam["lat"], cam["lon"])
    x, y = fr.xy(tgt[0], tgt[1])
    dz = tgt[2] - cam["hae"]
    horiz = math.hypot(x, y)
    return {
        "pan_deg": math.degrees(math.atan2(x, y)) % 360.0,
        "tilt_deg": math.degrees(math.atan2(dz, horiz)),
        "range_m": math.hypot(horiz, dz),
        "lat": tgt[0], "lon": tgt[1], "hae": tgt[2],
    }


class Triage:
    def __init__(self):
        self.target = None      # track uid
        self.since = 0.0        # when the current target was chosen

    def update(self, cues, pois, cam, now=None):
        now = time.time() if now is None else now
        fr = Frame(cam["lat"], cam["lon"])
        cam_pt = [fr.xy(cam["lat"], cam["lon"])]
        polys = [(p, rect_poly(fr, p)) for p in pois]
        scored = []
        for c in cues:
            fp = footprint(fr, c)
            if not fp:
                continue
            d_cam = poly_dist(fp, cam_pt * 3)
            if polys:
                d, poi = min(((poly_dist(fp, pp), (p, pp)) for p, pp in polys), key=lambda t: t[0])
            else:
                d, poi = d_cam, None
            scored.append({
                "track": c["track"], "kind": c["kind"],
                "nodes": [s["node"] for s in c.get("sources", [])],
                "dist_m": round(d, 1), "cam_dist_m": round(d_cam, 1),
                "poi": poi[0]["name"] if poi else None,
                "_rank": (d, 0 if c["kind"] == "fix" else 1, d_cam),
                "_cue": c, "_poi_poly": poi[1] if poi else None,
            })
        scored.sort(key=lambda s: s["_rank"])
        cur = next((s for s in scored if s["track"] == self.target), None)
        best = scored[0] if scored else None
        reason = None
        if best is None:
            chosen, reason = None, "no detections"
        elif cur is None:
            chosen, reason = best, "new target" if self.target is None else "previous target gone"
        elif best is cur:
            chosen, reason = cur, "still the best"
        elif now - self.since >= HOLD_S and best["dist_m"] + SWITCH_M <= cur["dist_m"]:
            chosen, reason = best, f"{cur['dist_m'] - best['dist_m']:.0f} m closer than the previous target"
        else:
            chosen, reason = cur, "held (challenger not clearly better)"
        if chosen is None:
            self.target = None
        elif chosen["track"] != self.target:
            self.target, self.since = chosen["track"], now
        out = {
            "time": now, "camera": cam, "pois": len(pois), "reason": reason,
            "ranking": "distance to nearest POI box" if pois else "distance to camera (no POI boxes)",
            "candidates": [{k: v for k, v in s.items() if not k.startswith("_")} for s in scored],
            "target": None,
        }
        if chosen:
            framed = band_framing(cam, chosen["_cue"], chosen["_poi_poly"], now)
            tgt = framed["point"] if framed else aim_point(fr, chosen["_cue"], chosen["_poi_poly"])
            out["target"] = {k: v for k, v in chosen.items() if not k.startswith("_")}
            out["target"]["since"] = self.since
            out["target"]["aim"] = pointing(cam, tgt)
            out["target"]["framing"] = framed["framing"] if framed else None
            out["target"]["err_m"] = (chosen["_cue"]["fix"]["err_m"] if chosen["kind"] == "fix"
                                      else chosen["_cue"]["ray"].get("aim_err_m", 0.0))
        return out


def cot_spi(result, uid="s2m-camera-cue", stale_s=5):
    """CoT for the camera system: one sensor point of interest (b-m-p-s-p-i)
    at the triaged aim point, or a delete when there is no target."""
    from datetime import datetime, timedelta, timezone

    now = datetime.now(timezone.utc)
    ts = lambda t: t.strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
    t = result.get("target")
    if not t:
        return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}-delete" '
                f'type="t-x-d-d" how="h-g-i-g-o" time="{ts(now)}" start="{ts(now)}" stale="{ts(now + timedelta(seconds=20))}">'
                f'<point lat="0" lon="0" hae="0" ce="9999999" le="9999999"/><detail><link uid="{uid}" relation="none" type="none"/>'
                f'<__forcedelete/></detail></event>')
    a = t["aim"]
    esc = lambda s: str(s).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")
    fm = t.get("framing")
    remarks = (f'Camera cue: {t["kind"]} {t["track"]} from {", ".join(t["nodes"])}; pan {a["pan_deg"]:.1f} tilt {a["tilt_deg"]:.1f} '
               f'range {a["range_m"]:.0f} m; {result["ranking"]}: {t["dist_m"]:.0f} m' + (f' ({t["poi"]})' if t["poi"] else ""))
    fattr = ""
    if fm:
        remarks += (f'; altitude band {fm["band_agl_m"][0]:.0f}-{fm["band_agl_m"][1]:.0f} m AGL needs '
                    f'{fm["need_h_deg"]:.1f} x {fm["need_v_deg"]:.1f} deg of {fm["fov_h_deg"]:.0f} x {fm["fov_v_deg"]:.1f}'
                    + ("" if fm["fits"] else f', frame {fm["frame"]}/{fm["frames"]}'))
        fattr = (f' fov_h="{fm["fov_h_deg"]:.1f}" fov_v="{fm["fov_v_deg"]:.2f}" need_h="{fm["need_h_deg"]:.2f}" '
                 f'need_v="{fm["need_v_deg"]:.2f}" fits="{str(fm["fits"]).lower()}" frame="{fm["frame"]}" frames="{fm["frames"]}" '
                 f'band_lo="{fm["band_agl_m"][0]:.0f}" band_hi="{fm["band_agl_m"][1]:.0f}"')
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><event version="2.0" uid="{uid}" type="b-m-p-s-p-i" '
            f'how="m-p" time="{ts(now)}" start="{ts(now)}" stale="{ts(now + timedelta(seconds=stale_s))}">'
            f'<point lat="{a["lat"]:.7f}" lon="{a["lon"]:.7f}" hae="{a["hae"]:.1f}" ce="{max(t["err_m"], 1):.1f}" le="9999999"/>'
            f'<detail><contact callsign="CAM CUE {esc(t["track"].replace("s2m-", ""))}"/><remarks>{esc(remarks)}</remarks>'
            f'<__s2m_triage track="{esc(t["track"])}" kind="{t["kind"]}" pan="{a["pan_deg"]:.2f}" tilt="{a["tilt_deg"]:.2f}" '
            f'range="{a["range_m"]:.1f}" poi="{esc(t["poi"] or "")}" dist="{t["dist_m"]:.1f}"{fattr}/>'
            f'<link uid="{esc(t["track"])}" relation="p-p" type="a-u-A-M-F-Q"/></detail></event>')
