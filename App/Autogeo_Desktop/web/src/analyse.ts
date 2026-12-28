// Terrain panel: find the best uphills, downhills, steepest kilometres and VKs (in the whole
// map view, or from a clicked point), other click tools (inspect, walking reach, viewshed)
// and elevation overlays.

import maplibregl from 'maplibre-gl';
import type { LL, Track } from './api';
import { api } from './api';
import { folderList, reloadFolders } from './folders';
import { ctx, type Tool } from './ctx';
import { OVERLAYS, type Overlay, groundBounds, line, setData, setOverlay } from './map';
import { $, NIV_COL, dur, engineMs, esc, km, mm, pct, toast } from './util';

const OV_INFO: Record<Overlay, { label: string; legend: string }> = {
  hypso: { label: 'Elevation tint', legend: '<div class="grad" style="background:linear-gradient(90deg,#468250,#78aa5a,#bec86e,#e1c878,#c8965f,#a07869,#f5f5f5)"></div><div class="gl"><span>200</span><span>800</span><span>1400</span><span>1990 m</span></div>' },
  slope: { label: 'Slope angle', legend: [['10–20°', '#b4e16e'], ['20–27°', '#f5d33f'], ['27–30°', '#f59b38'], ['30–35°', '#e5484d'], ['35–40°', '#b4237a'], ['40–45°', '#7a2ba8'], ['> 45°', '#1e1e28']].map(([l, c]) => `<span><i style="background:${c}"></i>${l}</span>`).join('') },
  aspect: { label: 'Aspect (facing)', legend: '<div class="grad" style="background:linear-gradient(90deg,hsl(0,75%,55%),hsl(90,75%,55%),hsl(180,75%,55%),hsl(270,75%,55%),hsl(360,75%,55%))"></div><div class="gl"><span>N</span><span>E</span><span>S</span><span>W</span><span>N</span></div>' },
  tpi: { label: 'Ridges & valleys (TPI 300 m)', legend: '<span><i style="background:#e65a1e"></i>ridge / convex</span><span><i style="background:#1e6ee6"></i>valley / concave</span>' },
};

type Find = 'up' | 'down' | 'steep' | 'vk' | 'half';
const FINDS: { id: Find; label: string; title: string }[] = [
  { id: 'up', label: 'Uphills', title: 'Best climbs: gain weighted by steepness' },
  { id: 'down', label: 'Downhills', title: 'Best descents' },
  { id: 'steep', label: 'Steepest km', title: 'Most metres gained in a fixed distance' },
  { id: 'vk', label: 'VK', title: 'Vertical Kilometer: 1000 m within 5 km (ISF, 5% tolerance)' },
  { id: 'half', label: 'Half VK', title: 'Half VK: 500 m within 2.5 km' },
];

interface Result { gain: number; dist: number; from: string; to: string; track: Track; route?: string; path?: string }
type BBox = [number, number, number, number];

const state = {
  ov: new Set<Overlay>(),
  opacity: 0.75,
  find: 'up' as Find,
  len: 6000,
  gain: 250,
  steepLen: 1000,
  sort: 'score' as 'score' | 'gain' | 'grade',
  k: 10,
  roads: false,
  vkDown: false,
  reachMin: 60,
  reachRoads: true,
  vsRadius: 10000,
  vsH: 1.7,
  source: 'network' as 'network' | 'existing',
  baseOnly: true,
  area: 'view' as 'view' | 'rect',
  rect: null as BBox | null,
  results: [] as Result[],
  sel: -1,
};
let drawing = false;
let swallowClick = false;

let vsMarker: maplibregl.Marker | null = null;
let reachShown = false;
let startMarker: maplibregl.Marker | null = null;
let numMarkers: maplibregl.Marker[] = [];

const isVk = () => state.find === 'vk' || state.find === 'half';
const isDown = () => state.find === 'down' || (isVk() && state.vkDown);
const vkGain = () => (state.find === 'vk' ? 1000 : 500);
const vkLen = () => (state.find === 'vk' ? 5000 : 2500);
const noun = () => ({ up: 'uphills', down: 'downhills', steep: `steepest ${km(state.steepLen)}`, vk: state.vkDown ? 'vertical kilometre descents' : 'Vertical Kilometers', half: state.vkDown ? 'half VK descents' : 'Half VKs' })[state.find];

