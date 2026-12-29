//! HTTP API (axum). Used by the desktop app (embedded, random port) and by autogeo-server.

use crate::analysis::{self, analyse, aspect_name, landform, wayhit, PlaceHit, PointInfo, Track};
use crate::graph::dist_m;
use crate::route::{self, RouteOpts, Router as GRouter};
use crate::tiles::{self, Kind};
use crate::App;
use axum::body::Body;
use axum::extract::{Path as AxPath, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub struct Srv {
    /// the loaded data pack
    pub app: std::sync::RwLock<Arc<App>>,
    pub web: Option<PathBuf>,
}

impl Srv {
    pub fn app(&self) -> Arc<App> {
        self.app.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
type St = State<Arc<Srv>>;

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    let msg = msg.into();
    // the area's OpenStreetMap data is loading (online.rs): 409 with the progress, the app retries
    if let Some(p) = msg.strip_prefix(crate::online::LOADING) {
        let progress: Value = serde_json::from_str(p).unwrap_or_default();
        return (StatusCode::CONFLICT, Json(json!({"error": "loading the paths for this area", "loading": true, "progress": progress}))).into_response();
    }
    (code, Json(json!({"error": msg})))
        .into_response()
}

fn raw_json(body: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// box of `m` metres around a point
fn around(lat: f64, lon: f64, m: f64) -> [f64; 4] {
    let dy = m / 110_540.0;
    let dx = m / (111_320.0 * lat.to_radians().cos().max(0.05));
    [lat - dy, lon - dx, lat + dy, lon + dx]
}

fn bbox_of(pts: &[(f64, f64)]) -> [f64; 4] {
    pts.iter().fold([90.0, 180.0, -90.0, -180.0], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
}

/// the App that answers for an area: the data pack, or OpenStreetMap downloaded for it
fn pick(app: &Arc<App>, b: [f64; 4]) -> Result<Arc<App>, String> {
    crate::online::app_for(app, b)
}

/// a way or relation id from the map: world ids start at WORLD_ID
fn by_id(s: &Srv, i: usize) -> Option<(Arc<App>, usize)> {
    if i >= crate::WORLD_ID as usize {
        crate::online::current().map(|a| (a, i - crate::WORLD_ID as usize))
    } else {
        Some((s.app(), i))
    }
}

async fn blocking<F, T>(f: F) -> Result<T, Response>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// CORS for the desktop webview / dev server, plus optional request log (AUTOGEO_LOG=1)
async fn cors(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        let mut r = StatusCode::NO_CONTENT.into_response();
        add_cors(&mut r);
        return r;
    }
    let log = *LOG.get_or_init(|| std::env::var("AUTOGEO_LOG").map(|v| v != "0").unwrap_or(false));
    let (m, p, t0) = (req.method().clone(), req.uri().path().to_string(), Instant::now());
    let mut r = next.run(req).await;
    add_cors(&mut r);
    if log {
        eprintln!("{} {} {} {:.1} ms", m, p, r.status().as_u16(), t0.elapsed().as_secs_f64() * 1000.0);
    }
    r
}

fn add_cors(r: &mut Response) {
    let h = r.headers_mut();
    h.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    h.insert("access-control-allow-methods", HeaderValue::from_static("GET, POST, OPTIONS"));
    h.insert("access-control-allow-headers", HeaderValue::from_static("content-type"));
}

pub fn router(app: Arc<App>, web: Option<PathBuf>) -> Router {
    let st = Arc::new(Srv { app: std::sync::RwLock::new(app), web });
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/meta", get(meta))
        .route("/api/catalog", get(|State(s): St| async move { raw_json(s.app().catalog_json.clone()) }))
        .route("/api/places", get(|State(s): St| async move { Json(s.app().places.clone()).into_response() }))
        .route("/api/park", get(park))
        .route("/api/network", get(|State(s): St| async move { raw_json(s.app().network_json.clone().into_bytes()) }))
        .route("/api/relations", get(relations))
        .route("/api/relation/{i}", get(relation))
        .route("/api/way/{i}", get(way))
        .route("/api/tiles/{kind}/{z}/{x}/{y}", get(tile))
        .route("/api/point", get(point))
        .route("/api/route", post(route_h))
        .route("/api/analyse", post(analyse_h))
        .route("/api/climbs", post(climbs_h))
        .route("/api/vk", post(vk_h))
        .route("/api/hunt", post(hunt_h))
        .route("/api/reach", post(reach_h))
        .route("/api/viewshed", post(viewshed_h))
        .route("/api/routes/tree", get(routes_tree))
        .route("/api/routes/file", get(routes_file))
        .route("/api/routes/save", post(routes_save))
        .route("/api/world", get(world_h))
        .route("/api/world/network", get(|| async move {
            match crate::online::current() {
                Some(a) => raw_json(a.network_json.clone().into_bytes()),
                None => raw_json(b"{\"type\":\"FeatureCollection\",\"features\":[]}".to_vec()),
            }
        }))
        .route("/api/geocode", get(geocode_h))
        .fallback(get(static_h))
        .layer(middleware::from_fn(cors))
        .with_state(st)
}

pub async fn serve(listener: tokio::net::TcpListener, app: Arc<App>, web: Option<PathBuf>) -> std::io::Result<()> {
    axum::serve(listener, router(app, web)).await
}

// ------------------------------------------------------------------ static

async fn static_h(State(s): St, req: Request) -> Response {
    let Some(root) = &s.web else { return err(StatusCode::NOT_FOUND, "not found") };
    let p = req.uri().path().trim_start_matches('/');
    let p = if p.is_empty() { "index.html" } else { p };
    if p.contains("..") {
        return err(StatusCode::BAD_REQUEST, "bad path");
    }
    let mut f = root.join(p);
    if !f.exists() {
        f = root.join("index.html");
    }
    match tokio::fs::read(&f).await {
        Ok(b) => {
            let ct = match f.extension().and_then(|e| e.to_str()).unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "json" => "application/json",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "woff2" => "font/woff2",
                _ => "application/octet-stream",
            };
            ([(header::CONTENT_TYPE, ct)], Body::from(b)).into_response()
        }
        Err(_) => err(StatusCode::NOT_FOUND, "not found"),
    }
}

// ------------------------------------------------------------------ Routes folder

/// difficulty per route file, from the engine's analysis; cached by path + file stamp
fn nivel_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (u64, u8)>> {
    static C: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (u64, u8)>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

async fn routes_tree(State(s): St) -> Response {
    let Some(root) = crate::routes::routes_dir() else {
        return err(StatusCode::NOT_FOUND, "Routes folder not found (set AUTOGEO_ROUTES)");
    };
    let app = s.app();
    let r = blocking(move || {
        let t0 = Instant::now();
        let mut tree = crate::routes::scan(&root);
        for f in crate::routes::files_mut(&mut tree) {
            let hit = nivel_cache().lock().unwrap_or_else(|e| e.into_inner()).get(&f.path).filter(|c| c.0 == f.stamp).map(|c| c.1);
            f.nivel = hit.unwrap_or_else(|| {
                let pts: Vec<(f64, f64)> = f.pts.iter().map(|p| (p[0], p[1])).collect();
                crate::remote::ensure_points(&app.dem, &pts, 8.0);
                let n = analysis::analyse_with_ele(&app.g, &app.dem, &pts, None, Some(&f.ele)).stats.nivel;
                nivel_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(f.path.clone(), (f.stamp, n));
                n
            });
        }
        json!({"root": root.display().to_string(), "tree": tree, "ms": t0.elapsed().as_secs_f64() * 1000.0})
    })
    .await;
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct RelPath {
    path: String,
}

async fn routes_file(Query(q): Query<RelPath>) -> Response {
    let Some(root) = crate::routes::routes_dir() else {
        return err(StatusCode::NOT_FOUND, "Routes folder not found (set AUTOGEO_ROUTES)");
    };
    let Some(p) = crate::routes::resolve(&root, &q.path) else {
        return err(StatusCode::BAD_REQUEST, "bad path");
    };
    match tokio::fs::read_to_string(&p).await {
        Ok(t) => Json(crate::routes::parse_gpx(&t)).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, format!("{}: {e}", q.path)),
    }
}

#[derive(Deserialize)]
struct SaveTrack {
    name: String,
    #[serde(default)]
    desc: String,
    lat: Vec<f64>,
    lon: Vec<f64>,
    #[serde(default)]
    ele: Vec<f64>,
}
#[derive(Deserialize)]
struct SaveReq {
    /// folder under Routes/, created when missing (e.g. "serra-da-estrela/climbs")
    folder: String,
    tracks: Vec<SaveTrack>,
}

/// save tracks as GPX files into a folder of the Routes folder (never overwrites)
async fn routes_save(Json(q): Json<SaveReq>) -> Response {
    let Some(root) = crate::routes::routes_dir() else {
        return err(StatusCode::NOT_FOUND, "Routes folder not found (set AUTOGEO_ROUTES)");
    };
    let Some(folder) = crate::routes::clean_folder(&q.folder) else {
        return err(StatusCode::BAD_REQUEST, "folder names: letters, digits, spaces, - and _ only, up to 4 levels");
    };
    if q.tracks.is_empty() || q.tracks.len() > 100 || q.tracks.iter().any(|t| t.lat.len() < 2 || t.lat.len() != t.lon.len() || t.lat.len() > 200_000) {
        return err(StatusCode::BAD_REQUEST, "nothing to save");
    }
    let r = blocking(move || -> Result<Vec<String>, String> {
        let dir = root.join(&folder);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{folder}: {e}"))?;
        // the folder must still be inside Routes once links are resolved
        let real = dir.canonicalize().map_err(|e| e.to_string())?;
        if !real.starts_with(root.canonicalize().map_err(|e| e.to_string())?) {
            return Err("folder outside the Routes folder".into());
        }
        let mut out = Vec::new();
        for t in &q.tracks {
            let base = crate::routes::slug(&t.name);
            let mut name = format!("{base}.gpx");
            let mut i = 2;
            while real.join(&name).exists() {
                name = format!("{base}-{i}.gpx");
                i += 1;
            }
            std::fs::write(real.join(&name), crate::routes::to_gpx(&t.name, &t.desc, &t.lat, &t.lon, &t.ele)).map_err(|e| format!("{name}: {e}"))?;
            out.push(format!("{folder}/{name}"));
        }
        Ok(out)
    })
    .await;
    match r {
        Ok(Ok(paths)) => Json(json!({"saved": paths})).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

// ------------------------------------------------------------------ the world

#[derive(Deserialize)]
struct BoxQ {
    bbox: String,
}

/// load OpenStreetMap paths for an area outside the pack (the map calls this when you pan)
async fn world_h(State(s): St, Query(q): Query<BoxQ>) -> Response {
    let b: Vec<f64> = q.bbox.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if b.len() != 4 || b[0] >= b[2] || b[1] >= b[3] {
        return err(StatusCode::BAD_REQUEST, "bbox=S,W,N,E");
    }
    let bb = [b[0], b[1], b[2], b[3]];
    let pack = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        if crate::online::in_pack(&pack, bb) {
            return Ok(json!({"in_pack": true}));
        }
        let a = crate::online::app_for(&pack, bb)?;
        Ok(json!({"in_pack": false, "ways": a.g.ways.len(), "places": a.places.len(), "km": a.summary["by_class"], "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct GeoQ {
    q: String,
    lat: Option<f64>,
    lon: Option<f64>,
}

/// worldwide place search
async fn geocode_h(Query(q): Query<GeoQ>) -> Response {
    if q.q.trim().len() < 2 {
        return Json(json!([])).into_response();
    }
    let near = q.lat.zip(q.lon);
    match blocking(move || crate::online::geocode(q.q.trim(), near)).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::BAD_GATEWAY, m),
        Err(e) => e,
    }
}

// ------------------------------------------------------------------ info

async fn meta(State(s): St) -> Response {
    let a = s.app();
    let (bs, bw, bn, be) = a.dem.bounds();
    Json(json!({
        "name": a.meta["name"], "created": a.meta["created"], "data_dir": a.dir.display().to_string(),
        "dem": a.meta["dem"], "dem_bounds": [bs, bw, bn, be], "summary": a.summary,
        "catalog": a.catalog_names.len(), "places": a.places.len(), "load_ms": a.load_ms,
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

async fn park(State(s): St) -> Response {
    let lines: Vec<Vec<[f64; 2]>> = s.app().park.iter().map(|r| r.iter().map(|p| [p.1, p.0]).collect()).collect();
    Json(json!({"type": "Feature", "properties": {"name": "Parque Natural da Serra da Estrela"},
        "geometry": {"type": "MultiLineString", "coordinates": lines}}))
    .into_response()
}

async fn relations(State(s): St) -> Response {
    let v: Vec<Value> = s
        .app()
        .g
        .relations
        .iter()
        .enumerate()
        .map(|(i, r)| json!({"i": i, "id": r.id, "ref": r.ref_, "name": r.name, "network": r.network, "colour": r.colour, "km": (r.len_m as f64 / 100.0).round() / 10.0, "ways": r.ways.len()}))
        .collect();
    Json(v).into_response()
}

fn ways_geojson(app: &App, ways: &[u32]) -> Value {
    let lines: Vec<Vec<[f64; 2]>> = ways.iter().map(|&w| app.g.way_pts(w as usize).iter().map(|p| [p.1, p.0]).collect()).collect();
    json!({"type": "Feature", "properties": {}, "geometry": {"type": "MultiLineString", "coordinates": lines}})
}

async fn relation(State(s): St, AxPath(i): AxPath<usize>) -> Response {
    let Some((app, i)) = by_id(&s, i) else { return err(StatusCode::NOT_FOUND, "no relation") };
    let Some(r) = app.g.relations.get(i) else { return err(StatusCode::NOT_FOUND, "no relation") };
    let mut f = ways_geojson(&app, &r.ways);
    f["properties"] = json!({"ref": r.ref_, "name": r.name, "km": r.len_m / 1000.0});
    Json(f).into_response()
}

async fn way(State(s): St, AxPath(i): AxPath<u32>) -> Response {
    let Some((app, i)) = by_id(&s, i as usize) else { return err(StatusCode::NOT_FOUND, "no way") };
    let i = i as u32;
    if i as usize >= app.g.ways.len() {
        return err(StatusCode::NOT_FOUND, "no way");
    }
    let mut f = ways_geojson(&app, &[i]);
    f["properties"] = serde_json::to_value(wayhit(&app.g, i, 0.0)).unwrap_or_default();
    Json(f).into_response()
}

// ------------------------------------------------------------------ tiles

async fn tile(State(s): St, AxPath((kind, z, x, y)): AxPath<(String, u32, u32, String)>) -> Response {
    let Some(k) = Kind::parse(&kind) else { return err(StatusCode::NOT_FOUND, "unknown tile kind") };
    let Ok(y) = y.trim_end_matches(".png").parse::<u32>() else { return err(StatusCode::BAD_REQUEST, "bad y") };
    if z > 18 {
        return err(StatusCode::BAD_REQUEST, "zoom too high");
    }
    let app = s.app();
    let png_hdr = |b: Vec<u8>| ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=86400")], b).into_response();
    if !app.dem.covers_map_tile(z, x, y) {
        if k == Kind::Terrarium && z <= 15 {
            // 3D terrain / hillshade outside the pack: the same AWS tiles, on demand
            if let Ok(Some(b)) = blocking(move || crate::remote::terrarium_tile(z, x, y)).await {
                return png_hdr(b);
            }
        } else if z >= 10 {
            // overlays: fetch the z14 elevation under this tile (plus context for slope / TPI)
            let (pz, px, py) = if z > 14 { (14, x >> (z - 14), y >> (z - 14)) } else { (z, x, y) };
            let a = app.clone();
            let _ = blocking(move || crate::remote::ensure_map_tile(&a.dem, pz, px, py, 64.0)).await;
        }
    }
    let png = match blocking(move || tiles::render(&app.dem, k, z, x, y).map(|t| tiles::encode_png(&t, 256, 256))).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            if k == Kind::Terrarium {
                // sea-level terrarium tile keeps the DEM source happy outside the data
                let mut t = vec![0u8; 256 * 256 * 4];
                for px in t.chunks_exact_mut(4) {
                    px.copy_from_slice(&[128, 0, 0, 255]);
                }
                tiles::encode_png(&t, 256, 256)
            } else {
                tiles::empty_png()
            }
        }
        Err(r) => return r,
    };
    png_hdr(png)
}

// ------------------------------------------------------------------ point

#[derive(Deserialize)]
struct LatLon {
    lat: f64,
    lon: f64,
}

async fn point(State(s): St, Query(q): Query<LatLon>) -> Response {
    let app = s.app();
    let r = blocking(move || {
        // outside the pack: OpenStreetMap for the nearest way and names (elevation works anyway)
        let a = &pick(&app, around(q.lat, q.lon, 1500.0)).unwrap_or_else(|_| app.clone());
        // elevation anywhere: fetch the tiles around the point if the pack does not cover it
        crate::remote::ensure_points(&a.dem, &[(q.lat, q.lon)], 160.0);
        let ele = a.dem.ele(q.lat, q.lon);
        let (slope, aspect) = a.dem.slope_aspect(q.lat, q.lon);
        let tpi300 = a.dem.tpi(q.lat, q.lon, 300.0);
        let tpi1000 = a.dem.tpi(q.lat, q.lon, 1000.0);
        let place = a.nearest_place(q.lat, q.lon, false).map(|(i, d)| PlaceHit { name: a.places[i].name.clone(), kind: a.places[i].kind.clone(), dist: d });
        let peak = a.nearest_place(q.lat, q.lon, true).map(|(i, d)| PlaceHit { name: a.places[i].name.clone(), kind: a.places[i].ele.clone(), dist: d });
        PointInfo {
            lat: q.lat,
            lon: q.lon,
            ele,
            slope,
            aspect,
            aspect_name: aspect_name(aspect).into(),
            tpi300,
            tpi1000,
            landform: landform(tpi300, tpi1000, slope).into(),
            in_park: a.in_park(q.lat, q.lon),
            way: a.g.nearest_way(q.lat, q.lon, 60.0).map(|(w, d)| {
                let mut h = wayhit(&a.g, w, d);
                if a.world {
                    h.i += crate::WORLD_ID;
                }
                h
            }),
            place,
            peak,
            catalog: a.cover.items_near(q.lat, q.lon),
        }
    })
    .await;
    match r {
        Ok(p) => Json(p).into_response(),
        Err(e) => e,
    }
}

// ------------------------------------------------------------------ routing

#[derive(Deserialize)]
struct RouteReq {
    waypoints: Vec<[f64; 2]>,
    #[serde(default)]
    opts: RouteOpts,
}

async fn route_h(State(s): St, Json(req): Json<RouteReq>) -> Response {
    if req.waypoints.len() < 2 {
        return err(StatusCode::BAD_REQUEST, "need at least two waypoints");
    }
    if req.waypoints.len() > 200 {
        return err(StatusCode::BAD_REQUEST, "too many waypoints");
    }
    let app = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        let pts: Vec<(f64, f64)> = req.waypoints.iter().map(|p| (p[0], p[1])).collect();
        let b = bbox_of(&pts);
        let app = pick(&app, [b[0] - 0.03, b[1] - 0.04, b[2] + 0.03, b[3] + 0.04])?;
        let g = &app.g;
        let mut nodes = Vec::new();
        let mut snapped = Vec::new();
        let mut snap_max = 0.0f64;
        for (i, w) in req.waypoints.iter().enumerate() {
            let (n, d) = g
                .snap(w[0], w[1], 2000.0)
                .ok_or_else(|| format!("waypoint {} is more than 2 km from any path", i + 1))?;
            nodes.push(n);
            snapped.push([g.lat[n as usize], g.lon[n as usize]]);
            snap_max = snap_max.max(d);
        }
        let rt = GRouter::new(g, req.opts.clone());
        let mut all_nodes: Vec<u32> = vec![nodes[0]];
        let mut all_ways: Vec<u32> = Vec::new();
        let mut legs = Vec::new();
        for i in 1..nodes.len() {
            let p = rt.route(nodes[i - 1], nodes[i]).ok_or_else(|| format!("no connection between waypoints {} and {}", i, i + 1))?;
            let mut d = 0.0;
            for k in 1..p.nodes.len() {
                let (a, b) = (p.nodes[k - 1] as usize, p.nodes[k] as usize);
                d += dist_m(g.lat[a], g.lon[a], g.lat[b], g.lon[b]);
            }
            legs.push(json!({"dist": d, "start": all_nodes.len() - 1}));
            all_nodes.extend_from_slice(&p.nodes[1..]);
            all_ways.extend_from_slice(&p.ways);
        }
        let pts: Vec<(f64, f64)> = all_nodes.iter().map(|&n| (g.lat[n as usize], g.lon[n as usize])).collect();
        let tr = analyse(g, &app.dem, &pts, Some(&all_ways));
        Ok(json!({"track": tr, "snapped": snapped, "snap_max": snap_max, "legs": legs, "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct AnalyseReq {
    points: Vec<[f64; 2]>,
    /// the track's own elevations, one per point (null where unknown): used outside the DEM
    #[serde(default)]
    ele: Option<Vec<Option<f64>>>,
}

async fn analyse_h(State(s): St, Json(req): Json<AnalyseReq>) -> Response {
    if req.points.len() > 200_000 {
        return err(StatusCode::BAD_REQUEST, "too many points");
    }
    let app = s.app();
    match blocking(move || {
        let t0 = Instant::now();
        let pts: Vec<(f64, f64)> = req.points.iter().map(|p| (p[0], p[1])).collect();
        // surfaces come from the path network: OpenStreetMap outside the pack (when not too large)
        let app = if pts.is_empty() { app } else { pick(&app, bbox_of(&pts)).unwrap_or(app) };
        crate::remote::ensure_points(&app.dem, &pts, 8.0);
        let ele: Option<Vec<f64>> = req.ele.map(|v| v.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect());
        let tr: Track = analysis::analyse_with_ele(&app.g, &app.dem, &pts, None, ele.as_deref());
        json!({"track": tr, "ms": t0.elapsed().as_secs_f64() * 1000.0})
    })
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct ClimbReq {
    lat: f64,
    lon: f64,
    #[serde(default)]
    down: bool,
    #[serde(default = "d_max_len")]
    max_len: f64,
    #[serde(default = "d_min_gain")]
    min_gain: f64,
    #[serde(default = "d_k")]
    k: usize,
    #[serde(default)]
    allow_roads: bool,
}
fn d_max_len() -> f64 {
    6000.0
}
fn d_min_gain() -> f64 {
    200.0
}
fn d_k() -> usize {
    5
}

async fn climbs_h(State(s): St, Json(q): Json<ClimbReq>) -> Response {
    let app = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        let app = pick(&app, around(q.lat, q.lon, q.max_len.clamp(500.0, 20000.0) + 1500.0))?;
        let g = &app.g;
        let (n, _) = g.snap(q.lat, q.lon, 1500.0).ok_or("no path within 1.5 km")?;
        let k = q.k.clamp(1, 12);
        let hits = route::climbs(g, n, q.down, q.max_len.clamp(500.0, 20000.0), q.min_gain, k * 3, q.allow_roads);
        let mut seen = std::collections::HashSet::new();
        let items: Vec<Value> = hits
            .iter()
            .filter_map(|h| {
                let pts: Vec<(f64, f64)> = h.nodes.iter().map(|&n| (g.lat[n as usize], g.lon[n as usize])).collect();
                let tr = analyse(g, &app.dem, &pts, Some(&h.ways));
                let top = *h.nodes.last().unwrap() as usize;
                let name = app
                    .nearest_place(g.lat[top], g.lon[top], true)
                    .filter(|x| x.1 < 1500.0)
                    .or_else(|| app.nearest_place(g.lat[top], g.lon[top], false))
                    .map(|(i, _)| app.places[i].name.clone())
                    .unwrap_or_default();
                // one result per named top (several summits of the same plateau look alike)
                seen.insert(name.clone()).then(|| json!({"gain": h.gain, "dist": h.dist, "to": name, "track": tr}))
            })
            .take(k)
            .collect();
        let from = app.nearest_place(g.lat[n as usize], g.lon[n as usize], false).map(|(i, _)| app.places[i].name.clone()).unwrap_or_default();
        Ok(json!({"start": [g.lat[n as usize], g.lon[n as usize], g.ele[n as usize]], "from": from, "items": items, "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

/// fill NaN gaps by carrying the nearest value (short gaps at the edge of the data)
fn fill_nan(mut v: Vec<f64>) -> Vec<f64> {
    let first = v.iter().copied().find(|e| e.is_finite()).unwrap_or(f64::NAN);
    let mut last = first;
    for e in v.iter_mut() {
        if e.is_finite() {
            last = *e;
        } else {
            *e = last;
        }
    }
    v
}

/// best climbs / descents / VKs passing through an area (map view or rectangle), see hunt.rs
async fn hunt_h(State(s): St, Json(mut q): Json<crate::hunt::Params>) -> Response {
    let app = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        let [so, w, n, e] = q.bbox;
        if !(so < n && w < e) || n - so > 0.6 || e - w > 0.8 {
            return Err("zoom in: search a view smaller than about 65 × 65 km".into());
        }
        q.k = q.k.clamp(1, 30);
        q.max_len = q.max_len.clamp(300.0, 20000.0);
        // outside the pack: OpenStreetMap for the area and the reach around it
        let app = if q.source == crate::hunt::Source::Existing { app } else { pick(&app, crate::hunt::grow_pub(q.bbox, q.max_len.min(6000.0)))? };
        let g = &app.g;
        let name_at = |la: f64, lo: f64, peaks: bool| {
            let pk = if peaks { app.nearest_place(la, lo, true).filter(|x| x.1 < 1500.0) } else { None };
            pk.or_else(|| app.nearest_place(la, lo, false)).map(|(i, _)| app.places[i].name.clone()).unwrap_or_default()
        };
        if q.source == crate::hunt::Source::Existing {
            let root = crate::routes::routes_dir().ok_or("Routes folder not found (set AUTOGEO_ROUTES)")?;
            let mut tree = crate::routes::scan(&root);
            let [bs, bw, bn, be] = crate::hunt::grow_pub(q.bbox, 100.0);
            let tracks: Vec<crate::hunt::Track> = crate::routes::files_mut(&mut tree)
                .into_iter()
                .filter(|f| (!q.base_only || f.base) && f.pts.len() > 1 && !(f.bbox[2] < bs || f.bbox[0] > bn || f.bbox[3] < bw || f.bbox[1] > be))
                .map(|f| {
                    let pts = crate::hunt::resample(&f.pts.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>());
                    crate::remote::ensure_points(&app.dem, &pts, 2.0);
                    // engine elevation (the same as everywhere else), the file's own where there is none
                    let ele = pts.iter().map(|&(la, lo)| app.dem.ele(la, lo) as f64).collect::<Vec<_>>();
                    let ok = ele.iter().filter(|e| e.is_finite()).count();
                    let ele = if ok * 10 >= ele.len() * 9 { fill_nan(ele) } else { vec![f64::NAN; pts.len()] };
                    crate::hunt::Track { path: f.path.clone(), name: f.name.clone(), pts, ele }
                })
                .filter(|t| t.ele.iter().all(|e| e.is_finite()))
                .collect();
            let n_tracks = tracks.len();
            let hits = crate::hunt::existing(&tracks, &q);
            let items: Vec<Value> = hits
                .iter()
                .map(|h| {
                    let tr = analyse(g, &app.dem, &h.pts, None);
                    let (a, b) = (h.pts[0], *h.pts.last().unwrap());
                    json!({"gain": h.gain, "dist": h.dist, "from": name_at(a.0, a.1, q.down), "to": name_at(b.0, b.1, !q.down),
                           "route": h.name, "path": h.path, "at": [h.from, h.to], "track": tr})
                })
                .collect();
            return Ok(json!({"items": items, "routes": n_tracks, "ms": t0.elapsed().as_secs_f64() * 1000.0}));
        }
        let out = crate::hunt::hunt(g, &q);
        let place = |i: usize, peaks: bool| name_at(g.lat[i], g.lon[i], peaks);
        let items: Vec<Value> = out
            .hits
            .iter()
            .map(|h| {
                let pts: Vec<(f64, f64)> = h.nodes.iter().map(|&n| (g.lat[n as usize], g.lon[n as usize])).collect();
                let tr = analyse(g, &app.dem, &pts, Some(&h.ways));
                let (a, b) = (h.nodes[0] as usize, *h.nodes.last().unwrap() as usize);
                // the top of a climb (start of a descent) is named after the nearest peak, if close
                json!({"gain": h.gain, "dist": h.dist, "from": place(a, q.down), "to": place(b, !q.down), "track": tr})
            })
            .collect();
        Ok(json!({"items": items, "starts": out.starts, "cell": out.cell, "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct VkReq {
    lat: f64,
    lon: f64,
    #[serde(default = "d_gain")]
    gain: f64,
    #[serde(default = "d_vk_len")]
    max_len: f64,
    #[serde(default)]
    down: bool,
}
fn d_gain() -> f64 {
    1000.0
}
fn d_vk_len() -> f64 {
    5000.0
}

async fn vk_h(State(s): St, Json(q): Json<VkReq>) -> Response {
    let app = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        let app = pick(&app, around(q.lat, q.lon, q.max_len.clamp(500.0, 20000.0) + 1500.0))?;
        let g = &app.g;
        let (n, _) = g.snap(q.lat, q.lon, 1500.0).ok_or("no path within 1.5 km")?;
        // ISF: 5% tolerance on the gain
        let p = route::vertical(g, n, q.gain * 0.95, q.max_len.clamp(500.0, 20000.0), q.down);
        let tr = p.map(|p| {
            let pts: Vec<(f64, f64)> = p.nodes.iter().map(|&n| (g.lat[n as usize], g.lon[n as usize])).collect();
            analyse(g, &app.dem, &pts, Some(&p.ways))
        });
        Ok(json!({"track": tr, "start": [g.lat[n as usize], g.lon[n as usize], g.ele[n as usize]], "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct ReachReq {
    lat: f64,
    lon: f64,
    minutes: f64,
    #[serde(default)]
    opts: RouteOpts,
}

async fn reach_h(State(s): St, Json(q): Json<ReachReq>) -> Response {
    let app = s.app();
    let r = blocking(move || -> Result<Value, String> {
        let t0 = Instant::now();
        // walking at most ~1.4 m/s, capped to what one OpenStreetMap load covers
        let app = pick(&app, around(q.lat, q.lon, (q.minutes.clamp(5.0, 360.0) * 60.0 * 1.4).min(30000.0)))?;
        let g = &app.g;
        let (n, _) = g.snap(q.lat, q.lon, 1500.0).ok_or("no path within 1.5 km")?;
        let max_s = q.minutes.clamp(5.0, 360.0) * 60.0;
        let t = route::reach(g, n, max_s, &q.opts);
        let mut coords: Vec<f64> = Vec::new();
        let mut tt: Vec<f32> = Vec::new();
        let mut km = 0.0;
        let mut reached = 0usize;
        let mut far = (0.0f64, n as usize);
        for u in 0..g.n() {
            if !t[u].is_finite() {
                continue;
            }
            reached += 1;
            let d = dist_m(g.lat[n as usize], g.lon[n as usize], g.lat[u], g.lon[u]);
            if d > far.0 {
                far = (d, u);
            }
            for e in g.off[u] as usize..g.off[u + 1] as usize {
                let v = g.to[e] as usize;
                if v > u && t[v].is_finite() {
                    coords.extend_from_slice(&[(g.lat[u] * 1e5).round() / 1e5, (g.lon[u] * 1e5).round() / 1e5, (g.lat[v] * 1e5).round() / 1e5, (g.lon[v] * 1e5).round() / 1e5]);
                    tt.push((t[u].max(t[v]) / 60.0) as f32);
                    km += g.len[e] as f64 / 1000.0;
                }
            }
        }
        let emax = (0..g.n()).filter(|&u| t[u].is_finite()).map(|u| g.ele[u]).fold(f32::MIN, f32::max);
        Ok(json!({"coords": coords, "t": tt, "km": km, "nodes": reached, "far_m": far.0, "ele_max": emax,
            "start": [g.lat[n as usize], g.lon[n as usize], g.ele[n as usize]], "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(m)) => err(StatusCode::UNPROCESSABLE_ENTITY, m),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct ViewReq {
    lat: f64,
    lon: f64,
    #[serde(default = "d_radius")]
    radius: f64,
    #[serde(default = "d_hobs")]
    h_obs: f64,
    #[serde(default)]
    h_tgt: f64,
}
fn d_radius() -> f64 {
    10000.0
}
fn d_hobs() -> f64 {
    1.7
}

async fn viewshed_h(State(s): St, Json(q): Json<ViewReq>) -> Response {
    let app = s.app();
    match blocking(move || {
        let t0 = Instant::now();
        let r = q.radius.clamp(500.0, 30000.0);
        crate::remote::ensure_points(&app.dem, &[(q.lat, q.lon)], r / crate::dem::px_m(q.lat));
        let v = analysis::viewshed(&app.dem, q.lat, q.lon, q.radius.clamp(500.0, 30000.0), q.h_obs.clamp(0.0, 500.0), q.h_tgt.clamp(0.0, 500.0));
        let png = tiles::encode_png(&v.rgba, v.w, v.h);
        json!({"png": format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)),
            "corners": v.corners, "visible_km2": v.visible_km2, "share": v.share, "observer_ele": v.observer_ele,
            "ms": t0.elapsed().as_secs_f64() * 1000.0})
    })
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => e,
    }
}
