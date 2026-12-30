# AutoGeoTrail

Trail and mountain-running routes for **Serra da Estrela** and **Serra da Gardunha** (Portugal), the apps used to explore and design them, and a knowledge base on training.

```
AutoGeoTrail/
├── Routes/      every GPX route, organised by region and category
├── App/         map dashboards + the AutoGeo desktop app
└── Knowledge/   Obsidian-style notes with an HTML viewer (graph, tags, backlinks)
```

| Section | What it is | Start with |
|---|---|---|
| [Routes](#routes) | 316 GPX files in 2 regions | `Routes/<region>/base_segments/` |
| [App](#app) | 2 static HTML dashboards + a Tauri/Rust desktop app | Open `App/AutoGeoEstrela.html`, or run `App/app_desktop_startup` |
| [Knowledge](#knowledge) | 31 linked Markdown notes (training science) | Open `Knowledge/index.html` |

---

## Routes

All GPX tracks live here, and only here. The apps and pages link to these files rather than keeping copies.

```
Routes/
├── gardunha/
│   ├── base_segments/   50   core segments
│   ├── variations/      41   routes built from base segments + links
│   └── ultras/           2   long combinations
├── serra-da-estrela/
│   ├── base_segments/  130   core segments
│   ├── variations/      48
│   ├── ultras/           6
│   ├── scenic/          10   scenic routes
│   ├── ridges/          17   ridge lines
│   └── vk/              12   vertical kilometres
└── auto/                     routes saved from the desktop app's Terrain panel
                              (auto/<kind>/: climbs, descents, steep, vk)
```

**Base segments are the core.** Every other route in a region is a sequence of `base_segments` plus short links between them. The desktop app works out that composition automatically: each route shows which base segments it follows, in order. Routes in `auto/` are matched against the base segments of every region.

To add routes, drop GPX files into a category folder, or create a new folder at any depth. The desktop app's Folders view reads `Routes/` live from disk.

---

## App

```
App/
├── AutoGeoEstrela.html     Serra da Estrela dashboard (223 routes)
├── AutoGeoGuardian.html    Gardunha dashboard (50 base + 43 derived routes)
├── app_desktop_startup     one-command launcher for the desktop app
└── Autogeo_Desktop/        AutoGeo: desktop app (Tauri 2 + Rust + MapLibre)
```

### Dashboards
Self-contained HTML maps of each region's routes, with difficulty colours, profiles and the base-segment view. They load their GPX files from `../Routes/...`, so open them from inside the repo, either directly in a browser or through a local server:

```bash
python3 -m http.server -d . 8000   # then http://localhost:8000/App/AutoGeoEstrela.html
```

### AutoGeo desktop app
A desktop app for route analysis and route design on a 7 m elevation model and the full OpenStreetMap path network (638k nodes). It has five panels:

- **Routes:** the `Routes/` folder tree and its base-segment composition, plus the Estrela catalogue.
- **Design:** waypoint routing with six profiles (technical trail, Tobler, steepest, …), export to GPX/GeoJSON.
- **Terrain:** finds the best climbs, descents, steepest kilometres and VKs in any area and saves them to `Routes/auto/`. Also point reports, reach and viewshed.
- **Network:** every mapped way coloured by surface, SAC grade, waymarking or "unexplored".
- **Files:** import any track to analyse it.

The app also works outside the data pack: it downloads OpenStreetMap paths and elevation tiles on demand.

```bash
App/app_desktop_startup          # desktop app (first run installs everything)
App/app_desktop_startup web      # browser mode, http://localhost:5173
App/app_desktop_startup serve    # optimised browser app, http://127.0.0.1:7878
App/app_desktop_startup stop     # stop background processes
```

Builds, tests, the data pipeline, environment variables and the engine API are documented in [`App/Autogeo_Desktop/README.md`](App/Autogeo_Desktop/README.md); `make help` lists the shortcuts. Notes:
- The prebuilt data pack (`data/`, ~170 MB) covers 40.02–40.65 N.
- Rebuilding the data pack (`scripts/data.sh`) reads the route catalogue from `stars/mapa-caminhos.html`, which sits **outside** this repo.
- A release build needs about 3 GB of free disk space.

---

## Knowledge

A simplified, Obsidian-like vault of training knowledge: notes on videos (currently 14 by coach David Roche), reusable concepts, workouts and syntheses, all cross-linked and tagged.

```
Knowledge/
├── index.html    the viewer (no dependencies, works from file://)
├── _build.py     bundles notes/*.md into vault.js
├── vault.js      generated, do not edit
└── notes/        the Markdown vault (also opens as an Obsidian vault)
    ├── Home.md          map of content
    ├── Sources/         one note per video/article (Sources/YouTube/The Comeback/ …)
    ├── Concepts/        reusable ideas: fatigue resistance, heat training, fuelling…
    ├── Workouts/        session recipes: hill strides, uphill treadmill Z2/threshold
    ├── Synthesis/       cheat sheet + own conclusions
    └── People/
```

**The viewer:**
- Renders Markdown, including callouts (`> [!tip]`, `[!workout]`, `[!insight]`…), tables, task lists, `[[wikilinks]]` and nested `#tags`.
- Graph view of notes, tags and keywords (press `g`).
- Backlinks with their surrounding text, an outline and a local graph for each note.
- Full-text search (`⌘K`, or `#` to search tags), hover previews and a light/dark theme.

**Workflow:** edit or add notes in `Knowledge/notes/`, then rebuild and reload:

```bash
python3 Knowledge/_build.py
```

You can also load the notes folder live with the folder button in the viewer, without building.

Note conventions: give each note frontmatter with `tags` (nested with `/`), `keywords` (free-form graph nodes), `aliases`, `summary` and `source`. Link with `[[Note]]`, `[[Note#Heading]]` or `[[Note|label]]`. See `notes/Home.md`.

---

## Conventions

- **No duplicate GPX.** `Routes/` is the single source of truth. Pages and tools link to it rather than copying files.
- **English folder names.** Region names stay as they are (`gardunha`, `serra-da-estrela`).
- Regenerated routes go back into the matching category folder. App-found routes go into `Routes/auto/`.