function legend() {
  const parts = [...state.ov].map(k => `<div class="lg"><b>${OV_INFO[k].label}</b><div class="lgi">${OV_INFO[k].legend}</div></div>`);
  if (reachShown) {
    parts.push(`<div class="lg"><b>Walking time</b><div class="grad" style="background:linear-gradient(90deg,#22c55e,#a3e635,#facc15,#f97316,#ef4444,#7e22ce)"></div><div class="gl"><span>0</span><span>60</span><span>120</span><span>180 min</span></div></div>`);
  }
  const el = $('#legend');
  el.innerHTML = parts.join('');
  el.style.display = parts.length ? 'block' : 'none';
}

function setStart(ll: LL | [number, number, number]) {
  startMarker?.remove();
  const el = document.createElement('div');
  el.className = 'startpin';
  startMarker = new maplibregl.Marker({ element: el }).setLngLat([ll[1], ll[0]]).addTo(ctx.map);
}

/** request parameters shared by the view search and the click search */
function params() {
  if (isVk()) return { kind: 'vertical' as const, down: state.vkDown, max_len: vkLen(), min_gain: vkGain(), sort: 'score' as const };
  if (state.find === 'steep') return { kind: 'climb' as const, down: false, max_len: state.steepLen, min_gain: 50, sort: 'gain' as const };
  return { kind: 'climb' as const, down: state.find === 'down', max_len: state.len, min_gain: state.gain, sort: state.sort };
}

/** search the whole map view */
const viewBox = (): BBox => groundBounds(ctx.map);

const where = () => (state.area === 'rect' ? 'the rectangle' : 'view');

/** search the whole area (map view or rectangle): results pass through it */
async function runView() {
  const box = $('#an-out');
  const bbox = state.area === 'rect' ? state.rect : viewBox();
  if (!bbox) { toast('Draw a rectangle first', 'error'); return; }
  box.innerHTML = `<div class="muted"><span class="spin sm"></span> ${state.source === 'existing' ? 'reading the routes' : 'searching every valley'} for ${esc(noun())} through ${where()}…</div>`;
  $<HTMLButtonElement>('#an-go').disabled = true;
  try {
    const r = await api.hunt({ bbox, ...params(), k: state.k, allow_roads: state.roads, source: state.source, base_only: state.baseOnly });
    engineMs(r.ms);
    startMarker?.remove(); startMarker = null;
    const sub = state.source === 'existing'
      ? `${r.routes ?? 0} ${state.baseOnly ? 'base segments' : 'routes'} through ${where()} read in ${(r.ms / 1000).toFixed(1)} s`
      : `${(r.starts ?? 0).toLocaleString('en')} starting points searched (one every ${Math.round(r.cell ?? 0)} m) in ${(r.ms / 1000).toFixed(1)} s`;
    showResults(r.items, `${r.items.length} best ${noun()} ${state.source === 'existing' ? 'on existing routes ' : ''}through ${where()}`, sub);
  } catch (e) { box.innerHTML = `<div class="err">${esc((e as Error).message)}</div>`; }
  finally { const b = document.querySelector<HTMLButtonElement>('#an-go'); if (b) b.disabled = false; }
}

function drawRectLayer() {
  const b = state.area === 'rect' ? state.rect : null;
  setData(ctx.map, 'hunt-rect', b ? { type: 'FeatureCollection', features: [{ type: 'Feature', properties: {}, geometry: { type: 'Polygon', coordinates: [[[b[1], b[0]], [b[3], b[0]], [b[3], b[2]], [b[1], b[2]], [b[1], b[0]]]] } }] } : null);
}

/** drag a rectangle on the map */
function drawRect() {
  const m = ctx.map;
  if (drawing) return;
  drawing = true;
  m.dragPan.disable();
  m.getCanvas().style.cursor = 'crosshair';
  const hint = $('#hint');
  hint.textContent = 'Drag a rectangle on the map (Esc cancels)';
  hint.style.display = 'block';
  let a: maplibregl.LngLat | null = null;
  const box = (p: maplibregl.LngLat): BBox => [Math.min(a!.lat, p.lat), Math.min(a!.lng, p.lng), Math.max(a!.lat, p.lat), Math.max(a!.lng, p.lng)];
  const down = (e: maplibregl.MapMouseEvent) => { a = e.lngLat; };
  const move = (e: maplibregl.MapMouseEvent) => { if (a) { state.rect = box(e.lngLat); drawRectLayer(); } };
  const end = (keep: boolean) => {
    m.off('mousedown', down); m.off('mousemove', move); m.off('mouseup', up);
    window.removeEventListener('keydown', esc_);
    m.dragPan.enable();
    drawing = false;
    swallowClick = keep;
    selectAnalyseTool(findTool());
    renderFind();
  };
  const up = (e: maplibregl.MapMouseEvent) => {
    if (!a) return;
    const b = box(e.lngLat);
    if (Math.abs(b[2] - b[0]) < 0.002 || Math.abs(b[3] - b[1]) < 0.002) { a = null; return; } // a click, not a drag
    state.rect = b;
    drawRectLayer();
    end(true);
  };
  const esc_ = (e: KeyboardEvent) => { if (e.key === 'Escape') { a = null; drawRectLayer(); end(false); } };
  m.on('mousedown', down); m.on('mousemove', move); m.on('mouseup', up);
  window.addEventListener('keydown', esc_);
}

