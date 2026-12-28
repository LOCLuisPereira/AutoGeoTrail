//! Which base segments make up a route.
//!
//! Every folder can have a sibling folder named `base_segments`: the core segments the other
//! routes are built from (variations, ultras, …). A base segment is part of a route when the
//! route follows it, in the segment's own direction, over at least 75% of its length (a loop
//! segment may be joined anywhere). What is left between the segments are links.
//!
//! Matching walks the route resampled every 10 m and tracks how far along each segment it is
//! (within 25 m of the segment, preferring the next point along it), so out-and-backs on the
//! same path match the up and the down segment separately. Checked against the dashboards'
//! own segment lists: 93 of 97 routes identical, 461 of 463 segments found.

use crate::graph::dist_m;
use serde::Serialize;
use std::collections::HashMap;

const STEP: f64 = 10.0;
const TOL: f64 = 25.0;
/// a segment counts when the route follows this share of it
pub const MIN_COVER: f64 = 0.75;

#[derive(Serialize, Clone, Debug)]
pub struct SegHit {
    /// path of the base segment (relative to the Routes folder)
    pub path: String,
    /// number from the file name (s12_… → 12), 0 when there is none
    pub n: u32,
    pub name: String,
    /// metres along the route where the segment starts / ends
    pub from: f64,
    pub to: f64,
    /// share of the base segment the route follows (0.75 … 1)
    pub cover: f64,
}

pub struct Base<'a> {
    pub path: &'a str,
    pub n: u32,
    pub name: &'a str,
    pub pts: &'a [[f64; 2]],
}

/// s12_name.gpx → 12
pub fn seg_number(file: &str) -> u32 {
    let d: String = file.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    if file.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) { d.parse().unwrap_or(0) } else { 0 }
}

/// points every STEP metres along the line, projected to local metres, with cumulative distance
fn resample(p: &[[f64; 2]], mx: f64, my: f64) -> (Vec<(f64, f64)>, Vec<f64>) {
    let mut xy = vec![(p[0][1] * mx, p[0][0] * my)];
    let mut cum = vec![0.0];
    let (mut carry, mut tot) = (0.0, 0.0);
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = dist_m(a[0], a[1], b[0], b[1]);
        if d <= 0.0 {
            continue;
        }
        let mut t = STEP - carry;
        while t <= d {
            let f = t / d;
            xy.push(((a[1] + (b[1] - a[1]) * f) * mx, (a[0] + (b[0] - a[0]) * f) * my));
            cum.push(tot + t);
            t += STEP;
        }
        carry = d - (t - STEP);
        tot += d;
    }
    if *cum.last().unwrap() < tot - 1.0 {
        let l = p[p.len() - 1];
        xy.push((l[1] * mx, l[0] * my));
        cum.push(tot);
    }
    (xy, cum)
}

struct Piece {
    /// route samples where the piece is at its lowest / highest point along the segment
    i0: usize,
    i1: usize,
    min: usize,
    max: usize,
    seen: Vec<bool>,
}

