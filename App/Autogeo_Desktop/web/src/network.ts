// Network panel: every mapped path / track / road, coloured by surface, SAC difficulty,
// waymarking or by how much of it the catalogue already uses; marked-route browser.

import type { Relation } from './api';
import { api } from './api';
import { ctx } from './ctx';
import { type NetworkMode, setData, setNetworkMode } from './map';
import { $, SURF_COL, bboxOf, esc, toast } from './util';

/** network shown (other modules ask before drawing the world layer) */
export const networkOn = () => st.on;

const st = { on: true, loaded: false, mode: 'surface' as NetworkMode, classes: [true, true, true, false], rels: [] as Relation[], relSel: -1 };

const MODE_LEGEND: Record<NetworkMode, [string, string][]> = {
  surface: [['Trail / footpath', SURF_COL[0]], ['Dirt track', SURF_COL[1]], ['Minor road', '#64748B'], ['Major road', '#1E293B']],
  sac: [['no SAC tag', '#94a3b8'], ['T1 hiking', '#22c55e'], ['T2 mountain', '#eab308'], ['T3 demanding', '#f97316'], ['T4 alpine', '#dc2626'], ['T5+', '#7e22ce']],
  official: [['Waymarked (PR / GR / …)', '#dc2626'], ['Not waymarked', '#94a3b8']],
  unexplored: [['Unused by the catalogue', '#e11d48'], ['Partly used', '#f59b0b'], ['Used', '#16a34a']],
};

async function ensureLoaded() {
  if (st.loaded) return;
  st.loaded = true;
  $('#nw-status').textContent = 'loading network…';
  const t0 = performance.now();
  try {
    const fc = await api.network();
    setData(ctx.map, 'network', fc);
    $('#nw-status').textContent = `${fc.features.length.toLocaleString('en')} ways loaded in ${Math.round(performance.now() - t0)} ms`;
  } catch (e) { st.loaded = false; toast(String(e), 'error'); }
}

function apply() {
  const vis = st.on ? 'visible' : 'none';
  for (const l of ['network', 'network-casing', 'world', 'world-casing']) ctx.map.setLayoutProperty(l, 'visibility', vis);
  setNetworkMode(ctx.map, st.mode, st.classes);
  $('#nw-legend').innerHTML = MODE_LEGEND[st.mode].map(([l, c]) => `<span><i style="background:${c}"></i>${l}</span>`).join('');
  if (st.on) ensureLoaded();
}

function renderRels(q = '') {
  const qq = q.toLowerCase();
  const list = st.rels.filter(r => !qq || `${r.ref} ${r.name}`.toLowerCase().includes(qq)).sort((a, b) => b.km - a.km);
  $('#nw-rels').innerHTML = list.map(r => `<div class="ci${r.i === st.relSel ? ' on' : ''}" data-i="${r.i}"><span class="cl ref">${esc(r.ref || '—')}</span>
    <div class="cm"><div class="cn">${esc(r.name || r.ref)}</div><div class="cs">${r.km} km mapped · ${esc(r.network || 'route')}</div></div></div>`).join('');
  document.querySelectorAll<HTMLElement>('#nw-rels .ci').forEach(d => (d.onclick = () => showRel(Number(d.dataset.i))));
}

async function showRel(i: number) {
  st.relSel = st.relSel === i ? -1 : i;
  document.querySelectorAll('#nw-rels .ci').forEach(d => d.classList.toggle('on', Number((d as HTMLElement).dataset.i) === st.relSel));
  if (st.relSel < 0) { setData(ctx.map, 'relation', null); return; }
  const f = await api.relation(i);
  setData(ctx.map, 'relation', f);
  const pts = (f.geometry as GeoJSON.MultiLineString).coordinates.flat().map(c => [c[1], c[0]] as [number, number]);
  if (pts.length) ctx.map.fitBounds(bboxOf(pts), { padding: 60, duration: 600 });
}

