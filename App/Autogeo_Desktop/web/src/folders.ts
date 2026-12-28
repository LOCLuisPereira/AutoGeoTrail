// Folder view of the repo's Routes/ folder (AutoGeoTrail/Routes), read live by the engine.
// The tree mirrors the folders on disk: Routes/<region>/<category>/*.gpx, any depth.
//
// `base_segments` folders hold the core segments; the routes in the sibling folders
// (variations, ultras, …) are built from them plus links. The engine works out which base
// segments each route follows (crates/autogeo-core/src/compose.rs). Like the old dashboard,
// the "Base segments" button (top right of the map) draws routes as their base segments only,
// and a selected route lists its segments, highlights them and bands them on the profile.

import type { Band, LL } from './api';
import { api } from './api';
import { ctx } from './ctx';
import { setData } from './map';
import { LINK_COL } from './profile';
import { $, NIV_COL, NIV_NAME, engineMs, esc, km, mm, toast } from './util';

export interface SegHit { path: string; n: number; name: string; from: number; to: number; cover: number }
export interface RouteFile {
  path: string; file: string; name: string; desc: string; points: number;
  dist: number; gain: number; loss: number; bbox: [number, number, number, number]; trace: number[];
  n: number; base: boolean; segs: SegHit[]; used_by: string[]; nivel: number;
}
export interface Folder { name: string; path: string; dirs: Folder[]; files: RouteFile[]; count: number }

const OPEN_KEY = 'ag.folders.open';
const SEGVIEW_KEY = 'ag.folders.segview';
const BASE_DIR = 'base_segments';

let tree: Folder | null = null;
let rootPath = '';
let all: RouteFile[] = [];
const byPath = new Map<string, RouteFile>();
let open = new Set<string>(JSON.parse(localStorage.getItem(OPEN_KEY) ?? '[""]'));
let focus = '';          // folder whose routes are drawn on the map
let selected = '';       // selected route path
let q = '';
let showOnMap = true;

const saveOpen = () => localStorage.setItem(OPEN_KEY, JSON.stringify([...open]));
const under = (path: string, folder: string) => !folder || path === folder || path.startsWith(folder + '/');
const norm = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
const matches = (f: RouteFile) => !q || norm(`${f.name} ${f.path} ${f.segs.map(s => '#' + s.n).join(' ')}`).includes(q);
const folderOf = (path: string) => path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '';
const nivCol = (n: number) => NIV_COL[n] ?? '#94a3b8';
const segCol = (s: SegHit) => nivCol(byPath.get(s.path)?.nivel ?? 0);
const label = (r: RouteFile) => (r.base && r.n ? `#${r.n} ` : '') + r.name;
const visibleCount = (f: Folder): number => f.files.filter(matches).length + f.dirs.reduce((s, d) => s + visibleCount(d), 0);
const pretty = (name: string) => name.replace(/_/g, ' ');

function walk(f: Folder, fn: (f: Folder) => void) { fn(f); f.dirs.forEach(d => walk(d, fn)); }

function findFolder(path: string): Folder | null {
  let hit: Folder | null = null;
  if (tree) walk(tree, f => { if (f.path === path) hit = f; });
  return hit;
}

function index() {
  all = [];
  byPath.clear();
  walk(tree!, f => f.files.forEach(r => { all.push(r); byPath.set(r.path, r); }));
}

// ------------------------------------------------------------------ geometry

/** trace points with cumulative distance scaled to the route's real length (metres) */
function traced(r: RouteFile) {
  const p: LL[] = [];
  for (let i = 0; i < r.trace.length; i += 2) p.push([r.trace[i], r.trace[i + 1]]);
  const c = [0];
  for (let i = 1; i < p.length; i++) {
    const [a, b] = [p[i - 1], p[i]];
    const dy = (b[0] - a[0]) * 110540, dx = (b[1] - a[1]) * 111320 * Math.cos(a[0] * Math.PI / 180);
    c.push(c[i - 1] + Math.hypot(dx, dy));
  }
  const k = c[c.length - 1] ? r.dist / c[c.length - 1] : 1;
  return { p, c: c.map(x => x * k) };
}

