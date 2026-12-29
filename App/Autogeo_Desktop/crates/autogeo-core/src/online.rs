//! The whole world, out of the box: outside the data pack the engine downloads the
//! OpenStreetMap paths, hiking relations, places and peaks of the area it is asked about
//! (Overpass API, cells of 0.1° ≈ 11 × 8 km, cached on disk in `.cache/osm/`) and builds a
//! "world" App from them. Routing, Find the best, reach, the point report and the network
//! layer then work anywhere, like inside the pack. Elevation was already global (remote.rs).
//!
//! One world App is kept: the cells of the latest area plus the most recent others (up to
//! `KEEP` cells), rebuilt when a request needs cells it does not have.
//!
//! Loading runs as a background job: a request for an area that is not ready yet gets a
//! `LOADING:` error right away (HTTP 409 with the progress, see api.rs) and the app retries
//! once the job is done. A first visit can take a minute (Overpass), longer than a web view
//! waits for one request.

use crate::App;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// cell size in degrees
pub const CELL: f64 = 0.1;
/// most cells one request may need (≈ 0.8° × 0.8°)
pub const MAX_CELLS: usize = 100;
/// most cells kept in the world App
const KEEP: usize = 100;
const ENDPOINTS: [&str; 3] = [
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];
const HW: &str = "path|footway|steps|bridleway|track|unclassified|residential|service|living_street|pedestrian|tertiary|secondary|primary|trunk|road";
/// a failed cell is not asked for again before this
const RETRY_AFTER: Duration = Duration::from_secs(90);

type Cell = (i64, i64);

#[derive(Default)]
struct Job {
    running: bool,
    /// cells the job loads
    cells: Vec<Cell>,
    /// cells downloaded so far / to download
    done: usize,
    total: usize,
    building: bool,
    /// the last job failed for these cells
    error: Option<String>,
}

#[derive(Default)]
struct World {
    /// cells in the current world App, most recent last
    cells: Vec<Cell>,
    app: Option<Arc<App>>,
    failed: HashMap<Cell, Instant>,
    job: Job,
}

/// prefix of the error a request gets while its area is loading (api.rs answers 409)
pub const LOADING: &str = "LOADING:";

fn progress(j: &Job) -> String {
    format!("{LOADING}{}", serde_json::json!({"done": j.done, "total": j.total, "building": j.building}))
}

fn world() -> &'static Mutex<World> {
    static W: OnceLock<Mutex<World>> = OnceLock::new();
    W.get_or_init(Default::default)
}
/// one download / rebuild at a time
fn busy() -> &'static Mutex<()> {
    static B: OnceLock<Mutex<()>> = OnceLock::new();
    B.get_or_init(Default::default)
}

pub fn cache_dir() -> PathBuf {
    crate::remote::cache_dir().with_file_name("osm")
}

fn cell_path(c: Cell) -> PathBuf {
    cache_dir().join(format!("{}_{}.json", c.0, c.1))
}

fn cells_of(b: [f64; 4]) -> Vec<Cell> {
    let (y0, y1) = ((b[0] / CELL).floor() as i64, (b[2] / CELL).floor() as i64);
    let (x0, x1) = ((b[1] / CELL).floor() as i64, (b[3] / CELL).floor() as i64);
    let mut v = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            v.push((y, x));
        }
    }
    v
}

/// the data pack answers for this area (its centre is well inside the pack's network)
pub fn in_pack(pack: &App, b: [f64; 4]) -> bool {
    let g = pack.g.bbox;
    let (la, lo) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    la > g[0] + 0.01 && la < g[2] - 0.01 && lo > g[1] + 0.01 && lo < g[3] - 0.01
}

/// The App for an area: the data pack, or the world App. When the area is not loaded yet
/// this starts loading it in the background and returns a `LOADING:` error with the progress.
pub fn app_for(pack: &Arc<App>, b: [f64; 4]) -> Result<Arc<App>, String> {
    if in_pack(pack, b) {
        return Ok(pack.clone());
    }
    let need = cells_of(b);
    if need.len() > MAX_CELLS {
        return Err(too_big());
    }
    let mut w = world().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(a) = &w.app {
        if need.iter().all(|c| w.cells.contains(c)) {
            return Ok(a.clone());
        }
    }
    if w.job.running {
        // the running job may already cover this area; if not, the next try starts one
        return Err(progress(&w.job));
    }
    if let Some(e) = w.job.error.take() {
        if need.iter().all(|c| w.job.cells.contains(c)) {
            return Err(e); // reported once; the next request tries again
        }
    }
    w.job = Job { running: true, cells: need.clone(), total: need.len(), ..Default::default() };
    let p = progress(&w.job);
    drop(w);
    let pack = pack.clone();
    std::thread::spawn(move || {
        let r = ensure(&pack, b);
        let mut w = world().lock().unwrap_or_else(|e| e.into_inner());
        w.job.running = false;
        w.job.building = false;
        w.job.error = r.err();
    });
    Err(p)
}

