#!/usr/bin/env python3
"""Download the OSM source data for the AutoGeo area from Overpass.

usage: python3 tools/fetch_osm.py [--out .cache/src] [--bbox S,W,N,E] [--force]

Writes ways_big.json (highway ways with geometry), relm_big.json (hiking/foot
route relations with members), places_big.json (places and peaks) and
park.json (Parque Natural da Serra da Estrela boundary).
"""
import argparse, json, os, sys, time
import urllib.parse, urllib.request

EPS = ["https://overpass-api.de/api/interpreter",
       "https://maps.mail.ru/osm/tools/overpass/api/interpreter"]
UA = "autogeo-data-fetch/1.0"


def overpass(q):
    wait = 5
    for attempt in range(10):
        ep = EPS[attempt % len(EPS)]
        try:
            req = urllib.request.Request(ep, data=urllib.parse.urlencode({"data": q}).encode(),
                                         headers={"User-Agent": UA})
            with urllib.request.urlopen(req, timeout=600) as r:
                d = json.loads(r.read())
            print(f"  ok {ep} -> {len(d.get('elements', []))} elements")
            return d
        except Exception as e:  # noqa: BLE001
            print(f"  fail {ep}: {str(e)[:100]}", file=sys.stderr)
            time.sleep(wait); wait = min(wait * 2, 90)
    sys.exit("overpass failed")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "..", ".cache", "src"))
    ap.add_argument("--bbox", default="40.02,-7.82,40.65,-7.28")
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()
    out = os.path.abspath(a.out); os.makedirs(out, exist_ok=True)
    bb = a.bbox
    hw = "path|footway|steps|bridleway|track|unclassified|residential|service|living_street|pedestrian|tertiary|secondary|primary|trunk|road"
    jobs = {
        "ways_big.json": f'[out:json][timeout:900];way["highway"~"^({hw})$"]({bb});out tags geom;',
        "relm_big.json": f'[out:json][timeout:600];relation["route"~"^(hiking|foot|running)$"]({bb});out body;',
        "places_big.json": f'[out:json][timeout:300];(node["place"~"^(town|village|hamlet|locality|city)$"]({bb});node["natural"~"^(peak|saddle)$"]["name"]({bb}););out;',
        "park.json": '[out:json][timeout:300];relation["boundary"="protected_area"]["name"="Serra da Estrela"];out geom;',
    }
    for fn, q in jobs.items():
        p = os.path.join(out, fn)
        if os.path.exists(p) and not a.force:
            print(f"skip {fn} (exists, use --force)"); continue
        print(f"fetch {fn}")
        json.dump(overpass(q), open(p, "w"))
    print("done:", out)


if __name__ == "__main__":
    main()
