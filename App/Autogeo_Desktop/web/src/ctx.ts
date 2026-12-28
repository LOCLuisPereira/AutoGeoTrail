// Shared application state: the map, loaded data, the active track and the map tool.

import maplibregl, { type Map as MLMap } from 'maplibre-gl';
import type { Band, CatalogItem, LL, Meta, Place, PointInfo, Track } from './api';
import { api } from './api';
import { exportTrack } from './gpx';
import { line, point, setData, trackFeatures } from './map';
import { ProfileChart, rangeStats } from './profile';
import { $, GRADE_COL, GRADE_LBL, NIV_COL, NIV_NAME, SURF_COL, SURF_LBL, bboxOf, dur, engineMs, esc, km, mm, pct, toast } from './util';

export type Tool = 'inspect' | 'design' | 'climb' | 'vk' | 'reach' | 'viewshed';

export interface Active {
  name: string;
  sub?: string;
  track: Track;
  /** base segments along the route (folder routes built from base_segments) */
  bands?: Band[];
  source: 'catalog' | 'folder' | 'design' | 'climb' | 'vk' | 'import' | 'saved';
  ref?: unknown;
}

type ClickHandler = (ll: LL, e: maplibregl.MapMouseEvent) => void;

export class Ctx {
  map!: MLMap;
  meta!: Meta;
  catalog: CatalogItem[] = [];
  places: Place[] = [];
  chart!: ProfileChart;
  active: Active | null = null;
  tool: Tool = 'inspect';
  private handlers = new Map<Tool, ClickHandler>();
  onEditActive: ((a: Active) => void) | null = null;
  onTab: ((tab: string) => void)[] = [];
  private popup: maplibregl.Popup | null = null;
  colorMode: 'grade' | 'surface' | 'segments' = 'grade';
  /** the colour mode picked by hand, used again when a route without segments is shown */
  private chosenMode: 'grade' | 'surface' | 'segments' = 'grade';
  /** "Base segments" view on: routes with segments open in segment colours */
  segView = false;
  /** called whenever the active track changes or is cleared (panels close stale route cards) */
  onActiveChange: ((a: Active | null) => void)[] = [];

  initDrawer() {
    this.chart = new ProfileChart($('#chart'), $('#ctip'), {
      hover: i => {
        if (i == null || !this.active) { setData(this.map, 'hover-pt', null); return; }
        setData(this.map, 'hover-pt', point(this.active.track.lat[i], this.active.track.lon[i]));
      },
      range: (a, b) => this.showRange(a, b),
    });
    $('#d-toggle').onclick = () => this.toggleDrawer();
    $('#d-close').onclick = () => this.clearActive();
    $('#d-gpx').onclick = () => this.active && exportTrack(this.active.name, this.active.track, 'gpx');
    $('#d-geojson').onclick = () => this.active && exportTrack(this.active.name, this.active.track, 'geojson');
    $('#d-edit').onclick = () => this.active && this.onEditActive?.(this.active);
    document.querySelectorAll<HTMLButtonElement>('#d-mode button').forEach(b => (b.onclick = () => {
      document.querySelectorAll('#d-mode button').forEach(x => x.classList.toggle('on', x === b));
      this.colorMode = this.chosenMode = b.dataset.m as 'grade' | 'surface' | 'segments';
      this.chart.mode = this.colorMode;
      this.chart.draw();
      this.drawActive();
    }));
  }

  toggleDrawer(force?: boolean) {
    const d = $('#drawer');
    const collapsed = force ?? !d.classList.contains('collapsed');
    d.classList.toggle('collapsed', collapsed);
    $('#d-toggle').textContent = collapsed ? '▴' : '▾';
    setTimeout(() => { this.map.resize(); this.chart.draw(); }, 220);
  }