/** search from a clicked start point */
async function runPoint(ll: LL) {
  if (drawing) return;
  if (swallowClick) { swallowClick = false; return; } // the click that ends a rectangle drag
  if (state.source === 'existing') { toast('Clicking a start point searches the path network: pick "Path network" above, or search the area', 'info'); return; }
  const box = $('#an-out');
  box.innerHTML = '<div class="muted"><span class="spin sm"></span> searching…</div>';
  try {
    if (isVk()) {
      const r = await api.vk({ lat: ll[0], lon: ll[1], gain: vkGain(), max_len: vkLen(), down: state.vkDown });
      engineMs(r.ms);
      setStart(r.start);
      if (!r.track) { clearResults(); box.innerHTML = `<div class="muted">No ${esc(noun())} from here: no way ${state.vkDown ? 'loses' : 'gains'} ${vkGain() * 0.95} m within ${km(vkLen())} (start ${mm(r.start[2])}).</div>`; return; }
      const s = r.track.stats;
      showResults([{ gain: Math.max(s.gain, s.loss), dist: s.dist, from: '', to: '', track: r.track }], `${state.find === 'vk' ? 'VK' : 'Half VK'} from ${mm(r.start[2])}`, 'Shortest way to gain 95% of the height (ISF tolerance).');
      return;
    }
    const p = params();
    const r = await api.climbs({ lat: ll[0], lon: ll[1], down: p.down, max_len: p.max_len, min_gain: p.min_gain, k: 8, allow_roads: state.roads });
    engineMs(r.ms);
    setStart(r.start);
    if (!r.items.length) { clearResults(); box.innerHTML = `<div class="muted">Nothing gaining ${p.min_gain} m within ${km(p.max_len)} from ${esc(r.from)} (${mm(r.start[2])}). Try a longer distance or a smaller gain.</div>`; return; }
    const items = r.items.map(c => (p.down ? { ...c, from: c.to, to: r.from } : { ...c, from: r.from }));
    showResults(items, `${items.length} best ${noun()} from ${esc(r.from)} · ${mm(r.start[2])}`, '');
  } catch (e) { box.innerHTML = `<div class="err">${esc((e as Error).message)}</div>`; }
}

function clearResults() {
  state.results = [];
  state.sel = -1;
  numMarkers.forEach(m => m.remove());
  numMarkers = [];
  setData(ctx.map, 'climbs', null);
}

function showResults(items: Result[], head: string, sub: string) {
  clearResults();
  const box = $('#an-out');
  state.results = items;
  if (!items.length) {
    box.innerHTML = `<div class="muted">No ${esc(noun())} through ${where()}${isVk() ? '' : ` with ${mm(params().min_gain)} or more`}. ${state.area === 'rect' ? 'Draw a larger rectangle' : 'Zoom out'}, or lower the gain.</div>`;
    return;
  }
  const arrow = isDown() ? '↘' : '↗';
  box.innerHTML = `<div class="lbl">${head}</div>${sub ? `<div class="muted small">${sub}</div>` : ''}
    <div class="btns"><button id="an-save" title="Save results as GPX files in the Routes folder">＋ Save to Routes…</button><button id="an-gpx" title="Download every result as one GPX file">⤓ GPX</button></div>
    <div id="an-saveform"></div>` +
    items.map((c, i) => {
      const s = c.track.stats;
      const steep = isDown() ? s.max_down : s.max_up;
      return `<div class="ci" data-i="${i}"><span class="cl" style="background:${NIV_COL[s.nivel]}">${i + 1}</span>
        <div class="cm"><div class="cn">${c.from || c.to ? `${esc(c.from || '…')} ${arrow} ${esc(c.to || '…')}` : `${arrow} ${mm(s.emin)} – ${mm(s.emax)}`}${s.vk ? ` <span class="badge">${s.vk}</span>` : ''}</div>
        <div class="cs"><b>${mm(c.gain)}</b> in ${km(c.dist)} · avg ${pct(c.gain / c.dist, 1)} · max ${pct(steep)} · ${mm(s.emin)}–${mm(s.emax)}</div>
        ${c.path ? `<div class="cs on-route">on <a data-route="${esc(c.path)}" title="Open this route">${esc(c.route ?? c.path)}</a></div>` : ''}</div></div>`;
    }).join('');
  box.querySelectorAll<HTMLElement>('.ci').forEach(d => (d.onclick = () => pick(Number(d.dataset.i), true)));
  box.querySelectorAll<HTMLElement>('[data-route]').forEach(a => (a.onclick = e => {
    e.stopPropagation();
    window.dispatchEvent(new CustomEvent('autogeo:tab', { detail: 'catalog' }));
    ctx.selectFolderRoute?.(a.dataset.route!);
  }));
  $('#an-gpx').onclick = saveAll;
  $('#an-save').onclick = saveForm;
  // numbered pins at the start of each result
  numMarkers = items.map((c, i) => {
    const el = document.createElement('div');
    el.className = 'numpin';
    el.textContent = String(i + 1);
    el.style.background = NIV_COL[c.track.stats.nivel];
    el.onclick = e => { e.stopPropagation(); pick(i, false); };
    return new maplibregl.Marker({ element: el }).setLngLat([c.track.lon[0], c.track.lat[0]]).addTo(ctx.map);
  });
  draw();
  pick(0, items.length === 1);
}

