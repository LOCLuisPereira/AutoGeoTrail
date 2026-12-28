//! Routing: elevation-aware A* with several profiles, climb finder and walking reach.

use crate::graph::{dist_m, Graph, MAJOR, MINOR, TRACK, TRAIL};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// technical: loves paths, tolerates tracks, hates roads
    #[default]
    Trail,
    /// connections: anything walkable, mild road penalty
    Balanced,
    /// pure distance
    Shortest,
    /// minimum walking time (Tobler hiking function)
    Fastest,
    /// steepest way up (direction dependent)
    Steep,
    /// dirt tracks first ("estradões"), then trails
    Track,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct RouteOpts {
    pub profile: Profile,
    pub avoid_roads: bool,
    pub prefer_official: bool,
    /// prefer ways no catalogue route uses yet
    pub prefer_unexplored: bool,
    /// forbid ways tagged with sac_scale above this level (1..6); 0 = no limit
    pub max_sac: u8,
}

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

/// Tobler hiking speed in m/s for grade dh/dx
#[inline]
pub fn tobler(grade: f64) -> f64 {
    6.0 * (-3.5 * (grade + 0.05).abs()).exp() / 3.6
}

impl RouteOpts {
    fn class_factor(&self, cls: u8, hw: &str) -> f64 {
        match self.profile {
            Profile::Trail => match hw {
                "path" => 1.0,
                "footway" | "bridleway" => 1.05,
                "steps" => 1.1,
                "track" => 1.6,
                "residential" | "living_street" => 2.2,
                "pedestrian" => 1.8,
                "unclassified" | "service" | "road" => 3.0,
                "tertiary" => 5.0,
                "secondary" => 8.0,
                "primary" => 12.0,
                "trunk" => 20.0,
                _ => 4.0,
            },
            Profile::Balanced => match hw {
                "path" | "footway" | "bridleway" => 1.0,
                "steps" => 1.05,
                "track" => 1.1,
                "unclassified" | "service" => 1.5,
                "residential" => 1.3,
                "living_street" => 1.2,
                "pedestrian" => 1.1,
                "tertiary" => 2.2,
                "secondary" => 3.5,
                "primary" => 6.0,
                "trunk" => 15.0,
                _ => 2.0,
            },
            Profile::Track => match cls {
                TRACK => 1.0,
                TRAIL => 1.3,
                MINOR => 2.0,
                _ => 6.0,
            },
            Profile::Shortest | Profile::Fastest => {
                if hw == "trunk" { 20.0 } else if hw == "primary" { 3.0 } else { 1.0 }
            }
            Profile::Steep => match cls {
                TRAIL => 1.0,
                TRACK => 1.15,
                MINOR => 1.8,
                _ => 6.0,
            },
        }
    }

    /// lower bound of cost per metre (for the A* heuristic)
    fn hmin(&self) -> f64 {
        let base = match self.profile {
            Profile::Trail => 0.675,
            Profile::Balanced => 0.85,
            Profile::Shortest => 1.0,
            Profile::Fastest => 0.6,
            Profile::Steep => 0.25,
            Profile::Track => 1.0,
        };
        let mut m = base;
        if self.prefer_official {
            m *= 0.75;
        }
        if self.prefer_unexplored {
            m *= 0.7;
        }
        m
    }
}

pub struct Router<'a> {
    pub g: &'a Graph,
    pub opts: RouteOpts,
    /// optional extra factor per way (e.g. reuse penalties)
    pub way_penalty: Option<&'a [f32]>,
}

pub struct Path {
    pub nodes: Vec<u32>,
    /// way index for each edge (len = nodes.len() - 1)
    pub ways: Vec<u32>,
    pub cost: f64,
}

