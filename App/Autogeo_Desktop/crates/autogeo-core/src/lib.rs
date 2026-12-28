//! AutoGeo core: loads the data pack and exposes the analysis engine.

pub mod analysis;
pub mod compose;
pub mod api;
pub mod dem;
pub mod graph;
pub mod hunt;
pub mod online;
pub mod remote;
pub mod route;
pub mod routes;
pub mod tiles;

use analysis::{way_coverage, Cover};
use dem::Dem;
use graph::{Graph, CLASS_NAMES};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Serialize)]
pub struct Place {
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub ele: String,
}

pub struct App {
    pub dir: PathBuf,
    pub meta: Value,
    pub dem: Dem,
    pub g: Graph,
    pub cover: Cover,
    pub park: Vec<Vec<(f64, f64)>>,
    pub places: Vec<Place>,
    pub catalog_json: Vec<u8>,
    pub catalog_names: Vec<String>,
    pub network_json: String,
    pub summary: Value,
    pub load_ms: u128,
    /// built on the fly from OpenStreetMap for a place outside the data pack (see online.rs)
    pub world: bool,
}

/// way and relation ids of a world App start here, so the map can tell them apart
pub const WORLD_ID: u32 = 10_000_000;

fn open_dem(dir: &Path, meta: &Value) -> Result<Dem, String> {
    let d = &meta["dem"];
    Dem::open(
        &dir.join("dem.u16"),
        d["px0"].as_i64().unwrap_or(0),
        d["py0"].as_i64().unwrap_or(0),
        d["w"].as_i64().unwrap_or(0),
        d["h"].as_i64().unwrap_or(0),
        d["offset"].as_f64().unwrap_or(500.0) as f32,
        d["scale"].as_f64().unwrap_or(0.1) as f32,
    )
    .map_err(|e| format!("dem.u16: {e}"))
}

fn rd(dir: &Path, f: &str) -> Result<Vec<u8>, String> {
    std::fs::read(dir.join(f)).map_err(|e| format!("{}: {e}", dir.join(f).display()))
}

/// Find the data directory: $AUTOGEO_DATA, then the given candidates.
pub fn find_data_dir(candidates: &[PathBuf]) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AUTOGEO_DATA") {
        let p = PathBuf::from(p);
        if p.join("meta.json").exists() {
            return Some(p);
        }
    }
    candidates.iter().find(|p| p.join("meta.json").exists()).cloned()
}

impl App {
    pub fn load(dir: &Path) -> Result<App, String> {
        let t0 = Instant::now();
        let meta: Value = serde_json::from_slice(&rd(dir, "meta.json")?).map_err(|e| e.to_string())?;
        let dem = open_dem(dir, &meta)?;
        let g = Graph::load(dir, &dem)?;
        Self::finish(dir, meta, dem, g, t0)
    }

    /// An App for a place outside the data pack, from OpenStreetMap elements (ways with
    /// geometry, hiking relations, place and peak nodes). Same elevation as the pack: the
    /// pack's grid where it has one, AWS tiles anywhere else.
    pub fn world(pack: &App, elements: &[&Value]) -> Result<App, String> {
        let t0 = Instant::now();
        let dem = open_dem(&pack.dir, &pack.meta)?;
        let mut g = Graph::from_osm(elements, &dem);
        let cover = Cover::build(&[]);
        way_coverage(&mut g, &cover);
        let places: Vec<Place> = elements
            .iter()
            .filter(|e| e["type"] == "node")
            .filter_map(|e| {
                let t = &e["tags"];
                let name = t["name"].as_str()?;
                let kind = t["place"].as_str().or(t["natural"].as_str())?.split(';').next()?.to_string();
                Some(Place { name: name.into(), kind, lat: e["lat"].as_f64()?, lon: e["lon"].as_f64()?, ele: t["ele"].as_str().unwrap_or("").into() })
            })
            .collect();
        let network_json = network_geojson(&g, WORLD_ID);
        let summary = summarise(&g);
        let mut meta = pack.meta.clone();
        meta["name"] = json!("OpenStreetMap (online)");
        Ok(App {
            dir: pack.dir.clone(), meta, dem, g, cover, park: Vec::new(), places, catalog_json: b"[]".to_vec(), catalog_names: Vec::new(),
            network_json, summary, load_ms: t0.elapsed().as_millis(), world: true,
        })
    }

