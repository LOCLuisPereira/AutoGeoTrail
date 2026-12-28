// Catalogue panel: the 223 routes of the Estrela dashboard, re-analysed by the engine.

import type { CatalogItem, LL } from './api';
import { api } from './api';
import { ctx } from './ctx';
import { setData } from './map';
import { $, GROUPS, NIV_COL, NIV_NAME, engineMs, esc, km, mm, pct, toast } from './util';

let grp = 'all';
let q = '';
let sort = 'n';
let showAll = true;
let selected = -1;
const lengths: number[] = [];

const pts = (c: CatalogItem): LL[] => { const p: LL[] = []; for (let i = 0; i < c.trace.length; i += 2) p.push([c.trace[i], c.trace[i + 1]]); return p; };

function hav(a: number, b: number, c: number, d: number) {
  const R = 6371000, r = Math.PI / 180, x = (c - a) * r, y = (d - b) * r;
  const h = Math.sin(x / 2) ** 2 + Math.cos(a * r) * Math.cos(c * r) * Math.sin(y / 2) ** 2;
  return 2 * R * Math.asin(Math.sqrt(h));
}

function filtered() {
  const qq = q.trim().toLowerCase();
  const list = ctx.catalog.map((c, i) => ({ c, i })).filter(({ c }) =>
    (grp === 'all' || c.grp === grp) &&
    (!qq || `${c.lbl} ${c.nome} ${c.localidade} ${c.tipo}`.toLowerCase().includes(qq)));
  const key: Record<string, (x: { c: CatalogItem; i: number }) => number> = {
    n: x => x.i, desn: x => -x.c.desn, incl: x => -x.c.incl, nivel: x => -x.c.nivel * 1e5 - x.c.desn, km: x => -lengths[x.i], kmasc: x => lengths[x.i],
  };
  return list.sort((a, b) => key[sort](a) - key[sort](b));
}

function drawOverlay() {
  const items = showAll ? filtered() : selected >= 0 ? [{ c: ctx.catalog[selected], i: selected }] : [];
  setData(ctx.map, 'catalog', {
    type: 'FeatureCollection',
    features: items.map(({ c, i }) => ({
      type: 'Feature', id: i, properties: { idx: i, col: NIV_COL[c.nivel] ?? '#888', name: `${c.lbl} · ${c.nome}` },
      geometry: { type: 'LineString', coordinates: pts(c).map(p => [p[1], p[0]]) },
    })),
  });
}

function renderList() {
  const list = filtered();
  $('#cat-count').textContent = `${list.length} routes`;
  const el = $('#cat-list');
  el.innerHTML = list.map(({ c, i }) => `
    <div class="ci${i === selected ? ' on' : ''}" data-i="${i}">
      <span class="cl" style="background:${NIV_COL[c.nivel]}">${esc(c.lbl)}</span>
      <div class="cm"><div class="cn">${esc(c.nome)}</div>
      <div class="cs">${km(lengths[i])} · D+ ${mm(c.desn)} · ${pct(c.incl, 1)} · ${esc(c.tipo)}</div></div>
    </div>`).join('');
  el.querySelectorAll<HTMLElement>('.ci').forEach(d => (d.onclick = () => select(Number(d.dataset.i))));
  drawOverlay();
}

export async function select(i: number) {
  const c = ctx.catalog[i];
  if (!c) return;
  selected = i;
  document.querySelectorAll('#cat-list .ci').forEach(d => d.classList.toggle('on', Number((d as HTMLElement).dataset.i) === i));
  const t0 = performance.now();
  try {
    const r = await api.analyse(pts(c));
    engineMs(r.ms);
    ctx.setActive({ name: `${c.lbl} · ${c.nome}`, sub: `${c.tipo} · ${c.localidade} · dashboard D+ ${c.desn} m`, track: r.track, source: 'catalog', ref: i });
  } catch (e) { toast(String(e), 'error'); return; }
  setData(ctx.map, 'pois', c.pois?.length ? {
    type: 'FeatureCollection', features: c.pois.map(p => ({ type: 'Feature', properties: { name: p[2] }, geometry: { type: 'Point', coordinates: [p[1], p[0]] } })),
  } : null);
  const det = $('#cat-detail');
  det.innerHTML = `<div class="card">
    <div class="ch"><span class="cl" style="background:${NIV_COL[c.nivel]}">${esc(c.lbl)}</span><b>${esc(c.nome)}</b><button class="icon cx" id="cat-close" title="Close (Esc)">✕</button></div>
    <div class="muted">${esc(NIV_NAME[c.nivel])} · ${esc(c.tipo)} · ${esc(c.localidade)} · ${esc(c.file)}</div>
    ${c.desc ? `<details><summary>Description</summary><div class="desc">${c.desc}</div></details>` : ''}
  </div>`;
  $('#cat-close').onclick = () => (ctx.active?.source === 'catalog' && ctx.active.ref === i ? ctx.clearActive() : closeCard());
  if (!showAll) drawOverlay();
  console.debug('catalog select', i, Math.round(performance.now() - t0), 'ms');
}