  setActive(a: Active, fit = true) {
    this.active = a;
    $('#drawer').classList.remove('empty');
    this.toggleDrawer(false);
    this.onActiveChange.forEach(f => f(a));
    this.chart.bands = a.bands ?? [];
    this.chart.hlBand = null;
    this.chart.set(a.track);
    this.syncMode();
    this.drawActive();
    this.renderStats();
    if (fit && a.track.lat.length) {
      const pts = a.track.lat.map((la, i) => [la, a.track.lon[i]] as LL);
      this.map.fitBounds(bboxOf(pts), { padding: { top: 60, bottom: 60, left: 60, right: 60 }, duration: 700, maxZoom: 15 });
    }
  }

  drawActive() {
    if (!this.active) return;
    setData(this.map, 'track', trackFeatures(this.active.track, i => this.chart.colorAt(i)));
    setData(this.map, 'track-sel', null);
  }

  /** pick the colour mode for the active track: segments when it has them and the view asks for it */
  syncMode() {
    const has = !!this.active?.bands?.length;
    let m = this.chosenMode;
    if (has && this.segView) m = 'segments';
    if (!has && m === 'segments') m = 'grade';
    this.colorMode = this.chart.mode = m;
    const sb = document.querySelector<HTMLElement>('#d-mode [data-m=segments]');
    if (sb) sb.hidden = !has;
    document.querySelectorAll('#d-mode button').forEach(x => x.classList.toggle('on', (x as HTMLElement).dataset.m === m));
    this.chart.draw();
  }

  /** highlight base segment k of the active track (null clears), on the profile and the map */
  highlightBand(k: number | null) {
    if (!this.active) return;
    const b = k == null ? null : this.active.bands?.[k];
    this.chart.hlBand = b ? k : null;
    this.chart.draw();
    this.drawActive();
    if (!b) return;
    const t = this.active.track;
    const a = t.d.findIndex(d => d >= b.from), z = t.d.findIndex(d => d >= b.to);
    const ia = Math.max(0, a), iz = z < 0 ? t.d.length - 1 : z;
    setData(this.map, 'track-sel', { type: 'FeatureCollection', features: [line(t, ia, iz)] });
    const pts = t.lat.slice(ia, iz + 1).map((la, i) => [la, t.lon[ia + i]] as LL);
    if (pts.length > 1) this.map.fitBounds(bboxOf(pts), { padding: 80, duration: 600, maxZoom: 15.5 });
  }

  clearActive() {
    this.active = null;
    this.chart.set(null);
    setData(this.map, 'track', null);
    setData(this.map, 'track-sel', null);
    setData(this.map, 'hover-pt', null);
    $('#drawer').classList.add('empty');
    $('#d-name').textContent = 'No route selected';
    $('#d-sub').textContent = '';
    $('#d-chips').innerHTML = '';
    $('#d-side').innerHTML = '';
    setData(this.map, 'pois', null);
    this.onActiveChange.forEach(f => f(null));
  }

