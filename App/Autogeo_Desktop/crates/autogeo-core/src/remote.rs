//! Elevation everywhere, out of the box: AWS Terrain Tiles (terrarium PNG) fetched on demand
//! for any place the local data pack does not cover, cached on disk and in memory.
//!
//! * `ensure_*` download the z14 tiles a request needs (with curl, in parallel) before it runs;
//! * `Dem::raw` falls back to `sample` for cells outside the pack: memory, then disk, never the
//!   network, so hot loops stay fast;
//! * `terrarium_tile` serves map tiles (3D terrain, hillshade) at any zoom straight from the
//!   same source.
//!
//! Cache: `$AUTOGEO_TILE_CACHE`, else `<app>/.cache/tiles`, else the system temp folder. It is
//! kept apart from `.cache/src/dem` so panning around never grows the data pack.
//! Offline, missing tiles stay missing (NaN) and analysis falls back to the track's own elevations.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";
const Z: u32 = 14;
/// decoded z14 tiles kept in memory (256 KB each)
const MEM_TILES: usize = 400;
/// most z14 tiles one request may download (≈ 45 × 45 km)
pub const MAX_FETCH: usize = 400;
/// how long a failed download is not retried
const RETRY_AFTER: Duration = Duration::from_secs(120);

type Tile = Arc<Vec<f32>>;

/// bumped after every download, so remembered misses are retried
static GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Store {
    /// tile → (generation, decoded tile or a remembered miss)
    mem: HashMap<(i64, i64), (u64, Option<Tile>)>,
    order: VecDeque<(i64, i64)>,
    failed: HashMap<(i64, i64, u32), Instant>,
}

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(Default::default)
}

thread_local! {
    static LAST: RefCell<Option<((i64, i64), u64, Option<Tile>)>> = const { RefCell::new(None) };
}

pub fn cache_dir() -> PathBuf {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        if let Ok(p) = std::env::var("AUTOGEO_TILE_CACHE") {
            return PathBuf::from(p);
        }
        match app_root() {
            Some(r) => r.join(".cache/tiles"),
            None => std::env::temp_dir().join("autogeo-tiles"),
        }
    })
    .clone()
}

/// the app folder (a source checkout, holding tools/); None in a packaged app
fn app_root() -> Option<PathBuf> {
    let p = std::env::var("AUTOGEO_ROOT").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    p.join("tools").is_dir().then(|| p.canonicalize().unwrap_or(p))
}

fn tile_path(z: u32, x: i64, y: i64) -> PathBuf {
    cache_dir().join(format!("terrarium/{z}/{x}/{y}.png"))
}

/// decode a terrarium PNG into elevations (m), row-major 256 × 256
fn decode(bytes: &[u8]) -> Option<Vec<f32>> {
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    if info.width != 256 || info.height != 256 || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    Some(buf.chunks_exact(ch).map(|p| p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0 - 32768.0).collect())
}

/// AWS has holes: some tiles decode as "no data" (-32768), e.g. z14 around 40.02 N, -7.5 W.
const NODATA: f32 = -1000.0;
fn has_gaps(t: &[f32]) -> bool {
    t.iter().any(|v| *v < NODATA)
}

/// Fill the no-data pixels of tile (z, x, y) from its parent tiles on disk (up to 3 zooms up),
/// bilinear. Pixels nothing can fill become NaN.
fn fill_gaps(z: u32, x: i64, y: i64, t: &mut [f32]) {
    for up in 1..=3u32.min(z) {
        if !has_gaps(t) {
            return;
        }
        let (pz, f) = (z - up, (1i64 << up) as f32);
        let (px, py) = (x >> up, y >> up);
        let Some(p) = std::fs::read(tile_path(pz, px, py)).ok().and_then(|b| decode(&b)) else { continue };
        // origin of this tile inside the parent, in parent pixels
        let (ox, oy) = (((x - (px << up)) * 256) as f32 / f, ((y - (py << up)) * 256) as f32 / f);
        for j in 0..256usize {
            for i in 0..256usize {
                let k = j * 256 + i;
                if t[k] >= NODATA {
                    continue;
                }
                let fx = (ox + (i as f32 + 0.5) / f - 0.5).clamp(0.0, 255.0);
                let fy = (oy + (j as f32 + 0.5) / f - 0.5).clamp(0.0, 255.0);
                let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(255), (y0 + 1).min(255));
                let (dx, dy) = (fx - x0 as f32, fy - y0 as f32);
                let g = |a: usize, b: usize| p[b * 256 + a];
                let v = g(x0, y0) * (1.0 - dx) * (1.0 - dy) + g(x1, y0) * dx * (1.0 - dy) + g(x0, y1) * (1.0 - dx) * dy + g(x1, y1) * dx * dy;
                if v >= NODATA {
                    t[k] = v;
                }
            }
        }
    }
    for v in t.iter_mut() {
        if *v < NODATA {
            *v = f32::NAN;
        }
    }
}

