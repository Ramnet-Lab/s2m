#!/usr/bin/env python3
"""Buildings and trees for the 3D view, from USGS 3DEP lidar point clouds.

A slow, polite, resumable background job. For each 2023 Miami-Dade lidar tile
(USGS_LPC_FL_MiamiDade_D23) over the site, one at a time:

  1. download it from USGS rockyweb (resumes partial downloads; on HTTP 429
     backs off 15 min, doubling up to 2 h; pauses between tiles),
  2. keep the highest point in each cell of the site's terrain grid (the same
     grid as terrain/site.json), leaving out noise (classes 7, 18) and wires
     (13, 14), as heights above the WGS84 ellipsoid,
  3. delete the tile and publish terrain/surface.bin.gz + surface.json: the
     surface so far, bare earth where no tile has landed yet.

State lives in terrain/work/ (done tiles, the running maximum), so it picks up
where it stopped after a reboot or a block. Needs terrain/site.json first
(tools/build_terrain.py).

Run (from dashboard/), e.g. in the background:
  nohup tools/.venv-terrain/bin/python -u tools/build_surface.py >> ../logs/surface.log 2>&1 &
"""

import gzip
import json
import math
import os
import re
import sys
import time
import urllib.error
import urllib.request

import laspy
import numpy as np
import pyproj
from pyproj import network

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TERRAIN = os.path.join(HERE, "terrain")
WORK = os.path.join(TERRAIN, "work")
S3 = "https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/LPC/Projects/FL_MiamiDade_D23/FL_MiamiDade_1_D23/"
VPC = S3 + "FL_MiamiDade_1_D23.vpc"
LINKS = S3 + "0_file_download_links.txt"
UA = {"User-Agent": "s2m-dashboard terrain (slow, one file at a time)"}
SKIP_CLASSES = (7, 13, 14, 18)  # low noise, wire guard, wire conductor, high noise
FT = 0.3048006096012192          # US survey foot
PAUSE_S = 120                    # between tiles
BACKOFF_S = (900, 7200)          # first and longest wait after a 429


def log(*a):
    print(time.strftime("%Y-%m-%d %H:%M:%S"), *a, flush=True)


def get(url, timeout=120):
    return urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=timeout).read()


def tiles_for(hdr):
    """Download URLs of the tiles whose footprint overlaps the grid."""
    cache = os.path.join(WORK, "tiles.json")
    if os.path.exists(cache):
        with open(cache) as f:
            return json.load(f)
    vpc = json.loads(get(VPC, 300))
    links = get(LINKS).decode().split()
    by_name = {u.rsplit("/", 1)[1]: u for u in links}
    out = []
    for ft in vpc["features"]:
        w, s, e, n = ft["bbox"][:4] if len(ft["bbox"]) == 4 else (ft["bbox"][0], ft["bbox"][1], ft["bbox"][3], ft["bbox"][4])
        if e < hdr["west"] or w > hdr["east"] or n < hdr["south"] or s > hdr["north"]:
            continue
        name = list(ft["assets"].values())[0]["href"].rsplit("/", 1)[1]
        if name in by_name:
            out.append(by_name[name])
    out.sort()
    with open(cache, "w") as f:
        json.dump(out, f, indent=1)
    return out