fn too_big() -> String {
    "zoom in: paths are loaded for areas up to about 100 × 75 km at a time".into()
}

fn set_job(f: impl FnOnce(&mut Job)) {
    f(&mut world().lock().unwrap_or_else(|e| e.into_inner()).job);
}

/// the App for a point
pub fn app_at(pack: &Arc<App>, lat: f64, lon: f64) -> Result<Arc<App>, String> {
    app_for(pack, [lat - 0.02, lon - 0.026, lat + 0.02, lon + 0.026])
}

/// the current world App, if one was built
pub fn current() -> Option<Arc<App>> {
    world().lock().unwrap_or_else(|e| e.into_inner()).app.clone()
}

/// download one cell from Overpass (several endpoints, each tried once)
fn fetch_cell(c: Cell) -> Result<(), String> {
    let (s, w) = (c.0 as f64 * CELL, c.1 as f64 * CELL);
    let bb = format!("{:.4},{:.4},{:.4},{:.4}", s, w, s + CELL, w + CELL);
    let q = format!(
        "[out:json][timeout:120];way[\"highway\"~\"^({HW})$\"]({bb});out tags geom;\
         relation[\"route\"~\"^(hiking|foot|running)$\"]({bb});out body;\
         (node[\"place\"~\"^(town|village|hamlet|locality|city|suburb)$\"]({bb});node[\"natural\"~\"^(peak|saddle|volcano)$\"][\"name\"]({bb}););out;"
    );
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = cell_path(c).with_extension("part");
    let mut last = String::new();
    // Overpass is shared: on 429 / 504 (busy) wait and try the next server, a few rounds
    for attempt in 0..6 {
        let ep = ENDPOINTS[attempt % ENDPOINTS.len()];
        if attempt >= ENDPOINTS.len() {
            std::thread::sleep(Duration::from_secs(4 * attempt as u64));
        }
        let out = Command::new("curl")
            .args(["-sS", "--max-time", "150", "-A", "autogeo/1.0", "--data-urlencode"])
            .arg(format!("data={q}"))
            .arg("-o")
            .arg(&part)
            .arg("-w")
            .arg("%{http_code}")
            .arg(ep)
            .output()
            .map_err(|e| format!("curl: {e}"))?;
        let code = String::from_utf8_lossy(&out.stdout).to_string();
        let ok = code == "200"
            && std::fs::read(&part).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| {
                v["elements"].is_array() && !v["remark"].as_str().unwrap_or("").contains("error")
            });
        if ok {
            return std::fs::rename(&part, cell_path(c)).map_err(|e| e.to_string());
        }
        last = format!("{ep}: HTTP {code} {}", String::from_utf8_lossy(&out.stderr).trim());
        let _ = std::fs::remove_file(&part);
    }
    Err(format!("OpenStreetMap download failed ({last})"))
}