/** the part of a trace between two distances, as [lon, lat] coordinates */
function slice(t: { p: LL[]; c: number[] }, from: number, to: number) {
  const out: number[][] = [];
  for (let i = 0; i < t.p.length; i++) if (t.c[i] >= from - 1 && t.c[i] <= to + 1) out.push([t.p[i][1], t.p[i][0]]);
  return out;
}

/** route stretches: base segments and the links between them */
function stretches(r: RouteFile) {
  const out: { from: number; to: number; seg: SegHit | null }[] = [];
  let at = 0;
  for (const s of r.segs) {
    if (s.from - at > 30) out.push({ from: at, to: s.from, seg: null });
    out.push({ from: s.from, to: s.to, seg: s });
    at = Math.max(at, s.to);
  }
  if (r.dist - at > 30) out.push({ from: at, to: r.dist, seg: null });
  return out;
}

// ------------------------------------------------------------------ map

function drawOverlay() {
  const items = showOnMap ? all.filter(r => under(r.path, focus) && matches(r)) : all.filter(r => r.path === selected);
  const feats: GeoJSON.Feature[] = [];
  let id = 0;
  for (const r of items) {
    if (ctx.segView && r.segs.length) {
      // "Base segments" view: the route drawn as its base segments, links thin and grey
      const t = traced(r);
      for (const s of stretches(r)) {
        const coords = slice(t, s.from, s.to);
        if (coords.length < 2) continue;
        feats.push({
          type: 'Feature', id: id++,
          properties: { path: r.path, name: r.name, col: s.seg ? segCol(s.seg) : LINK_COL, link: !s.seg, seg: s.seg ? `#${s.seg.n} ${s.seg.name}` : 'link' },
          geometry: { type: 'LineString', coordinates: coords },
        });
      }
    } else {
      const t = traced(r);
      feats.push({
        type: 'Feature', id: id++, properties: { path: r.path, name: label(r), col: nivCol(r.nivel), link: false, seg: '' },
        geometry: { type: 'LineString', coordinates: t.p.map(p => [p[1], p[0]]) },
      });
    }
  }
  setData(ctx.map, 'folders', { type: 'FeatureCollection', features: feats });
}

export function setSegView(on: boolean) {
  ctx.segView = on;
  localStorage.setItem(SEGVIEW_KEY, on ? '1' : '');
  document.querySelector('#segview')?.classList.toggle('on', on);
  drawOverlay();
  if (ctx.active) { ctx.syncMode(); ctx.drawActive(); }
}

// ------------------------------------------------------------------ list

function crumbs(path: string) {
  const parts = path ? path.split('/') : [];
  const links = [`<a data-crumb="">Routes</a>`, ...parts.map((p, i) => `<a data-crumb="${esc(parts.slice(0, i + 1).join('/'))}">${esc(pretty(p))}</a>`)];
  return links.join('<span class="sep">›</span>');
}