export async function initNetwork(root: HTMLElement) {
  const m = ctx.meta.summary;
  root.innerHTML = `
    <h2>Path network</h2>
    <label class="check"><input type="checkbox" id="nw-on" checked /> Show the OSM path network (zoom 10+)</label>
    <div class="muted" id="nw-status"></div>
    <div class="lbl">Colour by</div>
    <div class="seg" id="nw-mode"><button data-m="surface" class="on">Surface</button><button data-m="sac">Difficulty</button><button data-m="official">Marked</button><button data-m="unexplored">Unexplored</button></div>
    <div class="legend-inline" id="nw-legend"></div>
    <div class="lbl">Show</div>
    ${['Trails', 'Dirt tracks', 'Minor roads', 'Major roads'].map((l, i) => `<label class="check"><input type="checkbox" data-c="${i}" ${st.classes[i] ? 'checked' : ''}/> ${l}</label>`).join('')}
    <div class="lbl">Network in the data pack</div>
    <table class="tbl"><tr><th></th><th>km</th><th>not in catalogue</th></tr>
      ${m.by_class.map(c => `<tr><td>${esc(c.class)}</td><td>${c.km.toLocaleString('en')}</td><td>${c.unexplored_km.toLocaleString('en')}</td></tr>`).join('')}
      <tr><td>waymarked</td><td>${m.official_km.toLocaleString('en')}</td><td></td></tr></table>
    <p class="muted">Hover a way for its details; with the Inspect tool, double-click it for the full report. “Unexplored” shows which paths no catalogue route uses yet — the designer can prefer those.</p>
    <div class="lbl">Marked routes (${m.relations})</div>
    <input id="nw-q" type="search" class="full" placeholder="Filter PR / GR routes…" />
    <div id="nw-rels" class="list"></div>`;
  root.querySelector<HTMLInputElement>('#nw-on')!.onchange = e => { st.on = (e.target as HTMLInputElement).checked; apply(); };
  root.querySelectorAll<HTMLButtonElement>('#nw-mode button').forEach(b => (b.onclick = () => {
    st.mode = b.dataset.m as NetworkMode;
    root.querySelectorAll('#nw-mode button').forEach(x => x.classList.toggle('on', x === b));
    apply();
  }));
  root.querySelectorAll<HTMLInputElement>('[data-c]').forEach(c => (c.onchange = () => { st.classes[Number(c.dataset.c)] = c.checked; apply(); }));
  $<HTMLInputElement>('#nw-q').oninput = e => renderRels((e.target as HTMLInputElement).value);
  apply();
  st.rels = await api.relations();
  renderRels();

  // hover tooltip on the network
  let hov: number | null = null;
  const tip = $('#hovertip');
  const SAC = ['', 'T1', 'T2', 'T3', 'T4', 'T5', 'T6'];
  const CLS = ['trail', 'dirt track', 'minor road', 'major road'];
  for (const layer of ['network', 'world']) {
  ctx.map.on('mousemove', layer, e => {
    if (ctx.map.queryRenderedFeatures(e.point, { layers: ['catalog', 'folders'] }).length) return;
    const f = e.features?.[0];
    if (!f) return;
    if (hov != null) ctx.map.setFeatureState({ source: layer, id: hov }, { hover: false });
    hov = Number(f.id);
    ctx.map.setFeatureState({ source: layer, id: hov }, { hover: true });
    const p = f.properties as Record<string, any>;
    tip.innerHTML = `<b>${esc(p.n || p.h)}</b> · ${CLS[p.c]}${p.s ? ` · ${SAC[p.s]}` : ''}${p.r ? `<br>${esc(p.r)}` : ''}${layer === 'network' ? `<br><span class="muted">${Math.round(p.v * 100)}% used by catalogue</span>` : ''}`;
    tip.style.display = 'block';
    tip.style.left = e.point.x + 14 + 'px';
    tip.style.top = e.point.y + 10 + 'px';
  });
  ctx.map.on('mouseleave', layer, () => {
    if (hov != null) ctx.map.setFeatureState({ source: layer, id: hov }, { hover: false });
    hov = null;
    tip.style.display = 'none';
  });
  }
}
