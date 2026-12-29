//! Area search: the best uphills, downhills, steepest kilometres and Vertical Kilometers that
//! pass through an area (the map view or a drawn rectangle), not just from one clicked point.
//! A result belongs to the area when any of its points lies inside it: it may start and end
//! outside. Two sources:
//!
//! * `Network`: new lines on the path network (below);
//! * `Existing`: the best stretches of the GPX routes in the Routes folder (`existing`).
//!
//! Network: starts are the lowest walkable node of every `cell` × `cell` square (the highest one for
//! descents). From each start a length-bounded Dijkstra keeps its best end; the candidates are
//! ranked and picked greedily so that no two results share more than 30% of their nodes.
//! Starts run in parallel on every core, with per-thread scratch buffers that are reset through
//! a touched list (the graph has ~660k nodes, so clearing full arrays per start would dominate).

use crate::graph::{dist_m, Graph};
use crate::route::{big_road, unwind};
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// best climbs (or descents with `down`): score = gain · (gain/d)^0.6
    #[default]
    Climb,
    /// shortest way to gain (or lose) `gain` metres within `max_len` (ISF: 95% of the gain)
    Vertical,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// new lines on the path network
    #[default]
    Network,
    /// stretches of the routes in the Routes folder
    Existing,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// gain weighted by steepness (the climb finder's score)
    #[default]
    Score,
    /// most metres gained
    Gain,
    /// steepest average grade
    Grade,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Params {
    /// [south, west, north, east]: results pass through this area
    pub bbox: [f64; 4],
    #[serde(default)]
    pub source: Source,
    /// Existing: only files in base_segments folders
    #[serde(default)]
    pub base_only: bool,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub down: bool,
    #[serde(default = "d_len")]
    pub max_len: f64,
    #[serde(default = "d_gain")]
    pub min_gain: f64,
    #[serde(default)]
    pub sort: Sort,
    #[serde(default = "d_k")]
    pub k: usize,
    /// main roads count at their real length (otherwise 4×, and VKs never use them)
    #[serde(default)]
    pub allow_roads: bool,
}
fn d_len() -> f64 {
    6000.0
}
fn d_gain() -> f64 {
    250.0
}
fn d_k() -> usize {
    10
}

pub struct Hit {
    pub nodes: Vec<u32>,
    pub ways: Vec<u32>,
    pub gain: f64,
    pub dist: f64,
}

pub struct Outcome {
    pub hits: Vec<Hit>,
    pub starts: usize,
    pub cell: f64,
}

/// most starts searched; the cell grows until the view has no more than this
const MAX_STARTS: usize = 5000;

