# AutoGeo

A desktop app for mountain route analysis, built on the Serra da Estrela data from `guardians/stars` (three levels up). It loads the dashboard's 223 routes, the full OpenStreetMap path network and a 7 m elevation model, and adds route design and terrain analysis that run in milliseconds.

- **Desktop:** Tauri 2 (native macOS WebKit window, ~20 MB binary).
- **Engine:** Rust (`crates/autogeo-core`): a memory-mapped elevation model, a 638k-node path graph, routing with A* (a shortest-path search) using elevation-aware profiles, terrain analysis, and map tiles drawn on the fly from the elevation model.
- **Interface:** TypeScript, Vite and MapLibre GL, with no UI framework.
- **Same engine three ways:** inside the desktop app, as a headless HTTP server (`autogeo-server`), or in a browser.

## Features

| Panel | What it does |
|---|---|
| **Routes** | Two views. **Folders** (default) shows the repo's `AutoGeoTrail/Routes/` folder as a tree, read live from disk (`Routes/<region>/<category>/*.gpx`, any depth). A `base_segments` folder holds the core segments; the engine works out which base segments every route in the sibling folders (variations, ultras, …) follows, in order, with the links between them (`crates/autogeo-core/src/compose.rs`, checked against the dashboards: 461 of 463 segments). The route card shows them as chips and a sequence (click to highlight on the map and the profile), a base segment lists the routes that use it, and the **Base segments** button at the top right of the map (key `B`) draws routes as their base segments in difficulty colours with grey links, like the old dashboard. Filter across all folders (also by `#12`), breadcrumbs, ⤢ zooms to a folder, ↻ re-reads the folder. **Catalogue** is the Serra da Estrela dashboard's 223 routes. |
| **Design** | Click to add waypoints. Click on the line to insert a point, drag to move, right-click to delete. Undo, reverse, close the loop, out & back. Six routing profiles: *technical trail, dirt tracks, steepest, fastest on foot (Tobler), balanced, shortest*. Options: avoid roads, prefer waymarked trails, **prefer paths no catalogue route uses yet**, maximum SAC difficulty. Save routes, export GPX/GeoJSON. Any route (catalogue or imported) can be opened for editing. |
| **Terrain** | **Find the best** uphills, downhills, steepest km (most metres in a set distance), VKs and Half VKs. Search **the path network** (new lines; every valley or summit in the area is a start, in parallel, ~0.5 s; `crates/autogeo-core/src/hunt.rs`) or **existing routes** (the best stretches of the GPX files in the Routes folder, base segments only or every route). The area is **the map view** (the visible ground, also in a tilted 3D view) or **a rectangle** you drag on the map; a result only has to pass through the area, it may start and end outside. Rank by best (gain weighted by steepness), most gain or steepest; results are numbered on the map, open in the profile, and **Save to Routes…** writes them as GPX files, by default into `Routes/auto/<kind>/` (`climbs`, `descents`, `steep`, `vk`), or into any other folder or a new subfolder. Routes in `auto/` are matched against every region's base segments. On the network you can also click a start point. Other click tools: **Inspect** (double-click a point for elevation, slope, aspect, landform, nearest way with SAC grade and marked routes, catalogue routes through that point), **Reach** (how far you get on foot in N minutes), **Viewshed** (what is visible from a point). Elevation overlays: elevation tint, slope classes, aspect, ridges & valleys. 3D is on by default (Map box, top right). |
| **Network** | All 38.9k mapped ways, coloured by surface, SAC difficulty, waymarking, or **unexplored** (share already used by catalogue routes). Hover for details. Browser for the 79 PR/GR routes. Km totals per class. |
| **Files** | Import GPX/GeoJSON (or drag and drop) to analyse any track against the elevation model and network. Saved routes, export and import of saved routes, GPX/GeoJSON export. |

Profile chart: hover it to move a marker along the map; drag on it to get stats for that stretch; switch the colouring between grade and surface.

**Map box** (top-right, collapsible, remembered between sessions): basemap (Topo / Streets / Satellite / None), 3D on/off, Relief on/off, North ↑, and sliders for terrain exaggeration (1–3×), tilt (0–85°), rotation (±180°) and relief shading. The sliders follow the map when you rotate or tilt with the mouse. 3D is on by default, like the stars dashboard.

**Side panel:** hide it with the `‹` tab on the map's left edge, with `[`, or by clicking the active rail icon. Clicking any rail icon opens it again.

Mouse: click a route line to select it; double-click the map for the point report (elevation, slope, nearest way).

Shortcuts: `B` base segments view, `1`–`6` switch panels, `/` search, `T` 3D, `P` collapse the profile, `[` hide/show the side panel, `⌘Z` undo a waypoint, `Esc` clear.

**Works anywhere in the world, out of the box.** Outside the data pack the engine downloads the OpenStreetMap paths, hiking relations, places and peaks of the area you look at (Overpass API, cells of 0.1° ≈ 11 × 8 km, cached in `.cache/osm/`; `crates/autogeo-core/src/online.rs`) and builds a second network from them, so routing, Find the best, reach, the point report, surfaces and the network layer work there like at home. It happens when you pan (zoom 10.5+; a pill at the bottom shows it): a new area takes a few seconds the first time, about a second after that. The search box also finds places worldwide (Photon, by Komoot, on OpenStreetMap data).

**Elevation works everywhere, out of the box.** Inside the data pack it comes from local data; anywhere else the engine fetches the same AWS Terrain Tiles on demand (`crates/autogeo-core/src/remote.rs`, cached in `.cache/tiles/`, or `AUTOGEO_TILE_CACHE`). So 3D terrain, hillshade, the overlays, the point report and route profiles work wherever you pan. AWS has a few empty z14 tiles (e.g. around 40.02 N); the engine fills them from the coarser z13–z11 tiles, and `tools/repair_dem.py` does the same for the data pack (run by `scripts/data.sh`).