function folderRow(f: Folder, depth: number): string {
  const vis = q ? visibleCount(f) : f.count;
  if (q && !vis) return '';
  const isOpen = q ? true : open.has(f.path);
  const isBase = f.name === BASE_DIR;
  const head = f.path === '' ? '' : `
    <div class="fr${focus === f.path ? ' focus' : ''}${isBase ? ' base' : ''}" data-dir="${esc(f.path)}" style="--d:${depth - 1}" ${isBase ? 'title="The core segments the routes beside this folder are built from"' : ''}>
      <span class="tw">${isOpen ? '▾' : '▸'}</span>
      <svg class="fi" viewBox="0 0 24 24"><path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/></svg>
      <span class="fn">${esc(pretty(f.name))}</span>
      ${isBase ? '<span class="core">core</span>' : f.path === 'auto' ? '<span class="core auto" title="Routes found in the Terrain panel are saved here unless you pick another folder">found</span>' : ''}
      <span class="fc">${vis}</span>
      <button class="icon fz" data-zoom="${esc(f.path)}" title="Zoom the map to this folder">⤢</button>
    </div>`;
  if (!isOpen && f.path !== '') return head;
  const dirs = f.dirs.map(d => folderRow(d, depth + 1)).join('');
  const files = f.files.filter(matches).map(r => `
    <div class="rr${r.path === selected ? ' on' : ''}" data-path="${esc(r.path)}" style="--d:${depth}" title="${esc(r.path)}">
      <i class="dot" style="background:${nivCol(r.nivel)}" title="${esc(NIV_NAME[r.nivel] ?? '')}"></i>
      <div class="cm"><div class="cn">${esc(label(r))}</div>
      <div class="cs">${km(r.dist)}${r.gain ? ` · D+ ${mm(r.gain)}` : ''}${r.segs.length ? ` · ${r.segs.length} base segment${r.segs.length > 1 ? 's' : ''}` : ''}${r.base ? ` · in ${r.used_by.length} route${r.used_by.length === 1 ? '' : 's'}` : ''}</div></div>
    </div>`).join('');
  return head + `<div class="fk">${dirs}${files}</div>`;
}

function render() {
  if (!tree) return;
  const shown = q ? visibleCount(tree) : tree.count;
  $('#fo-count').textContent = q ? `${shown} of ${tree.count} routes` : `${tree.count} routes`;
  $('#fo-crumbs').innerHTML = crumbs(focus);
  const el = $('#fo-tree');
  el.innerHTML = tree.count ? folderRow(tree, 0) : '<div class="muted">No GPX files in the Routes folder yet.</div>';
  el.querySelectorAll<HTMLElement>('.fr').forEach(d => (d.onclick = () => {
    const p = d.dataset.dir!;
    // first click opens and focuses a folder; clicking the focused, open folder closes it
    if (open.has(p) && focus === p) open.delete(p); else open.add(p);
    focus = p;
    saveOpen();
    render();
  }));
  el.querySelectorAll<HTMLElement>('[data-zoom]').forEach(b => (b.onclick = e => { e.stopPropagation(); focus = b.dataset.zoom!; open.add(focus); saveOpen(); render(); zoomTo(focus); }));
  el.querySelectorAll<HTMLElement>('.rr').forEach(d => (d.onclick = () => select(d.dataset.path!)));
  $('#fo-crumbs').querySelectorAll<HTMLElement>('[data-crumb]').forEach(a => (a.onclick = () => { focus = a.dataset.crumb!; render(); zoomTo(focus); }));
  drawOverlay();
}

function zoomTo(folder: string) {
  const rs = all.filter(r => under(r.path, folder));
  if (!rs.length) return;
  const b = rs.reduce((b, r) => [Math.min(b[0], r.bbox[0]), Math.min(b[1], r.bbox[1]), Math.max(b[2], r.bbox[2]), Math.max(b[3], r.bbox[3])], [90, 180, -90, -180]);
  ctx.map.fitBounds([[b[1], b[0]], [b[3], b[2]]], { padding: 50, duration: 700, maxZoom: 14 });
}

// ------------------------------------------------------------------ detail card