/// make sure the world App covers the area and return it
pub fn ensure(pack: &Arc<App>, b: [f64; 4]) -> Result<Arc<App>, String> {
    let need = cells_of(b);
    if need.len() > MAX_CELLS {
        return Err(too_big());
    }
    {
        let w = world().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = &w.app {
            if need.iter().all(|c| w.cells.contains(c)) {
                return Ok(a.clone());
            }
        }
    }
    let _guard = busy().lock().unwrap_or_else(|e| e.into_inner());
    // another request may have built it meanwhile
    {
        let w = world().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = &w.app {
            if need.iter().all(|c| w.cells.contains(c)) {
                return Ok(a.clone());
            }
        }
    }
    // download missing cells, two at a time (Overpass allows few parallel slots)
    let missing: Vec<Cell> = {
        let w = world().lock().unwrap_or_else(|e| e.into_inner());
        need.iter().copied().filter(|&c| !cell_path(c).exists() && w.failed.get(&c).is_none_or(|t| t.elapsed() > RETRY_AFTER)).collect()
    };
    let present = need.len() - missing.len();
    set_job(|j| {
        j.done = present;
        j.total = need.len();
    });
    let errors: Vec<(Cell, String)> = missing
        .chunks(2)
        .flat_map(|pair| {
            let r = std::thread::scope(|s| {
                let hs: Vec<_> = pair.iter().map(|&c| s.spawn(move || (c, fetch_cell(c)))).collect();
                hs.into_iter().filter_map(|h| h.join().ok()).filter_map(|(c, r)| r.err().map(|e| (c, e))).collect::<Vec<_>>()
            });
            set_job(|j| j.done += pair.len());
            r
        })
        .collect();
    set_job(|j| j.building = true);
    {
        let mut w = world().lock().unwrap_or_else(|e| e.into_inner());
        for (c, _) in &errors {
            w.failed.insert(*c, Instant::now());
        }
    }
    let have: Vec<Cell> = need.iter().copied().filter(|&c| cell_path(c).exists()).collect();
    if have.is_empty() {
        return Err(errors.first().map(|e| e.1.clone()).unwrap_or_else(|| "no OpenStreetMap data for this area".into()));
    }
    // the new set: what this request needs, then the most recent others
    let cells: Vec<Cell> = {
        let w = world().lock().unwrap_or_else(|e| e.into_inner());
        let mut keep: Vec<Cell> = w.cells.iter().copied().filter(|c| !have.contains(c) && cell_path(*c).exists()).collect();
        let room = KEEP.saturating_sub(have.len());
        if keep.len() > room {
            keep.drain(..keep.len() - room);
        }
        keep.into_iter().chain(have.iter().copied()).collect()
    };
    let docs: Vec<Value> = cells.iter().filter_map(|&c| std::fs::read(cell_path(c)).ok().and_then(|b| serde_json::from_slice(&b).ok())).collect();
    // cells overlap at their borders: every element once
    let mut seen: HashSet<(u8, i64)> = HashSet::new();
    let mut els: Vec<&Value> = Vec::new();
    for d in &docs {
        for e in d["elements"].as_array().into_iter().flatten() {
            let t = match e["type"].as_str() {
                Some("way") => 0,
                Some("relation") => 1,
                _ => 2,
            };
            if seen.insert((t, e["id"].as_i64().unwrap_or(0))) {
                els.push(e);
            }
        }
    }
    let t0 = Instant::now();
    // node elevations come from the AWS tiles: download the ones under the paths first
    let pts: Vec<(f64, f64)> = els
        .iter()
        .filter(|e| e["type"] == "way")
        .flat_map(|e| e["geometry"].as_array().into_iter().flatten())
        .filter_map(|p| Some((p["lat"].as_f64()?, p["lon"].as_f64()?)))
        .collect();
    for _ in 0..8 {
        if crate::remote::ensure_points(&pack.dem, &pts, 2.0) == 0 {
            break;
        }
    }
    let app = Arc::new(App::world(pack, &els)?);
    if std::env::var_os("AUTOGEO_LOG").is_some() {
        eprintln!("world: {} cells, {} ways, {} places, built in {} ms", cells.len(), app.g.ways.len(), app.places.len(), t0.elapsed().as_millis());
    }
    let mut w = world().lock().unwrap_or_else(|e| e.into_inner());
    w.cells = cells;
    w.app = Some(app.clone());
    Ok(app)
}

/// worldwide place search (Photon, by Komoot, on OpenStreetMap data)
pub fn geocode(q: &str, near: Option<(f64, f64)>) -> Result<Value, String> {
    let mut url = format!("https://photon.komoot.io/api/?limit=8&q={}", urlenc(q));
    if let Some((la, lo)) = near {
        url += &format!("&lat={la:.4}&lon={lo:.4}");
    }
    let out = Command::new("curl").args(["-sSf", "--max-time", "15", "-A", "autogeo/1.0"]).arg(&url).output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("place search failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let items: Vec<Value> = v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            let c = f["geometry"]["coordinates"].as_array()?;
            let name = p["name"].as_str()?;
            let kind = p["osm_value"].as_str().unwrap_or("");
            let sub: Vec<&str> = ["city", "county", "state", "country"].iter().filter_map(|k| p[*k].as_str()).filter(|s| *s != name).collect();
            let ext = p["extent"].as_array().map(|e| e.iter().filter_map(|x| x.as_f64()).collect::<Vec<_>>());
            Some(serde_json::json!({"name": name, "kind": kind, "sub": sub.join(", "), "lat": c[1].as_f64()?, "lon": c[0].as_f64()?, "extent": ext}))
        })
        .collect();
    Ok(Value::Array(items))
}

fn urlenc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o += &format!("%{b:02X}"),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_cover_the_box() {
        let c = cells_of([40.75, -4.05, 40.85, -3.9]);
        assert!(c.contains(&(407, -41)) && c.contains(&(408, -40)));
        assert_eq!(c.len(), 2 * 3);
        assert_eq!(urlenc("Peñalara 2428"), "Pe%C3%B1alara%202428");
    }
}
