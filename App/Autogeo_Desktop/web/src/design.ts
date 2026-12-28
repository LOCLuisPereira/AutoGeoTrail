// Route designer: click to add waypoints, drag to move, right-click to delete.
// Every change is re-routed by the engine (A* with elevation-aware profiles).

import maplibregl from 'maplibre-gl';
import type { LL, RouteOpts, Track } from './api';
import { api } from './api';
import { ctx, type Active } from './ctx';
import { setData } from './map';
import { $, debounce, engineMs, esc, km, mm, toast } from './util';

const PROFILES: { id: RouteOpts['profile']; label: string; tip: string }[] = [
  { id: 'trail', label: 'Technical trail', tip: 'Loves footpaths, tolerates dirt tracks, avoids roads' },
  { id: 'track', label: 'Dirt tracks', tip: 'Prefers estradões (dirt tracks), then trails' },
  { id: 'steep', label: 'Steepest', tip: 'Looks for steep climbing (direction matters)' },
  { id: 'fastest', label: 'Fastest on foot', tip: 'Minimum walking time (Tobler hiking function)' },
  { id: 'balanced', label: 'Balanced', tip: 'Any walkable way, light road penalty' },
  { id: 'shortest', label: 'Shortest', tip: 'Pure distance' },
];

export interface SavedRoute { id: string; name: string; waypoints: LL[]; opts: RouteOpts; created: string; dist: number; gain: number }
export const SAVED_KEY = 'autogeo.routes.v1';
export const loadSaved = (): SavedRoute[] => { try { return JSON.parse(localStorage.getItem(SAVED_KEY) ?? '[]'); } catch { return []; } };
export const storeSaved = (r: SavedRoute[]) => localStorage.setItem(SAVED_KEY, JSON.stringify(r));

const st = {
  wps: [] as LL[],
  hist: [] as LL[][],
  opts: { profile: 'trail', avoid_roads: false, prefer_official: false, prefer_unexplored: false, max_sac: 0 } as RouteOpts,
  name: 'New route',
  markers: [] as maplibregl.Marker[],
  track: null as Track | null,
  snapped: [] as LL[],
  busy: false,
};

function push() { st.hist.push(st.wps.map(p => [...p] as LL)); if (st.hist.length > 100) st.hist.shift(); }

function nearestSample(t: Track, ll: LL, from = 0) {
  let best = from, bd = Infinity;
  const k = Math.cos(ll[0] * Math.PI / 180);
  for (let i = from; i < t.lat.length; i++) {
    const d = (t.lat[i] - ll[0]) ** 2 + ((t.lon[i] - ll[1]) * k) ** 2;
    if (d < bd) { bd = d; best = i; }
  }
  return { i: best, m: Math.sqrt(bd) * 111320 };
}

function addPoint(ll: LL) {
  push();
  // insert into the route when the click is on the current line, otherwise append
  if (st.track && st.wps.length >= 2) {
    const z = ctx.map.getZoom();
    const tol = 40 * Math.pow(2, 14 - z);
    const hit = nearestSample(st.track, ll);
    if (hit.m < tol) {
      let from = 0;
      const idx = st.snapped.map(p => (from = nearestSample(st.track!, p, from).i));
      const at = idx.findIndex(i => i > hit.i);
      if (at > 0) { st.wps.splice(at, 0, ll); refresh(); return; }
    }
  }
  st.wps.push(ll);
  refresh();
}

function marker(i: number) {
  const el = document.createElement('div');
  el.className = 'wp' + (i === 0 ? ' first' : i === st.wps.length - 1 ? ' last' : '');
  el.textContent = i === 0 ? 'S' : i === st.wps.length - 1 ? 'F' : String(i);
  el.title = 'Drag to move · right-click to delete';
  const m = new maplibregl.Marker({ element: el, draggable: true }).setLngLat([st.wps[i][1], st.wps[i][0]]).addTo(ctx.map);
  m.on('dragstart', () => push());
  m.on('dragend', () => { const p = m.getLngLat(); st.wps[i] = [p.lat, p.lng]; refresh(); });
  el.addEventListener('contextmenu', e => { e.preventDefault(); e.stopPropagation(); removeAt(i); });
  el.addEventListener('click', e => e.stopPropagation());
  return m;
}

