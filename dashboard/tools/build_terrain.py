#!/usr/bin/env python3
"""Build the 3D view's terrain from USGS 3DEP 1 m lidar DEM (public domain).

Reads only the site window from the cloud-optimised USGS tiles over HTTP,
resamples it to a regular lat/lon grid, converts NAVD88 heights to heights
above the WGS84 ellipsoid (GEOID18 / NADCON5 grids via PROJ), and writes:

  terrain/site.json     grid header (bounds, size, scale, source)
  terrain/site.bin.gz   int16 heights in centimetres, row-major, north row first

Usage (from dashboard/):
  tools/.venv-terrain/bin/python tools/build_terrain.py [--res 2] [--margin 1500]

Needs rasterio, pyproj and numpy (tools/.venv-terrain). The site extent comes
from the arrays' locked GPS (sensor_gps.json) plus --margin metres.
"""

import argparse
import gzip
import json
import math
import os
import sys
import time

import numpy as np
import pyproj
import rasterio
from pyproj import network
from rasterio.env import Env
from rasterio.merge import merge

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASE = "https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/1m/Projects"
UTM = "EPSG:26917"  # NAD83 / UTM 17N, the tiles' CRS


def site_bbox(margin_m):
    with open(os.path.join(HERE, "sensor_gps.json")) as f:
        g = json.load(f)
    la = [v["lat"] for v in g.values()]
    lo = [v["lon"] for v in g.values()]
    mid = math.radians((min(la) + max(la)) / 2)
    dlat = margin_m / 111320
    dlon = margin_m / (111320 * math.cos(mid))
    return min(lo) - dlon, min(la) - dlat, max(lo) + dlon, max(la) + dlat