/** chips + sequence for a route built from base segments (dashboard style) */
function composition(r: RouteFile) {
  if (!r.segs.length) return '';
  const st = stretches(r);
  const segM = r.segs.reduce((s, x) => s + (x.to - x.from), 0);
  const linkShare = 1 - segM / Math.max(1, r.dist);
  const chips = r.segs.map((s, k) => {
    const b = byPath.get(s.path);
    return `<button class="schip" data-k="${k}" style="border-left-color:${segCol(s)}" title="${esc(s.name)} · ${esc(NIV_NAME[b?.nivel ?? 0] ?? '')}${s.cover < 0.97 ? ` · the route follows ${Math.round(s.cover * 100)}% of it` : ''}">#${s.n}${s.cover < 0.97 ? `<small>${Math.round(s.cover * 100)}%</small>` : ''}</button>`;
  }).join('');
  let k = -1;
  const seq = st.map(x => {
    if (!x.seg) return `<li class="lg"><span class="d" style="background:${LINK_COL}"></span>link ${km(x.to - x.from)}</li>`;
    k = r.segs.indexOf(x.seg);
    return `<li data-k="${k}"><span class="d" style="background:${segCol(x.seg)}"></span><b>#${x.seg.n}</b> <span class="sn">${esc(x.seg.name)}</span> <span class="muted">· ${km(x.to - x.from)}</span><a class="go" data-open="${esc(x.seg.path)}" title="Open this base segment">↗</a></li>`;
  }).join('');
  return `
    ${linkShare > 0.3 ? `<div class="note">⚠ ${Math.round(linkShare * 100)}% of the distance is links between base segments</div>` : ''}
    <div class="lbl">Base segments · click to highlight</div>
    <div class="schips">${chips}</div>
    <div class="muted">${r.segs.length} base segments · ${km(segM)} on them · ${km(Math.max(0, r.dist - segM))} of links</div>
    <details ${r.segs.length <= 10 ? 'open' : ''}><summary>Sequence (${r.segs.length} base segments + links)</summary><ol class="seq">${seq}</ol></details>`;
}

function usedBy(r: RouteFile) {
  if (!r.base) return '';
  if (!r.used_by.length) return '<div class="lbl">Used in</div><div class="muted">No route in the folders beside base_segments uses this segment yet.</div>';
  return `<div class="lbl">Used in ${r.used_by.length} route${r.used_by.length > 1 ? 's' : ''}</div>
    <div class="uses">${r.used_by.map(p => { const u = byPath.get(p); return `<a data-open="${esc(p)}"><i class="dot" style="background:${nivCol(u?.nivel ?? 0)}"></i>${esc(u?.name ?? p)}<span class="muted"> · ${esc(pretty(folderOf(p).split('/').pop() ?? ''))}</span></a>`; }).join('')}</div>`;
}

export async function select(path: string) {
  const r = byPath.get(path);
  if (!r) return;
  selected = path;
  // open every folder on the way, so the selected route is visible in the tree
  const parts = path.split('/');
  for (let i = 1; i < parts.length; i++) open.add(parts.slice(0, i).join('/'));
  saveOpen();
  render();
  document.querySelector('#fo-tree .rr.on')?.scrollIntoView({ block: 'nearest' });
  try {
    const g = await api.routeFile(path);
    const res = await api.analyse(g.pts, g.ele);
    engineMs(res.ms);
    const bands: Band[] = r.segs.map(s => ({ from: s.from, to: s.to, n: s.n, name: s.name, col: segCol(s), path: s.path, cover: s.cover }));
    ctx.setActive({ name: label(r), sub: `Routes / ${parts.slice(0, -1).map(pretty).join(' / ')}`, track: res.track, source: 'folder', ref: path, bands });
    setData(ctx.map, 'pois', g.wpts.length ? {
      type: 'FeatureCollection', features: g.wpts.map(w => ({ type: 'Feature', properties: { name: w[2] }, geometry: { type: 'Point', coordinates: [w[1], w[0]] } })),
    } : null);
    const s = res.track.stats;
    $('#fo-detail').innerHTML = `<div class="card">
      <div class="ch"><span class="niv" style="background:${nivCol(s.nivel)}">${esc(NIV_NAME[s.nivel] ?? '')}</span><b>${esc(label(r))}</b><button class="icon cx" id="fo-close" title="Close (Esc)">✕</button></div>
      <div class="crumbs small">${crumbs(folderOf(path))}</div>
      <div class="stats4">
        <div><span>Distance</span><b>${km(s.dist)}</b></div><div><span>D+</span><b>${mm(s.gain)}</b></div>
        <div><span>D−</span><b>${mm(s.loss)}</b></div><div><span>Altitude</span><b>${Math.round(s.emin)}–${Math.round(s.emax)}</b></div>
      </div>
      ${composition(r)}
      ${usedBy(r)}
      ${s.ele_outside > 0.005 ? `<div class="note">${Math.round(s.ele_outside * 100)}% of this route has no elevation data: elevation there comes from the GPX file.</div>` : ''}
      ${r.desc ? `<details><summary>Description</summary><div class="desc">${esc(r.desc)}</div></details>` : ''}
      <div class="muted mono fl">${esc(r.file)} · ${r.points.toLocaleString('en')} points${g.wpts.length ? ` · ${g.wpts.length} waypoints` : ''}</div>
    </div>`;
    const det = $('#fo-detail');
    det.querySelectorAll<HTMLElement>('[data-crumb]').forEach(a => (a.onclick = () => { focus = a.dataset.crumb!; render(); zoomTo(focus); }));
    let hl: number | null = null;
    const highlight = (k: number | null) => {
      hl = k;
      det.querySelectorAll<HTMLElement>('.schip, .seq li[data-k]').forEach(c => c.classList.toggle('on', Number(c.dataset.k) === k));
      ctx.highlightBand(k);
    };
    det.querySelectorAll<HTMLElement>('.schip, .seq li[data-k]').forEach(c => (c.onclick = e => {
      if ((e.target as HTMLElement).closest('[data-open]')) return;
      const k = Number(c.dataset.k);
      highlight(hl === k ? null : k);
    }));
    det.querySelectorAll<HTMLElement>('[data-open]').forEach(a => (a.onclick = e => { e.stopPropagation(); select(a.dataset.open!); }));
    $('#fo-close').onclick = () => (ctx.active?.source === 'folder' && ctx.active.ref === selected ? ctx.clearActive() : closeCard());
  } catch (e) { toast(`${r.file}: ${(e as Error).message}`, 'error'); }
}