  private renderStats() {
    const a = this.active!;
    const s = a.track.stats;
    $('#d-name').textContent = a.name;
    $('#d-sub').textContent = a.sub ?? '';
    const chip = (k: string, v: string, title = '') => `<span class="chip" title="${esc(title)}"><i>${k}</i>${v}</span>`;
    $('#d-chips').innerHTML = [
      `<span class="niv" style="background:${NIV_COL[s.nivel]}">${NIV_NAME[s.nivel]}</span>`,
      s.vk ? `<span class="niv vk">${s.vk}</span>` : '',
      chip('dist', km(s.dist)),
      chip('D+', mm(s.gain)),
      chip('D−', mm(s.loss)),
      chip('max', mm(s.emax), `min ${mm(s.emin)}`),
      chip('avg', pct(s.incl, 1), 'climb (or descent) per distance'),
      chip('steepest', `${pct(s.max_up)} / −${pct(s.max_down)}`, 'steepest 50 m up / down'),
      chip('time', dur(s.time_s), 'walking time, Tobler hiking function'),
    ].join('');
    const bar = (vals: number[], cols: string[], lbls: string[]) => {
      const tot = vals.reduce((x, y) => x + y, 0) || 1;
      return `<div class="sbar">${vals.map((v, i) => v > 0 ? `<span style="width:${(v / tot) * 100}%;background:${cols[i]}" title="${lbls[i]}: ${km(v)} (${pct(v / tot)})"></span>` : '').join('')}</div>
        <div class="slegend">${vals.map((v, i) => v / tot > 0.02 ? `<span><i style="background:${cols[i]}"></i>${lbls[i]} ${pct(v / tot)}</span>` : '').join('')}</div>`;
    };
    $('#d-side').innerHTML = `
      <div class="lbl">Surface</div>${bar(s.surface, SURF_COL, SURF_LBL)}
      <div class="lbl">Grade</div>${bar(s.grades, GRADE_COL, GRADE_LBL)}
      <div class="kv">
        <span>Best 1 km climb</span><b>${mm(s.best_1k_gain)}</b>
        <span>Steeper than 33%</span><b>${pct(s.steep33, 1)}</b>
        <span>Marked trails</span><b>${pct(s.official_m / Math.max(1, s.dist))}</b>
        ${s.sac_max ? `<span>Hardest SAC</span><b>${esc(s.sac_name)}</b>` : ''}
      </div>
      ${s.relations.length ? `<div class="lbl">Marked routes</div><div class="tags">${s.relations.map(r => `<span>${esc(r)}</span>`).join('')}</div>` : ''}
      ${s.names.length ? `<div class="lbl">Named ways</div><div class="tags">${s.names.map(r => `<span>${esc(r)}</span>`).join('')}</div>` : ''}
      <div id="d-range"></div>`;
  }

  private showRange(a: number, b: number) {
    const el = $('#d-range');
    if (!this.active || a < 0) { setData(this.map, 'track-sel', null); if (el) el.innerHTML = ''; return; }
    const r = rangeStats(this.active.track, a, b);
    setData(this.map, 'track-sel', { type: 'FeatureCollection', features: [line(this.active.track, a, b)] });
    el.innerHTML = `<div class="lbl">Selection</div><div class="kv">
      <span>Distance</span><b>${km(r.dist)}</b><span>D+ / D−</span><b>${mm(r.gain)} / ${mm(r.loss)}</b>
      <span>Net grade</span><b>${pct(r.grade, 1)}</b><span>Elevation</span><b>${mm(r.emin)} – ${mm(r.emax)}</b></div>
      <div class="muted">Double-click the profile to clear</div>`;
  }

  // ---------------------------------------------------------------- tools

  setTool(t: Tool, hint = '') {
    this.tool = t;
    document.body.dataset.tool = t;
    this.map.getCanvas().style.cursor = t === 'inspect' ? '' : 'crosshair';
    const h = $('#hint');
    h.textContent = hint;
    h.style.display = hint ? 'block' : 'none';
    document.querySelectorAll<HTMLElement>('[data-tool]').forEach(b => b.classList.toggle('on', b.dataset.tool === t));
  }

  on(t: Tool, fn: ClickHandler) { this.handlers.set(t, fn); }

  bindMap() {
    const m = this.map;
    // single click: the active tool, or (Inspect) select the route line under the cursor;
    // double click (Inspect): the point report popup, instead of zooming in
    m.on('click', e => {
      const ll: LL = [e.lngLat.lat, e.lngLat.lng];
      const fn = this.handlers.get(this.tool);
      if (fn) fn(ll, e); else this.pickRoute(e);
    });
    m.on('dblclick', e => {
      if (this.handlers.has(this.tool)) return;
      e.preventDefault();
      this.inspect([e.lngLat.lat, e.lngLat.lng]);
    });
  }

