import 'maplibre-gl/dist/maplibre-gl.css';
import './styles.css';

import { DESKTOP, api, waitReady } from './api';
import { clearAnalysis, currentAnalyseTool, initAnalyse, selectAnalyseTool } from './analyse';
import { initMapTools, initPanelToggle, panelOpen, setPanel, toggle3d } from './maptools';
import { initCatalog, select as selectCatalog } from './catalog';
import { ctx } from './ctx';
import { initDesign, undo } from './design';
import { initFiles } from './files';
import { folderRoutesVisible, initFolders, routesSearch, select as selectFolderRoute } from './folders';
import { addAppLayers, createMap, setData } from './map';
import { initNetwork } from './network';
import { initWorld, worldPlaces } from './world';
import { $, $$, esc, km, toast } from './util';

let tab = 'catalog';

function setTab(t: string) {
  tab = t;
  $$('#rail button').forEach(b => b.classList.toggle('on', b.dataset.tab === t));
  $$('#panel .tab').forEach(s => s.classList.toggle('on', s.id === `tab-${t}`));
  if (t === 'design') ctx.setTool('design', 'Click the map to add waypoints');
  else if (t === 'analyse') selectAnalyseTool(currentAnalyseTool);
  else ctx.setTool('inspect');
  ctx.closePopup();
}

// Routes tab: the Routes folder as a tree (default) or the Estrela dashboard catalogue
let routesView = (localStorage.getItem('ag.routes.view') as 'folders' | 'catalog') ?? 'folders';

function setRoutesView(v: 'folders' | 'catalog') {
  routesView = v;
  localStorage.setItem('ag.routes.view', v);
  $$('#rt-view button').forEach(b => b.classList.toggle('on', b.dataset.v === v));
  $('#rt-folders').hidden = v !== 'folders';
  $('#rt-catalog').hidden = v !== 'catalog';
  folderRoutesVisible(v === 'folders');
  ctx.map.setLayoutProperty('catalog', 'visibility', v === 'catalog' ? 'visible' : 'none');
}

function initRoutesTab(root: HTMLElement) {
  root.innerHTML = `
    <h2>Routes</h2>
    <div class="seg" id="rt-view"><button data-v="folders">Folders</button><button data-v="catalog">Catalogue</button></div>
    <div id="rt-folders"></div>
    <div id="rt-catalog"></div>`;
  $$('#rt-view button').forEach(b => (b.onclick = () => setRoutesView(b.dataset.v as 'folders' | 'catalog')));
  initCatalog($('#rt-catalog'));
  const selCat = ctx.selectCatalog;
  ctx.selectCatalog = i => { setRoutesView('catalog'); selCat(i); };
  initFolders($('#rt-folders'));
  setRoutesView(routesView);
}