def download(url, dest):
    """Resumable single-connection download. Waits out 429s. Returns when done."""
    wait = BACKOFF_S[0]
    while True:
        have = os.path.getsize(dest + ".part") if os.path.exists(dest + ".part") else 0
        hdrs = dict(UA)
        if have:
            hdrs["Range"] = f"bytes={have}-"
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=hdrs), timeout=300) as r:
                if have and r.status != 206:
                    have = 0  # server ignored the range: start over
                total = have + int(r.headers.get("Content-Length", 0))
                t0, got = time.time(), 0
                with open(dest + ".part", "ab" if have else "wb") as f:
                    while True:
                        b = r.read(1 << 20)
                        if not b:
                            break
                        f.write(b)
                        got += len(b)
                dt = max(time.time() - t0, 0.001)
                log(f"  downloaded {(have + got) / 1e6:.0f} of {total / 1e6:.0f} MB ({got / dt / 1e6:.2f} MB/s)")
                if total and have + got < total:
                    raise OSError("short read")
            os.replace(dest + ".part", dest)
            return
        except urllib.error.HTTPError as e:
            if e.code in (429, 503):
                ra = e.headers.get("Retry-After")
                pause = int(ra) if ra and ra.isdigit() else wait
                log(f"  HTTP {e.code}: server busy, waiting {pause // 60} min")
                time.sleep(pause)
                wait = min(wait * 2, BACKOFF_S[1])
                continue
            if e.code == 416 and have:  # already complete
                os.replace(dest + ".part", dest)
                return
            raise
        except (urllib.error.URLError, OSError, TimeoutError) as e:
            log(f"  download interrupted ({e}); retrying in 5 min")
            time.sleep(300)


class Grid:
    def __init__(self, hdr):
        self.h = hdr
        self.to_ll = None  # set per tile CRS
        # Geoid separation (NAVD88 -> ellipsoid) on a coarse grid, as build_terrain.py.
        network.set_network_enabled(True)
        grp = pyproj.transformer.TransformerGroup("EPSG:26917+5703", "EPSG:4979", always_xy=True)
        if not grp.best_available:
            sys.exit("PROJ could not get the NOAA geoid grids (network needed)")
        to_utm = pyproj.Transformer.from_crs("EPSG:4326", "EPSG:26917", always_xy=True)
        self.gn = 12
        glon = np.linspace(hdr["west"], hdr["east"], self.gn)
        glat = np.linspace(hdr["north"], hdr["south"], self.gn)
        gl2, gt2 = np.meshgrid(glon, glat)
        ge, gnn = to_utm.transform(gl2, gt2)
        self.sep = np.asarray(grp.transformers[0].transform(ge, gnn, np.zeros_like(ge))[2], dtype=np.float64)

    def sep_at(self, lon, lat):
        h, g = self.h, self.gn
        x = np.clip((lon - h["west"]) / (h["east"] - h["west"]) * (g - 1), 0, g - 1.000001)
        y = np.clip((h["north"] - lat) / (h["north"] - h["south"]) * (g - 1), 0, g - 1.000001)
        x0, y0 = x.astype(int), y.astype(int)
        fx, fy = x - x0, y - y0
        s = self.sep
        return (s[y0, x0] * (1 - fx) * (1 - fy) + s[y0, x0 + 1] * fx * (1 - fy)
                + s[y0 + 1, x0] * (1 - fx) * fy + s[y0 + 1, x0 + 1] * fx * fy)

    def add_tile(self, path, surf):
        """Fold one LAZ tile's highest points into surf (float32 HAE, NaN = none)."""
        h = self.h
        nx, ny = h["nx"], h["ny"]
        n_in = 0
        with laspy.open(path) as f:
            crs = f.header.parse_crs()
            to_ll = pyproj.Transformer.from_crs(crs.sub_crs_list[0] if crs.is_compound else crs, "EPSG:4326", always_xy=True)
            zscale = FT if "foot" in (crs.to_wkt().lower()) else 1.0
            for pts in f.chunk_iterator(4_000_000):
                keep = ~np.isin(np.asarray(pts.classification), SKIP_CLASSES)
                if not keep.any():
                    continue
                x = np.asarray(pts.x)[keep]
                y = np.asarray(pts.y)[keep]
                z = np.asarray(pts.z)[keep] * zscale
                lon, lat = to_ll.transform(x, y)
                col = np.round((lon - h["west"]) / (h["east"] - h["west"]) * (nx - 1)).astype(np.int64)
                row = np.round((h["north"] - lat) / (h["north"] - h["south"]) * (ny - 1)).astype(np.int64)
                ok = (col >= 0) & (col < nx) & (row >= 0) & (row < ny)
                if not ok.any():
                    continue
                idx = row[ok] * nx + col[ok]
                hae = (z[ok] + self.sep_at(lon[ok], lat[ok])).astype(np.float32)
                order = np.argsort(idx, kind="stable")
                idx, hae = idx[order], hae[order]
                u, start = np.unique(idx, return_index=True)
                mx = np.maximum.reduceat(hae, start)
                flat = surf.reshape(-1)
                flat[u] = np.fmax(flat[u], mx)
                n_in += int(ok.sum())
        return n_in


