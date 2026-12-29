//! Trail / track / road graph (CSR), way table and spatial indexes.

use crate::dem::Dem;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

/// Surface class of a way.
pub const TRAIL: u8 = 0; // path, footway, steps, bridleway
pub const TRACK: u8 = 1; // track (estradão / dirt road)
pub const MINOR: u8 = 2; // unclassified, service, residential, ...
pub const MAJOR: u8 = 3; // tertiary, secondary, primary, trunk

pub const CLASS_NAMES: [&str; 4] = ["trail", "track", "minor road", "major road"];

#[derive(Clone, Serialize)]
pub struct Way {
    pub osm: i64,
    pub hw: String,
    pub cls: u8,
    pub official: bool,
    pub sac: u8,
    pub name: String,
    pub rels: Vec<u32>,
    /// share of the way already used by a catalogue route (0..1)
    pub cov: f32,
    pub len_m: f32,
}

#[derive(Clone, Serialize)]
pub struct Relation {
    pub id: i64,
    #[serde(rename = "ref")]
    pub ref_: String,
    pub name: String,
    pub network: String,
    pub colour: String,
    pub ways: Vec<u32>,
    pub len_m: f32,
}

pub fn classify(hw: &str) -> u8 {
    match hw {
        "path" | "footway" | "steps" | "bridleway" => TRAIL,
        "track" => TRACK,
        "tertiary" | "secondary" | "primary" | "trunk" => MAJOR,
        _ => MINOR,
    }
}

pub fn sac_level(s: &str) -> u8 {
    match s {
        "hiking" => 1,
        "mountain_hiking" => 2,
        "demanding_mountain_hiking" => 3,
        "alpine_hiking" => 4,
        "demanding_alpine_hiking" => 5,
        "difficult_alpine_hiking" => 6,
        _ => 0,
    }
}

pub const SAC_NAMES: [&str; 7] = [
    "",
    "T1 hiking",
    "T2 mountain hiking",
    "T3 demanding mountain hiking",
    "T4 alpine hiking",
    "T5 demanding alpine hiking",
    "T6 difficult alpine hiking",
];

/// Uniform lat/lon bucket grid over the data bbox.
pub struct Grid {
    pub s: f64,
    pub w: f64,
    pub cell: f64,
    pub nx: i64,
    pub ny: i64,
    pub cells: Vec<Vec<u32>>,
}

impl Grid {
    pub fn new(s: f64, w: f64, n: f64, e: f64, cell: f64) -> Grid {
        let nx = ((e - w) / cell).ceil() as i64 + 1;
        let ny = ((n - s) / cell).ceil() as i64 + 1;
        Grid { s, w, cell, nx, ny, cells: vec![Vec::new(); (nx * ny) as usize] }
    }
    #[inline]
    pub fn key(&self, lat: f64, lon: f64) -> (i64, i64) {
        (((lon - self.w) / self.cell).floor() as i64, ((lat - self.s) / self.cell).floor() as i64)
    }
    #[inline]
    pub fn get(&self, cx: i64, cy: i64) -> &[u32] {
        if cx < 0 || cy < 0 || cx >= self.nx || cy >= self.ny {
            return &[];
        }
        &self.cells[(cy * self.nx + cx) as usize]
    }
    #[inline]
    pub fn push(&mut self, lat: f64, lon: f64, v: u32) {
        let (cx, cy) = self.key(lat, lon);
        if cx < 0 || cy < 0 || cx >= self.nx || cy >= self.ny {
            return;
        }
        let c = &mut self.cells[(cy * self.nx + cx) as usize];
        if c.last() != Some(&v) {
            c.push(v);
        }
    }
}

pub struct Graph {
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    pub ele: Vec<f32>,
    pub off: Vec<u32>,
    pub to: Vec<u32>,
    pub len: Vec<f32>,
    pub way: Vec<u32>,
    pub ways: Vec<Way>,
    pub way_off: Vec<u32>,
    pub way_xy: Vec<[i32; 2]>,
    pub relations: Vec<Relation>,
    pub node_grid: Grid,
    pub way_grid: Grid,
    pub bbox: [f64; 4],
    /// connected component id per node, and component sizes (nodes)
    pub comp: Vec<u32>,
    pub comp_size: Vec<u32>,
}

