//! Track statistics, point inspection, catalogue coverage and viewshed.

use crate::dem::{px_m, world_ll, world_px, Dem};
use crate::graph::{dist_m, hav, Graph, CLASS_NAMES, SAC_NAMES, TRAIL};
use crate::route::tobler;
use serde::Serialize;
use std::collections::HashMap;

pub const OFF_NET: u8 = 4;

/// grade classes (absolute %) used for colouring: <5, 5-10, 10-15, 15-20, 20-30, >30
pub const GRADE_BOUNDS: [f64; 5] = [0.05, 0.10, 0.15, 0.20, 0.30];

#[derive(Serialize, Default, Clone)]
pub struct Stats {
    pub dist: f64,
    pub gain: f64,
    pub loss: f64,
    pub emin: f64,
    pub emax: f64,
    pub e_start: f64,
    pub e_end: f64,
    /// steepest 50 m uphill / downhill grade (fraction)
    pub max_up: f64,
    pub max_down: f64,
    /// gain / distance for the climbing direction
    pub incl: f64,
    /// distance (m) by grade class (abs grade): see GRADE_BOUNDS
    pub grades: [f64; 6],
    /// distance (m) by surface: trail, track, minor road, major road, off network
    pub surface: [f64; 5],
    pub official_m: f64,
    pub sac_max: u8,
    pub sac_name: String,
    /// walking time (s), Tobler with a 12% trail penalty
    pub time_s: f64,
    pub best_1k_gain: f64,
    /// share of distance steeper than 33% (ISF VK rule)
    pub steep33: f64,
    pub vk: String,
    /// difficulty 1..5 (same scale as the dashboard)
    pub nivel: u8,
    pub names: Vec<String>,
    pub relations: Vec<String>,
    /// share of samples (0..1) whose elevation is not from the DEM: taken from the GPX's own
    /// elevations, or interpolated, because the point lies outside the elevation model
    pub ele_outside: f64,
}

#[derive(Serialize, Default, Clone)]
pub struct Track {
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    pub d: Vec<f32>,
    pub e: Vec<f32>,
    /// surface class per sample (0 trail, 1 track, 2 minor, 3 major, 4 off network)
    pub cls: Vec<u8>,
    pub stats: Stats,
}

/// max rise e[i] - e[j] with c[i] - c[j] <= len (monotone deque), returns (rise, j, i)
pub fn max_rise(c: &[f64], e: &[f64], len: f64) -> (f64, usize, usize) {
    let mut dq: std::collections::VecDeque<usize> = Default::default();
    let mut best = (0.0, 0, 0);
    for i in 0..e.len() {
        while let Some(&b) = dq.back() {
            if e[b] >= e[i] {
                dq.pop_back();
            } else {
                break;
            }
        }
        dq.push_back(i);
        while let Some(&f) = dq.front() {
            if c[i] - c[f] > len {
                dq.pop_front();
            } else {
                break;
            }
        }
        let j = *dq.front().unwrap();
        if e[i] - e[j] > best.0 {
            best = (e[i] - e[j], j, i);
        }
    }
    best
}

/// Analyse a polyline. `edge_ways` (one way index per input edge) is used when known;
/// otherwise every sample is matched to the nearest way within 15 m.
pub fn analyse(g: &Graph, dem: &Dem, pts: &[(f64, f64)], edge_ways: Option<&[u32]>) -> Track {
    analyse_with_ele(g, dem, pts, edge_ways, None)
}

/// Fill NaN elevations by linear interpolation along the cumulative distance `c`; leading and
/// trailing gaps take the nearest known value; all unknown → 0.
fn fill_gaps(e: &mut [f64], c: &[f64]) {
    let known: Vec<usize> = (0..e.len()).filter(|&i| e[i].is_finite()).collect();
    if known.is_empty() {
        e.iter_mut().for_each(|x| *x = 0.0);
        return;
    }
    let (first, last) = (known[0], *known.last().unwrap());
    for i in 0..first {
        e[i] = e[first];
    }
    for i in last + 1..e.len() {
        e[i] = e[last];
    }
    for w in known.windows(2) {
        let (a, b) = (w[0], w[1]);
        let span = (c[b] - c[a]).max(1e-9);
        for i in a + 1..b {
            e[i] = e[a] + (e[b] - e[a]) * (c[i] - c[a]) / span;
        }
    }
}

