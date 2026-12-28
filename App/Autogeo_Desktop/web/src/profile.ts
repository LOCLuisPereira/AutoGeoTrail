// Elevation profile: canvas chart with grade / surface colouring, hover sync with the map
// and drag-to-select range statistics.

import type { Band, Track } from './api';
import { GRADE_COL, SURF_COL, SURF_LBL, esc, gradeClass, km, mm, pct } from './util';

export type ColorMode = 'grade' | 'surface' | 'segments';

/** colour of a stretch that is not a base segment (a link) */
export const LINK_COL = '#64748b';

export interface ProfileEvents {
  hover: (i: number | null) => void;
  range: (a: number, b: number) => void;
}

export class ProfileChart {
  private cv: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private t: Track | null = null;
  private grade: number[] = [];
  private hi: number | null = null;
  private sel: [number, number] | null = null;
  private drag: number | null = null;
  mode: ColorMode = 'grade';
  /** base segments along the track (metres), drawn as numbered bands like the dashboard */
  bands: Band[] = [];
  /** index into bands of the highlighted one */
  hlBand: number | null = null;
  private pad = { l: 46, r: 14, t: 12, b: 22 };

  /** the band at distance d (metres), if any */
  bandAt(d: number) { return this.bands.findIndex(b => d >= b.from && d <= b.to); }

  /** colour of sample i in the current mode */
  colorAt(i: number): string {
    const t = this.t!;
    if (this.mode === 'surface') return SURF_COL[t.cls[i]] ?? '#999';
    if (this.mode === 'segments') { const k = this.bandAt(t.d[i]); return k < 0 ? LINK_COL : k === this.hlBand ? '#facc15' : this.bands[k].col; }
    return GRADE_COL[gradeClass(this.grade[i])];
  }

  constructor(private host: HTMLElement, private tip: HTMLElement, private ev: ProfileEvents) {
    this.cv = document.createElement('canvas');
    host.append(this.cv);
    this.ctx = this.cv.getContext('2d')!;
    new ResizeObserver(() => this.draw()).observe(host);
    this.cv.addEventListener('mousemove', e => this.move(e));
    this.cv.addEventListener('mouseleave', () => { this.hi = null; this.tip.style.display = 'none'; this.ev.hover(null); this.draw(); });
    this.cv.addEventListener('mousedown', e => { const i = this.idx(e); if (i != null) { this.drag = i; this.sel = [i, i]; } });
    window.addEventListener('mouseup', () => {
      if (this.drag != null && this.sel) {
        const [a, b] = this.sel[0] < this.sel[1] ? this.sel : [this.sel[1], this.sel[0]];
        if (this.t && this.t.d[b] - this.t.d[a] > 30) this.ev.range(a, b); else this.sel = null;
      }
      this.drag = null; this.draw();
    });
    this.cv.addEventListener('dblclick', () => { this.sel = null; this.ev.range(-1, -1); this.draw(); });
  }

  set(t: Track | null) {
    this.t = t; this.sel = null; this.hi = null;
    this.grade = [];
    if (t) {
      const n = t.d.length;
      let j = 0;
      for (let i = 0; i < n; i++) {
        while (j < i && t.d[i] - t.d[j] > 50) j++;
        const a = Math.max(0, j - 1);
        const dd = t.d[i] - t.d[a];
        this.grade.push(dd > 20 ? (t.e[i] - t.e[a]) / dd : (this.grade[i - 1] ?? 0));
      }
    }
    this.draw();
  }

  gradeAt(i: number) { return this.grade[i] ?? 0; }

  highlight(i: number | null) { this.hi = i; this.draw(); }

  private idx(e: MouseEvent): number | null {
    if (!this.t) return null;
    const r = this.cv.getBoundingClientRect();
    const x = e.clientX - r.left;
    const W = r.width - this.pad.l - this.pad.r;
    const D = this.t.d[this.t.d.length - 1];
    const d = Math.max(0, Math.min(D, ((x - this.pad.l) / W) * D));
    let lo = 0, hi = this.t.d.length - 1;
    while (lo < hi) { const m = (lo + hi) >> 1; if (this.t.d[m] < d) lo = m + 1; else hi = m; }
    return lo;
  }

  private move(e: MouseEvent) {
    const i = this.idx(e);
    if (i == null || !this.t) return;
    if (this.drag != null && this.sel) this.sel[1] = i;
    this.hi = i;
    this.ev.hover(i);
    const t = this.t;
    const r = this.cv.getBoundingClientRect();
    this.tip.style.display = 'block';
    const k = this.bands.length ? this.bandAt(t.d[i]) : -1;
    const seg = this.bands.length ? `<br><span class="muted">${k < 0 ? 'link' : `#${this.bands[k].n} ${esc(this.bands[k].name)}`}</span>` : '';
    this.tip.innerHTML = `<b>${km(t.d[i])}</b> · ${mm(t.e[i])}<br>grade ${pct(this.grade[i], 1)} · ${SURF_LBL[t.cls[i]] ?? ''}${seg}`;
    const x = e.clientX - r.left;
    this.tip.style.left = Math.min(r.width - 150, x + 12) + 'px';
    this.tip.style.top = '6px';
    this.draw();
  }