/** close the route card and unselect the route (the map overlay stays) */
function closeCard() {
  if (!selected && !$('#fo-detail').innerHTML) return;
  selected = '';
  $('#fo-detail').innerHTML = '';
  render();
}

// ------------------------------------------------------------------ load / init

async function load(keepView = false) {
  const t0 = performance.now();
  try {
    const res = await api.routesTree();
    tree = res.tree;
    rootPath = res.root;
    index();
    if (!findFolder(focus)) focus = '';
    $('#fo-root').textContent = rootPath.split('/').slice(-2).join('/');
    $('#fo-root').title = rootPath;
    render();
    if (!keepView) toast(`Routes folder: ${tree.count} routes in ${Math.round(performance.now() - t0)} ms`, 'ok');
  } catch (e) {
    $('#fo-tree').innerHTML = `<div class="err">Could not read the Routes folder: ${esc((e as Error).message)}</div>`;
  }
}

/** every folder path (for "save to") */
export function folderList(): string[] {
  const out: string[] = [];
  if (tree) walk(tree, f => { if (f.path) out.push(f.path); });
  return out;
}
/** read the Routes folder again (after saving files into it) */
export async function reloadFolders() { await load(true); }

export function routesSearch(s: string, go: (path: string) => void) {
  return all.filter(r => norm(`${label(r)} ${r.file}`).includes(s)).slice(0, 8)
    .map(r => ({ label: label(r), sub: `Routes / ${pretty(folderOf(r.path))}`, go: () => go(r.path) }));
}

export function folderRoutesVisible(on: boolean) {
  for (const l of ['folders', 'folders-case']) ctx.map.setLayoutProperty(l, 'visibility', on ? 'visible' : 'none');
  const b = document.querySelector<HTMLElement>('#segview');
  if (b) b.style.display = on ? '' : 'none';
}

