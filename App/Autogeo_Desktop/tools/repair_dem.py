#!/usr/bin/env python3
"""Find and re-download broken tiles of the data pack's elevation grid (data/dem.u16).

AWS has holes at z14 (tiles that decode as "no data", e.g. around 40.02 N); those pixels
are filled from the z13 / z12 / z11 parent tiles, bilinear (≈ 19 m instead of ≈ 9.5 m cells).

A 256 px tile is broken when it holds empty cells (0) or values below -100 m (nothing in
mainland Portugal is below sea level; junk like this once came from a failed merge).
Each broken tile is fetched again from AWS Terrain Tiles (terrarium z14, the source of the
whole grid) and written in place. Run with --check to only list them.

    python3 tools/repair_dem.py [--data data] [--check]
"""
import argparse, io, json, os, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor

import numpy as np
from PIL import Image

URL = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png"
T = 256


def main():
    ap = argparse.ArgumentParser()
    here = os.path.dirname(os.path.abspath(__file__))
    ap.add_argument("--data", default=os.path.join(here, "..", "data"))
    ap.add_argument("--check", action="store_true", help="list broken tiles, change nothing")
    a = ap.parse_args()
    meta = json.load(open(os.path.join(a.data, "meta.json")))["dem"]
    w, h, z = meta["w"], meta["h"], meta["z"]
    off, sc = meta["offset"], meta["scale"]
    tx0, ty0 = meta["px0"] // T, meta["py0"] // T
    grid = np.memmap(os.path.join(a.data, "dem.u16"), dtype="<u2", mode="r" if a.check else "r+", shape=(h, w))

    bad = []
    for ty in range(h // T):
        for tx in range(w // T):
            t = grid[ty * T:(ty + 1) * T, tx * T:(tx + 1) * T]
            e = t.astype(np.float32) * sc - off
            if (t == 0).any() or (e < -100).any():
                bad.append((tx, ty))
    print(f"{len(bad)} broken tiles of {(w // T) * (h // T)}")
    if a.check or not bad:
        return

    def get(zz, x, y):
        req = urllib.request.Request(URL.format(z=zz, x=x, y=y), headers={"User-Agent": "autogeo-dem-repair/1.0"})
        with urllib.request.urlopen(req, timeout=60) as r:
            img = np.asarray(Image.open(io.BytesIO(r.read())).convert("RGB"), dtype=np.float32)
        return img[..., 0] * 256 + img[..., 1] + img[..., 2] / 256 - 32768

    def fetch(xy):
        tx, ty = xy
        x, y = tx0 + tx, ty0 + ty
        ele = get(z, x, y)
        # AWS has holes at z14 (tiles of "no data"): fill them from the parent tiles, bilinear
        for up in (1, 2, 3):
            gap = ele < -1000
            if not gap.any():
                break
            f = 2 ** up
            p = get(z - up, x >> up, y >> up)
            ox, oy = (x - ((x >> up) << up)) * T / f, (y - ((y >> up) << up)) * T / f
            jj, ii = np.mgrid[0:T, 0:T].astype(np.float32)
            fx = np.clip(ox + (ii + 0.5) / f - 0.5, 0, T - 1)
            fy = np.clip(oy + (jj + 0.5) / f - 0.5, 0, T - 1)
            x0, y0 = np.floor(fx).astype(int), np.floor(fy).astype(int)
            x1, y1 = np.minimum(x0 + 1, T - 1), np.minimum(y0 + 1, T - 1)
            dx, dy = fx - x0, fy - y0
            v = p[y0, x0] * (1 - dx) * (1 - dy) + p[y0, x1] * dx * (1 - dy) + p[y1, x0] * (1 - dx) * dy + p[y1, x1] * dx * dy
            ok = gap & (v > -1000)
            ele[ok] = v[ok]
        if (ele < -1000).any():
            print(f"  tile {x},{y}: {int((ele < -1000).sum())} pixels have no data at any zoom", flush=True)
        return xy, ele

    done = 0
    with ThreadPoolExecutor(8) as ex:
        for (tx, ty), ele in ex.map(fetch, bad):
            v = np.clip(np.round((ele + off) / sc), 1, 65535).astype("<u2")
            grid[ty * T:(ty + 1) * T, tx * T:(tx + 1) * T] = v
            done += 1
            if done % 20 == 0:
                print(f"  {done}/{len(bad)}", flush=True)
    grid.flush()
    print(f"repaired {done} tiles; restart the engine to recompute path elevations")


if __name__ == "__main__":
    sys.exit(main())