/// Like `analyse`, with the track's own elevations (one per input point, NaN where unknown).
/// The DEM is used wherever it has data; outside it the track's elevations are used, and any
/// remaining gap is interpolated along the distance from the nearest known samples.
pub fn analyse_with_ele(g: &Graph, dem: &Dem, pts: &[(f64, f64)], edge_ways: Option<&[u32]>, src_ele: Option<&[f64]>) -> Track {
    let mut t = Track::default();
    if pts.is_empty() {
        return t;
    }
    let step = 10.0;
    let mut way_of: Vec<Option<u32>> = Vec::new();
    let src_at = |i: usize| src_ele.and_then(|s| s.get(i).copied()).unwrap_or(f64::NAN);
    let mut src: Vec<f64> = vec![src_at(0)];
    t.lat.push(pts[0].0);
    t.lon.push(pts[0].1);
    way_of.push(edge_ways.and_then(|w| w.first().copied()));
    for i in 1..pts.len() {
        let (a, b) = (pts[i - 1], pts[i]);
        let d = hav(a.0, a.1, b.0, b.1);
        let k = ((d / step).floor() as usize).max(1);
        let w = edge_ways.and_then(|w| w.get(i - 1).copied());
        for j in 1..=k {
            let f = j as f64 / k as f64;
            t.lat.push(a.0 + (b.0 - a.0) * f);
            t.lon.push(a.1 + (b.1 - a.1) * f);
            let (ea, eb) = (src_at(i - 1), src_at(i));
            src.push(if ea.is_finite() && eb.is_finite() { ea + (eb - ea) * f } else if f == 1.0 { eb } else { f64::NAN });
            way_of.push(w);
        }
    }
    let n = t.lat.len();
    let mut c = vec![0.0f64; n];
    for i in 1..n {
        c[i] = c[i - 1] + hav(t.lat[i - 1], t.lon[i - 1], t.lat[i], t.lon[i]);
    }
    let mut raw: Vec<f64> = (0..n)
        .map(|i| {
            let v = dem.ele(t.lat[i], t.lon[i]);
            if v.is_nan() { src[i] } else { v as f64 }
        })
        .collect();
    let outside = (0..n).filter(|&i| dem.ele(t.lat[i], t.lon[i]).is_nan()).count();
    fill_gaps(&mut raw, &c);
    // smooth ±3 samples (≈60 m window) like the stars pipeline
    let r = 3usize;
    let e: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(r), (i + r).min(n - 1));
            raw[a..=b].iter().sum::<f64>() / (b - a + 1) as f64
        })
        .collect();
    // surface per sample
    if edge_ways.is_none() {
        for i in 0..n {
            way_of[i] = g.nearest_way(t.lat[i], t.lon[i], 15.0).map(|x| x.0);
        }
    }
    t.cls = way_of.iter().map(|w| w.map_or(OFF_NET, |w| g.ways[w as usize].cls)).collect();
    t.d = c.iter().map(|&x| x as f32).collect();
    t.e = e.iter().map(|&x| x as f32).collect();

    let s = &mut t.stats;
    s.ele_outside = outside as f64 / n as f64;
    s.dist = c[n - 1];
    s.emin = e.iter().cloned().fold(f64::INFINITY, f64::min);
    s.emax = e.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    s.e_start = e[0];
    s.e_end = e[n - 1];
    let mut steep = 0.0;
    let mut j = 0usize;
    let mut names: HashMap<String, f64> = HashMap::new();
    let mut rels: HashMap<u32, f64> = HashMap::new();
    for i in 1..n {
        let dl = c[i] - c[i - 1];
        let de = e[i] - e[i - 1];
        if de > 0.0 { s.gain += de } else { s.loss -= de }
        while c[i] - c[j] > 50.0 {
            j += 1;
        }
        // 50 m window grade, evaluated once the window is long enough
        let jj = if c[i] - c[j] < 40.0 && j > 0 { j - 1 } else { j };
        let gw = if c[i] - c[jj] >= 25.0 { (e[i] - e[jj]) / (c[i] - c[jj]) } else { 0.0 };
        s.max_up = s.max_up.max(gw);
        s.max_down = s.max_down.min(gw);
        if gw.abs() > 0.33 {
            steep += dl;
        }
        let gabs = gw.abs();
        let gi = GRADE_BOUNDS.iter().position(|&b| gabs < b).unwrap_or(5);
        s.grades[gi] += dl;
        s.surface[t.cls[i] as usize] += dl;
        let speed = tobler(gw.clamp(-1.0, 1.0)) / if t.cls[i] == TRAIL { 1.12 } else { 1.0 };
        s.time_s += dl / speed;
        if let Some(w) = way_of[i] {
            let w = &g.ways[w as usize];
            if w.official {
                s.official_m += dl;
            }
            s.sac_max = s.sac_max.max(w.sac);
            if !w.name.is_empty() {
                *names.entry(w.name.clone()).or_default() += dl;
            }
            for &r in &w.rels {
                *rels.entry(r).or_default() += dl;
            }
        }
    }
    s.max_down = -s.max_down;
    s.steep33 = if s.dist > 0.0 { steep / s.dist } else { 0.0 };
    let climb = s.gain.max(s.loss);
    s.incl = if s.dist > 0.0 { climb / s.dist } else { 0.0 };
    s.best_1k_gain = max_rise(&c, &e, 1000.0).0;
    // VK test on raw DEM elevations (ISF: 1000 m, 5% tolerance, <= 5 km)
    let er: Vec<f64> = raw.iter().rev().cloned().collect();
    let cr: Vec<f64> = c.iter().rev().map(|x| c[n - 1] - x).collect();
    let up5 = max_rise(&c, &raw, 5000.0).0.max(max_rise(&cr, &er, 5000.0).0);
    let up25 = max_rise(&c, &raw, 2500.0).0.max(max_rise(&cr, &er, 2500.0).0);
    s.vk = if up5 >= 950.0 {
        "VK".into()
    } else if up25 >= 475.0 {
        "Half VK".into()
    } else {
        String::new()
    };
    s.sac_name = SAC_NAMES[s.sac_max as usize].into();
    let mut nv: Vec<(String, f64)> = names.into_iter().collect();
    nv.sort_by(|a, b| b.1.total_cmp(&a.1));
    s.names = nv.into_iter().take(6).map(|x| x.0).collect();
    let mut rv: Vec<(u32, f64)> = rels.into_iter().collect();
    rv.sort_by(|a, b| b.1.total_cmp(&a.1));
    s.relations = rv
        .into_iter()
        .take(8)
        .map(|(r, _)| {
            let r = &g.relations[r as usize];
            if r.ref_.is_empty() { r.name.clone() } else if r.name.is_empty() { r.ref_.clone() } else { format!("{} · {}", r.ref_, r.name) }
        })
        .collect();
    let trail_share = if s.dist > 0.0 { s.surface[0] / s.dist } else { 0.0 };
    let mut score = s.incl * 100.0 / 3.5 + climb / 450.0 + trail_share * 1.2;
    if s.max_up.max(s.max_down) > 0.30 {
        score += 0.8;
    }
    if s.emax >= 1800.0 {
        score += 0.5;
    }
    if s.sac_max >= 3 {
        score += 1.0;
    }
    s.nivel = (1.0 + score / 2.0).floor().clamp(1.0, 5.0) as u8;
    t
}