export async function initFolders(root: HTMLElement) {
  root.innerHTML = `
    <div class="row">
      <input id="fo-q" type="search" placeholder="Filter by name, file or #segment…" />
      <button id="fo-refresh" class="icon" title="Read the Routes folder again">↻</button>
      <button id="fo-collapse" class="icon" title="Collapse all folders">⊟</button>
    </div>
    <div class="fo-meta"><span id="fo-count"></span><span id="fo-root" class="mono"></span></div>
    <div class="crumbs" id="fo-crumbs"></div>
    <label class="check"><input type="checkbox" id="fo-all" checked /> Show the open folder's routes on the map</label>
    <div class="nivleg">${[1, 2, 3, 4, 5].map(n => `<span><i class="dot" style="background:${nivCol(n)}"></i>${NIV_NAME[n]}</span>`).join('')}</div>
    <div id="fo-detail"></div>
    <div id="fo-tree" class="tree"><div class="muted">Reading the Routes folder… (the first read rates every route, a few seconds)</div></div>`;
  $<HTMLInputElement>('#fo-q').oninput = e => { q = norm((e.target as HTMLInputElement).value.trim()); render(); };
  $('#fo-refresh').onclick = () => load(true).then(() => toast(`Routes folder read again: ${tree?.count ?? 0} routes`, 'ok'));
  $('#fo-collapse').onclick = () => { open = new Set(['']); saveOpen(); render(); };
  $<HTMLInputElement>('#fo-all').onchange = e => { showOnMap = (e.target as HTMLInputElement).checked; drawOverlay(); };
  ctx.selectFolderRoute = p => select(p);
  // the card follows the active track: cleared (✕ in the profile, Esc) or replaced → card closes
  ctx.onActiveChange.push(a => { if (!a || a.source !== 'folder' || a.ref !== selected) closeCard(); });

  // top-right map button: routes as their base segments (the dashboard's "Só caminhos originais")
  const btn = document.createElement('button');
  btn.id = 'segview';
  btn.title = 'Show routes as their base segments: each segment in its difficulty colour, links in grey (B)';
  btn.innerHTML = '<svg viewBox="0 0 24 24"><path d="M3 17l5-6 4 3 4-7 5 8"/><circle cx="8" cy="11" r="1.6"/><circle cx="12" cy="14" r="1.6"/><circle cx="16" cy="7" r="1.6"/></svg><span>Base segments</span>';
  btn.onclick = () => setSegView(!ctx.segView);
  $('#mapwrap').append(btn);
  window.addEventListener('keydown', e => {
    if ((e.key === 'b' || e.key === 'B') && !(e.target as HTMLElement).matches('input, select, textarea') && !e.metaKey && !e.ctrlKey) setSegView(!ctx.segView);
  });
  ctx.segView = !!localStorage.getItem(SEGVIEW_KEY);
  btn.classList.toggle('on', ctx.segView);

  // hover: route name, and in the base segments view the segment under the cursor
  let hov: number | null = null;
  ctx.map.on('mousemove', 'folders', e => {
    const f = e.features?.[0];
    if (!f) return;
    if (hov != null) ctx.map.setFeatureState({ source: 'folders', id: hov }, { hover: false });
    hov = Number(f.id);
    ctx.map.setFeatureState({ source: 'folders', id: hov }, { hover: true });
    ctx.map.getCanvas().style.cursor = 'pointer';
    const t = $('#hovertip');
    const seg = String(f.properties?.seg ?? '');
    t.innerHTML = `${esc(f.properties?.name ?? '')}${seg ? `<br><b>${esc(seg)}</b>` : ''}<br><span class="muted">${esc(pretty(folderOf(String(f.properties?.path ?? ''))))}</span>`;
    t.style.display = 'block';
    t.style.left = e.point.x + 14 + 'px';
    t.style.top = e.point.y + 10 + 'px';
  });
  ctx.map.on('mouseleave', 'folders', () => {
    if (hov != null) ctx.map.setFeatureState({ source: 'folders', id: hov }, { hover: false });
    hov = null;
    ctx.map.getCanvas().style.cursor = ctx.tool === 'inspect' ? '' : 'crosshair';
    $('#hovertip').style.display = 'none';
  });
  await load(true);
}