fn read_bytes(p: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(p)
}
fn read_u32(p: &Path) -> std::io::Result<Vec<u32>> {
    Ok(read_bytes(p)?.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}
fn read_f32(p: &Path) -> std::io::Result<Vec<f32>> {
    Ok(read_bytes(p)?.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}
fn read_i32(p: &Path) -> std::io::Result<Vec<i32>> {
    Ok(read_bytes(p)?.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}
fn read_f64(p: &Path) -> std::io::Result<Vec<f64>> {
    Ok(read_bytes(p)?
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect())
}

/// fast local distance in metres (equirectangular, fine below ~50 km)
#[inline]
pub fn dist_m(la1: f64, lo1: f64, la2: f64, lo2: f64) -> f64 {
    let kx = ((la1 + la2) * 0.5).to_radians().cos();
    let dx = (lo2 - lo1) * kx * 111_320.0;
    let dy = (la2 - la1) * 110_574.0;
    (dx * dx + dy * dy).sqrt()
}

/// haversine distance in metres
pub fn hav(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let r = std::f64::consts::PI / 180.0;
    let x = (c - a) * r;
    let y = (d - b) * r;
    let h = (x / 2.0).sin().powi(2) + (a * r).cos() * (c * r).cos() * (y / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().asin()
}

/// distance (m) from point p to segment a-b, plus the parameter t of the closest point.
pub fn point_seg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let kx = p.0.to_radians().cos() * 111_320.0;
    let ky = 110_574.0;
    let (ax, ay) = ((a.1 - p.1) * kx, (a.0 - p.0) * ky);
    let (bx, by) = ((b.1 - p.1) * kx, (b.0 - p.0) * ky);
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (-(ax * dx + ay * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    ((cx * cx + cy * cy).sqrt(), t)
}

impl Graph {
    pub fn load(dir: &Path, dem: &Dem) -> Result<Graph, String> {
        let e = |p: &str| -> String { format!("{}: {}", dir.join(p).display(), "read failed") };
        let xy = read_f64(&dir.join("nodes.f64")).map_err(|_| e("nodes.f64"))?;
        let n = xy.len() / 2;
        let lat: Vec<f64> = (0..n).map(|i| xy[2 * i]).collect();
        let lon: Vec<f64> = (0..n).map(|i| xy[2 * i + 1]).collect();
        let off = read_u32(&dir.join("adj_off.u32")).map_err(|_| e("adj_off.u32"))?;
        let to = read_u32(&dir.join("adj_to.u32")).map_err(|_| e("adj_to.u32"))?;
        let len = read_f32(&dir.join("adj_len.f32")).map_err(|_| e("adj_len.f32"))?;
        let way = read_u32(&dir.join("adj_way.u32")).map_err(|_| e("adj_way.u32"))?;
        let way_off = read_u32(&dir.join("way_off.u32")).map_err(|_| e("way_off.u32"))?;
        let wxy = read_i32(&dir.join("way_xy.i32")).map_err(|_| e("way_xy.i32"))?;
        let way_xy: Vec<[i32; 2]> = wxy.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        if off.len() != n + 1 || to.len() != len.len() || to.len() != way.len() {
            return Err("graph files are inconsistent; re-run scripts/data.sh".into());
        }
        let wj: Value = serde_json::from_slice(&read_bytes(&dir.join("ways.json")).map_err(|_| e("ways.json"))?)
            .map_err(|x| x.to_string())?;
        let mut ways = Vec::new();
        for w in wj.as_array().ok_or("ways.json")? {
            let hw = w[1].as_str().unwrap_or("").to_string();
            ways.push(Way {
                osm: w[0].as_i64().unwrap_or(0),
                cls: classify(&hw),
                hw,
                official: w[2].as_i64().unwrap_or(0) != 0,
                sac: sac_level(w[3].as_str().unwrap_or("")),
                name: w[4].as_str().unwrap_or("").to_string(),
                rels: w[5].as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u32)).collect()).unwrap_or_default(),
                cov: 0.0,
                len_m: 0.0,
            });
        }
        let rj: Value = serde_json::from_slice(&read_bytes(&dir.join("relations.json")).map_err(|_| e("relations.json"))?)
            .map_err(|x| x.to_string())?;
        let mut relations = Vec::new();
        for r in rj.as_array().ok_or("relations.json")? {
            relations.push(Relation {
                id: r["id"].as_i64().unwrap_or(0),
                ref_: r["ref"].as_str().unwrap_or("").into(),
                name: r["name"].as_str().unwrap_or("").into(),
                network: r["network"].as_str().unwrap_or("").into(),
                colour: r["colour"].as_str().unwrap_or("").into(),
                ways: r["ways"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u32)).collect()).unwrap_or_default(),
                len_m: 0.0,
            });
        }
        Ok(Graph::build(lat, lon, off, to, len, way, ways, way_off, way_xy, relations, dem))
    }

    /// Graph from raw Overpass elements (`way` with `geometry`, hiking `relation`s), the same
    /// way tools/export_data.py builds the data pack: nodes are shared by exact coordinates.
    pub fn from_osm(elements: &[&Value], dem: &Dem) -> Graph {
        let mut idx: std::collections::HashMap<(i64, i64), u32> = Default::default();
        let (mut lat, mut lon): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        let mut edges: Vec<(u32, u32, f32, u32)> = Vec::new();
        let mut ways: Vec<Way> = Vec::new();
        let mut way_off = vec![0u32];
        let mut way_xy: Vec<[i32; 2]> = Vec::new();
        let mut wayidx: std::collections::HashMap<i64, u32> = Default::default();
        for w in elements.iter().filter(|e| e["type"] == "way") {
            let Some(geo) = w["geometry"].as_array() else { continue };
            let t = &w["tags"];
            let hw = t["highway"].as_str().unwrap_or("");
            if hw.is_empty() || geo.len() < 2 {
                continue;
            }
            let trail = classify(hw) == TRAIL;
            if matches!(t["access"].as_str(), Some("private") | Some("no")) && !trail {
                continue;
            }
            let wi = ways.len() as u32;
            wayidx.insert(w["id"].as_i64().unwrap_or(0), wi);
            let name = t["name"].as_str().filter(|s| !s.is_empty()).or(t["ref"].as_str()).unwrap_or("");
            ways.push(Way {
                osm: w["id"].as_i64().unwrap_or(0),
                hw: hw.into(),
                cls: classify(hw),
                official: false,
                sac: sac_level(t["sac_scale"].as_str().unwrap_or("")),
                name: name.into(),
                rels: Vec::new(),
                cov: 0.0,
                len_m: 0.0,
            });
            let mut ids: Vec<u32> = Vec::with_capacity(geo.len());
            for p in geo {
                let (la, lo) = (p["lat"].as_f64().unwrap_or(0.0), p["lon"].as_f64().unwrap_or(0.0));
                let k = ((la * 1e7).round() as i64, (lo * 1e7).round() as i64);
                let i = *idx.entry(k).or_insert_with(|| {
                    lat.push(k.0 as f64 * 1e-7);
                    lon.push(k.1 as f64 * 1e-7);
                    (lat.len() - 1) as u32
                });
                ids.push(i);
                way_xy.push([k.0 as i32, k.1 as i32]);
            }
            way_off.push(way_xy.len() as u32);
            for p in ids.windows(2) {
                if p[0] != p[1] {
                    let (a, b) = (p[0] as usize, p[1] as usize);
                    edges.push((p[0], p[1], hav(lat[a], lon[a], lat[b], lon[b]) as f32, wi));
                }
            }
        }
        let mut relations = Vec::new();
        for r in elements.iter().filter(|e| e["type"] == "relation") {
            let mem: Vec<u32> = r["members"]
                .as_array()
                .map(|m| m.iter().filter(|m| m["type"] == "way").filter_map(|m| wayidx.get(&m["ref"].as_i64().unwrap_or(0)).copied()).collect())
                .unwrap_or_default();
            if mem.is_empty() {
                continue;
            }
            let ri = relations.len() as u32;
            for &wi in &mem {
                ways[wi as usize].official = true;
                ways[wi as usize].rels.push(ri);
            }
            let t = &r["tags"];
            let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
            relations.push(Relation { id: r["id"].as_i64().unwrap_or(0), ref_: s("ref"), name: s("name"), network: s("network"), colour: s("colour"), ways: mem, len_m: 0.0 });
        }
        // CSR, both directions
        let n = lat.len();
        let mut off = vec![0u32; n + 1];
        for &(a, b, _, _) in &edges {
            off[a as usize + 1] += 1;
            off[b as usize + 1] += 1;
        }
        for i in 0..n {
            off[i + 1] += off[i];
        }
        let m = off[n] as usize;
        let (mut to, mut len, mut way) = (vec![0u32; m], vec![0f32; m], vec![0u32; m]);
        let mut fill = off.clone();
        for &(a, b, l, w) in &edges {
            for (u, v) in [(a, b), (b, a)] {
                let k = fill[u as usize] as usize;
                to[k] = v;
                len[k] = l;
                way[k] = w;
                fill[u as usize] += 1;
            }
        }
        Graph::build(lat, lon, off, to, len, way, ways, way_off, way_xy, relations, dem)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        lat: Vec<f64>, lon: Vec<f64>, off: Vec<u32>, to: Vec<u32>, len: Vec<f32>, way: Vec<u32>, ways: Vec<Way>,
        way_off: Vec<u32>, way_xy: Vec<[i32; 2]>, relations: Vec<Relation>, dem: &Dem,
    ) -> Graph {
        let n = lat.len();
        // read elevations tile by tile: outside the pack each z14 tile is decoded once, not
        // again for every way that crosses it
        let mut order: Vec<u32> = (0..n as u32).collect();
        let key = |i: u32| {
            let (x, y) = crate::dem::world_px(lat[i as usize], lon[i as usize]);
            ((y / 256.0) as i64, (x / 256.0) as i64)
        };
        order.sort_by_cached_key(|&i| key(i));
        let mut ele = vec![f32::NAN; n];
        for i in order {
            ele[i as usize] = dem.ele(lat[i as usize], lon[i as usize]);
        }
        // nodes with no elevation (a tile that could not be downloaded): the mean of their
        // neighbours, spreading inwards, never 0 m (that made fake 1000 m climbs)
        for _ in 0..200 {
            let mut changed = false;
            for u in 0..n {
                if !ele[u].is_nan() {
                    continue;
                }
                let (mut s, mut k) = (0.0f32, 0);
                for e in off[u] as usize..off[u + 1] as usize {
                    let v = ele[to[e] as usize];
                    if !v.is_nan() {
                        s += v;
                        k += 1;
                    }
                }
                if k > 0 {
                    ele[u] = s / k as f32;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for v in ele.iter_mut() {
            if v.is_nan() {
                *v = 0.0;
            }
        }
        let (mut s, mut w, mut no, mut ea) = (90.0f64, 180.0f64, -90.0f64, -180.0f64);
        if n == 0 {
            (s, w, no, ea) = (0.0, 0.0, 0.0, 0.0);
        }
        for i in 0..n {
            s = s.min(lat[i]);
            no = no.max(lat[i]);
            w = w.min(lon[i]);
            ea = ea.max(lon[i]);
        }
        let mut node_grid = Grid::new(s, w, no, ea, 0.004);
        for i in 0..n {
            node_grid.push(lat[i], lon[i], i as u32);
        }
        let mut way_grid = Grid::new(s, w, no, ea, 0.004);
        let mut g = Graph {
            lat,
            lon,
            ele,
            off,
            to,
            len,
            way,
            ways,
            way_off,
            way_xy,
            relations,
            node_grid,
            way_grid: Grid::new(s, w, no, ea, 1.0),
            bbox: [s, w, no, ea],
            comp: Vec::new(),
            comp_size: Vec::new(),
        };
        g.components();
        for wi in 0..g.ways.len() {
            let pts = g.way_pts(wi);
            let mut l = 0.0;
            for k in 0..pts.len() {
                way_grid.push(pts[k].0, pts[k].1, wi as u32);
                if k > 0 {
                    let (a, b) = (pts[k - 1], pts[k]);
                    let d = dist_m(a.0, a.1, b.0, b.1);
                    l += d;
                    // make sure long segments are registered in every cell they cross
                    let steps = (d / 150.0) as usize;
                    for j in 1..=steps {
                        let t = j as f64 / (steps + 1) as f64;
                        way_grid.push(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, wi as u32);
                    }
                }
            }
            g.ways[wi].len_m = l as f32;
        }
        for c in way_grid.cells.iter_mut() {
            c.sort_unstable();
            c.dedup();
        }
        g.way_grid = way_grid;
        for r in g.relations.iter_mut() {
            r.len_m = r.ways.iter().map(|&w| g.ways[w as usize].len_m).sum();
        }
        g
    }

    /// label connected components (iterative flood fill)
    fn components(&mut self) {
        let n = self.n();
        let mut comp = vec![u32::MAX; n];
        let mut sizes = Vec::new();
        let mut stack = Vec::new();
        for s in 0..n {
            if comp[s] != u32::MAX {
                continue;
            }
            let id = sizes.len() as u32;
            let mut size = 0u32;
            comp[s] = id;
            stack.push(s as u32);
            while let Some(u) = stack.pop() {
                size += 1;
                let u = u as usize;
                for e in self.off[u] as usize..self.off[u + 1] as usize {
                    let v = self.to[e] as usize;
                    if comp[v] == u32::MAX {
                        comp[v] = id;
                        stack.push(v as u32);
                    }
                }
            }
            sizes.push(size);
        }
        self.comp = comp;
        self.comp_size = sizes;
    }

    /// node belongs to a well connected part of the network (not an isolated fragment)
    #[inline]
    pub fn connected(&self, i: u32) -> bool {
        self.comp_size[self.comp[i as usize] as usize] >= 2000
    }

    /// node has at least one edge that is not a major road
    pub fn walkable(&self, i: u32) -> bool {
        let u = i as usize;
        self.connected(i) && (self.off[u]..self.off[u + 1]).any(|e| self.ways[self.way[e as usize] as usize].cls != MAJOR)
    }

    /// snap a point to the walkable network
    pub fn snap(&self, lat: f64, lon: f64, max_m: f64) -> Option<(u32, f64)> {
        self.nearest_node(lat, lon, max_m, &|i| self.walkable(i))
    }

    #[inline]
    pub fn n(&self) -> usize {
        self.lat.len()
    }

    pub fn way_pts(&self, wi: usize) -> Vec<(f64, f64)> {
        let (a, b) = (self.way_off[wi] as usize, self.way_off[wi + 1] as usize);
        self.way_xy[a..b].iter().map(|p| (p[0] as f64 * 1e-7, p[1] as f64 * 1e-7)).collect()
    }

    /// nearest node, optionally filtered; returns (node, distance m)
    pub fn nearest_node(&self, lat: f64, lon: f64, max_m: f64, filter: &dyn Fn(u32) -> bool) -> Option<(u32, f64)> {
        let g = &self.node_grid;
        let (cx, cy) = g.key(lat, lon);
        let cell_m = g.cell * 111_320.0 * lat.to_radians().cos();
        let rmax = (max_m / cell_m).ceil() as i64 + 1;
        let mut best: Option<(u32, f64)> = None;
        for r in 0..=rmax {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    for &i in g.get(cx + dx, cy + dy) {
                        let d = dist_m(lat, lon, self.lat[i as usize], self.lon[i as usize]);
                        if d <= max_m && best.map_or(true, |b| d < b.1) && filter(i) {
                            best = Some((i, d));
                        }
                    }
                }
            }
            if let Some(b) = best {
                if b.1 < (r as f64) * cell_m {
                    break;
                }
            }
        }
        best
    }

    /// nearest way to a point: (way index, distance m, position along the segment)
    pub fn nearest_way(&self, lat: f64, lon: f64, max_m: f64) -> Option<(u32, f64)> {
        let g = &self.way_grid;
        let (cx, cy) = g.key(lat, lon);
        let cell_m = g.cell * 111_320.0 * lat.to_radians().cos();
        let r = (max_m / cell_m).ceil() as i64;
        let mut best: Option<(u32, f64)> = None;
        let mut seen = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                for &wi in g.get(cx + dx, cy + dy) {
                    seen.push(wi);
                }
            }
        }
        seen.sort_unstable();
        seen.dedup();
        for wi in seen {
            let (a, b) = (self.way_off[wi as usize] as usize, self.way_off[wi as usize + 1] as usize);
            for k in a + 1..b {
                let p = self.way_xy[k - 1];
                let q = self.way_xy[k];
                let (d, _) = point_seg(
                    (lat, lon),
                    (p[0] as f64 * 1e-7, p[1] as f64 * 1e-7),
                    (q[0] as f64 * 1e-7, q[1] as f64 * 1e-7),
                );
                if d <= max_m && best.map_or(true, |x| d < x.1) {
                    best = Some((wi, d));
                }
            }
        }
        best
    }

    /// ways whose cells intersect a bbox
    pub fn ways_in(&self, s: f64, w: f64, n: f64, e: f64) -> Vec<u32> {
        let g = &self.way_grid;
        let (x0, y0) = g.key(s, w);
        let (x1, y1) = g.key(n, e);
        let mut out = Vec::new();
        for cy in y0.max(0)..=y1.min(g.ny - 1) {
            for cx in x0.max(0)..=x1.min(g.nx - 1) {
                out.extend_from_slice(g.get(cx, cy));
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}