    fn finish(dir: &Path, meta: Value, dem: Dem, g: Graph, t0: Instant) -> Result<App, String> {
        let mut g = g;
        // catalogue
        let catalog_json = rd(dir, "catalog.json")?;
        let cat: Value = serde_json::from_slice(&catalog_json).map_err(|e| e.to_string())?;
        let mut traces = Vec::new();
        let mut catalog_names = Vec::new();
        for it in cat.as_array().cloned().unwrap_or_default() {
            let tr = it["trace"].as_array().cloned().unwrap_or_default();
            let pts: Vec<(f64, f64)> =
                tr.chunks_exact(2).map(|c| (c[0].as_f64().unwrap_or(0.0), c[1].as_f64().unwrap_or(0.0))).collect();
            traces.push(pts);
            catalog_names.push(format!("{} · {}", it["lbl"].as_str().unwrap_or(""), it["nome"].as_str().unwrap_or("")));
        }
        let cover = Cover::build(&traces);
        way_coverage(&mut g, &cover);

        let pj: Value = serde_json::from_slice(&rd(dir, "park.json")?).map_err(|e| e.to_string())?;
        let park: Vec<Vec<(f64, f64)>> = pj
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|r| {
                r.as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0)))
                    .collect()
            })
            .collect();
        let places: Vec<Place> = serde_json::from_slice::<Value>(&rd(dir, "places.json")?)
            .map_err(|e| e.to_string())?
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|p| Place {
                name: p["name"].as_str().unwrap_or("").into(),
                kind: p["kind"].as_str().unwrap_or("").into(),
                lat: p["lat"].as_f64().unwrap_or(0.0),
                lon: p["lon"].as_f64().unwrap_or(0.0),
                ele: p["ele"].as_str().unwrap_or("").into(),
            })
            .collect();

        let network_json = network_geojson(&g, 0);
        let summary = summarise(&g);
        let load_ms = t0.elapsed().as_millis();
        Ok(App { dir: dir.into(), meta, dem, g, cover, park, places, catalog_json, catalog_names, network_json, summary, load_ms, world: false })
    }

    pub fn in_park(&self, lat: f64, lon: f64) -> bool {
        analysis::in_poly(&self.park, lat, lon)
    }

    pub fn nearest_place(&self, lat: f64, lon: f64, peaks: bool) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (i, p) in self.places.iter().enumerate() {
            let is_peak = p.kind == "peak" || p.kind == "saddle";
            if is_peak != peaks {
                continue;
            }
            let d = graph::dist_m(lat, lon, p.lat, p.lon);
            if best.map_or(true, |b| d < b.1) {
                best = Some((i, d));
            }
        }
        best
    }
}

fn esc(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// whole network as GeoJSON (built once at start-up, ~15 MB)
fn network_geojson(g: &Graph, id0: u32) -> String {
    let mut s = String::with_capacity(16 << 20);
    s.push_str("{\"type\":\"FeatureCollection\",\"features\":[");
    for (i, w) in g.ways.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let refs: Vec<String> = w.rels.iter().map(|&r| {
            let r = &g.relations[r as usize];
            if r.ref_.is_empty() { r.name.clone() } else { r.ref_.clone() }
        }).collect();
        let _ = write!(
            s,
            "{{\"type\":\"Feature\",\"id\":{},\"properties\":{{\"i\":{},\"c\":{},\"s\":{},\"o\":{},\"v\":{:.2},\"h\":{},\"n\":{},\"r\":{}}},\"geometry\":{{\"type\":\"LineString\",\"coordinates\":[",
            i as u32 + id0,
            i as u32 + id0,
            w.cls,
            w.sac,
            w.official as u8,
            w.cov,
            esc(&w.hw),
            esc(&w.name),
            esc(&refs.join(", "))
        );
        let (a, b) = (g.way_off[i] as usize, g.way_off[i + 1] as usize);
        for k in a..b {
            if k > a {
                s.push(',');
            }
            let p = g.way_xy[k];
            let _ = write!(s, "[{:.5},{:.5}]", p[1] as f64 * 1e-7, p[0] as f64 * 1e-7);
        }
        s.push_str("]}}");
    }
    s.push_str("]}");
    s
}

fn summarise(g: &Graph) -> Value {
    let mut km = [0.0f64; 4];
    let mut unexplored = [0.0f64; 4];
    let mut official = 0.0;
    for w in &g.ways {
        km[w.cls as usize] += w.len_m as f64 / 1000.0;
        unexplored[w.cls as usize] += w.len_m as f64 * (1.0 - w.cov as f64) / 1000.0;
        if w.official {
            official += w.len_m as f64 / 1000.0;
        }
    }
    let by: Vec<Value> = (0..4)
        .map(|c| json!({"class": CLASS_NAMES[c], "km": km[c].round(), "unexplored_km": unexplored[c].round()}))
        .collect();
    json!({
        "nodes": g.n(), "edges": g.to.len(), "ways": g.ways.len(), "relations": g.relations.len(),
        "by_class": by, "official_km": official.round(), "bbox": g.bbox,
    })
}