  /** select the route line under a click; false if there is none */
  pickRoute(e: maplibregl.MapMouseEvent) {
    const layers = ['folders', 'catalog'].filter(l => this.map.getLayoutProperty(l, 'visibility') !== 'none');
    const f = this.map.queryRenderedFeatures(e.point, { layers })[0];
    if (f?.layer.id === 'folders' && f.properties?.path) { this.selectFolderRoute(String(f.properties.path)); return true; }
    if (f && f.properties?.idx != null) { this.selectCatalog(Number(f.properties.idx)); return true; }
    return false;
  }

  async inspect(ll: LL) {
    try {
      const t0 = performance.now();
      const p = await api.point(ll[0], ll[1]);
      engineMs(performance.now() - t0);
      this.showPoint(p);
    } catch (err) { toast(String(err), 'error'); }
  }

  selectCatalog: (i: number) => void = () => {};
  selectFolderRoute: (path: string) => void = () => {};

  showPoint(p: PointInfo) {
    this.popup?.remove();
    const w = p.way;
    const cat = p.catalog.slice(0, 6).map(i => this.catalog[i]).filter(Boolean);
    const html = `<div class="pi">
      <div class="pi-h"><b>${isNaN(p.ele) ? '–' : mm(p.ele)}</b><span>${p.lat.toFixed(5)}, ${p.lon.toFixed(5)}</span></div>
      <div class="kv">
        <span>Slope</span><b>${isNaN(p.slope) ? '–' : p.slope.toFixed(1) + '° · ' + pct(Math.tan(p.slope * Math.PI / 180))}</b>
        <span>Facing</span><b>${p.aspect_name || '–'}</b>
        <span>Landform</span><b>${esc(p.landform || '–')}</b>
        <span>TPI 300 / 1000 m</span><b>${isNaN(p.tpi300) ? '–' : `${p.tpi300.toFixed(0)} / ${p.tpi1000.toFixed(0)} m`}</b>
        <span>Natural park</span><b>${p.in_park ? 'inside' : 'outside'}</b>
        ${p.peak ? `<span>Nearest peak</span><b>${esc(p.peak.name)}${p.peak.kind ? ` (${esc(p.peak.kind)} m)` : ''} · ${km(p.peak.dist)}</b>` : ''}
        ${p.place ? `<span>Nearest place</span><b>${esc(p.place.name)} · ${km(p.place.dist)}</b>` : ''}
      </div>
      ${w ? `<div class="pi-w"><div class="lbl">Nearest way · ${Math.round(w.dist)} m</div>
        <div><b>${esc(w.name || w.hw)}</b> <span class="muted">${esc(w.class)} (${esc(w.hw)}) · ${km(w.len_m)}</span></div>
        ${w.sac ? `<div>${esc(w.sac)}</div>` : ''}
        ${w.relations.length ? `<div class="tags">${w.relations.map(r => `<span>${esc(r)}</span>`).join('')}</div>` : ''}
        <div class="muted">${w.cov > 0.5 ? 'Used by catalogue routes' : w.cov > 0 ? 'Partly used by catalogue routes' : 'Not used by any catalogue route'} · <a href="https://www.openstreetmap.org/way/${w.osm}" target="_blank" rel="noreferrer">OSM ${w.osm}</a></div></div>` : '<div class="muted">No mapped way within 60 m</div>'}
      ${cat.length ? `<div class="lbl">Catalogue routes here</div>${cat.map(c => `<a class="pi-cat" data-n="${this.catalog.indexOf(c)}">${esc(c.lbl)} · ${esc(c.nome)}</a>`).join('')}` : ''}
    </div>`;
    this.popup = new maplibregl.Popup({ maxWidth: '340px', className: 'ag-pop' }).setLngLat([p.lon, p.lat]).setHTML(html).addTo(this.map);
    this.popup.getElement().querySelectorAll<HTMLElement>('.pi-cat').forEach(a => (a.onclick = () => this.selectCatalog(Number(a.dataset.n))));
  }

  closePopup() { this.popup?.remove(); }
}

export const ctx = new Ctx();