function draw() {
  setData(ctx.map, 'climbs', {
    type: 'FeatureCollection',
    features: state.results.map((c, i) => line(c.track, 0, c.track.lat.length - 1, { col: NIV_COL[c.track.stats.nivel], active: i === state.sel })),
  });
  numMarkers.forEach((m, i) => m.getElement().classList.toggle('on', i === state.sel));
}

function pick(i: number, fit: boolean) {
  state.sel = i;
  const c = state.results[i];
  document.querySelectorAll('#an-out .ci').forEach(d => d.classList.toggle('on', Number((d as HTMLElement).dataset.i) === i));
  document.querySelector('#an-out .ci.on')?.scrollIntoView({ block: 'nearest' });
  draw();
  const kind = isVk() ? (state.find === 'vk' ? 'VK' : 'Half VK') : isDown() ? 'Descent' : state.find === 'steep' ? 'Steep climb' : 'Climb';
  const name = c.from || c.to ? `${kind} #${i + 1}: ${c.from || '…'} → ${c.to || '…'}` : `${kind} #${i + 1}`;
  ctx.setActive({ name, sub: `${mm(c.gain)} in ${km(c.dist)} · avg ${pct(c.gain / c.dist, 1)}`, track: c.track, source: 'climb' }, fit);
}

const SUB: Record<Find, string> = { up: 'climbs', down: 'descents', steep: 'steep', vk: 'vk', half: 'vk' };
const lastFolder: Partial<Record<Find, string>> = {};
const AUTO = 'auto';

/** name of result i, as saved */
function resultName(c: Result, i: number) {
  const kind = isVk() ? (state.find === 'vk' ? 'VK' : 'Half VK') + (state.vkDown ? ' descent' : '') : isDown() ? 'Descent' : state.find === 'steep' ? 'Steep' : 'Climb';
  return `${kind} ${c.route ? `on ${c.route}: ` : ''}${c.from || '…'} - ${c.to || '…'} (${Math.round(c.gain)} m in ${(c.dist / 1000).toFixed(1)} km)`.replace(/… - …/, `${Math.round(c.track.stats.emin)}-${Math.round(c.track.stats.emax)} m`);
}