def bilinear(img, x, y):
    """Sample img at fractional pixel coords (x right, y down). NaN outside."""
    h, w = img.shape
    x0 = np.floor(x).astype(np.int64)
    y0 = np.floor(y).astype(np.int64)
    fx, fy = x - x0, y - y0
    ok = (x0 >= 0) & (y0 >= 0) & (x0 < w - 1) & (y0 < h - 1)
    x0c, y0c = np.clip(x0, 0, w - 2), np.clip(y0, 0, h - 2)
    a = img[y0c, x0c]
    b = img[y0c, x0c + 1]
    c = img[y0c + 1, x0c]
    d = img[y0c + 1, x0c + 1]
    v = a * (1 - fx) * (1 - fy) + b * fx * (1 - fy) + c * (1 - fx) * fy + d * fx * fy
    return np.where(ok, v, np.nan)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--project", default="FL_MiamiDade_D23", help="USGS 1 m DEM project")
    ap.add_argument("--res", type=float, default=2.0, help="output grid spacing, metres")
    ap.add_argument("--margin", type=float, default=1500.0, help="metres round the arrays")
    ap.add_argument("--out", default=os.path.join(HERE, "terrain"))
    a = ap.parse_args()

    west, south, east, north = site_bbox(a.margin)
    to_utm = pyproj.Transformer.from_crs("EPSG:4326", UTM, always_xy=True)
    xs, ys = to_utm.transform([west, east, west, east], [south, south, north, north])
    left, right = math.floor(min(xs)) - 5, math.ceil(max(xs)) + 5
    bottom, top = math.floor(min(ys)) - 5, math.ceil(max(ys)) + 5
    tiles = sorted({(int(x // 10000), int(math.ceil(y / 10000)))
                    for x in (left, right) for y in (bottom, top)})
    urls = [f"/vsicurl/{BASE}/{a.project}/TIFF/USGS_1M_17_x{x}y{y}_{a.project}.tif" for x, y in tiles]
    print(f"site {west:.5f},{south:.5f} to {east:.5f},{north:.5f}; UTM {left}..{right} E, {bottom}..{top} N")
    print("tiles:", ", ".join(u.rsplit("/", 1)[1] for u in urls), flush=True)

    t0 = time.time()
    with Env(GDAL_DISABLE_READDIR_ON_OPEN="EMPTY_DIR", CPL_VSIL_CURL_ALLOWED_EXTENSIONS=".tif",
             GDAL_HTTP_MAX_RETRY="4", GDAL_HTTP_RETRY_DELAY="2", VSI_CACHE="TRUE"):
        srcs = [rasterio.open(u) for u in urls]
        nodata = srcs[0].nodata
        mosaic, transform = merge(srcs, bounds=(left, bottom, right, top), res=1.0, nodata=nodata)
        for s in srcs:
            s.close()
    dem = mosaic[0].astype(np.float32)
    dem[dem == nodata] = np.nan
    print(f"read {dem.shape[1]} x {dem.shape[0]} m in {time.time() - t0:.0f} s;"
          f" {np.isnan(dem).mean() * 100:.1f}% no data", flush=True)

    # Output grid: regular in lat/lon, about res metres, north row first.
    mid = math.radians((south + north) / 2)
    dlat = a.res / 111320
    dlon = a.res / (111320 * math.cos(mid))
    nx = int(round((east - west) / dlon)) + 1
    ny = int(round((north - south) / dlat)) + 1
    lons = west + np.arange(nx) * dlon
    lats = north - np.arange(ny) * dlat
    lon2, lat2 = np.meshgrid(lons, lats)
    ex, ny_ = to_utm.transform(lon2, lat2)
    px = (ex - transform.c) / transform.a - 0.5   # pixel centres
    py = (ny_ - transform.f) / transform.e - 0.5
    navd = bilinear(dem, px, py)
    missing = np.isnan(navd)
    navd[missing] = 0.0  # no data (open water): sea level

    # NAVD88 -> ellipsoid: geoid separation on a coarse grid, interpolated.
    network.set_network_enabled(True)
    grp = pyproj.transformer.TransformerGroup("EPSG:26917+5703", "EPSG:4979", always_xy=True)
    if not grp.best_available:
        sys.exit("PROJ could not get the NOAA geoid grids (network needed)")
    geo = grp.transformers[0]
    gn = 12
    glon = np.linspace(west, east, gn)
    glat = np.linspace(north, south, gn)
    gl2, gt2 = np.meshgrid(glon, glat)
    ge, gnn = to_utm.transform(gl2, gt2)
    _, _, sep = geo.transform(ge, gnn, np.zeros_like(ge))
    sep = np.asarray(sep, dtype=np.float64)
    sx = (lon2 - west) / (east - west) * (gn - 1)
    sy = (north - lat2) / (north - south) * (gn - 1)
    sep_full = bilinear(np.pad(sep, ((0, 1), (0, 1)), mode="edge"), sx, sy)
    hae = navd + sep_full

    cm = np.round(hae * 100).astype(np.int16)
    os.makedirs(a.out, exist_ok=True)
    with gzip.open(os.path.join(a.out, "site.bin.gz.tmp"), "wb", compresslevel=6) as f:
        f.write(cm.tobytes(order="C"))
    os.replace(os.path.join(a.out, "site.bin.gz.tmp"), os.path.join(a.out, "site.bin.gz"))
    header = {
        "west": west, "south": south, "east": east, "north": north,
        "nx": nx, "ny": ny, "scale": 0.01, "dtype": "int16", "order": "rows north to south",
        "datum": "WGS84 ellipsoid height (NAVD88 + GEOID18 via PROJ)",
        "geoid_separation_m": [float(sep.min()), float(sep.max())],
        "source": f"USGS 3DEP 1 m DEM, project {a.project} (public domain)",
        "kind": "bare earth",
        "res_m": a.res, "no_data_filled_pct": float(missing.mean() * 100),
        "built": time.strftime("%Y-%m-%dT%H:%M:%S"),
    }
    with open(os.path.join(a.out, "site.json"), "w") as f:
        json.dump(header, f, indent=1)
    print(f"grid {nx} x {ny}; ground {np.nanmin(navd):.1f}..{np.nanmax(navd):.1f} m NAVD88;"
          f" geoid {sep.min():.2f}..{sep.max():.2f} m; ellipsoid {hae.min():.1f}..{hae.max():.1f} m;"
          f" {os.path.getsize(os.path.join(a.out, 'site.bin.gz')) / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
