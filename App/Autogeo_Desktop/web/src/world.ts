// The whole world, out of the box: when the map shows a place outside the data pack, the
// engine loads its OpenStreetMap paths, places and peaks (crates/autogeo-core/src/online.rs)
// and this draws them like the pack's network. Routing, Find the best, reach and the point
// report use the same data on the engine side, so they work wherever you look.

import { type WorldProgress, api } from './api';
import { ctx } from './ctx';
import { groundBounds, setData } from './map';
import { $, esc } from './util';

type BBox = [number, number, number, number];

/** smallest zoom at which paths are loaded (a wider view is too many cells at once) */
const MIN_ZOOM = 10.5;
let lastWays = -1;
let busy = false;
let again = false;
let timer = 0;

const pill = () => $('#worldpill');

function show(html: string, kind: '' | 'busy' | 'err' = '', ms = 0) {
  const p = pill();
  p.innerHTML = html;
  p.className = kind;
  p.style.display = 'block';
  if (ms) setTimeout(() => { if (p.innerHTML === html) p.style.display = 'none'; }, ms);
}
const hide = () => { pill().style.display = 'none'; };

/** the data pack's own network covers this view */
function inPack(b: BBox) {
  const g = ctx.meta.summary.bbox;
  return b[0] >= g[0] && b[2] <= g[2] && b[1] >= g[1] && b[3] <= g[3];
}

async function check() {
  const m = ctx.map;
  if (m.getZoom() < MIN_ZOOM) { hide(); return; }
  const b = groundBounds(m);
  if (inPack(b)) { hide(); return; }
  if (b[2] - b[0] > 0.75 || b[3] - b[1] > 0.75) { show('Zoom in to load the paths here', '', 2500); return; }
  if (busy) { again = true; return; }
  busy = true;
  const t = setTimeout(() => { if (pill().className !== 'busy') show('<span class="spin sm"></span> Loading OpenStreetMap paths for this area…', 'busy'); }, 400);
  try {
    const r = await api.world(b);
    clearTimeout(t);
    if (!r.in_pack && r.ways !== lastWays) {
      lastWays = r.ways ?? 0;
      setData(m, 'world', await api.worldNetwork());
      const km = Math.round((r.km ?? []).reduce((s, c) => s + c.km, 0));
      show(`Paths loaded: ${km.toLocaleString('en')} km of OpenStreetMap ways, ${(r.places ?? 0).toLocaleString('en')} places`, '', 3500);
    } else hide();
  } catch (e) {
    clearTimeout(t);
    show(`Could not load the paths here: ${esc((e as Error).message)}`, 'err', 6000);
  } finally {
    busy = false;
    if (again) { again = false; check(); }
  }
}

export function initWorld() {
  const p = document.createElement('div');
  p.id = 'worldpill';
  $('#mapwrap').append(p);
  // any request waiting for an area's paths (search, routing, Find the best, …) reports here
  let done = 0;
  window.addEventListener('autogeo:loading', e => {
    const g = (e as CustomEvent<WorldProgress>).detail;
    show(g.building
      ? '<span class="spin sm"></span> Building the path network for this area…'
      : `<span class="spin sm"></span> Loading OpenStreetMap paths: ${g.done} / ${g.total} areas`, 'busy');
    clearTimeout(done);
    done = window.setTimeout(() => { if (pill().className === 'busy') { hide(); check(); } }, 2500);
  });
  ctx.map.on('moveend', () => { clearTimeout(timer); timer = window.setTimeout(check, 500); });
  check();
}

/** places anywhere in the world for the search box */
export async function worldPlaces(q: string) {
  const c = ctx.map.getCenter();
  try {
    return await api.geocode(q, [c.lat, c.lng]);
  } catch { return []; }
}