function closeCard() {
  if (selected < 0 && !$('#cat-detail').innerHTML) return;
  selected = -1;
  $('#cat-detail').innerHTML = '';
  document.querySelectorAll('#cat-list .ci.on').forEach(d => d.classList.remove('on'));
  if (!showAll) drawOverlay();
}

export function initCatalog(root: HTMLElement) {
  ctx.onActiveChange.push(a => { if (!a || a.source !== 'catalog' || a.ref !== selected) closeCard(); });
  ctx.catalog.forEach((c, i) => {
    let d = 0;
    for (let k = 2; k < c.trace.length; k += 2) d += hav(c.trace[k - 2], c.trace[k - 1], c.trace[k], c.trace[k + 1]);
    lengths[i] = d;
  });
  const counts = Object.fromEntries(GROUPS.map(g => [g.id, g.id === 'all' ? ctx.catalog.length : ctx.catalog.filter(c => c.grp === g.id).length]));
  root.innerHTML = `
    <div class="fo-meta"><span>Serra da Estrela dashboard</span><span id="cat-count"></span></div>
    <div class="chips" id="cat-grp">${GROUPS.map(g => `<button data-g="${g.id}" class="${g.id === grp ? 'on' : ''}">${g.label} <i>${counts[g.id]}</i></button>`).join('')}</div>
    <div class="row">
      <input id="cat-q" type="search" placeholder="Filter by name, village, type…" />
      <select id="cat-sort" title="Sort">
        <option value="n">Dashboard order</option><option value="desn">Most D+</option><option value="incl">Steepest</option>
        <option value="nivel">Hardest</option><option value="km">Longest</option><option value="kmasc">Shortest</option>
      </select>
    </div>
    <label class="check"><input type="checkbox" id="cat-all" checked /> Show filtered routes on the map</label>
    <div id="cat-detail"></div>
    <div id="cat-list" class="list"></div>`;
  root.querySelectorAll<HTMLButtonElement>('#cat-grp button').forEach(b => (b.onclick = () => {
    grp = b.dataset.g!;
    root.querySelectorAll('#cat-grp button').forEach(x => x.classList.toggle('on', x === b));
    renderList();
  }));
  $<HTMLInputElement>('#cat-q').oninput = e => { q = (e.target as HTMLInputElement).value; renderList(); };
  $<HTMLSelectElement>('#cat-sort').onchange = e => { sort = (e.target as HTMLSelectElement).value; renderList(); };
  $<HTMLInputElement>('#cat-all').onchange = e => { showAll = (e.target as HTMLInputElement).checked; drawOverlay(); };
  ctx.selectCatalog = i => select(i);
  renderList();

  // hover highlight on the catalogue layer
  let hov: number | null = null;
  ctx.map.on('mousemove', 'catalog', e => {
    const f = e.features?.[0];
    if (!f) return;
    if (hov != null) ctx.map.setFeatureState({ source: 'catalog', id: hov }, { hover: false });
    hov = Number(f.id);
    ctx.map.setFeatureState({ source: 'catalog', id: hov }, { hover: true });
    ctx.map.getCanvas().style.cursor = 'pointer';
    const t = $('#hovertip');
    t.textContent = String(f.properties?.name ?? '');
    t.style.display = 'block';
    t.style.left = e.point.x + 14 + 'px';
    t.style.top = e.point.y + 10 + 'px';
  });
  ctx.map.on('mouseleave', 'catalog', () => {
    if (hov != null) ctx.map.setFeatureState({ source: 'catalog', id: hov }, { hover: false });
    hov = null;
    ctx.map.getCanvas().style.cursor = ctx.tool === 'inspect' ? '' : 'crosshair';
    $('#hovertip').style.display = 'none';
  });
}

export function catalogPoints(i: number) { return pts(ctx.catalog[i]); }