impl<'a> Router<'a> {
    pub fn new(g: &'a Graph, opts: RouteOpts) -> Router<'a> {
        Router { g, opts, way_penalty: None }
    }

    #[inline]
    pub fn edge_cost(&self, u: usize, e: usize) -> f64 {
        let g = self.g;
        let w = &g.ways[g.way[e] as usize];
        let o = &self.opts;
        if o.max_sac > 0 && w.sac > o.max_sac {
            return f64::INFINITY;
        }
        let l = g.len[e] as f64;
        let v = g.to[e] as usize;
        let mut f = o.class_factor(w.cls, &w.hw);
        let base = match o.profile {
            Profile::Fastest => {
                let gr = if l > 0.5 { ((g.ele[v] - g.ele[u]) as f64 / l).clamp(-1.0, 1.0) } else { 0.0 };
                l / tobler(gr)
            }
            Profile::Steep => {
                let gr = if l > 0.5 { ((g.ele[v] - g.ele[u]) as f64 / l).clamp(-1.0, 1.0) } else { 0.0 };
                // reward climbing up to 40%, penalise descending
                let k = if gr > 0.0 { 1.6 - 3.4 * gr.min(0.4) } else { 1.6 + 2.0 * (-gr).min(0.5) };
                l * k.max(0.25)
            }
            _ => l,
        };
        if o.avoid_roads {
            f *= match w.cls {
                MINOR => 4.0,
                MAJOR => 10.0,
                _ => 1.0,
            };
        }
        if o.prefer_official && w.official {
            f *= 0.75;
        }
        if o.prefer_unexplored {
            f *= if w.cov < 0.2 { 0.7 } else if w.cov > 0.8 { 1.4 } else { 1.0 };
        }
        if let Some(p) = self.way_penalty {
            f *= p[g.way[e] as usize] as f64;
        }
        base * f
    }

    /// A* between two nodes
    pub fn route(&self, a: u32, b: u32) -> Option<Path> {
        let g = self.g;
        if a == b {
            return Some(Path { nodes: vec![a], ways: vec![], cost: 0.0 });
        }
        let n = g.n();
        let (tl, to) = (g.lat[b as usize], g.lon[b as usize]);
        let hm = self.opts.hmin();
        let h = |i: usize| dist_m(g.lat[i], g.lon[i], tl, to) * hm * 0.98;
        let mut dist = vec![f64::INFINITY; n];
        let mut prev = vec![u32::MAX; n]; // edge index
        let mut pq = BinaryHeap::new();
        dist[a as usize] = 0.0;
        pq.push(St { f: h(a as usize), u: a });
        while let Some(St { f, u }) = pq.pop() {
            let u = u as usize;
            if u == b as usize {
                break;
            }
            let du = dist[u];
            if f - h(u) > du + 1e-9 {
                continue;
            }
            for e in g.off[u] as usize..g.off[u + 1] as usize {
                let c = self.edge_cost(u, e);
                if !c.is_finite() {
                    continue;
                }
                let v = g.to[e] as usize;
                let nd = du + c;
                if nd < dist[v] {
                    dist[v] = nd;
                    prev[v] = e as u32;
                    pq.push(St { f: nd + h(v), u: v as u32 });
                }
            }
        }
        if !dist[b as usize].is_finite() {
            return None;
        }
        Some(unwind(g, &prev, a, b, dist[b as usize]))
    }
}

/// rebuild a path from the edge-predecessor array
pub fn unwind(g: &Graph, prev: &[u32], a: u32, b: u32, cost: f64) -> Path {
    let mut nodes = vec![b];
    let mut ways = Vec::new();
    let mut cur = b as usize;
    while cur != a as usize {
        let e = prev[cur] as usize;
        ways.push(g.way[e]);
        // source of edge e: the last node u with off[u] <= e (CSR offsets are sorted)
        let u = g.off.partition_point(|&x| x as usize <= e) - 1;
        nodes.push(u as u32);
        cur = u;
    }
    nodes.reverse();
    ways.reverse();
    Path { nodes, ways, cost }
}

/// roads a mountain runner would not climb on (tertiary roads are allowed, like the stars VK search)
#[inline]
pub fn big_road(hw: &str) -> bool {
    matches!(hw, "primary" | "secondary" | "trunk")
}

#[derive(Serialize, Clone)]
pub struct ClimbHit {
    pub nodes: Vec<u32>,
    pub ways: Vec<u32>,
    pub gain: f64,
    pub dist: f64,
}

/// Best climbs (or descents) starting at node `s`.
/// Score = gain · (gain/d)^0.6, as in the stars segment generator.
/// Main roads are not forbidden (a start in a village often sits on one) but cost 4× their
/// length against the `max_len` budget unless `allow_roads`.
pub fn climbs(g: &Graph, s: u32, down: bool, max_len: f64, min_gain: f64, k: usize, allow_roads: bool) -> Vec<ClimbHit> {
    let n = g.n();
    let mut cost = vec![f64::INFINITY; n];
    let mut real = vec![0.0f64; n];
    let mut prev = vec![u32::MAX; n];
    let mut pq = BinaryHeap::new();
    cost[s as usize] = 0.0;
    pq.push(St { f: 0.0, u: s });
    let e0 = g.ele[s as usize] as f64;
    let mut cands: Vec<(f64, u32)> = Vec::new();
    while let Some(St { f, u }) = pq.pop() {
        let u = u as usize;
        if f > cost[u] {
            continue;
        }
        let d = real[u];
        let gain = if down { e0 - g.ele[u] as f64 } else { g.ele[u] as f64 - e0 };
        if gain >= min_gain && d > 50.0 {
            cands.push((gain * (gain / d).powf(0.6), u as u32));
        }
        for e in g.off[u] as usize..g.off[u + 1] as usize {
            let w = &g.ways[g.way[e] as usize];
            let l = g.len[e] as f64;
            let k = if !allow_roads && big_road(&w.hw) { 4.0 } else { 1.0 };
            let v = g.to[e] as usize;
            let nc = f + l * k;
            if nc <= max_len && nc < cost[v] {
                cost[v] = nc;
                real[v] = d + l;
                prev[v] = e as u32;
                pq.push(St { f: nc, u: v as u32 });
            }
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<ClimbHit> = Vec::new();
    let mut tops: Vec<u32> = Vec::new();
    for (_, t) in cands {
        if out.len() >= k {
            break;
        }
        let (la, lo) = (g.lat[t as usize], g.lon[t as usize]);
        if tops.iter().any(|&o| dist_m(la, lo, g.lat[o as usize], g.lon[o as usize]) < 700.0) {
            continue;
        }
        let p = unwind(g, &prev, s, t, real[t as usize]);
        tops.push(t);
        let gain = (g.ele[t as usize] as f64 - e0).abs();
        out.push(ClimbHit { nodes: p.nodes, ways: p.ways, gain, dist: real[t as usize] });
    }
    out
}

/// Walking reach (isochrone): Tobler time from `s`, limited to `max_s` seconds.
/// Returns time (s) per node, INFINITY when not reached.
pub fn reach(g: &Graph, s: u32, max_s: f64, opts: &RouteOpts) -> Vec<f64> {
    let n = g.n();
    let mut t = vec![f64::INFINITY; n];
    let mut pq = BinaryHeap::new();
    t[s as usize] = 0.0;
    pq.push(St { f: 0.0, u: s });
    while let Some(St { f, u }) = pq.pop() {
        let u = u as usize;
        if f > t[u] {
            continue;
        }
        for e in g.off[u] as usize..g.off[u + 1] as usize {
            let w = &g.ways[g.way[e] as usize];
            if opts.max_sac > 0 && w.sac > opts.max_sac {
                continue;
            }
            if opts.avoid_roads && w.cls >= MINOR {
                continue;
            }
            let v = g.to[e] as usize;
            let l = g.len[e] as f64;
            let gr = if l > 0.5 { ((g.ele[v] - g.ele[u]) as f64 / l).clamp(-1.0, 1.0) } else { 0.0 };
            // trails are slower than tracks and roads
            let k = match w.cls {
                TRAIL => 1.12,
                _ => 1.0,
            };
            let nd = f + l / tobler(gr) * k;
            if nd <= max_s && nd < t[v] {
                t[v] = nd;
                pq.push(St { f: nd, u: v as u32 });
            }
        }
    }
    t
}

/// shortest-distance path that gains (or loses) `gain` metres within `max_len` (VK search)
pub fn vertical(g: &Graph, s: u32, gain: f64, max_len: f64, down: bool) -> Option<Path> {
    let n = g.n();
    let mut dist = vec![f64::INFINITY; n];
    let mut prev = vec![u32::MAX; n];
    let mut pq = BinaryHeap::new();
    dist[s as usize] = 0.0;
    pq.push(St { f: 0.0, u: s });
    let e0 = g.ele[s as usize] as f64;
    while let Some(St { f, u }) = pq.pop() {
        let u = u as usize;
        if f > dist[u] {
            continue;
        }
        let d = if down { e0 - g.ele[u] as f64 } else { g.ele[u] as f64 - e0 };
        if d >= gain {
            return Some(unwind(g, &prev, s, u as u32, f));
        }
        for e in g.off[u] as usize..g.off[u + 1] as usize {
            if big_road(&g.ways[g.way[e] as usize].hw) {
                continue;
            }
            let v = g.to[e] as usize;
            let nd = f + g.len[e] as f64;
            if nd <= max_len && nd < dist[v] {
                dist[v] = nd;
                prev[v] = e as u32;
                pq.push(St { f: nd, u: v as u32 });
            }
        }
    }
    None
}
