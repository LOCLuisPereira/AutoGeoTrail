// Engine API client. In the desktop app the engine runs in-process on a random port that
// Tauri injects as window.__AUTOGEO_API__; in browser mode Vite proxies /api.

declare global {
  interface Window {
    __AUTOGEO_API__?: string;
    __AUTOGEO_DESKTOP__?: boolean;
    __TAURI_INTERNALS__?: unknown;
  }
}

export const API = (window.__AUTOGEO_API__ ?? '').replace(/\/$/, '');
export const DESKTOP = !!window.__AUTOGEO_DESKTOP__ || !!window.__TAURI_INTERNALS__;
export const url = (p: string) => `${API}/api/${p}`;

export type LL = [number, number];

export interface Stats {
  dist: number; gain: number; loss: number; emin: number; emax: number; e_start: number; e_end: number;
  max_up: number; max_down: number; incl: number; grades: number[]; surface: number[]; official_m: number;
  sac_max: number; sac_name: string; time_s: number; best_1k_gain: number; steep33: number; vk: string;
  nivel: number; names: string[]; relations: string[];
  /** share of the route outside the elevation model (elevation from the GPX or interpolated) */
  ele_outside: number;
}

export interface Track {
  lat: number[]; lon: number[]; d: number[]; e: number[]; cls: number[]; stats: Stats;
}

export type Profile = 'trail' | 'balanced' | 'shortest' | 'fastest' | 'steep' | 'track';
export interface RouteOpts {
  profile: Profile; avoid_roads: boolean; prefer_official: boolean; prefer_unexplored: boolean; max_sac: number;
}

export interface PointInfo {
  lat: number; lon: number; ele: number; slope: number; aspect: number; aspect_name: string;
  tpi300: number; tpi1000: number; landform: string; in_park: boolean;
  way: null | { i: number; osm: number; dist: number; hw: string; class: string; name: string; sac: string; official: boolean; relations: string[]; cov: number; len_m: number };
  place: null | { name: string; kind: string; dist: number };
  peak: null | { name: string; kind: string; dist: number };
  catalog: number[];
}

export interface CatalogItem {
  n: number; lbl: string; grp: string; nome: string; tipo: string; nivel: number; desn: number; incl: number;
  localidade: string; ele: number[]; trace: number[]; file: string; dir: string; desc?: string;
  pois?: [number, number, string, string][]; segs?: number[];
}

export interface GpxFile { name: string; desc: string; pts: LL[]; ele: (number | null)[]; wpts: [number, number, string][] }

/** a base segment inside a route, in metres along it (see crates/autogeo-core/src/compose.rs) */
export interface Band { from: number; to: number; n: number; name: string; col: string; path: string; cover: number }

export interface Place { name: string; kind: string; lat: number; lon: number; ele: string }

export interface Meta {
  name: string; created: string; data_dir: string; dem_bounds: [number, number, number, number];
  summary: { nodes: number; edges: number; ways: number; relations: number; official_km: number; bbox: number[];
    by_class: { class: string; km: number; unexplored_km: number }[] };
  catalog: number; places: number; load_ms: number; version: string;
}

export interface Relation { i: number; id: number; ref: string; name: string; network: string; colour: string; km: number; ways: number }

/** progress of the OpenStreetMap paths loading for an area outside the data pack */
export interface WorldProgress { done: number; total: number; building: boolean }

async function req<T>(path: string, body?: unknown): Promise<T> {
  const t0 = Date.now();
  for (;;) {
    const r = await fetch(url(path), body === undefined ? undefined : {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
    });
    const t = await r.text();
    let j: any;
    try { j = JSON.parse(t); } catch { throw new Error(`${r.status} ${t.slice(0, 120)}`); }
    // outside the data pack the engine first loads the area's paths in the background
    // (online.rs): show the progress, wait and ask again, instead of one long request
    if (r.status === 409 && j?.loading && Date.now() - t0 < 10 * 60_000) {
      window.dispatchEvent(new CustomEvent<WorldProgress>('autogeo:loading', { detail: j.progress }));
      await new Promise(res => setTimeout(res, 1200));
      continue;
    }
    if (!r.ok) throw new Error(j?.error ?? `HTTP ${r.status}`);
    return j as T;
  }
}

