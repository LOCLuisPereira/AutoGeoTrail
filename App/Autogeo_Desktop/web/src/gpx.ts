// GPX / GeoJSON import and export, through native dialogs in the desktop app
// and through file inputs / downloads in the browser.

import type { LL, Track } from './api';
import { DESKTOP } from './api';
import { esc, slug, toast } from './util';

export interface ImportedTrack { name: string; pts: LL[]; ele?: (number | null)[] }

export function parseGpx(text: string, fallback: string): ImportedTrack[] {
  const doc = new DOMParser().parseFromString(text, 'application/xml');
  if (doc.querySelector('parsererror')) throw new Error('not a valid GPX file');
  const out: ImportedTrack[] = [];
  const read = (els: Element[]) => els
    .map(p => ({ ll: [parseFloat(p.getAttribute('lat')!), parseFloat(p.getAttribute('lon')!)] as LL, e: parseFloat(p.querySelector('ele')?.textContent ?? '') }))
    .filter(p => isFinite(p.ll[0]) && isFinite(p.ll[1]));
  const pts = (els: Element[]) => read(els).map(p => p.ll);
  const ele = (els: Element[]) => read(els).map(p => (isFinite(p.e) ? p.e : null));
  doc.querySelectorAll('trk').forEach((trk, i) => {
    const name = trk.querySelector(':scope > name')?.textContent?.trim() || `${fallback}${i ? ' ' + (i + 1) : ''}`;
    const els = [...trk.querySelectorAll('trkpt')];
    const p = pts(els);
    if (p.length > 1) out.push({ name, pts: p, ele: ele(els) });
  });
  doc.querySelectorAll('rte').forEach((rte, i) => {
    const name = rte.querySelector(':scope > name')?.textContent?.trim() || `${fallback} route ${i + 1}`;
    const els = [...rte.querySelectorAll('rtept')];
    const p = pts(els);
    if (p.length > 1) out.push({ name, pts: p, ele: ele(els) });
  });
  return out;
}

export function parseGeoJson(text: string, fallback: string): ImportedTrack[] {
  const j = JSON.parse(text);
  const feats: any[] = j.type === 'FeatureCollection' ? j.features : j.type === 'Feature' ? [j] : [{ geometry: j, properties: {} }];
  const out: ImportedTrack[] = [];
  feats.forEach((f, i) => {
    const g = f.geometry; if (!g) return;
    const name = f.properties?.name || `${fallback}${i ? ' ' + (i + 1) : ''}`;
    const lines: number[][][] = g.type === 'LineString' ? [g.coordinates] : g.type === 'MultiLineString' ? g.coordinates : [];
    const pts = lines.flat().map(c => [c[1], c[0]] as LL);
    if (pts.length > 1) out.push({ name, pts });
  });
  return out;
}

export function parseAny(name: string, text: string): ImportedTrack[] {
  const base = name.replace(/\.[^.]+$/, '');
  return /\.(geo)?json$/i.test(name) ? parseGeoJson(text, base) : parseGpx(text, base);
}

export function toGpx(name: string, t: Track): string {
  const pts: string[] = [];
  for (let i = 0; i < t.lat.length; i++) {
    pts.push(`<trkpt lat="${t.lat[i].toFixed(6)}" lon="${t.lon[i].toFixed(6)}"><ele>${t.e[i].toFixed(1)}</ele></trkpt>`);
  }
  return `<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="AutoGeo" xmlns="http://www.topografix.com/GPX/1/1">
<metadata><name>${esc(name)}</name></metadata>
<trk><name>${esc(name)}</name><trkseg>
${pts.join('\n')}
</trkseg></trk>
</gpx>
`;
}

export function toGeoJson(name: string, t: Track): string {
  return JSON.stringify({
    type: 'Feature',
    properties: { name, dist_m: Math.round(t.stats.dist), gain_m: Math.round(t.stats.gain), loss_m: Math.round(t.stats.loss) },
    geometry: { type: 'LineString', coordinates: t.lat.map((la, i) => [+t.lon[i].toFixed(6), +la.toFixed(6), +t.e[i].toFixed(1)]) },
  });
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(cmd, args);
}

export async function saveText(filename: string, content: string, ext: string) {
  if (DESKTOP) {
    try {
      const p = await invoke<string | null>('save_text', { name: filename, content, ext });
      if (p) toast(`Saved ${p}`, 'ok');
      return;
    } catch (e) {
      toast(`Save failed: ${e}`, 'error');
      return;
    }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([content], { type: ext === 'gpx' ? 'application/gpx+xml' : 'application/geo+json' }));
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
}

export async function exportTrack(name: string, t: Track, fmt: 'gpx' | 'geojson' = 'gpx') {
  const content = fmt === 'gpx' ? toGpx(name, t) : toGeoJson(name, t);
  await saveText(`${slug(name)}.${fmt}`, content, fmt);
}

/** pick files: native dialog in the desktop app, <input type=file> in the browser */
export async function pickFiles(): Promise<[string, string][]> {
  if (DESKTOP) {
    try { return await invoke<[string, string][]>('open_text'); } catch (e) { toast(`Open failed: ${e}`, 'error'); return []; }
  }
  return new Promise(res => {
    const inp = document.createElement('input');
    inp.type = 'file'; inp.multiple = true; inp.accept = '.gpx,.geojson,.json';
    inp.onchange = async () => res(await Promise.all([...(inp.files ?? [])].map(async f => [f.name, await f.text()] as [string, string])));
    inp.click();
  });
}