/** inline form: folder (existing or new subfolder), which results, save */
function saveForm() {
  const el = $('#an-saveform');
  if (el.innerHTML) { el.innerHTML = ''; return; }
  const folders = folderList();
  // Routes/auto is where found routes go unless another folder is picked (created on first save)
  if (!folders.includes(AUTO)) folders.unshift(AUTO);
  const def = lastFolder[state.find] ?? `${AUTO}/${SUB[state.find]}`;
  const exists = folders.includes(def);
  const parent = exists ? def : def.slice(0, def.lastIndexOf('/')) || AUTO;
  el.innerHTML = `<div class="card saveform">
    <label class="mtl">Folder</label>
    <select id="sv-folder">${folders.map(f => `<option value="${esc(f)}" ${f === parent ? 'selected' : ''}>${esc(f.replace(/\//g, ' / '))}</option>`).join('')}</select>
    <label class="mtl">New subfolder <span class="muted">(optional, created inside it)</span></label>
    <input id="sv-sub" type="text" placeholder="e.g. ${SUB[state.find]}" value="${exists ? '' : esc(def.slice(def.lastIndexOf('/') + 1))}" />
    <div class="seg full" id="sv-which"><button data-v="sel" class="on">Selected (#${state.sel + 1})</button><button data-v="all">All ${state.results.length}</button></div>
    <div class="muted small" id="sv-to"></div>
    <div class="btns"><button id="sv-go" class="primary">Save</button><button id="sv-x">Cancel</button></div>
  </div>`;
  let which = 'sel';
  const target = () => {
    const sub = $<HTMLInputElement>('#sv-sub').value.trim().replace(/\s+/g, '-').toLowerCase();
    return $<HTMLSelectElement>('#sv-folder').value + (sub ? '/' + sub : '');
  };
  const sync = () => { $('#sv-to').textContent = `→ Routes/${target()}/`; };
  $('#sv-folder').onchange = sync;
  $('#sv-sub').oninput = sync;
  el.querySelectorAll<HTMLButtonElement>('#sv-which button').forEach(b => (b.onclick = () => {
    which = b.dataset.v!;
    el.querySelectorAll('#sv-which button').forEach(x => x.classList.toggle('on', x === b));
  }));
  sync();
  $('#sv-x').onclick = () => { el.innerHTML = ''; };
  $('#sv-go').onclick = async () => {
    const folder = target();
    const idx = which === 'all' ? state.results.map((_, i) => i) : [Math.max(0, state.sel)];
    const tracks = idx.map(i => {
      const c = state.results[i], t = c.track, s = t.stats;
      return {
        name: resultName(c, i),
        desc: `Found by AutoGeo (${noun()}${c.path ? `, a stretch of ${c.path}` : ''}): ${Math.round(c.gain)} m in ${(c.dist / 1000).toFixed(2)} km, average ${(100 * c.gain / c.dist).toFixed(1)}%, max ${Math.round(100 * Math.max(s.max_up, s.max_down))}%.`,
        lat: t.lat, lon: t.lon, ele: t.e,
      };
    });
    $<HTMLButtonElement>('#sv-go').disabled = true;
    try {
      const r = await api.routesSave(folder, tracks);
      lastFolder[state.find] = folder;
      el.innerHTML = '';
      await reloadFolders();
      toast(`Saved ${r.saved.length} file${r.saved.length > 1 ? 's' : ''} to Routes/${folder}`, 'ok');
    } catch (e) {
      toast((e as Error).message, 'error');
      const b = document.querySelector<HTMLButtonElement>('#sv-go'); if (b) b.disabled = false;
    }
  };
}

function saveAll() {
  const trk = state.results.map((c, i) => {
    const t = c.track;
    const pts = t.lat.map((la, j) => `<trkpt lat="${la.toFixed(6)}" lon="${t.lon[j].toFixed(6)}"><ele>${t.e[j].toFixed(1)}</ele></trkpt>`).join('');
    return `<trk><name>${i + 1}. ${esc(c.from)} - ${esc(c.to)} (${Math.round(c.gain)} m / ${(c.dist / 1000).toFixed(2)} km)</name><trkseg>${pts}</trkseg></trk>`;
  }).join('\n');
  const gpx = `<?xml version="1.0" encoding="UTF-8"?>\n<gpx version="1.1" creator="AutoGeo" xmlns="http://www.topografix.com/GPX/1/1">\n${trk}\n</gpx>\n`;
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([gpx], { type: 'application/gpx+xml' }));
  a.download = `${noun().replace(/\s+/g, '-').toLowerCase()}.gpx`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
}

async function runReach(ll: LL) {
  const box = $('#an-out');
  box.innerHTML = '<div class="muted">computing…</div>';
  try {
    const r = await api.reach({ lat: ll[0], lon: ll[1], minutes: state.reachMin, opts: { avoid_roads: !state.reachRoads } });
    engineMs(r.ms);
    setStart(r.start);
    const feats: GeoJSON.Feature[] = [];
    for (let i = 0; i < r.t.length; i++) {
      const c = r.coords;
      feats.push({ type: 'Feature', properties: { t: r.t[i] }, geometry: { type: 'LineString', coordinates: [[c[4 * i + 1], c[4 * i]], [c[4 * i + 3], c[4 * i + 2]]] } });
    }
    setData(ctx.map, 'reach', { type: 'FeatureCollection', features: feats });
    reachShown = true;
    legend();
    box.innerHTML = `<div class="card"><b>Reach in ${dur(state.reachMin * 60)}</b><div class="kv">
      <span>Paths reached</span><b>${Math.round(r.km)} km</b><span>Farthest point</span><b>${km(r.far_m)} away</b>
      <span>Highest point</span><b>${mm(r.ele_max)}</b><span>Start</span><b>${mm(r.start[2])}</b></div>
      <div class="muted">Tobler walking speed on the slope of every edge, trails 12% slower.</div></div>`;
  } catch (e) { box.innerHTML = `<div class="err">${esc((e as Error).message)}</div>`; }
}

async function runViewshed(ll: LL) {
  const box = $('#an-out');
  box.innerHTML = '<div class="muted">casting rays…</div>';
  try {
    const r = await api.viewshed({ lat: ll[0], lon: ll[1], radius: state.vsRadius, h_obs: state.vsH, h_tgt: 0 });
    engineMs(r.ms);
    clearViewshed();
    ctx.map.addSource('viewshed', { type: 'image', url: r.png, coordinates: r.corners as any });
    ctx.map.addLayer({ id: 'viewshed', type: 'raster', source: 'viewshed', paint: { 'raster-opacity': 0.85, 'raster-fade-duration': 0 } }, 'park');
    const el = document.createElement('div');
    el.className = 'eye';
    el.textContent = '👁';
    vsMarker = new maplibregl.Marker({ element: el }).setLngLat([ll[1], ll[0]]).addTo(ctx.map);
    box.innerHTML = `<div class="card"><b>Viewshed</b><div class="kv">
      <span>Visible area</span><b>${r.visible_km2.toFixed(1)} km²</b><span>Share of ${km(state.vsRadius)} circle</span><b>${pct(r.share, 1)}</b>
      <span>Observer</span><b>${mm(r.observer_ele)} + ${state.vsH} m</b></div>
      <div class="muted">Yellow = visible ground. Line of sight on the 7 m DEM with earth curvature and refraction; trees and buildings are not modelled.</div></div>`;
  } catch (e) { box.innerHTML = `<div class="err">${esc((e as Error).message)}</div>`; }
}

function clearViewshed() {
  if (ctx.map.getLayer('viewshed')) ctx.map.removeLayer('viewshed');
  if (ctx.map.getSource('viewshed')) ctx.map.removeSource('viewshed');
  vsMarker?.remove(); vsMarker = null;
}

export function clearAnalysis() {
  clearViewshed();
  setData(ctx.map, 'reach', null);
  reachShown = false;
  clearResults();
  startMarker?.remove(); startMarker = null;
  const o = $('#an-out'); if (o) o.innerHTML = '';
  legend();
}

const TOOLS: { id: Tool; label: string; hint: string }[] = [
  { id: 'inspect', label: 'Inspect', hint: '' },
  { id: 'reach', label: 'Reach', hint: 'Click a start point to see how far you get on foot' },
  { id: 'viewshed', label: 'Viewshed', hint: 'Click a viewpoint to see what is visible from it' },
];
export let currentAnalyseTool: Tool = 'climb';

const findTool = (): Tool => (isVk() ? 'vk' : 'climb');
const findHint = () => (state.source === 'existing' ? '' : `Click a start point to find ${noun()} from there`);

function renderFind() {
  const el = $('#an-find');
  const num = (id: string, label: string, v: number, min: number, max: number, step: number, fmt: (v: number) => string) =>
    `<label class="range"><span>${label}</span><input type="range" id="${id}" min="${min}" max="${max}" step="${step}" value="${v}"><b id="${id}-v">${fmt(v)}</b></label>`;
  const f = state.find;
  const ex = state.source === 'existing';
  el.innerHTML = `
    <div class="row2"><span class="muted">Search</span><div class="seg" id="fd-src">
      <button data-v="network" class="${ex ? '' : 'on'}" title="New lines on the path network">Path network</button>
      <button data-v="existing" class="${ex ? 'on' : ''}" title="The best stretches of the GPX routes in the Routes folder">Existing routes</button></div></div>
    ${ex ? `<label class="check"><input type="checkbox" id="fd-base" ${state.baseOnly ? 'checked' : ''}/> Base segments only (otherwise every route)</label>` : ''}
    <div class="row2"><span class="muted">Through</span><div class="seg" id="fd-area">
      <button data-v="view" class="${state.area === 'view' ? 'on' : ''}">Map view</button>
      <button data-v="rect" class="${state.area === 'rect' ? 'on' : ''}">Rectangle</button></div>
      ${state.area === 'rect' ? `<button id="fd-draw" title="Drag a rectangle on the map">${state.rect ? '✎ Redraw' : '✎ Draw'}</button>` : ''}</div>
    <div class="muted small">A result only has to pass through the ${state.area === 'rect' ? 'rectangle' : 'view'}: it may start and end outside.</div>
    <div class="seg full" id="fd-kind">${FINDS.map(x => `<button data-v="${x.id}" title="${x.title}" class="${x.id === f ? 'on' : ''}">${x.label}</button>`).join('')}</div>
    ${f === 'up' || f === 'down' ? `
      ${num('fd-len', 'Max length', state.len, 1000, 15000, 500, km)}
      ${num('fd-gain', f === 'down' ? 'Min drop' : 'Min gain', state.gain, 100, 1500, 50, mm)}
      <div class="row2"><span class="muted">Rank by</span><div class="seg" id="fd-sort">${([['score', 'Best', 'gain weighted by steepness'], ['gain', 'Most gain', 'the most metres'], ['grade', 'Steepest', 'the steepest average grade']] as const).map(([k, l, t]) => `<button data-v="${k}" title="${t}" class="${state.sort === k ? 'on' : ''}">${l}</button>`).join('')}</div></div>`
    : f === 'steep' ? num('fd-sl', 'Distance', state.steepLen, 300, 3000, 100, km) + '<p class="muted small">The most metres gained over this distance, anywhere in view: the steepest walls.</p>'
    : `<p class="muted small">${f === 'vk' ? '1000 m within 5 km' : '500 m within 2.5 km'}, the shortest line per start (ISF: 95% of the height). The ⓥ badge shows which also pass the ≥ 5% steeper-than-33% rule.</p>
      <label class="check"><input type="checkbox" id="fd-vkdown" ${state.vkDown ? 'checked' : ''}/> Downhill (vertical descent)</label>`}
    ${f !== 'vk' && f !== 'half' ? `<label class="check"><input type="checkbox" id="fd-roads" ${state.roads ? 'checked' : ''}/> Main roads at their real length (otherwise they count 4×)</label>` : ''}
    ${num('fd-k', 'Results', state.k, 3, 30, 1, v => String(v))}
    <div class="btns"><button id="an-go" class="primary" ${state.area === 'rect' && !state.rect ? 'disabled' : ''}>${state.area === 'rect' ? (state.rect ? 'Search the rectangle' : 'Draw a rectangle first') : 'Search this map view'}</button></div>
    ${ex ? '' : '<div class="muted small">…or click a start point on the map.</div>'}`;
  const bind = (id: string, fn: (v: number) => void, fmt: (v: number) => string) => {
    const i = el.querySelector<HTMLInputElement>('#' + id);
    if (i) i.oninput = () => { fn(Number(i.value)); el.querySelector('#' + id + '-v')!.textContent = fmt(Number(i.value)); };
  };
  bind('fd-len', v => (state.len = v), km); bind('fd-gain', v => (state.gain = v), mm);
  bind('fd-sl', v => (state.steepLen = v), km); bind('fd-k', v => (state.k = v), v => String(v));
  el.querySelectorAll<HTMLButtonElement>('#fd-kind button').forEach(b => (b.onclick = () => { state.find = b.dataset.v as Find; renderFind(); selectAnalyseTool(findTool()); }));
  el.querySelectorAll<HTMLButtonElement>('#fd-sort button').forEach(b => (b.onclick = () => { state.sort = b.dataset.v as typeof state.sort; renderFind(); }));
  const ck = (id: string, fn: (v: boolean) => void) => { const i = el.querySelector<HTMLInputElement>('#' + id); if (i) i.onchange = () => { fn(i.checked); selectAnalyseTool(findTool()); }; };
  ck('fd-roads', v => (state.roads = v)); ck('fd-vkdown', v => (state.vkDown = v));
  $('#an-go').onclick = runView;
  el.querySelectorAll<HTMLButtonElement>('#fd-src button').forEach(b => (b.onclick = () => { state.source = b.dataset.v as 'network' | 'existing'; renderFind(); }));
  el.querySelectorAll<HTMLButtonElement>('#fd-area button').forEach(b => (b.onclick = () => {
    state.area = b.dataset.v as 'view' | 'rect';
    drawRectLayer();
    renderFind();
    if (state.area === 'rect' && !state.rect) drawRect();
  }));
  const fdb = el.querySelector<HTMLInputElement>('#fd-base'); if (fdb) fdb.onchange = () => (state.baseOnly = fdb.checked);
  const fdd = el.querySelector<HTMLButtonElement>('#fd-draw'); if (fdd) fdd.onclick = e => { e.stopPropagation(); drawRect(); };
}

function renderOptions() {
  const el = $('#an-opts');
  const t = currentAnalyseTool;
  const num = (id: string, label: string, v: number, min: number, max: number, step: number, unit: string) =>
    `<label class="range"><span>${label}</span><input type="range" id="${id}" min="${min}" max="${max}" step="${step}" value="${v}"><b id="${id}-v">${v}${unit}</b></label>`;
  el.innerHTML = t === 'inspect' ? '<p class="muted">Double-click anywhere for elevation, slope, aspect, landform, the nearest way (difficulty, marked routes) and catalogue routes passing there.</p>'
    : t === 'reach' ? `${num('re-min', 'Time', state.reachMin, 15, 240, 15, ' min')}<label class="check"><input type="checkbox" id="re-roads" ${state.reachRoads ? 'checked' : ''}/> Use roads</label>`
    : t === 'viewshed' ? `${num('vs-r', 'Radius', state.vsRadius, 2000, 25000, 1000, ' m')}${num('vs-h', 'Eye height', state.vsH, 1.7, 50, 0.1, ' m')}`
    : '';
  const bind = (id: string, fn: (v: number) => void, unit: string) => {
    const i = el.querySelector<HTMLInputElement>('#' + id);
    if (i) i.oninput = () => { fn(Number(i.value)); el.querySelector('#' + id + '-v')!.textContent = i.value + unit; };
  };
  bind('re-min', v => (state.reachMin = v), ' min'); bind('vs-r', v => (state.vsRadius = v), ' m'); bind('vs-h', v => (state.vsH = v), ' m');
  const ck = (id: string, fn: (v: boolean) => void) => { const i = el.querySelector<HTMLInputElement>('#' + id); if (i) i.onchange = () => fn(i.checked); };
  ck('re-roads', v => (state.reachRoads = v));
}

export function selectAnalyseTool(t: Tool) {
  currentAnalyseTool = t;
  const finding = t === 'climb' || t === 'vk';
  const info = TOOLS.find(x => x.id === t);
  ctx.setTool(t, finding ? findHint() : info?.hint ?? '');
  document.querySelector('#an-find-box')?.classList.toggle('on', finding);
  renderOptions();
}

export function initAnalyse(root: HTMLElement) {
  root.innerHTML = `
    <h2>Terrain analysis</h2>
    <div id="an-find-box" class="findbox" data-tool="climb">
      <div class="lbl">Find the best</div>
      <div id="an-find"></div>
    </div>
    <div id="an-out"></div>
    <div class="lbl">Other click tools</div>
    <div class="chips wrap" id="an-tools">${TOOLS.map(t => `<button data-tool="${t.id}">${t.label}</button>`).join('')}</div>
    <div id="an-opts"></div>
    <div class="btns"><button id="an-clear">Clear results</button></div>
    <div class="lbl">Elevation overlays (computed live from the elevation model)</div>
    ${OVERLAYS.map(k => `<label class="check"><input type="checkbox" data-ov="${k}" /> ${OV_INFO[k].label}</label>`).join('')}
    <label class="range"><span>Overlay opacity</span><input type="range" id="an-op" min="0.2" max="1" step="0.05" value="${state.opacity}"><b id="an-op-v">${Math.round(state.opacity * 100)}%</b></label>`;
  renderFind();
  root.querySelectorAll<HTMLButtonElement>('#an-tools button').forEach(b => (b.onclick = () => selectAnalyseTool(b.dataset.tool as Tool)));
  $('#an-find-box').onclick = e => { if (currentAnalyseTool !== findTool() && !(e.target as HTMLElement).closest('#an-go')) selectAnalyseTool(findTool()); };
  root.querySelectorAll<HTMLInputElement>('[data-ov]').forEach(c => (c.onchange = () => {
    const k = c.dataset.ov as Overlay;
    if (c.checked) state.ov.add(k); else state.ov.delete(k);
    setOverlay(ctx.map, k, c.checked, state.opacity);
    legend();
  }));
  const op = $<HTMLInputElement>('#an-op');
  op.oninput = () => { state.opacity = Number(op.value); $('#an-op-v').textContent = Math.round(state.opacity * 100) + '%'; state.ov.forEach(k => setOverlay(ctx.map, k, true, state.opacity)); };
  $('#an-clear').onclick = clearAnalysis;
  ctx.on('climb', runPoint);
  ctx.on('vk', runPoint);
  ctx.on('reach', runReach);
  ctx.on('viewshed', runViewshed);
  renderOptions();
}