def publish(surf, dem_cm, hdr, done, total):
    """Surface so far: highest lidar point per cell, never below bare earth."""
    dem = dem_cm.astype(np.float32) * 0.01
    out = np.where(np.isnan(surf), dem, np.maximum(surf, dem))
    cm = np.round(out * 100).clip(-32768, 32767).astype(np.int16)
    tmp = os.path.join(TERRAIN, "surface.bin.gz.tmp")
    with gzip.open(tmp, "wb", compresslevel=6) as f:
        f.write(cm.tobytes())
    os.replace(tmp, os.path.join(TERRAIN, "surface.bin.gz"))
    covered = float((~np.isnan(surf)).mean() * 100)
    meta = {k: hdr[k] for k in ("west", "south", "east", "north", "nx", "ny", "scale", "dtype", "order", "res_m")}
    meta.update({
        "kind": "surface (buildings, trees: highest lidar return per cell; bare earth where none yet)",
        "datum": "WGS84 ellipsoid height (NAVD88 + GEOID18 via PROJ)",
        "source": "USGS 3DEP lidar point cloud, FL_MiamiDade_D23 (public domain)",
        "tiles_done": done, "tiles_total": total, "covered_pct": round(covered, 1),
        "built": time.strftime("%Y-%m-%dT%H:%M:%S"),
    })
    with open(os.path.join(TERRAIN, "surface.json.tmp"), "w") as f:
        json.dump(meta, f, indent=1)
    os.replace(os.path.join(TERRAIN, "surface.json.tmp"), os.path.join(TERRAIN, "surface.json"))
    log(f"published surface: {done}/{total} tiles, {covered:.1f}% of cells from lidar")


def main():
    os.makedirs(WORK, exist_ok=True)
    with open(os.path.join(TERRAIN, "site.json")) as f:
        hdr = json.load(f)
    with gzip.open(os.path.join(TERRAIN, "site.bin.gz")) as f:
        dem_cm = np.frombuffer(f.read(), dtype=np.int16).reshape(hdr["ny"], hdr["nx"])
    tiles = tiles_for(hdr)
    state_f = os.path.join(WORK, "done.json")
    done = json.load(open(state_f)) if os.path.exists(state_f) else []
    surf_f = os.path.join(WORK, "surface_max.npy")
    surf = np.load(surf_f) if os.path.exists(surf_f) and done else np.full((hdr["ny"], hdr["nx"]), np.nan, np.float32)
    log(f"{len(tiles)} tiles over the site, {len(done)} done")
    grid = Grid(hdr)
    for i, url in enumerate(tiles):
        name = url.rsplit("/", 1)[1]
        if name in done:
            continue
        log(f"tile {len(done) + 1}/{len(tiles)}: {name}")
        dest = os.path.join(WORK, name)
        download(url, dest)
        t0 = time.time()
        try:
            n = grid.add_tile(dest, surf)
        except Exception as e:  # a corrupt file: fetch it again next run
            log(f"  could not read {name}: {e}; removing it")
            os.remove(dest)
            continue
        log(f"  {n / 1e6:.1f} M points on the grid in {time.time() - t0:.0f} s")
        np.save(surf_f + ".tmp.npy", surf)
        os.replace(surf_f + ".tmp.npy", surf_f)
        done.append(name)
        with open(state_f, "w") as f:
            json.dump(done, f)
        os.remove(dest)
        publish(surf, dem_cm, hdr, len(done), len(tiles))
        if len(done) < len(tiles):
            time.sleep(PAUSE_S)
    log("all tiles done")


if __name__ == "__main__":
    main()