  draw() {
    const dpr = window.devicePixelRatio || 1;
    const w = this.host.clientWidth, hgt = this.host.clientHeight;
    if (!w || !hgt) return;
    this.cv.width = w * dpr; this.cv.height = hgt * dpr;
    this.cv.style.width = w + 'px'; this.cv.style.height = hgt + 'px';
    const c = this.ctx;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.clearRect(0, 0, w, hgt);
    const t = this.t;
    if (!t || t.d.length < 2) {
      c.fillStyle = '#7b8494'; c.font = '13px system-ui';
      c.fillText('Select a route, design one, or import a GPX to see its profile', this.pad.l, hgt / 2);
      return;
    }
    this.pad.t = this.bands.length ? 24 : 12;
    const { l, r, t: pt, b } = this.pad;
    const W = w - l - r, H = hgt - pt - b;
    const D = t.d[t.d.length - 1];
    let e0 = Math.min(...t.e), e1 = Math.max(...t.e);
    const span = Math.max(100, e1 - e0); e0 -= span * 0.08; e1 = e0 + span * 1.16;
    const X = (d: number) => l + (d / D) * W;
    const Y = (e: number) => pt + H - ((e - e0) / (e1 - e0)) * H;
    // grid
    c.strokeStyle = 'rgba(148,163,184,.18)'; c.fillStyle = '#8a93a3'; c.font = '11px system-ui'; c.lineWidth = 1;
    const estep = [50, 100, 200, 250, 500][[50, 100, 200, 250, 500].findIndex(s => (e1 - e0) / s < 7)] ?? 500;
    for (let e = Math.ceil(e0 / estep) * estep; e < e1; e += estep) {
      c.beginPath(); c.moveTo(l, Y(e)); c.lineTo(w - r, Y(e)); c.stroke();
      c.fillText(String(e), 4, Y(e) + 4);
    }
    const dstep = [500, 1000, 2000, 5000, 10000, 20000].find(s => D / s < 12) ?? 20000;
    for (let d = 0; d <= D; d += dstep) {
      c.beginPath(); c.moveTo(X(d), pt); c.lineTo(X(d), pt + H); c.stroke();
      c.fillText((d / 1000).toFixed(dstep < 1000 ? 1 : 0) + ' km', X(d) + 3, hgt - 6);
    }
    // base segment bands: light background, coloured strip and number on top (dashboard style)
    this.bands.forEach((bd, k) => {
      const x0 = X(bd.from), x1 = X(bd.to), on = this.hlBand === k;
      c.fillStyle = on ? 'rgba(250,204,21,.14)' : 'rgba(255,255,255,.045)';
      c.fillRect(x0, pt, x1 - x0, H);
      c.fillStyle = on ? '#facc15' : bd.col;
      c.fillRect(x0, pt - 8, Math.max(1, x1 - x0 - 1), 4);
      if (x1 - x0 > 24) {
        c.fillStyle = on ? '#facc15' : '#cbd5e1'; c.font = '600 10px system-ui'; c.textAlign = 'center';
        c.fillText('#' + bd.n, (x0 + x1) / 2, pt + 11);
        c.textAlign = 'left';
      }
    });
    // filled area, coloured by grade, surface or base segment
    const n = t.d.length;
    for (let i = 1; i < n; i++) {
      c.fillStyle = this.colorAt(i);
      c.globalAlpha = this.hlBand != null && this.bandAt(t.d[i]) !== this.hlBand ? 0.4 : 0.85;
      c.beginPath();
      c.moveTo(X(t.d[i - 1]), pt + H); c.lineTo(X(t.d[i - 1]), Y(t.e[i - 1])); c.lineTo(X(t.d[i]), Y(t.e[i])); c.lineTo(X(t.d[i]), pt + H);
      c.closePath(); c.fill();
    }
    c.globalAlpha = 1;
    c.strokeStyle = '#f8fafc'; c.lineWidth = 1.6; c.beginPath();
    for (let i = 0; i < n; i++) (i ? c.lineTo(X(t.d[i]), Y(t.e[i])) : c.moveTo(X(t.d[i]), Y(t.e[i])));
    c.stroke();
    // selection
    if (this.sel) {
      const [a, bb] = this.sel[0] < this.sel[1] ? this.sel : [this.sel[1], this.sel[0]];
      c.fillStyle = 'rgba(56,189,248,.18)';
      c.fillRect(X(t.d[a]), pt, X(t.d[bb]) - X(t.d[a]), H);
      c.strokeStyle = 'rgba(56,189,248,.9)';
      c.strokeRect(X(t.d[a]), pt, X(t.d[bb]) - X(t.d[a]), H);
    }
    // hover
    if (this.hi != null) {
      const x = X(t.d[this.hi]);
      c.strokeStyle = '#38bdf8'; c.lineWidth = 1; c.beginPath(); c.moveTo(x, pt); c.lineTo(x, pt + H); c.stroke();
      c.fillStyle = '#38bdf8'; c.beginPath(); c.arc(x, Y(t.e[this.hi]), 4, 0, Math.PI * 2); c.fill();
    }
  }
}

/** stats for a sample range [a, b] */
export function rangeStats(t: Track, a: number, b: number) {
  let gain = 0, loss = 0, emax = -1e9, emin = 1e9;
  for (let i = a + 1; i <= b; i++) {
    const de = t.e[i] - t.e[i - 1];
    if (de > 0) gain += de; else loss -= de;
  }
  for (let i = a; i <= b; i++) { emax = Math.max(emax, t.e[i]); emin = Math.min(emin, t.e[i]); }
  const dist = t.d[b] - t.d[a];
  return { dist, gain, loss, emax, emin, grade: (t.e[b] - t.e[a]) / Math.max(1, dist) };
}
