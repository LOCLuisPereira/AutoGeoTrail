#!/usr/bin/env python3
"""Convert the raw OSM / DEM / dashboard sources into AutoGeo's binary data pack.

usage: python3 tools/export_data.py --src <dir with ways_big.json, relm_big.json,
        places_big.json, park.json and dem/> [--catalog ../stars/mapa-caminhos.html] [--out data]

Output (little endian):
  meta.json            sizes, bbox, DEM grid description
  dem.u16              DEM grid at z14 (≈7 m), value = (ele_m + 500) * 10, 0 = no data
  nodes.f64            lat,lon interleaved, one pair per graph node
  adj_off.u32          CSR offsets (N + 1)
  adj_to.u32 / adj_len.f32 / adj_way.u32   directed edges (both directions stored)
  ways.json            per way: [osm_id, highway, official, sac_scale, name, [relation idx]]
  way_off.u32 / way_xy.i32                 way geometry (lat, lon * 1e7)
  relations.json       hiking relations: id, ref, name, network, ways
  places.json          towns, villages, hamlets, peaks
  park.json            park boundary polylines
  catalog.json         the 223 routes of the Estrela dashboard (stars/mapa-caminhos.html)
"""
import argparse, json, math, os, sys, time
import numpy as np
from PIL import Image

TRAIL = {'path', 'footway', 'steps', 'bridleway'}
R = 6371000.0


def hav(a, b, c, d):
    r = math.pi / 180
    x = (c - a) * r; y = (d - b) * r
    h = math.sin(x / 2) ** 2 + math.cos(a * r) * math.cos(c * r) * math.sin(y / 2) ** 2
    return 2 * R * math.asin(math.sqrt(h))


def log(*a):
    print(f"[{time.strftime('%H:%M:%S')}]", *a, flush=True)


def export_dem(src, out, meta):
    d = os.path.join(src, 'dem')
    fs = [f for f in os.listdir(d) if f.endswith('.png')]
    xs = [int(f.split('_')[0]) for f in fs]; ys = [int(f.split('_')[1][:-4]) for f in fs]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    W = (x1 - x0 + 1) * 256; H = (y1 - y0 + 1) * 256
    grid = np.zeros((H, W), dtype=np.uint16)
    for f, x, y in zip(fs, xs, ys):
        a = np.asarray(Image.open(os.path.join(d, f)).convert('RGB')).astype(np.float64)
        e = a[:, :, 0] * 256 + a[:, :, 1] + a[:, :, 2] / 256 - 32768
        v = np.clip(np.round((e + 500) * 10), 1, 65535).astype(np.uint16)
        grid[(y - y0) * 256:(y - y0 + 1) * 256, (x - x0) * 256:(x - x0 + 1) * 256] = v
    grid.astype('<u2').tofile(os.path.join(out, 'dem.u16'))
    meta['dem'] = dict(z=14, px0=x0 * 256, py0=y0 * 256, w=W, h=H, offset=500.0, scale=0.1, tiles=len(fs))
    log(f"dem {W}x{H} px from {len(fs)} tiles")


