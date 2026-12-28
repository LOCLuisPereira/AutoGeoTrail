// MapLibre map: basemaps, local DEM layers (hillshade, 3D, slope, ...), the trail network,
// catalogue overlay and the "active track" drawn by grade or surface.

import maplibregl, { type Map as MLMap, type StyleSpecification } from 'maplibre-gl';
import type { Meta, Track } from './api';
import { API } from './api';
import { SURF_COL } from './util';

export const BASEMAPS: Record<string, { label: string; tiles: string[]; max: number; attr: string } | null> = {
  topo: { label: 'Topographic', tiles: ['https://a.tile.opentopomap.org/{z}/{x}/{y}.png', 'https://b.tile.opentopomap.org/{z}/{x}/{y}.png', 'https://c.tile.opentopomap.org/{z}/{x}/{y}.png'], max: 17, attr: '© OpenTopoMap (CC-BY-SA), © OpenStreetMap contributors' },
  osm: { label: 'OpenStreetMap', tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'], max: 19, attr: '© OpenStreetMap contributors' },
  sat: { label: 'Satellite', tiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}'], max: 19, attr: 'Imagery © Esri, Maxar, Earthstar Geographics' },
  none: null,
};

export const OVERLAYS = ['hypso', 'slope', 'aspect', 'tpi'] as const;
export type Overlay = typeof OVERLAYS[number];

export function createMap(container: HTMLElement, meta: Meta): MLMap {
  const [s, w, n, e] = meta.dem_bounds;
  const tile = (k: string) => [`${API || location.origin}/api/tiles/${k}/{z}/{x}/{y}.png`];
  const style: StyleSpecification = {
    version: 8,
    sources: {
      // elevation works everywhere: the engine serves the local pack and fetches AWS Terrain Tiles elsewhere
      dem: { type: 'raster-dem', tiles: tile('terrarium'), tileSize: 256, maxzoom: 14, encoding: 'terrarium' },
      demhs: { type: 'raster-dem', tiles: tile('terrarium'), tileSize: 256, maxzoom: 14, encoding: 'terrarium' },
      ...Object.fromEntries(OVERLAYS.map(k => [`ov-${k}`, { type: 'raster', tiles: tile(k), tileSize: 256, minzoom: 0, maxzoom: 16 } as const])),
      ...Object.fromEntries(Object.entries(BASEMAPS).filter(([, b]) => b).map(([k, b]) => [`bm-${k}`, { type: 'raster', tiles: b!.tiles, tileSize: 256, maxzoom: b!.max, attribution: b!.attr } as const])),
    },
    layers: [
      { id: 'bg', type: 'background', paint: { 'background-color': '#e8e4da' } },
      ...Object.keys(BASEMAPS).filter(k => BASEMAPS[k]).map(k => ({ id: `bm-${k}`, type: 'raster' as const, source: `bm-${k}`, layout: { visibility: (k === 'topo' ? 'visible' : 'none') as 'visible' | 'none' } })),
      ...OVERLAYS.map(k => ({ id: `ov-${k}`, type: 'raster' as const, source: `ov-${k}`, layout: { visibility: 'none' as const }, paint: { 'raster-opacity': 0.75 } })),
      { id: 'hillshade', type: 'hillshade', source: 'demhs', layout: { visibility: 'visible' }, paint: { 'hillshade-exaggeration': 0.45, 'hillshade-shadow-color': '#3b3b46', 'hillshade-highlight-color': '#ffffff' } },
    ],
  };
  const map = new maplibregl.Map({
    container, style, bounds: [[w + 0.08, s + 0.08], [e - 0.08, n - 0.08]], maxPitch: 80, attributionControl: { compact: true },
    canvasContextAttributes: { antialias: true },
  });
  map.addControl(new maplibregl.NavigationControl({ visualizePitch: true }), 'bottom-right');
  map.addControl(new maplibregl.ScaleControl({ unit: 'metric' }), 'bottom-right');
  return map;
}

export function setBasemap(map: MLMap, id: string) {
  for (const k of Object.keys(BASEMAPS)) if (BASEMAPS[k]) map.setLayoutProperty(`bm-${k}`, 'visibility', k === id ? 'visible' : 'none');
  map.setPaintProperty('bg', 'background-color', id === 'none' ? '#f1efe9' : '#e8e4da');
}

export function setOverlay(map: MLMap, k: Overlay, on: boolean, opacity = 0.75) {
  map.setLayoutProperty(`ov-${k}`, 'visibility', on ? 'visible' : 'none');
  map.setPaintProperty(`ov-${k}`, 'raster-opacity', opacity);
}

const EMPTY: GeoJSON.FeatureCollection = { type: 'FeatureCollection', features: [] };

/** add all vector sources/layers used by the app (called once the style is loaded) */
export function addAppLayers(map: MLMap) {
  const src = (id: string) => map.addSource(id, { type: 'geojson', data: EMPTY });
  ['park', 'network', 'world', 'relation', 'catalog', 'folders', 'hunt-rect', 'track', 'track-sel', 'climbs', 'reach', 'design-line', 'pois', 'hover-pt'].forEach(src);

  map.addLayer({ id: 'park', type: 'line', source: 'park', paint: { 'line-color': '#15803d', 'line-width': 2, 'line-dasharray': [3, 2], 'line-opacity': 0.8 } });

  // trail network: colour expression is swapped by setNetworkMode
  map.addLayer({ id: 'network-casing', type: 'line', source: 'network', minzoom: 11, layout: { 'line-cap': 'round', 'line-join': 'round', visibility: 'none' },
    paint: { 'line-color': '#ffffff', 'line-opacity': 0.55, 'line-width': ['interpolate', ['linear'], ['zoom'], 11, 1.5, 15, 4.5] } });
  map.addLayer({ id: 'network', type: 'line', source: 'network', minzoom: 10, layout: { 'line-cap': 'round', 'line-join': 'round', visibility: 'none' },
    paint: { 'line-color': '#C2410C', 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 0.6, 15, 2.6],
      'line-opacity': ['case', ['boolean', ['feature-state', 'hover'], false], 1, 0.85] } });
  map.addLayer({ id: 'network-hover', type: 'line', source: 'network', layout: { 'line-cap': 'round' },
    paint: { 'line-color': '#0ea5e9', 'line-width': ['case', ['boolean', ['feature-state', 'hover'], false], 6, 0], 'line-opacity': 0.7 } });
  // the same network outside the data pack, loaded from OpenStreetMap as you pan (world.ts)
  map.addLayer({ id: 'world-casing', type: 'line', source: 'world', minzoom: 11, layout: { 'line-cap': 'round', 'line-join': 'round', visibility: 'none' },
    paint: { 'line-color': '#ffffff', 'line-opacity': 0.55, 'line-width': ['interpolate', ['linear'], ['zoom'], 11, 1.5, 15, 4.5] } });
  map.addLayer({ id: 'world', type: 'line', source: 'world', minzoom: 10, layout: { 'line-cap': 'round', 'line-join': 'round', visibility: 'none' },
    paint: { 'line-color': '#C2410C', 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 0.6, 15, 2.6],
      'line-opacity': ['case', ['boolean', ['feature-state', 'hover'], false], 1, 0.85] } });
  map.addLayer({ id: 'world-hover', type: 'line', source: 'world', layout: { 'line-cap': 'round' },
    paint: { 'line-color': '#0ea5e9', 'line-width': ['case', ['boolean', ['feature-state', 'hover'], false], 6, 0], 'line-opacity': 0.7 } });

  map.addLayer({ id: 'relation', type: 'line', source: 'relation', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': '#dc2626', 'line-width': 5, 'line-opacity': 0.55 } });

  map.addLayer({ id: 'catalog', type: 'line', source: 'catalog', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': ['get', 'col'], 'line-width': ['case', ['boolean', ['feature-state', 'hover'], false], 5, 2.4], 'line-opacity': 0.85 } });
  // Routes folder: whole routes, or (Base segments view) segment stretches + thin grey links
  map.addLayer({ id: 'folders-case', type: 'line', source: 'folders', layout: { 'line-cap': 'round', 'line-join': 'round' },
    filter: ['!', ['boolean', ['get', 'link'], false]],
    paint: { 'line-color': '#0b1016', 'line-width': ['case', ['boolean', ['feature-state', 'hover'], false], 8, 5], 'line-opacity': 0.55 } });
  map.addLayer({ id: 'folders', type: 'line', source: 'folders', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: {
      'line-color': ['get', 'col'],
      'line-width': ['case', ['boolean', ['get', 'link'], false], 1.6, ['boolean', ['feature-state', 'hover'], false], 5, 2.8],
      'line-opacity': ['case', ['boolean', ['get', 'link'], false], 0.55, 0.95],
    } });

  map.addLayer({ id: 'reach', type: 'line', source: 'reach', layout: { 'line-cap': 'round' },
    paint: { 'line-color': ['interpolate', ['linear'], ['get', 't'], 0, '#22c55e', 30, '#a3e635', 60, '#facc15', 90, '#f97316', 120, '#ef4444', 180, '#7e22ce'],
      'line-width': ['interpolate', ['linear'], ['zoom'], 10, 1.5, 15, 4] } });

  map.addLayer({ id: 'hunt-rect-fill', type: 'fill', source: 'hunt-rect', paint: { 'fill-color': '#2dd4bf', 'fill-opacity': 0.08 } });
  map.addLayer({ id: 'hunt-rect', type: 'line', source: 'hunt-rect', paint: { 'line-color': '#2dd4bf', 'line-width': 2.2, 'line-dasharray': [3, 2] } });
  map.addLayer({ id: 'climbs', type: 'line', source: 'climbs', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': ['get', 'col'], 'line-width': ['case', ['boolean', ['get', 'active'], false], 6, 3.5], 'line-opacity': ['case', ['boolean', ['get', 'active'], false], 1, 0.6] } });

  map.addLayer({ id: 'track-casing', type: 'line', source: 'track', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': '#0f172a', 'line-width': 8, 'line-opacity': 0.55 } });
  map.addLayer({ id: 'track', type: 'line', source: 'track', layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': ['get', 'col'], 'line-width': 5 } });
  map.addLayer({ id: 'track-sel', type: 'line', source: 'track-sel', layout: { 'line-cap': 'round' },
    paint: { 'line-color': '#38bdf8', 'line-width': 11, 'line-opacity': 0.45 } });
  map.addLayer({ id: 'design-line', type: 'line', source: 'design-line', paint: { 'line-color': '#0f172a', 'line-width': 1.5, 'line-dasharray': [2, 2] } });

  map.addLayer({ id: 'pois', type: 'circle', source: 'pois', paint: { 'circle-radius': 6, 'circle-color': '#0ea5e9', 'circle-stroke-color': '#fff', 'circle-stroke-width': 2 } });
  map.addLayer({ id: 'hover-pt', type: 'circle', source: 'hover-pt', paint: { 'circle-radius': 7, 'circle-color': '#38bdf8', 'circle-stroke-color': '#0f172a', 'circle-stroke-width': 2 } });
}

export function setData(map: MLMap, id: string, data: GeoJSON.FeatureCollection | GeoJSON.Feature | null) {
  (map.getSource(id) as maplibregl.GeoJSONSource | undefined)?.setData(data ?? EMPTY);
}

export type NetworkMode = 'surface' | 'sac' | 'official' | 'unexplored';

export function setNetworkMode(map: MLMap, mode: NetworkMode, classes: boolean[]) {
  const color: any = {
    surface: ['match', ['get', 'c'], 0, SURF_COL[0], 1, SURF_COL[1], 2, '#64748B', '#1E293B'],
    sac: ['match', ['get', 's'], 0, '#94a3b8', 1, '#22c55e', 2, '#eab308', 3, '#f97316', 4, '#dc2626', 5, '#7e22ce', '#111827'],
    official: ['case', ['==', ['get', 'o'], 1], '#dc2626', '#94a3b8'],
    unexplored: ['interpolate', ['linear'], ['get', 'v'], 0, '#e11d48', 0.5, '#f59e0b', 1, '#16a34a'],
  }[mode];
  const allowed = classes.map((on, i) => (on ? i : -1)).filter(i => i >= 0);
  const filter: any = ['in', ['get', 'c'], ['literal', allowed]];
  for (const l of ['network', 'world']) {
    map.setPaintProperty(l, 'line-color', color);
    map.setFilter(l, filter);
    map.setFilter(l + '-casing', filter);
  }
}

/** the ground the map shows (S, W, N, E): in a tilted 3D view the plain bounds reach the horizon */
export function groundBounds(m: MLMap): [number, number, number, number] {
  const c = m.getCanvas();
  const w = c.clientWidth, h = c.clientHeight;
  const top = m.getPitch() > 20 ? h * 0.3 : 0;
  const ps = [[0, top], [w, top], [0, h], [w, h], [w / 2, h / 2]].map(([x, y]) => m.unproject([x, y] as [number, number]));
  return [Math.min(...ps.map(p => p.lat)), Math.min(...ps.map(p => p.lng)), Math.max(...ps.map(p => p.lat)), Math.max(...ps.map(p => p.lng))];
}

/** active track as runs of equal colour (grade or surface) */
export function trackFeatures(t: Track, colorAt: (i: number) => string): GeoJSON.FeatureCollection {
  const feats: GeoJSON.Feature[] = [];
  let run: number[][] = [];
  let col = '';
  for (let i = 0; i < t.lat.length; i++) {
    const c = colorAt(i);
    const p = [t.lon[i], t.lat[i]];
    if (c !== col && run.length) {
      run.push(p);
      feats.push({ type: 'Feature', properties: { col }, geometry: { type: 'LineString', coordinates: run } });
      run = [];
    }
    col = c;
    run.push(p);
  }
  if (run.length > 1) feats.push({ type: 'Feature', properties: { col }, geometry: { type: 'LineString', coordinates: run } });
  return { type: 'FeatureCollection', features: feats };
}

export function line(t: { lat: number[]; lon: number[] }, a = 0, b = t.lat.length - 1, props: Record<string, unknown> = {}): GeoJSON.Feature {
  const c: number[][] = [];
  for (let i = a; i <= b; i++) c.push([t.lon[i], t.lat[i]]);
  return { type: 'Feature', properties: props, geometry: { type: 'LineString', coordinates: c } };
}

export function point(lat: number, lon: number): GeoJSON.FeatureCollection {
  return { type: 'FeatureCollection', features: [{ type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: [lon, lat] } }] };
}