## Quick start

```bash
cd AutoGeoTrail/App/Autogeo_Desktop   # or just run App/app_desktop_startup
scripts/setup.sh        # Rust toolchain (pinned, minimal), npm packages, data check
scripts/dev.sh          # desktop app with hot reload (first build ~4 min)
```

The data pack (`data/`, ~170 MB) is already built. It covers Serra da Estrela and Gardunha (40.02–40.65 N). To rebuild it, run `scripts/data.sh` (`AUTOGEO_BBOX` for another area).

## Scripts

| Script | `make` | Purpose |
|---|---|---|
| `scripts/setup.sh [--check]` | `make setup` | Check and install toolchains and npm packages; build the data pack if missing |
| `scripts/data.sh [all\|fetch [--force]\|export\|info]` | `make data` | Download OSM (Overpass) and elevation tiles into `.cache/src`, export `data/` (reads the catalogue from `../../../stars/mapa-caminhos.html`) |
| `scripts/dev.sh [-v]` | `make dev` | Desktop app in development mode (`tauri dev`, Vite hot reload) |
| `scripts/web.sh [--release] [-v]` | `make web` | Browser mode: engine API in the background plus Vite at http://localhost:5173 |
| `scripts/server.sh [--release] [--web] [--port N] [--host H] [-v]` | `make server` | Engine API only (foreground). `--web` also serves `dist/` |
| `scripts/serve.sh` | `make serve` | Optimised single process serving the UI and API at http://127.0.0.1:7878 |
| `scripts/build.sh [--dmg\|--server]` | `make build` / `make dmg` | Release `AutoGeo.app` with the data pack bundled (needs about 3 GB free while building) |
| `scripts/test.sh [--quick]` | `make test` | Rust engine tests, TypeScript type-check, HTTP smoke test |
| `scripts/stop.sh` | `make stop` | Stop background processes the scripts started |
| `scripts/clean.sh [--all]` | `make clean` | Delete `target/` and `dist/` (`--all` also deletes node_modules). Never touches the data |

`-v` (or `AUTOGEO_LOG=1`) logs every engine request with its timing. Other environment variables:
- `AUTOGEO_DATA`: alternative data pack;
- `AUTOGEO_PORT`: server port;
- `AUTOGEO_ROUTES`: another Routes folder for the Folders view (default: `AutoGeoTrail/Routes`, two levels above this app);
- `AUTOGEO_BBOX="S,W,N,E"` and `AUTOGEO_CATALOG=…`: build a pack for another area or catalogue.

## Layout

```
autogeo/
├── crates/autogeo-core/     engine (lib): dem.rs graph.rs route.rs analysis.rs tiles.rs api.rs
│   └── tests/engine.rs      engine tests on the real data pack
├── crates/autogeo-server/   headless HTTP server binary
├── src-tauri/               desktop shell: starts the engine on a random 127.0.0.1 port, native file dialogs
├── web/                     UI (index.html, src/*.ts, styles.css)
├── tools/                   fetch_osm.py, fetch_dem.py, export_data.py (data pipeline)
├── scripts/                 the scripts above
├── data/                    generated data pack (git-ignored)
└── .cache/src/              raw OSM + elevation sources (git-ignored)
```

## Engine API

All endpoints are under `/api`. They return JSON unless noted.

| Endpoint | |
|---|---|
| `GET meta` | Data pack info, network summary |
| `GET catalog`, `places`, `park`, `relations`, `relation/{i}`, `way/{i}`, `network` | Static data (`network` is all ways as GeoJSON) |
| `GET tiles/{terrarium\|slope\|aspect\|hypso\|tpi}/{z}/{x}/{y}.png` | Map tiles drawn on the fly from the elevation model |
| `GET point?lat&lon` | Point report |
| `POST route` `{waypoints:[[lat,lon]…], opts:{profile, avoid_roads, prefer_official, prefer_unexplored, max_sac}}` | Route plus full analysis |
| `POST analyse` `{points:[[lat,lon]…]}` | Analyse any polyline |
| `POST climbs` `{lat, lon, down, max_len, min_gain, k, allow_roads}` | Best climbs or descents |
| `POST vk` `{lat, lon, gain, max_len, down}` | Shortest way to gain or lose `gain` metres (VK search) |
| `POST reach` `{lat, lon, minutes, opts}` | Walking reach (edges with arrival time) |
| `POST viewshed` `{lat, lon, radius, h_obs, h_tgt}` | Viewshed as a PNG plus its map corners |

Typical timings (debug build, Apple Silicon):

| Request | Time |
|---|---|
| Route across the range | 4–11 ms |
| Climbs / VK search | 1–6 ms |
| 2 h walking reach | 4 ms |
| 15 km viewshed | ~250 ms |
| Map tile | 2–60 ms |
| Data pack load | 0.8–1.8 s |

## Notes

- **Elevation data:** AWS Terrain Tiles at z14 (~7 m pixels, of mixed source quality). D+ comes from elevations smoothed over ±30 m, matching the stars pipeline.
- **VK rules:** ISF Vertical Kilometer is 1000 m of climb (5% tolerance) in at most 5 km. Half VK uses 500 m in 2.5 km.
- **Walking times:** Tobler hiking function, with trails counted 12% slower.
- **Viewshed limits:** bare-earth line of sight with earth curvature and refraction. Trees and buildings are not modelled.
- **Saved routes:** stored in the app's local storage. Use *Files → Export saved routes* to back them up.
- **Data sources:** map data © OpenStreetMap contributors (ODbL). Elevation: Mapzen / AWS Terrain Tiles.