/// The base segments a route follows, in route order.
pub fn compose(route: &[[f64; 2]], bases: &[Base]) -> Vec<SegHit> {
    if route.len() < 2 {
        return vec![];
    }
    let my = 110_540.0;
    let mx = 111_320.0 * route[0][0].to_radians().cos();
    let (rxy, rc) = resample(route, mx, my);
    let (mut rx0, mut ry0, mut rx1, mut ry1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in &rxy {
        rx0 = rx0.min(x);
        ry0 = ry0.min(y);
        rx1 = rx1.max(x);
        ry1 = ry1.max(y);
    }
    let cell = |x: f64, y: f64| ((x / TOL).floor() as i64, (y / TOL).floor() as i64);
    // (route metres span, base index, i0, i1, cover)
    let mut cands: Vec<(f64, usize, usize, usize, f64)> = Vec::new();
    for (bi, b) in bases.iter().enumerate() {
        if b.pts.len() < 2 {
            continue;
        }
        // quick reject: bounding boxes apart
        let (mut sx0, mut sy0, mut sx1, mut sy1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in b.pts {
            let (x, y) = (p[1] * mx, p[0] * my);
            sx0 = sx0.min(x);
            sy0 = sy0.min(y);
            sx1 = sx1.max(x);
            sy1 = sy1.max(y);
        }
        if sx0 > rx1 + TOL || sx1 < rx0 - TOL || sy0 > ry1 + TOL || sy1 < ry0 - TOL {
            continue;
        }
        let (sxy, _) = resample(b.pts, mx, my);
        let n = sxy.len();
        if n < 3 {
            continue;
        }
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (j, &(x, y)) in sxy.iter().enumerate() {
            grid.entry(cell(x, y)).or_default().push(j);
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut piece: Option<Piece> = None;
        let (mut prev, mut gap): (Option<usize>, usize) = (None, 0);
        for (i, &(x, y)) in rxy.iter().enumerate() {
            let (gx, gy) = cell(x, y);
            let mut best: Option<usize> = None;
            let mut bk = f64::MAX;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let Some(v) = grid.get(&(gx + dx, gy + dy)) else { continue };
                    for &j in v {
                        let d = (sxy[j].0 - x).powi(2) + (sxy[j].1 - y).powi(2);
                        if d > TOL * TOL {
                            continue;
                        }
                        // prefer continuing along the segment; else the nearest point
                        let k = match prev {
                            Some(p) => (j as f64 - (p + 1) as f64).abs(),
                            None => d / 1e6,
                        };
                        if k < bk {
                            bk = k;
                            best = Some(j);
                        }
                    }
                }
            }
            let Some(j) = best else {
                gap += 1;
                if gap > 6 {
                    pieces.extend(piece.take());
                    prev = None;
                }
                continue;
            };
            gap = 0;
            // going backwards along the segment ends the piece (the reverse segment matches that)
            if piece.as_ref().is_some_and(|p| j + 4 < p.max) {
                pieces.extend(piece.take());
            }
            let p = piece.get_or_insert_with(|| Piece { i0: i, i1: i, min: j, max: j, seen: vec![false; n / 3 + 1] });
            // pin the ends to where the route is level with the segment's ends, not 25 m before / after
            if j <= p.min {
                p.min = j;
                p.i0 = i;
            }
            if j > p.max {
                p.max = j;
                p.i1 = i;
            }
            p.seen[j / 3] = true;
            prev = Some(j);
        }
        pieces.extend(piece.take());
        let is_loop = ((sxy[0].0 - sxy[n - 1].0).powi(2) + (sxy[0].1 - sxy[n - 1].1).powi(2)).sqrt() < 100.0;
        for p in pieces {
            let cover = (p.seen.iter().filter(|s| **s).count() * 3) as f64 / n as f64;
            if cover >= MIN_COVER && (is_loop || (p.max - p.min) as f64 >= 0.7 * n as f64) {
                cands.push((rc[p.i1] - rc[p.i0], bi, p.i0, p.i1, cover.min(1.0)));
            }
        }
    }
    // longest first (ties: lower segment number); no more than 30% overlap with accepted ones
    cands.sort_by(|a, b| ((b.0 / 20.0).round()).total_cmp(&(a.0 / 20.0).round()).then(bases[a.1].n.cmp(&bases[b.1].n)));
    let mut acc: Vec<(f64, usize, usize, usize, f64)> = Vec::new();
    for c in cands {
        let ok = acc.iter().all(|a| (c.3.min(a.3) as f64 - c.2.max(a.2) as f64) < 0.3 * (c.3 - c.2) as f64);
        if ok {
            acc.push(c);
        }
    }
    acc.sort_by_key(|a| a.2);
    acc.into_iter()
        .map(|(_, bi, i0, i1, cover)| SegHit {
            path: bases[bi].path.to_string(),
            n: bases[bi].n,
            name: bases[bi].name.to_string(),
            from: rc[i0],
            to: rc[i1],
            cover: (cover * 100.0).round() / 100.0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2], n: usize) -> Vec<[f64; 2]> {
        (0..=n).map(|i| { let f = i as f64 / n as f64; [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f] }).collect()
    }

    #[test]
    fn out_and_back_matches_up_and_down() {
        let (a, b, c) = ([40.0, -7.5], [40.01, -7.5], [40.01, -7.49]);
        let up = line(a, b, 50);
        let down: Vec<_> = up.iter().rev().copied().collect();
        let other = line(b, c, 40);
        // route: link east, up, down
        let mut route = line([40.0, -7.51], a, 20);
        route.extend(&up);
        route.extend(&down);
        let bases = [
            Base { path: "b/s1_up.gpx", n: 1, name: "up", pts: &up },
            Base { path: "b/s2_down.gpx", n: 2, name: "down", pts: &down },
            Base { path: "b/s3_other.gpx", n: 3, name: "other", pts: &other },
        ];
        let h = compose(&route, &bases);
        assert_eq!(h.iter().map(|h| h.n).collect::<Vec<_>>(), vec![1, 2]);
        // up ends and down starts at the turnaround (≈ 853 + 1112 m)
        assert!((h[0].from - 853.0).abs() < 30.0, "{h:?}");
        assert!((h[0].to - h[1].from).abs() < 30.0, "{h:?}");
        assert_eq!(seg_number("s12_pelourinho.gpx"), 12);
        assert_eq!(seg_number("vk01_x.gpx"), 1);
        assert_eq!(seg_number("2023_x.gpx"), 0);
    }
}