/// encode elevations as a terrarium PNG
fn encode(t: &[f32]) -> Vec<u8> {
    let mut px = Vec::with_capacity(t.len() * 3);
    for &v in t {
        let v = if v.is_nan() { 0.0 } else { v } + 32768.0;
        let r = (v / 256.0).floor();
        let g = (v - r * 256.0).floor();
        let b = ((v - r * 256.0 - g) * 256.0).floor();
        px.extend([r as u8, g as u8, b as u8]);
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, 256, 256);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        if let Ok(mut w) = e.write_header() {
            let _ = w.write_image_data(&px);
        }
    }
    out
}

fn load(key: (i64, i64), gen: u64) -> Option<Tile> {
    let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((g, t)) = st.mem.get(&key) {
        if t.is_some() || *g == gen {
            return t.clone();
        }
    }
    let p = tile_path(Z, key.0, key.1);
    let t = if p.exists() {
        std::fs::read(&p).ok().and_then(|b| decode(&b)).map(|mut t| {
            if has_gaps(&t) {
                fill_gaps(Z, key.0, key.1, &mut t);
            }
            Arc::new(t)
        })
    } else {
        None
    };
    if st.mem.insert(key, (gen, t.clone())).is_none() {
        st.order.push_back(key);
    }
    st.order.push_back(key);
    while st.order.len() > MEM_TILES {
        if let Some(k) = st.order.pop_front() {
            st.mem.remove(&k);
        }
    }
    t
}

/// Elevation of one z14 world pixel from the remote tiles (memory or disk only).
pub fn sample(ix: i64, iy: i64) -> f32 {
    let key = (ix.div_euclid(256), iy.div_euclid(256));
    let gen = GEN.load(Ordering::Relaxed);
    let t = LAST.with(|l| {
        let mut l = l.borrow_mut();
        match &*l {
            Some((k, g, t)) if *k == key && (t.is_some() || *g == gen) => t.clone(),
            _ => {
                let t = load(key, gen);
                *l = Some((key, gen, t.clone()));
                t
            }
        }
    });
    match t {
        Some(t) => t[(iy.rem_euclid(256) * 256 + ix.rem_euclid(256)) as usize],
        None => f32::NAN,
    }
}

/// Download the given tiles (z, x, y) that are not cached yet. Returns how many were fetched.
pub fn fetch(tiles: &[(u32, i64, i64)]) -> usize {
    let now = Instant::now();
    let todo: Vec<(u32, i64, i64)> = {
        let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
        st.failed.retain(|_, t| now.duration_since(*t) < RETRY_AFTER);
        tiles.iter().copied().filter(|&(z, x, y)| !tile_path(z, x, y).exists() && !st.failed.contains_key(&(x, y, z))).take(MAX_FETCH).collect()
    };
    if todo.len() > 80 {
        // big batches in parts, so one slow part cannot time the rest out
        return todo.chunks(80).map(fetch).sum();
    }
    let todo: Vec<(u32, i64, i64)> = {
        todo
    };
    if todo.is_empty() {
        return 0;
    }
    let mut cmd = Command::new("curl");
    cmd.args(["-sfL", "--retry", "3", "--connect-timeout", "10", "--max-time", "60", "--parallel", "--parallel-max", "12", "--create-dirs", "-A", "autogeo-dem/1.0"]);
    let tmp: Vec<(PathBuf, PathBuf)> = todo
        .iter()
        .map(|&(z, x, y)| {
            let p = tile_path(z, x, y);
            (p.with_extension("part"), p)
        })
        .collect();
    for (&(z, x, y), (part, _)) in todo.iter().zip(&tmp) {
        cmd.arg("-o").arg(part).arg(format!("{URL}/{z}/{x}/{y}.png"));
    }
    let _ = cmd.output();
    GEN.fetch_add(1, Ordering::Relaxed);
    let mut got = 0;
    let mut parents: HashSet<(u32, i64, i64)> = HashSet::new();
    {
        let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
        for (&(z, x, y), (part, fin)) in todo.iter().zip(&tmp) {
            let t = std::fs::read(part).ok().and_then(|b| decode(&b));
            let ok = t.is_some() && std::fs::rename(part, fin).is_ok();
            if ok {
                got += 1;
                // a tile with holes needs its parent to fill them (see fill_gaps)
                if z > 0 && t.is_some_and(|t| has_gaps(&t)) {
                    parents.insert((z - 1, x >> 1, y >> 1));
                }
            } else {
                let _ = std::fs::remove_file(part);
                st.failed.insert((x, y, z), now);
            }
        }
    }
    if !parents.is_empty() && todo[0].0 + 3 > Z {
        fetch(&parents.into_iter().collect::<Vec<_>>());
    }
    got
}

