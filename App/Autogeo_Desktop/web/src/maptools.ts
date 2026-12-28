// Floating "Map" box (like the stars dashboard): basemap, relief, 3D, exaggeration,
// tilt and rotation, all kept in sync with the map and remembered between sessions.

import { ctx } from './ctx';
import { BASEMAPS, setBasemap } from './map';
import { $ } from './util';

const KEY = 'autogeo.maptools.v1';
const st = {
  base: 'topo',
  relief: true,
  shade: 0.45,
  three: true,
  exag: 1.5,
  pitch: 60,
  min: false,
};
const save = () => localStorage.setItem(KEY, JSON.stringify(st));

function applyTerrain() {
  const m = ctx.map;
  m.setTerrain(st.three ? { source: 'dem', exaggeration: st.exag } : null);
  $('#mt-3d').classList.toggle('on', st.three);
}

export function toggle3d(on = !st.three) {
  st.three = on;
  applyTerrain();
  ctx.map.easeTo({ pitch: on ? Math.max(st.pitch, 45) : 0, duration: 700 });
  save();
}

export function initMapTools() {
  try { Object.assign(st, JSON.parse(localStorage.getItem(KEY) ?? '{}')); } catch { /* defaults */ }
  const box = $('#maptools');
  const bases = Object.entries(BASEMAPS).map(([k, b]) => `<button data-b="${k}">${b ? ({ topo: 'Topo', osm: 'Streets', sat: 'Satellite' } as Record<string, string>)[k] ?? b.label : 'None'}</button>`).join('');
  box.innerHTML = `
    <div class="mth" id="mt-h"><span>Map</span><span class="spacer"></span><i id="mt-chev">▾</i></div>
    <div class="mtb">
      <div class="seg full" id="mt-base">${bases}</div>
      <div class="seg full"><button id="mt-3d">3D</button><button id="mt-relief">Relief</button><button id="mt-north" title="Reset rotation">North ↑</button></div>
      <label class="mtl">Terrain exaggeration <b id="mt-exv"></b></label><input id="mt-ex" type="range" min="1" max="3" step="0.1">
      <label class="mtl">Tilt <b id="mt-ptv"></b></label><input id="mt-pt" type="range" min="0" max="85" step="1">
      <label class="mtl">Rotation <b id="mt-brv"></b></label><input id="mt-br" type="range" min="-180" max="180" step="1">
      <label class="mtl">Relief shading <b id="mt-shv"></b></label><input id="mt-sh" type="range" min="0" max="1" step="0.05">
      <div class="hint">Rotate / tilt: right-drag, Ctrl + drag, or two fingers. <kbd>T</kbd> toggles 3D.</div>
    </div>`;
  const m = ctx.map;
  const ex = $<HTMLInputElement>('#mt-ex'), pt = $<HTMLInputElement>('#mt-pt'), br = $<HTMLInputElement>('#mt-br'), sh = $<HTMLInputElement>('#mt-sh');
  const syncBase = () => box.querySelectorAll<HTMLElement>('#mt-base button').forEach(b => b.classList.toggle('on', b.dataset.b === st.base));
  const syncRelief = () => {
    $('#mt-relief').classList.toggle('on', st.relief);
    m.setLayoutProperty('hillshade', 'visibility', st.relief ? 'visible' : 'none');
    m.setPaintProperty('hillshade', 'hillshade-exaggeration', st.shade);
    sh.value = String(st.shade); $('#mt-shv').textContent = Math.round(st.shade * 100) + '%';
  };
  const syncView = () => {
    const p = Math.round(m.getPitch()), b = Math.round(m.getBearing());
    pt.value = String(p); $('#mt-ptv').textContent = p + '°';
    br.value = String(b); $('#mt-brv').textContent = b + '°';
  };
  const setMin = (v: boolean) => { st.min = v; box.classList.toggle('min', v); $('#mt-chev').textContent = v ? '▸' : '▾'; save(); };

  // initial state
  if (!BASEMAPS[st.base] && st.base !== 'none') st.base = 'topo';
  setBasemap(m, st.base); syncBase();
  syncRelief();
  ex.value = String(st.exag); $('#mt-exv').textContent = st.exag.toFixed(1) + '×';
  applyTerrain();
  if (st.three) m.jumpTo({ pitch: st.pitch });
  syncView();
  setMin(st.min);

  $('#mt-h').onclick = () => setMin(!st.min);
  box.querySelectorAll<HTMLButtonElement>('#mt-base button').forEach(b => (b.onclick = () => { st.base = b.dataset.b!; setBasemap(m, st.base); syncBase(); save(); }));
  $('#mt-3d').onclick = () => toggle3d();
  $('#mt-relief').onclick = () => { st.relief = !st.relief; syncRelief(); save(); };
  $('#mt-north').onclick = () => m.easeTo({ bearing: 0, duration: 600 });
  ex.oninput = () => { st.exag = Number(ex.value); $('#mt-exv').textContent = st.exag.toFixed(1) + '×'; if (st.three) applyTerrain(); save(); };
  pt.oninput = () => m.setPitch(Number(pt.value));
  br.oninput = () => m.setBearing(Number(br.value));
  sh.oninput = () => { st.shade = Number(sh.value); syncRelief(); save(); };
  m.on('rotate', syncView);
  m.on('pitch', () => { syncView(); if (st.three) { st.pitch = Math.round(m.getPitch()); save(); } });
}

// ------------------------------------------------------------------ side panel toggle

const PKEY = 'autogeo.panel.v1';
export function setPanel(open: boolean) {
  document.body.classList.toggle('nopanel', !open);
  $('#ptog').textContent = open ? '‹' : '›';
  $('#ptog').title = open ? 'Hide side panel ( [ )' : 'Show side panel ( [ )';
  localStorage.setItem(PKEY, open ? '1' : '0');
  setTimeout(() => ctx.map.resize(), 220);
}
export const panelOpen = () => !document.body.classList.contains('nopanel');
export function initPanelToggle() {
  $('#ptog').onclick = () => setPanel(!panelOpen());
  setPanel(localStorage.getItem(PKEY) !== '0');
}
