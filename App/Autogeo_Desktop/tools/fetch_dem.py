#!/usr/bin/env python3
"""Download AWS Terrain Tiles (terrarium PNG, z14) covering the AutoGeo bbox.

usage: python3 tools/fetch_dem.py [--out .cache/src/dem] [--bbox S,W,N,E] [--zoom 14]
Tiles are saved as dem/{x}_{y}.png. Existing tiles are skipped.
Source: https://registry.opendata.aws/terrain-tiles/ (Mapzen terrain, public dataset).
"""
import argparse, math, os, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor

URL = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png"


def tile(lat, lon, z):
    n = 2 ** z
    x = int((lon + 180) / 360 * n)
    y = int((1 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2 * n)
    return x, y


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "..", ".cache", "src", "dem"))
    ap.add_argument("--bbox", default="40.02,-7.82,40.65,-7.28")
    ap.add_argument("--zoom", type=int, default=14)
    a = ap.parse_args()
    s, w, n, e = map(float, a.bbox.split(","))
    out = os.path.abspath(a.out); os.makedirs(out, exist_ok=True)
    x0, y0 = tile(n, w, a.zoom); x1, y1 = tile(s, e, a.zoom)
    jobs = [(x, y) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1)]
    print(f"{len(jobs)} tiles x {x0}..{x1} y {y0}..{y1}")

    def get(xy):
        x, y = xy
        p = os.path.join(out, f"{x}_{y}.png")
        if os.path.exists(p) and os.path.getsize(p) > 0:
            return 0
        req = urllib.request.Request(URL.format(z=a.zoom, x=x, y=y), headers={"User-Agent": "autogeo-dem-fetch/1.0"})
        with urllib.request.urlopen(req, timeout=60) as r:
            open(p, "wb").write(r.read())
        return 1

    with ThreadPoolExecutor(8) as ex:
        got = sum(ex.map(get, jobs))
    print(f"downloaded {got}, total {len(jobs)} -> {out}")


if __name__ == "__main__":
    sys.exit(main())