function removeAt(i: number) { push(); st.wps.splice(i, 1); refresh(); }

function drawMarkers() {
  st.markers.forEach(m => m.remove());
  st.markers = st.wps.map((_, i) => marker(i));
}

const reroute = debounce(async () => {
  if (st.wps.length < 2) {
    st.track = null;
    if (ctx.active?.source === 'design') ctx.clearActive();
    renderInfo();
    return;
  }
  st.busy = true; renderInfo();
  try {
    const r = await api.route(st.wps, st.opts);
    engineMs(r.ms);
    st.track = r.track;
    st.snapped = r.snapped;
    ctx.setActive({ name: st.name, sub: `designed · ${PROFILES.find(p => p.id === st.opts.profile)?.label}`, track: r.track, source: 'design' }, false);
    if (r.snap_max > 150) toast(`A waypoint is ${Math.round(r.snap_max)} m from the nearest path`, 'info');
  } catch (e) { toast(String((e as Error).message ?? e), 'error'); }
  st.busy = false; renderInfo();
}, 60);

function refresh() {
  drawMarkers();
  setData(ctx.map, 'design-line', null);
  reroute();
  renderInfo();
}

function renderInfo() {
  const el = $('#ds-info');
  if (!el) return;
  const s = st.track?.stats;
  el.innerHTML = `
    <div class="kv big">
      <span>Waypoints</span><b>${st.wps.length}</b>
      <span>Distance</span><b>${s ? km(s.dist) : '–'}</b>
      <span>D+ / D−</span><b>${s ? `${mm(s.gain)} / ${mm(s.loss)}` : '–'}</b>
    </div>
    ${st.busy ? '<div class="muted">routing…</div>' : ''}
    <div class="wplist">${st.wps.map((p, i) => `<div><span class="wpn">${i === 0 ? 'S' : i === st.wps.length - 1 ? 'F' : i}</span>${p[0].toFixed(5)}, ${p[1].toFixed(5)}<button class="icon" data-rm="${i}" title="Remove">✕</button></div>`).join('')}</div>`;
  el.querySelectorAll<HTMLElement>('[data-rm]').forEach(b => (b.onclick = () => removeAt(Number(b.dataset.rm))));
}

export function loadRoute(r: { name: string; waypoints: LL[]; opts?: RouteOpts }) {
  push();
  st.wps = r.waypoints.map(p => [...p] as LL);
  st.name = r.name;
  if (r.opts) st.opts = { ...st.opts, ...r.opts };
  syncForm();
  refresh();
  setTimeout(() => {
    if (st.wps.length) {
      const b = new maplibregl.LngLatBounds();
      st.wps.forEach(p => b.extend([p[1], p[0]]));
      ctx.map.fitBounds(b, { padding: 80, duration: 600, maxZoom: 15 });
    }
  }, 50);
}

/** turn any track into editable waypoints (one every ~800 m) */
export function editTrack(a: Active) {
  const t = a.track;
  const wps: LL[] = [[t.lat[0], t.lon[0]]];
  let last = 0;
  for (let i = 1; i < t.d.length - 1; i++) if (t.d[i] - t.d[last] >= 800) { wps.push([t.lat[i], t.lon[i]]); last = i; }
  wps.push([t.lat[t.lat.length - 1], t.lon[t.lon.length - 1]]);
  loadRoute({ name: `${a.name} (edit)`, waypoints: wps });
}

function syncForm() {
  const f = $('#tab-design');
  if (!f.innerHTML) return;
  $<HTMLInputElement>('#ds-name').value = st.name;
  f.querySelectorAll<HTMLButtonElement>('#ds-prof button').forEach(b => b.classList.toggle('on', b.dataset.p === st.opts.profile));
  $<HTMLInputElement>('#ds-roads').checked = st.opts.avoid_roads;
  $<HTMLInputElement>('#ds-off').checked = st.opts.prefer_official;
  $<HTMLInputElement>('#ds-new').checked = st.opts.prefer_unexplored;
  $<HTMLSelectElement>('#ds-sac').value = String(st.opts.max_sac);
}