/// z14 tiles covering the world-pixel box, minus those `skip` says are covered locally.
fn tiles_in(px0: f64, py0: f64, px1: f64, py1: f64, skip: impl Fn(i64, i64) -> bool) -> Vec<(u32, i64, i64)> {
    let (x0, y0) = ((px0 / 256.0).floor() as i64, (py0 / 256.0).floor() as i64);
    let (x1, y1) = ((px1 / 256.0).floor() as i64, (py1 / 256.0).floor() as i64);
    let mut v = Vec::new();
    for x in x0..=x1 {
        for y in y0..=y1 {
            if !skip(x, y) {
                v.push((Z, x, y));
            }
        }
    }
    v
}

/// Make sure elevation is available around every point (lat, lon), with `margin_px` z14 pixels
/// of context (for slope / TPI). Tiles fully inside the local pack are skipped.
pub fn ensure_points(dem: &crate::dem::Dem, pts: &[(f64, f64)], margin_px: f64) -> usize {
    let mut need: HashSet<(u32, i64, i64)> = HashSet::new();
    for &(la, lo) in pts {
        let (x, y) = crate::dem::world_px(la, lo);
        for t in tiles_in(x - margin_px, y - margin_px, x + margin_px, y + margin_px, |tx, ty| dem.covers_tile(tx, ty) || tile_path(Z, tx, ty).exists()) {
            need.insert(t);
        }
        if need.len() > MAX_FETCH {
            break;
        }
    }
    fetch(&need.into_iter().collect::<Vec<_>>())
}

/// Same for a map tile at zoom z (≤ 14): the z14 tiles under it.
pub fn ensure_map_tile(dem: &crate::dem::Dem, z: u32, x: u32, y: u32, margin_px: f64) -> usize {
    if z > Z || Z - z > 4 {
        return 0; // below z10 that is more than 256 tiles: overlays stay local there
    }
    let s = (1u64 << (Z - z)) as f64 * 256.0;
    let (bx, by) = (x as f64 * s, y as f64 * s);
    fetch(&tiles_in(bx - margin_px, by - margin_px, bx + s + margin_px, by + s + margin_px, |tx, ty| dem.covers_tile(tx, ty)))
}

/// A terrarium map tile at any zoom, from the cache or AWS.
pub fn terrarium_tile(z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
    let p = tile_path(z, x as i64, y as i64);
    if !p.exists() {
        fetch(&[(z, x as i64, y as i64)]);
    }
    let b = std::fs::read(&p).ok()?;
    match decode(&b) {
        Some(mut t) if has_gaps(&t) => {
            if z > 0 {
                let mut parents = vec![(z - 1, x as i64 >> 1, y as i64 >> 1)];
                if z > 1 {
                    parents.push((z - 2, x as i64 >> 2, y as i64 >> 2));
                }
                fetch(&parents);
            }
            fill_gaps(z, x as i64, y as i64, &mut t);
            Some(encode(&t))
        }
        _ => Some(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_terrarium() {
        // 256 × 256 RGB tile at 1000 m: 1000 + 32768 = 33768 = 131 * 256 + 232
        let px = [131u8, 232, 0].repeat(256 * 256);
        let mut b = Vec::new();
        {
            let mut e = png::Encoder::new(&mut b, 256, 256);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&px).unwrap();
        }
        let v = decode(&b).unwrap();
        assert_eq!(v.len(), 65536);
        assert!((v[0] - 1000.0).abs() < 1e-3);
        // and back
        let w = decode(&encode(&v)).unwrap();
        assert!((w[1234] - 1000.0).abs() < 0.01);
    }
}