function initSearch() {
  const q = $<HTMLInputElement>('#q');
  const res = $('#qres');
  let items: { label: string; sub: string; go: () => void; world?: boolean }[] = [];
  let sel = 0;
  let geoTimer = 0;
  let geoSeq = 0;
  const norm = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const render = () => {
    let head = false;
    res.innerHTML = items.map((it, i) => {
      const h = it.world && !head ? ((head = true), '<div class="qh">Places worldwide</div>') : '';
      return `${h}<div class="qi${i === sel ? ' on' : ''}" data-i="${i}"><b>${esc(it.label)}</b><span>${esc(it.sub)}</span></div>`;
    }).join('');
    res.style.display = items.length ? 'block' : 'none';
    res.querySelectorAll<HTMLElement>('.qi').forEach(d => (d.onmousedown = e => { e.preventDefault(); pick(Number(d.dataset.i)); }));
  };
  const pick = (i: number) => { items[i]?.go(); q.blur(); res.style.display = 'none'; };
  q.oninput = () => {
    const s = norm(q.value.trim());
    sel = 0;
    if (s.length < 2) { items = []; render(); return; }
    const pl = ctx.places.filter(p => norm(p.name).includes(s)).sort((a, b) => Number(norm(b.name).startsWith(s)) - Number(norm(a.name).startsWith(s)) || (a.kind === 'peak' ? -1 : 1)).slice(0, 8)
      .map(p => ({ label: p.name, sub: `${p.kind}${p.ele ? ' · ' + p.ele + ' m' : ''}`, go: () => ctx.map.flyTo({ center: [p.lon, p.lat], zoom: p.kind === 'peak' ? 14 : 13.5, duration: 900 }) }));
    const cat = ctx.catalog.map((c, i) => ({ c, i })).filter(({ c }) => norm(`${c.lbl} ${c.nome}`).includes(s)).slice(0, 8)
      .map(({ c, i }) => ({ label: `${c.lbl} · ${c.nome}`, sub: `catalogue · ${c.tipo}`, go: () => { setTab('catalog'); setRoutesView('catalog'); selectCatalog(i); } }));
    const m = s.match(/^(-?\d+(?:\.\d+)?)[,\s]+(-?\d+(?:\.\d+)?)$/);
    const coord = m ? [{ label: `${m[1]}, ${m[2]}`, sub: 'coordinates', go: () => { const la = +m[1], lo = +m[2]; ctx.map.flyTo({ center: [lo, la], zoom: 15 }); ctx.inspect([la, lo]); } }] : [];
    const rf = routesSearch(s, p => { setTab('catalog'); setRoutesView('folders'); selectFolderRoute(p); });
    items = [...coord, ...pl, ...rf, ...cat];
    render();
    // anywhere in the world (OpenStreetMap, via the engine), after a short pause in typing
    clearTimeout(geoTimer);
    const seq = ++geoSeq;
    const raw = q.value.trim();
    if (coord.length || raw.length < 3) return;
    geoTimer = window.setTimeout(async () => {
      const w = await worldPlaces(raw);
      if (seq !== geoSeq) return;
      const local = new Set(items.map(i => norm(i.label)));
      const extra = w.filter(p => !local.has(norm(p.name))).slice(0, 6).map(p => ({
        label: p.name, sub: [p.kind.replace(/_/g, ' '), p.sub].filter(Boolean).join(' · '), world: true,
        go: () => {
          const e = p.extent;
          if (e && e.length === 4 && Math.abs(e[2] - e[0]) > 0.005) ctx.map.fitBounds([[e[0], e[3]], [e[2], e[1]]], { padding: 40, duration: 1200, maxZoom: 14 });
          else ctx.map.flyTo({ center: [p.lon, p.lat], zoom: p.kind === 'peak' ? 14 : 13, duration: 1200 });
        },
      }));
      items = [...items, ...extra];
      if (document.activeElement === q) render();
    }, 350);
  };
  q.onkeydown = e => {
    if (e.key === 'ArrowDown') { sel = Math.min(items.length - 1, sel + 1); render(); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { sel = Math.max(0, sel - 1); render(); e.preventDefault(); }
    else if (e.key === 'Enter') pick(sel);
    else if (e.key === 'Escape') { q.value = ''; items = []; render(); q.blur(); }
  };
  q.onblur = () => setTimeout(() => (res.style.display = 'none'), 150);
}

function initAbout(root: HTMLElement) {
  const m = ctx.meta;
  root.innerHTML = `
    <h2>AutoGeo</h2>
    <p>Desktop geo analysis for mountain routes, anywhere in the world. The Rust engine loads a data pack (OSM network, elevation model, the Estrela route catalogue) and answers in milliseconds; outside it, it loads OpenStreetMap paths and AWS elevation for the area you look at.</p>
    <div class="kv">
      <span>Area</span><b>${esc(m.name)}</b><span>Data pack</span><b>${esc(m.created)}</b>
      <span>Graph</span><b>${m.summary.nodes.toLocaleString('en')} nodes · ${m.summary.ways.toLocaleString('en')} ways</b>
      <span>Catalogue</span><b>${m.catalog} routes</b><span>Engine load</span><b>${m.load_ms} ms</b>
      <span>Mode</span><b>${DESKTOP ? 'desktop app' : 'browser'}</b><span>Version</span><b>${esc(m.version)}</b>
    </div>
    <div class="lbl">Shortcuts</div>
    <div class="kv keys">
      <span><kbd>1</kbd>–<kbd>6</kbd></span><b>panels</b><span><kbd>/</kbd></span><b>search</b>
      <span><kbd>T</kbd></span><b>3D terrain</b><span><kbd>P</kbd></span><b>collapse profile</b>
      <span><kbd>[</kbd> or <kbd>‹</kbd></span><b>hide / show side panel</b><span><kbd>⌘/Ctrl Z</kbd></span><b>undo waypoint</b>
      <span><kbd>Esc</kbd></span><b>clear route / results</b>
    </div>
    <div class="lbl">Data</div>
    <p class="muted">Map data © OpenStreetMap contributors (ODbL). Elevation: AWS Terrain Tiles (Mapzen, z14). Basemaps: OpenTopoMap, OpenStreetMap, Esri World Imagery (online). 3D terrain, hillshade and the elevation overlays are computed by the engine from the same tiles, everywhere.</p>
    <p class="muted">Data dir: ${esc(m.data_dir)}</p>`;
}

function keys() {
  window.addEventListener('keydown', e => {
    const tgt = e.target as HTMLElement;
    if (tgt.matches('input, select, textarea')) return;
    if ((e.metaKey || e.ctrlKey) && e.key === 'z') { undo(); e.preventDefault(); return; }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const tabs = ['catalog', 'design', 'analyse', 'network', 'files', 'about'];
    if (/^[1-6]$/.test(e.key)) setTab(tabs[Number(e.key) - 1]);
    else if (e.key === '/') { $('#q').focus(); e.preventDefault(); }
    else if (e.key === 't' || e.key === 'T') toggle3d();
    else if (e.key === 'p' || e.key === 'P') ctx.toggleDrawer();
    else if (e.key === '[') setPanel(!panelOpen());
    else if (e.key === 'Escape') { ctx.closePopup(); if (tab === 'analyse') clearAnalysis(); else ctx.clearActive(); setData(ctx.map, 'pois', null); }
  });
}

async function boot() {
  const meta = await waitReady(n => { if (n === 8) $('#loading-msg').textContent = 'Loading the data pack…'; if (n === 80) $('#loading-msg').textContent = 'Still waiting for the engine — is the server running? (scripts/server.sh)'; });
  ctx.meta = meta;
  const [catalog, places, park] = await Promise.all([api.catalog(), api.places(), api.park()]);
  ctx.catalog = catalog;
  ctx.places = places;
  ctx.map = createMap($('#map'), meta);
  if (import.meta.env.DEV) (window as any).__ag = { ctx };
  ctx.initDrawer();
  ctx.map.on('load', () => {
    addAppLayers(ctx.map);
    initMapTools();
    initPanelToggle();
    setData(ctx.map, 'park', park);
    ctx.bindMap();
    initRoutesTab($('#tab-catalog'));
    initDesign($('#tab-design'));
    initAnalyse($('#tab-analyse'));
    initNetwork($('#tab-network'));
    initWorld();
    initFiles($('#tab-files'));
    initAbout($('#tab-about'));
    initSearch();
    keys();
    setTab('catalog');
    $('#loading').classList.add('gone');
    $('#area').textContent = `${meta.name} · ${meta.catalog} routes · ${km(meta.summary.by_class.reduce((s, c) => s + c.km * 1000, 0))} of ways`;
  });
  ctx.map.on('error', e => {
    const msg = String((e as any)?.error?.message ?? '');
    if (msg && !/tile|Failed to fetch|AJAXError/i.test(msg)) console.warn(msg);
  });
  // clicking the active tab hides/shows the side panel; any tab re-opens it
  $$('#rail button').forEach(b => (b.onclick = () => {
    if (b.dataset.tab === tab && panelOpen()) setPanel(false);
    else { setTab(b.dataset.tab!); if (!panelOpen()) setPanel(true); }
  }));
  // handle for debugging and the headless UI tests
  (window as unknown as { autogeo: typeof ctx }).autogeo = ctx;
  window.addEventListener('autogeo:tab', e => setTab((e as CustomEvent).detail));
}

boot().catch(e => { toast(String(e), 'error', 10000); $('#loading-msg').textContent = `Failed to start: ${e}`; });