export function undo() {
  const h = st.hist.pop();
  if (!h) return;
  st.wps = h;
  refresh();
}

export function initDesign(root: HTMLElement) {
  root.innerHTML = `
    <h2>Route designer</h2>
    <p class="muted">Click the map to add waypoints. Click on the route to insert a point, drag points to move them, right-click to delete. Ctrl/⌘+Z undoes.</p>
    <input id="ds-name" class="full" placeholder="Route name" />
    <div class="lbl">Routing profile</div>
    <div class="chips wrap" id="ds-prof">${PROFILES.map(p => `<button data-p="${p.id}" title="${esc(p.tip)}">${p.label}</button>`).join('')}</div>
    <label class="check"><input type="checkbox" id="ds-roads" /> Avoid roads</label>
    <label class="check"><input type="checkbox" id="ds-off" /> Prefer marked trails (PR / GR)</label>
    <label class="check"><input type="checkbox" id="ds-new" /> Prefer paths no catalogue route uses yet</label>
    <div class="row"><span class="muted">Max difficulty</span>
      <select id="ds-sac"><option value="0">no limit</option><option value="1">T1 hiking</option><option value="2">T2 mountain</option><option value="3">T3 demanding</option><option value="4">T4 alpine</option></select></div>
    <div class="btns">
      <button id="ds-undo">Undo</button><button id="ds-rev">Reverse</button><button id="ds-loop">Close loop</button>
      <button id="ds-oab">Out &amp; back</button><button id="ds-clear" class="danger">Clear</button>
    </div>
    <div id="ds-info"></div>
    <div class="btns"><button id="ds-save" class="primary">Save route</button></div>`;
  syncForm();
  $<HTMLInputElement>('#ds-name').oninput = e => { st.name = (e.target as HTMLInputElement).value || 'New route'; if (ctx.active?.source === 'design') { ctx.active.name = st.name; $('#d-name').textContent = st.name; } };
  root.querySelectorAll<HTMLButtonElement>('#ds-prof button').forEach(b => (b.onclick = () => { st.opts.profile = b.dataset.p as RouteOpts['profile']; syncForm(); reroute(); }));
  const ck = (id: string, k: 'avoid_roads' | 'prefer_official' | 'prefer_unexplored') => ($<HTMLInputElement>(id).onchange = e => { st.opts[k] = (e.target as HTMLInputElement).checked; reroute(); });
  ck('#ds-roads', 'avoid_roads'); ck('#ds-off', 'prefer_official'); ck('#ds-new', 'prefer_unexplored');
  $<HTMLSelectElement>('#ds-sac').onchange = e => { st.opts.max_sac = Number((e.target as HTMLSelectElement).value); reroute(); };
  $('#ds-undo').onclick = undo;
  $('#ds-rev').onclick = () => { push(); st.wps.reverse(); refresh(); };
  $('#ds-loop').onclick = () => { if (st.wps.length > 1) { push(); st.wps.push([...st.wps[0]] as LL); refresh(); } };
  $('#ds-oab').onclick = () => { if (st.wps.length > 1) { push(); st.wps = [...st.wps, ...st.wps.slice(0, -1).reverse()]; refresh(); } };
  $('#ds-clear').onclick = () => { push(); st.wps = []; refresh(); };
  $('#ds-save').onclick = () => {
    if (st.wps.length < 2 || !st.track) { toast('Add at least two waypoints first'); return; }
    const all = loadSaved();
    all.unshift({ id: String(Date.now()), name: st.name, waypoints: st.wps, opts: st.opts, created: new Date().toISOString(), dist: st.track.stats.dist, gain: st.track.stats.gain });
    storeSaved(all);
    toast(`Saved “${st.name}”`, 'ok');
    window.dispatchEvent(new Event('autogeo:saved'));
  };
  ctx.on('design', ll => addPoint(ll));
  ctx.onEditActive = a => { editTrack(a); window.dispatchEvent(new CustomEvent('autogeo:tab', { detail: 'design' })); };
  renderInfo();
}