def export_graph(src, out, meta):
    W = json.load(open(os.path.join(src, 'ways_big.json')))['elements']
    rels = json.load(open(os.path.join(src, 'relm_big.json')))['elements']
    idx = {}; xy = []; edges = []
    ways = []; way_off = [0]; way_xy = []
    wayidx = {}
    for w in W:
        geo = w.get('geometry')
        if not geo: continue
        t = w.get('tags', {}); hw = t.get('highway')
        if t.get('access') in ('private', 'no') and hw not in TRAIL: continue
        wi = len(ways); wayidx[w['id']] = wi
        ways.append([w['id'], hw, 0, t.get('sac_scale', ''), t.get('name', '') or t.get('ref', ''), []])
        ids = []
        for p in geo:
            k = (round(p['lat'], 7), round(p['lon'], 7))
            i = idx.get(k)
            if i is None:
                i = len(xy); idx[k] = i; xy.append(k)
            ids.append(i)
            way_xy.append((int(round(p['lat'] * 1e7)), int(round(p['lon'] * 1e7))))
        way_off.append(len(way_xy))
        for a, b in zip(ids, ids[1:]):
            if a == b: continue
            edges.append((a, b, hav(*xy[a], *xy[b]), wi))
    # relations
    R_ = []
    for r in rels:
        t = r.get('tags', {})
        if r.get('type') != 'relation': continue
        mem = [wayidx[m['ref']] for m in r.get('members', []) if m['type'] == 'way' and m['ref'] in wayidx]
        if not mem: continue
        ri = len(R_)
        R_.append(dict(id=r['id'], ref=t.get('ref', ''), name=t.get('name', ''), network=t.get('network', ''),
                       colour=t.get('colour', ''), ways=mem))
        for wi in mem:
            ways[wi][2] = 1; ways[wi][5].append(ri)
    N = len(xy)
    E = np.array(edges, dtype=np.float64)
    a = E[:, 0].astype(np.int64); b = E[:, 1].astype(np.int64)
    src_ = np.concatenate([a, b]); dst = np.concatenate([b, a])
    ln = np.concatenate([E[:, 2], E[:, 2]]); wy = np.concatenate([E[:, 3], E[:, 3]]).astype(np.int64)
    order = np.argsort(src_, kind='stable')
    src_, dst, ln, wy = src_[order], dst[order], ln[order], wy[order]
    off = np.zeros(N + 1, dtype=np.int64); np.add.at(off, src_ + 1, 1); off = np.cumsum(off)
    np.array(xy, dtype='<f8').tofile(os.path.join(out, 'nodes.f64'))
    off.astype('<u4').tofile(os.path.join(out, 'adj_off.u32'))
    dst.astype('<u4').tofile(os.path.join(out, 'adj_to.u32'))
    ln.astype('<f4').tofile(os.path.join(out, 'adj_len.f32'))
    wy.astype('<u4').tofile(os.path.join(out, 'adj_way.u32'))
    np.array(way_off, dtype='<u4').tofile(os.path.join(out, 'way_off.u32'))
    np.array(way_xy, dtype='<i4').tofile(os.path.join(out, 'way_xy.i32'))
    json.dump(ways, open(os.path.join(out, 'ways.json'), 'w'), ensure_ascii=False, separators=(',', ':'))
    json.dump(R_, open(os.path.join(out, 'relations.json'), 'w'), ensure_ascii=False, separators=(',', ':'))
    lat = np.array([p[0] for p in xy]); lon = np.array([p[1] for p in xy])
    meta['graph'] = dict(nodes=N, edges=int(len(dst)), ways=len(ways), relations=len(R_))
    meta['bbox'] = [float(lat.min()), float(lon.min()), float(lat.max()), float(lon.max())]
    log(f"graph {N} nodes, {len(dst)} directed edges, {len(ways)} ways, {len(R_)} relations")


def export_misc(src, out, catalog, meta):
    P = json.load(open(os.path.join(src, 'places_big.json')))['elements']
    places = []
    for e in P:
        t = e.get('tags', {})
        if not t.get('name') or 'lat' not in e: continue
        kind = (t.get('place') or t.get('natural') or '').split(';')[0]
        places.append(dict(name=t['name'], kind=kind, lat=e['lat'], lon=e['lon'], ele=t.get('ele', '')))
    json.dump(places, open(os.path.join(out, 'places.json'), 'w'), ensure_ascii=False, separators=(',', ':'))
    park = []
    for e in json.load(open(os.path.join(src, 'park.json')))['elements']:
        if e['id'] != 9975183: continue
        for m in e.get('members', []):
            if m.get('role') == 'outer' and m.get('geometry'):
                park.append([[round(p['lat'], 6), round(p['lon'], 6)] for p in m['geometry']])
    json.dump(park, open(os.path.join(out, 'park.json'), 'w'), separators=(',', ':'))
    meta['places'] = len(places)
    if catalog and os.path.exists(catalog):
        s = open(catalog, encoding='utf-8').read()
        i = s.index('const DATA=') + len('const DATA='); j = s.index('];\nconst COL') + 1
        D = json.loads(s[i:j])
        json.dump(D, open(os.path.join(out, 'catalog.json'), 'w'), ensure_ascii=False, separators=(',', ':'))
        meta['catalog'] = len(D)
        log(f"catalog {len(D)} routes from {catalog}")
    else:
        json.dump([], open(os.path.join(out, 'catalog.json'), 'w'))
        meta['catalog'] = 0
        log("no catalog found, wrote empty catalog.json")


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser()
    ap.add_argument('--src', default=os.path.join(here, '..', '.cache', 'src'))
    ap.add_argument('--catalog', default=os.path.join(here, '..', '..', '..', '..', 'stars', 'mapa-caminhos.html'))
    ap.add_argument('--out', default=os.path.join(here, '..', 'data'))
    a = ap.parse_args()
    src = os.path.abspath(a.src); out = os.path.abspath(a.out)
    for f in ('ways_big.json', 'relm_big.json', 'places_big.json', 'park.json', 'dem'):
        if not os.path.exists(os.path.join(src, f)):
            sys.exit(f"missing {f} in {src}: run scripts/data.sh fetch first")
    os.makedirs(out, exist_ok=True)
    meta = dict(format=1, created=time.strftime('%Y-%m-%dT%H:%M:%S'), name='Serra da Estrela')
    export_dem(src, out, meta)
    export_graph(src, out, meta)
    export_misc(src, out, os.path.abspath(a.catalog), meta)
    json.dump(meta, open(os.path.join(out, 'meta.json'), 'w'), indent=1)
    log('wrote', out)


if __name__ == '__main__':
    main()
