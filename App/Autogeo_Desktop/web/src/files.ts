// Files panel: import GPX / GeoJSON for analysis, saved designer routes, exports.

import type { Track } from './api';
import { api } from './api';
import { ctx } from './ctx';
import { loadRoute, loadSaved, storeSaved } from './design';
import { exportTrack, parseAny, pickFiles } from './gpx';
import { $, engineMs, esc, km, mm, toast } from './util';

const imported: { name: string; track: Track }[] = [];

async function importFiles(files: [string, string][]) {
  let n = 0;
  for (const [name, text] of files) {
    try {
      for (const t of parseAny(name, text)) {
        const r = await api.analyse(t.pts, t.ele);
        engineMs(r.ms);
        imported.unshift({ name: t.name, track: r.track });
        n++;
      }
    } catch (e) { toast(`${name}: ${(e as Error).message}`, 'error'); }
  }
  if (n) {
    toast(`Imported ${n} track${n > 1 ? 's' : ''}`, 'ok');
    renderImported();
    show(0);
  }
}

function show(i: number) {
  const t = imported[i];
  ctx.setActive({ name: t.name, sub: 'imported', track: t.track, source: 'import' });
}

function renderImported() {
  $('#fi-imp').innerHTML = imported.length ? imported.map((t, i) => `<div class="ci" data-i="${i}"><span class="cl ref">GPX</span>
    <div class="cm"><div class="cn">${esc(t.name)}</div><div class="cs">${km(t.track.stats.dist)} · D+ ${mm(t.track.stats.gain)} · ${t.track.stats.vk || ''}</div></div>
    <button class="icon" data-x="${i}" title="Remove">✕</button></div>`).join('') : '<div class="muted">Nothing imported yet. Drop GPX files anywhere on the window.</div>';
  document.querySelectorAll<HTMLElement>('#fi-imp .ci').forEach(d => (d.onclick = () => show(Number(d.dataset.i))));
  document.querySelectorAll<HTMLElement>('#fi-imp [data-x]').forEach(b => (b.onclick = e => { e.stopPropagation(); imported.splice(Number(b.dataset.x), 1); renderImported(); }));
}

function renderSaved() {
  const all = loadSaved();
  $('#fi-saved').innerHTML = all.length ? all.map(r => `<div class="ci" data-id="${r.id}"><span class="cl ref">★</span>
    <div class="cm"><div class="cn">${esc(r.name)}</div><div class="cs">${km(r.dist)} · D+ ${mm(r.gain)} · ${r.waypoints.length} pts · ${new Date(r.created).toLocaleDateString()}</div></div>
    <button class="icon" data-del="${r.id}" title="Delete">✕</button></div>`).join('') : '<div class="muted">Routes you save in the designer appear here.</div>';
  document.querySelectorAll<HTMLElement>('#fi-saved .ci').forEach(d => (d.onclick = () => {
    const r = loadSaved().find(x => x.id === d.dataset.id);
    if (r) { loadRoute(r); window.dispatchEvent(new CustomEvent('autogeo:tab', { detail: 'design' })); }
  }));
  document.querySelectorAll<HTMLElement>('#fi-saved [data-del]').forEach(b => (b.onclick = e => {
    e.stopPropagation();
    const r = loadSaved().find(x => x.id === b.dataset.del);
    if (r && confirm(`Delete saved route “${r.name}”?`)) { storeSaved(loadSaved().filter(x => x.id !== r.id)); renderSaved(); }
  }));
}

export function initFiles(root: HTMLElement) {
  root.innerHTML = `
    <h2>Files</h2>
    <div class="btns"><button id="fi-open" class="primary">Import GPX / GeoJSON…</button></div>
    <p class="muted">Imported tracks are analysed by the engine: elevation from the DEM, grades, surface matched to the OSM network, marked routes used, VK check.</p>
    <div class="lbl">Imported</div><div id="fi-imp" class="list"></div>
    <div class="lbl">Saved routes</div><div id="fi-saved" class="list"></div>
    <div class="btns"><button id="fi-exp-all">Export saved routes (JSON)</button><button id="fi-imp-all">Import saved routes…</button></div>
    <div class="lbl">Active track</div>
    <div class="btns"><button id="fi-gpx">Export GPX</button><button id="fi-gj">Export GeoJSON</button></div>`;
  $('#fi-open').onclick = async () => importFiles(await pickFiles());
  $('#fi-gpx').onclick = () => ctx.active ? exportTrack(ctx.active.name, ctx.active.track, 'gpx') : toast('No active track');
  $('#fi-gj').onclick = () => ctx.active ? exportTrack(ctx.active.name, ctx.active.track, 'geojson') : toast('No active track');
  $('#fi-exp-all').onclick = async () => {
    const { saveText } = await import('./gpx');
    saveText('autogeo-routes.json', JSON.stringify(loadSaved(), null, 1), 'json');
  };
  $('#fi-imp-all').onclick = async () => {
    const f = await pickFiles();
    try {
      const add = f.flatMap(([, t]) => JSON.parse(t)).filter((r: any) => Array.isArray(r?.waypoints));
      const all = loadSaved();
      const ids = new Set(all.map(r => r.id));
      storeSaved([...add.filter((r: any) => !ids.has(r.id)), ...all]);
      renderSaved();
      toast(`Imported ${add.length} saved routes`, 'ok');
    } catch (e) { toast(`Not an AutoGeo routes file: ${(e as Error).message}`, 'error'); }
  };
  window.addEventListener('autogeo:saved', renderSaved);
  // drag & drop anywhere
  window.addEventListener('dragover', e => { e.preventDefault(); document.body.classList.add('dropping'); });
  window.addEventListener('dragleave', e => { if (!e.relatedTarget) document.body.classList.remove('dropping'); });
  window.addEventListener('drop', async e => {
    e.preventDefault();
    document.body.classList.remove('dropping');
    const fs = [...(e.dataTransfer?.files ?? [])];
    if (fs.length) importFiles(await Promise.all(fs.map(async f => [f.name, await f.text()] as [string, string])));
  });
  renderImported();
  renderSaved();
}