#[derive(Copy, Clone, PartialEq)]
struct St {
    f: f64,
    u: u32,
}
impl Eq for St {}
impl Ord for St {
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.total_cmp(&self.f)
    }
}
impl PartialOrd for St {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

struct Scratch {
    cost: Vec<f64>,
    real: Vec<f64>,
    prev: Vec<u32>,
    /// the tree path from the start to this node passes through the area
    inside: Vec<bool>,
    touched: Vec<u32>,
}

impl Scratch {
    fn new(n: usize) -> Scratch {
        Scratch { cost: vec![f64::INFINITY; n], real: vec![0.0; n], prev: vec![u32::MAX; n], inside: vec![false; n], touched: Vec::new() }
    }
    fn reset(&mut self) {
        for &v in &self.touched {
            self.cost[v as usize] = f64::INFINITY;
            self.prev[v as usize] = u32::MAX;
        }
        self.touched.clear();
    }
}

struct Cand {
    rank: f64,
    gain: f64,
    dist: f64,
    nodes: Vec<u32>,
    ways: Vec<u32>,
}

/// the lowest (or highest) walkable node of every cell in the box
fn starts(g: &Graph, b: [f64; 4], down: bool, cell: f64) -> Vec<u32> {
    let [s, w, n, e] = b;
    let lat0 = (s + n) / 2.0;
    let dy = cell / 110_540.0;
    let dx = cell / (111_320.0 * lat0.to_radians().cos());
    let mut best: std::collections::HashMap<(i64, i64), u32> = Default::default();
    for i in 0..g.n() {
        let (la, lo) = (g.lat[i], g.lon[i]);
        if la < s || la > n || lo < w || lo > e || !g.walkable(i as u32) || g.comp_size[g.comp[i] as usize] < 50 {
            continue;
        }
        let key = (((la - s) / dy) as i64, ((lo - w) / dx) as i64);
        let el = g.ele[i];
        best.entry(key)
            .and_modify(|o| {
                let oe = g.ele[*o as usize];
                if (down && el > oe) || (!down && el < oe) {
                    *o = i as u32;
                }
            })
            .or_insert(i as u32);
    }
    let mut v: Vec<u32> = best.into_values().collect();
    v.sort_unstable();
    v
}

#[inline]
fn in_box(b: &[f64; 4], la: f64, lo: f64) -> bool {
    la >= b[0] && la <= b[2] && lo >= b[1] && lo <= b[3]
}

/// the box grown by `m` metres on every side
pub fn grow_pub(b: [f64; 4], m: f64) -> [f64; 4] {
    grow(b, m)
}
fn grow(b: [f64; 4], m: f64) -> [f64; 4] {
    let dy = m / 110_540.0;
    let dx = m / (111_320.0 * ((b[0] + b[2]) / 2.0).to_radians().cos());
    [b[0] - dy, b[1] - dx, b[2] + dy, b[3] + dx]
}

fn search(g: &Graph, s: u32, p: &Params, sc: &mut Scratch) -> Option<Cand> {
    sc.reset();
    let e0 = g.ele[s as usize] as f64;
    let target = p.min_gain * 0.95;
    let inb = |v: usize| in_box(&p.bbox, g.lat[v], g.lon[v]);
    sc.cost[s as usize] = 0.0;
    sc.real[s as usize] = 0.0;
    sc.inside[s as usize] = inb(s as usize);
    sc.touched.push(s);
    let mut pq = BinaryHeap::new();
    pq.push(St { f: 0.0, u: s });
    let mut best: Option<(f64, u32)> = None;
    while let Some(St { f, u }) = pq.pop() {
        let u = u as usize;
        if f > sc.cost[u] {
            continue;
        }
        let d = sc.real[u];
        let gain = if p.down { e0 - g.ele[u] as f64 } else { g.ele[u] as f64 - e0 };
        // no path climbs more than its length: that is broken elevation data, not a climb
        let bogus = gain > d + 30.0;
        match p.kind {
            // only lines that pass through the area count
            _ if !sc.inside[u] || bogus => {}
            Kind::Vertical => {
                if gain >= target {
                    best = Some((-d, u as u32));
                    break;
                }
            }
            Kind::Climb => {
                if gain >= p.min_gain && d > 50.0 {
                    let r = match p.sort {
                        Sort::Score => gain * (gain / d).powf(0.6),
                        Sort::Gain => gain - d * 1e-4,
                        Sort::Grade => gain / d,
                    };
                    if best.map_or(true, |b| r > b.0) {
                        best = Some((r, u as u32));
                    }
                }
            }
        }
        for e in g.off[u] as usize..g.off[u + 1] as usize {
            let big = big_road(&g.ways[g.way[e] as usize].hw);
            if big && !p.allow_roads && p.kind == Kind::Vertical {
                continue;
            }
            let l = g.len[e] as f64;
            let k = if big && !p.allow_roads { 4.0 } else { 1.0 };
            let v = g.to[e] as usize;
            let nc = f + l * k;
            if nc <= p.max_len && nc < sc.cost[v] {
                if sc.cost[v].is_infinite() {
                    sc.touched.push(v as u32);
                }
                sc.cost[v] = nc;
                sc.real[v] = d + l;
                sc.prev[v] = e as u32;
                sc.inside[v] = sc.inside[u] || inb(v);
                pq.push(St { f: nc, u: v as u32 });
            }
        }
    }
    let (rank, t) = best?;
    let path = unwind(g, &sc.prev, s, t, sc.real[t as usize]);
    let gain = (g.ele[t as usize] as f64 - e0).abs();
    Some(Cand { rank, gain, dist: sc.real[t as usize], nodes: path.nodes, ways: path.ways })
}

pub fn hunt(g: &Graph, p: &Params) -> Outcome {
    // a line may start outside the area and cross it later: start from anywhere within reach
    let reach = grow(p.bbox, p.max_len.min(6000.0));
    let [s, w, n, e] = reach;
    let area = dist_m(s, w, n, w) * dist_m(s, w, s, e);
    // ~150 m cells for a valley-sized view, larger for big views so the search stays a few seconds
    let mut cell = (area / MAX_STARTS as f64).sqrt().max(150.0);
    let mut st = starts(g, reach, p.down, cell);
    while st.len() > MAX_STARTS {
        cell *= 1.25;
        st = starts(g, reach, p.down, cell);
    }
    let threads = std::thread::available_parallelism().map_or(4, |x| x.get()).min(16);
    let chunk = st.len().div_ceil(threads).max(1);
    let mut cands: Vec<Cand> = std::thread::scope(|sco| {
        let hs: Vec<_> = st
            .chunks(chunk)
            .map(|part| {
                sco.spawn(move || {
                    let mut sc = Scratch::new(g.n());
                    part.iter().filter_map(|&s| search(g, s, p, &mut sc)).collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    cands.sort_by(|a, b| b.rank.total_cmp(&a.rank));
    // greedy pick: skip anything that mostly repeats a better result
    let mut used: HashSet<u32> = HashSet::new();
    let mut ends: Vec<(u32, u32)> = Vec::new();
    let mut hits = Vec::new();
    for c in cands {
        if hits.len() >= p.k {
            break;
        }
        let shared = c.nodes.iter().filter(|x| used.contains(x)).count();
        if shared as f64 > 0.3 * c.nodes.len() as f64 {
            continue;
        }
        // the same climb on a parallel path: both ends within 800 m of a better result
        let (a, b) = (c.nodes[0], *c.nodes.last().unwrap_or(&c.nodes[0]));
        let near = |x: u32, y: u32| dist_m(g.lat[x as usize], g.lon[x as usize], g.lat[y as usize], g.lon[y as usize]) < 800.0;
        if ends.iter().any(|&(oa, ob)| near(a, oa) && near(b, ob)) {
            continue;
        }
        ends.push((a, b));
        used.extend(c.nodes.iter().copied());
        let (mut nodes, mut ways) = (c.nodes, c.ways);
        // descents were searched from the top, so they already run downhill; nothing to flip
        if nodes.len() < 2 {
            continue;
        }
        nodes.shrink_to_fit();
        ways.shrink_to_fit();
        hits.push(Hit { nodes, ways, gain: c.gain, dist: c.dist });
    }
    Outcome { hits, starts: st.len(), cell }
}

// ------------------------------------------------------------------ existing routes

/// a route of the Routes folder, resampled every `STEP` m with its elevation
pub struct Track {
    pub path: String,
    pub name: String,
    pub pts: Vec<(f64, f64)>,
    pub ele: Vec<f64>,
}

pub struct ExHit {
    pub path: String,
    pub name: String,
    /// metres along the route
    pub from: f64,
    pub to: f64,
    pub pts: Vec<(f64, f64)>,
    pub gain: f64,
    pub dist: f64,
}

pub const STEP: f64 = 20.0;

/// up to 3 best windows of one track (not overlapping each other)
fn windows(t: &Track, p: &Params) -> Vec<(f64, usize, usize)> {
    let n = t.pts.len();
    let w = (p.max_len / STEP).round() as usize;
    let target = p.min_gain * 0.95;
    // prefix count of points inside the area
    let mut inside = vec![0u32; n + 1];
    for i in 0..n {
        inside[i + 1] = inside[i] + in_box(&p.bbox, t.pts[i].0, t.pts[i].1) as u32;
    }
    let mut out: Vec<(f64, usize, usize)> = Vec::new();
    let mut taken = vec![false; n];
    for _ in 0..3 {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 0..n {
            if taken[i] {
                continue;
            }
            for j in i + 1..n.min(i + w + 1) {
                if taken[j] {
                    break;
                }
                let gain = if p.down { t.ele[i] - t.ele[j] } else { t.ele[j] - t.ele[i] };
                let d = (j - i) as f64 * STEP;
                if gain < if p.kind == Kind::Vertical { target } else { p.min_gain } || inside[j + 1] == inside[i] {
                    continue;
                }
                let r = match (p.kind, p.sort) {
                    (Kind::Vertical, _) => -d,
                    (_, Sort::Score) => gain * (gain / d).powf(0.6),
                    (_, Sort::Gain) => gain - d * 1e-4,
                    (_, Sort::Grade) => gain / d,
                };
                if best.map_or(true, |b| r > b.0) {
                    best = Some((r, i, j));
                }
                if p.kind == Kind::Vertical {
                    break; // the shortest window from i is the first one that makes it
                }
            }
        }
        let Some(b) = best else { break };
        taken[b.1..=b.2].iter_mut().for_each(|x| *x = true);
        out.push(b);
    }
    out
}

/// the best stretches of existing routes; one stretch shared by several routes is kept once
pub fn existing(tracks: &[Track], p: &Params) -> Vec<ExHit> {
    let mut cands: Vec<(f64, usize, usize, usize)> = Vec::new();
    for (ti, t) in tracks.iter().enumerate() {
        if t.pts.len() < 2 {
            continue;
        }
        cands.extend(windows(t, p).into_iter().map(|(r, i, j)| (r, ti, i, j)));
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    // overlap on a ~30 m grid
    let key = |(la, lo): (f64, f64)| ((la * 3700.0).round() as i64, (lo * 2850.0).round() as i64);
    let mut used: HashSet<(i64, i64)> = HashSet::new();
    let mut out = Vec::new();
    for (_, ti, i, j) in cands {
        if out.len() >= p.k {
            break;
        }
        let t = &tracks[ti];
        let cells: HashSet<(i64, i64)> = t.pts[i..=j].iter().map(|&q| key(q)).collect();
        if cells.iter().filter(|c| used.contains(c)).count() as f64 > 0.3 * cells.len() as f64 {
            continue;
        }
        used.extend(cells);
        out.push(ExHit {
            path: t.path.clone(),
            name: t.name.clone(),
            from: i as f64 * STEP,
            to: j as f64 * STEP,
            pts: t.pts[i..=j].to_vec(),
            gain: (t.ele[j] - t.ele[i]).abs(),
            dist: (j - i) as f64 * STEP,
        });
    }
    out
}

/// resample a polyline every `STEP` metres (positions only)
pub fn resample(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = vec![pts[0]];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = dist_m(a.0, a.1, b.0, b.1);
        let mut at = STEP - carry;
        while at <= l {
            let f = at / l;
            out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
            at += STEP;
        }
        carry = (carry + l) % STEP;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_defaults() {
        let p: Params = serde_json::from_str(r#"{"bbox":[0,0,1,1]}"#).unwrap();
        assert_eq!(p.kind, Kind::Climb);
        assert_eq!(p.sort, Sort::Score);
        assert_eq!(p.k, 10);
        assert!(!p.down);
        assert_eq!(p.source, Source::Network);
    }

    #[test]
    fn existing_window_must_touch_the_area() {
        // a straight 2 km line climbing 300 m on its second half; the area covers only its end
        let pts: Vec<(f64, f64)> = (0..=100).map(|i| (40.0 + i as f64 * STEP / 110_540.0, -7.5)).collect();
        let ele: Vec<f64> = (0..=100).map(|i| if i < 50 { 500.0 } else { 500.0 + (i - 50) as f64 * 6.0 }).collect();
        let t = Track { path: "a.gpx".into(), name: "a".into(), pts: pts.clone(), ele };
        let mut p: Params = serde_json::from_str(r#"{"bbox":[0,0,1,1],"min_gain":200,"max_len":3000}"#).unwrap();
        p.bbox = [pts[95].0, -7.6, 41.0, -7.4];
        let h = existing(std::slice::from_ref(&t), &p);
        assert_eq!(h.len(), 1);
        assert!((h[0].gain - 300.0).abs() < 1.0, "{}", h[0].gain);
        assert!(h[0].from >= 49.0 * STEP && h[0].from <= 51.0 * STEP);
        // area away from the line: nothing
        p.bbox = [39.0, -7.6, 39.5, -7.4];
        assert!(existing(std::slice::from_ref(&t), &p).is_empty());
    }
}