// ------------------------------------------------------------------ coverage

/// 30 m cells -> catalogue items passing through
pub struct Cover {
    cells: HashMap<(i32, i32), Vec<u16>>,
}

const CLAT: f64 = 0.00027;
const CLON: f64 = 0.00035;

impl Cover {
    pub fn build(traces: &[Vec<(f64, f64)>]) -> Cover {
        let mut cells: HashMap<(i32, i32), Vec<u16>> = HashMap::new();
        for (k, tr) in traces.iter().enumerate() {
            for i in 1..tr.len() {
                let (a, b) = (tr[i - 1], tr[i]);
                let d = dist_m(a.0, a.1, b.0, b.1);
                let m = ((d / 12.0) as usize).max(1);
                for j in 0..=m {
                    let f = j as f64 / m as f64;
                    let key = Self::key(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                    let v = cells.entry(key).or_default();
                    if v.last() != Some(&(k as u16)) && !v.contains(&(k as u16)) {
                        v.push(k as u16);
                    }
                }
            }
        }
        Cover { cells }
    }
    #[inline]
    fn key(lat: f64, lon: f64) -> (i32, i32) {
        ((lat / CLAT).floor() as i32, (lon / CLON).floor() as i32)
    }
    /// catalogue items within ~30 m of a point
    pub fn items_near(&self, lat: f64, lon: f64) -> Vec<u16> {
        let (a, b) = Self::key(lat, lon);
        let mut out = Vec::new();
        for da in -1..=1 {
            for db in -1..=1 {
                if let Some(v) = self.cells.get(&(a + da, b + db)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    pub fn covered(&self, lat: f64, lon: f64) -> bool {
        let (a, b) = Self::key(lat, lon);
        (-1..=1).any(|da| (-1..=1).any(|db| self.cells.contains_key(&(a + da, b + db))))
    }
}

/// fill Way::cov (share of each way already used by catalogue routes)
pub fn way_coverage(g: &mut Graph, cov: &Cover) {
    for wi in 0..g.ways.len() {
        let pts = g.way_pts(wi);
        let (mut tot, mut hit) = (0usize, 0usize);
        for i in 1..pts.len() {
            let (a, b) = (pts[i - 1], pts[i]);
            let d = dist_m(a.0, a.1, b.0, b.1);
            let m = ((d / 15.0) as usize).max(1);
            for j in 0..m {
                let f = (j as f64 + 0.5) / m as f64;
                tot += 1;
                if cov.covered(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f) {
                    hit += 1;
                }
            }
        }
        g.ways[wi].cov = if tot > 0 { hit as f32 / tot as f32 } else { 0.0 };
    }
}

// ------------------------------------------------------------------ point inspection

#[derive(Serialize)]
pub struct WayHit {
    pub i: u32,
    pub osm: i64,
    pub dist: f64,
    pub hw: String,
    pub class: String,
    pub name: String,
    pub sac: String,
    pub official: bool,
    pub relations: Vec<String>,
    pub cov: f32,
    pub len_m: f32,
}

#[derive(Serialize)]
pub struct PlaceHit {
    pub name: String,
    pub kind: String,
    pub dist: f64,
}

#[derive(Serialize)]
pub struct PointInfo {
    pub lat: f64,
    pub lon: f64,
    pub ele: f32,
    pub slope: f32,
    pub aspect: f32,
    pub aspect_name: String,
    pub tpi300: f32,
    pub tpi1000: f32,
    pub landform: String,
    pub in_park: bool,
    pub way: Option<WayHit>,
    pub place: Option<PlaceHit>,
    pub peak: Option<PlaceHit>,
    pub catalog: Vec<u16>,
}

pub fn aspect_name(a: f32) -> &'static str {
    if a.is_nan() {
        return "";
    }
    const N: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    N[(((a + 22.5) / 45.0).floor() as usize) % 8]
}

pub fn landform(tpi300: f32, tpi1000: f32, slope: f32) -> &'static str {
    if tpi1000.is_nan() {
        return "";
    }
    if tpi300 > 18.0 && tpi1000 > 35.0 {
        "ridge / summit"
    } else if tpi300 < -18.0 && tpi1000 < -35.0 {
        "valley / gorge"
    } else if tpi1000 > 60.0 {
        "upper slope"
    } else if tpi1000 < -60.0 {
        "lower slope"
    } else if slope < 6.0 {
        if tpi1000 > 0.0 { "plateau" } else { "flat / basin" }
    } else {
        "mid slope"
    }
}

pub fn wayhit(g: &Graph, wi: u32, dist: f64) -> WayHit {
    let w = &g.ways[wi as usize];
    WayHit {
        i: wi,
        osm: w.osm,
        dist,
        hw: w.hw.clone(),
        class: CLASS_NAMES[w.cls as usize].into(),
        name: w.name.clone(),
        sac: SAC_NAMES[w.sac as usize].into(),
        official: w.official,
        relations: w
            .rels
            .iter()
            .map(|&r| {
                let r = &g.relations[r as usize];
                if r.ref_.is_empty() { r.name.clone() } else { format!("{} · {}", r.ref_, r.name) }
            })
            .collect(),
        cov: w.cov,
        len_m: w.len_m,
    }
}

/// even-odd point in polygon over a set of rings / polylines
pub fn in_poly(rings: &[Vec<(f64, f64)>], lat: f64, lon: f64) -> bool {
    let mut c = false;
    for r in rings {
        for i in 1..r.len() {
            let (y1, x1) = r[i - 1];
            let (y2, x2) = r[i];
            if (y1 > lat) != (y2 > lat) && lon < (x2 - x1) * (lat - y1) / (y2 - y1 + 1e-15) + x1 {
                c = !c;
            }
        }
    }
    c
}

// ------------------------------------------------------------------ viewshed

pub struct Viewshed {
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
    /// corners [lon, lat]: top-left, top-right, bottom-right, bottom-left
    pub corners: [[f64; 2]; 4],
    pub visible_km2: f64,
    pub share: f64,
    pub observer_ele: f64,
}

/// Line-of-sight viewshed by ray casting on the DEM, `k` source pixels per output pixel.
pub fn viewshed(dem: &Dem, lat: f64, lon: f64, radius_m: f64, h_obs: f64, h_tgt: f64) -> Viewshed {
    let pm = px_m(lat);
    let k = ((radius_m / pm) / 900.0).ceil().max(1.0); // keep the output ≤ ~1800 px
    let cell = pm * k; // metres per output pixel
    let r = (radius_m / cell).ceil() as i64;
    let size = (2 * r + 1) as usize;
    let (ox, oy) = world_px(lat, lon);
    let e0 = dem.at_px(ox, oy) as f64 + h_obs;
    let mut vis = vec![0u8; size * size]; // 0 unknown, 1 hidden, 2 visible
    let center = r as usize;
    vis[center * size + center] = 2;
    let earth = 6_371_000.0 / 0.87; // refraction-corrected radius
    let mut perimeter = Vec::new();
    for i in -r..=r {
        perimeter.push((i, -r));
        perimeter.push((i, r));
        perimeter.push((-r, i));
        perimeter.push((r, i));
    }
    for (tx, ty) in perimeter {
        let steps = tx.abs().max(ty.abs()) * 2;
        let mut max_t = f64::NEG_INFINITY;
        for s in 1..=steps {
            let f = s as f64 / steps as f64;
            let gx = tx as f64 * f;
            let gy = ty as f64 * f;
            let d = (gx * gx + gy * gy).sqrt() * cell;
            if d > radius_m {
                break;
            }
            let ix = (gx.round() as i64 + r) as usize;
            let iy = (gy.round() as i64 + r) as usize;
            let e = dem.at_px(ox + gx * k, oy + gy * k) as f64;
            if e.is_nan() {
                break;
            }
            let drop = d * d / (2.0 * earth);
            let tg = (e + h_tgt - drop - e0) / d; // target with height
            let tt = (e - drop - e0) / d; // terrain itself
            let idx = iy * size + ix;
            if tg >= max_t {
                vis[idx] = 2;
            } else if vis[idx] == 0 {
                vis[idx] = 1;
            }
            if tt > max_t {
                max_t = tt;
            }
        }
    }
    let mut rgba = vec![0u8; size * size * 4];
    let (mut nv, mut nt) = (0usize, 0usize);
    for iy in 0..size {
        for ix in 0..size {
            let i = iy * size + ix;
            let (dx, dy) = (ix as f64 - r as f64, iy as f64 - r as f64);
            if (dx * dx + dy * dy).sqrt() * cell > radius_m {
                continue;
            }
            nt += 1;
            match vis[i] {
                2 => {
                    nv += 1;
                    rgba[i * 4..i * 4 + 4].copy_from_slice(&[255, 196, 0, 150]);
                }
                _ => rgba[i * 4..i * 4 + 4].copy_from_slice(&[20, 24, 60, 70]),
            }
        }
    }
    let half = (r as f64 + 0.5) * k;
    let (n, w) = world_ll(ox - half, oy - half);
    let (s, e) = world_ll(ox + half, oy + half);
    Viewshed {
        rgba,
        w: size as u32,
        h: size as u32,
        corners: [[w, n], [e, n], [e, s], [w, s]],
        visible_km2: nv as f64 * cell * cell / 1e6,
        share: if nt > 0 { nv as f64 / nt as f64 } else { 0.0 },
        observer_ele: e0 - h_obs,
    }
}

#[cfg(test)]
mod gap_tests {
    use super::fill_gaps;
    #[test]
    fn fills_gaps_without_zeros() {
        let n = f64::NAN;
        let mut e = [n, 100.0, n, n, 130.0, n];
        fill_gaps(&mut e, &[0.0, 10.0, 20.0, 30.0, 40.0, 50.0]);
        assert_eq!(e, [100.0, 100.0, 110.0, 120.0, 130.0, 130.0]);
    }
}