export const api = {
  meta: () => req<Meta>('meta'),
  catalog: () => req<CatalogItem[]>('catalog'),
  places: () => req<Place[]>('places'),
  park: () => req<GeoJSON.Feature>('park'),
  network: () => req<GeoJSON.FeatureCollection>('network'),
  relations: () => req<Relation[]>('relations'),
  relation: (i: number) => req<GeoJSON.Feature>(`relation/${i}`),
  way: (i: number) => req<GeoJSON.Feature>(`way/${i}`),
  point: (lat: number, lon: number) => req<PointInfo>(`point?lat=${lat}&lon=${lon}`),
  route: (waypoints: LL[], opts: RouteOpts) =>
    req<{ track: Track; snapped: LL[]; snap_max: number; legs: { dist: number; start: number }[]; ms: number }>('route', { waypoints, opts }),
  /** ele: the track's own elevations (one per point, null where unknown), used outside the elevation model */
  analyse: (points: LL[], ele?: (number | null)[]) => req<{ track: Track; ms: number }>('analyse', { points, ele }),
  climbs: (b: { lat: number; lon: number; down: boolean; max_len: number; min_gain: number; k: number; allow_roads: boolean }) =>
    req<{ start: [number, number, number]; from: string; items: { gain: number; dist: number; to: string; track: Track }[]; ms: number }>('climbs', b),
  vk: (b: { lat: number; lon: number; gain: number; max_len: number; down: boolean }) =>
    req<{ track: Track | null; start: [number, number, number]; ms: number }>('vk', b),
  reach: (b: { lat: number; lon: number; minutes: number; opts: Partial<RouteOpts> }) =>
    req<{ coords: number[]; t: number[]; km: number; nodes: number; far_m: number; ele_max: number; start: [number, number, number]; ms: number }>('reach', b),
  hunt: (b: { bbox: [number, number, number, number]; kind: 'climb' | 'vertical'; down: boolean; max_len: number; min_gain: number; sort: 'score' | 'gain' | 'grade'; k: number; allow_roads: boolean; source: 'network' | 'existing'; base_only: boolean }) =>
    req<{ items: { gain: number; dist: number; from: string; to: string; track: Track; route?: string; path?: string; at?: [number, number] }[]; starts?: number; cell?: number; routes?: number; ms: number }>('hunt', b),
  routesSave: (folder: string, tracks: { name: string; desc: string; lat: number[]; lon: number[]; ele: number[] }[]) =>
    req<{ saved: string[] }>('routes/save', { folder, tracks }),
  world: (b: [number, number, number, number]) =>
    req<{ in_pack: boolean; ways?: number; places?: number; km?: { class: string; km: number }[]; ms?: number }>(`world?bbox=${b.map(x => x.toFixed(4)).join(',')}`),
  worldNetwork: () => req<GeoJSON.FeatureCollection>('world/network'),
  geocode: (q: string, near?: [number, number]) =>
    req<{ name: string; kind: string; sub: string; lat: number; lon: number; extent: number[] | null }[]>(`geocode?q=${encodeURIComponent(q)}${near ? `&lat=${near[0].toFixed(4)}&lon=${near[1].toFixed(4)}` : ''}`),
  routesTree: () => req<{ root: string; tree: import('./folders').Folder; ms: number }>('routes/tree'),
  routeFile: (path: string) => req<GpxFile>(`routes/file?path=${encodeURIComponent(path)}`),
  viewshed: (b: { lat: number; lon: number; radius: number; h_obs: number; h_tgt: number }) =>
    req<{ png: string; corners: [number, number][]; visible_km2: number; share: number; observer_ele: number; ms: number }>('viewshed', b),
};

/** wait until the engine answers (it loads the data pack at start-up) */
export async function waitReady(onTick?: (n: number) => void): Promise<Meta> {
  for (let n = 0; ; n++) {
    try { return await api.meta(); } catch { onTick?.(n); await new Promise(r => setTimeout(r, 250)); }
  }
}
