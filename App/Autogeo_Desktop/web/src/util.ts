// Formatting, colours and tiny DOM helpers shared by the panels.

export const $ = <T extends HTMLElement = HTMLElement>(s: string, root: ParentNode = document) => root.querySelector(s) as T;
export const $$ = <T extends HTMLElement = HTMLElement>(s: string, root: ParentNode = document) => [...root.querySelectorAll(s)] as T[];

export const esc = (t: unknown) => String(t ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
export const km = (m: number) => (m / 1000).toFixed(m < 10000 ? 2 : 1) + ' km';
export const mm = (m: number) => Math.round(m).toLocaleString('en') + ' m';
export const pct = (f: number, d = 0) => (f * 100).toFixed(d) + '%';
export const dur = (s: number) => { const h = Math.floor(s / 3600), m = Math.round((s % 3600) / 60); return h ? `${h}h${String(m).padStart(2, '0')}` : `${m} min`; };

/** dashboard difficulty colours and names */
export const NIV_COL: Record<number, string> = { 1: '#00C2FF', 2: '#2F6BFF', 3: '#B43CFF', 4: '#FF2E93', 5: '#FF1F1F' };
export const NIV_NAME: Record<number, string> = { 1: 'Easy', 2: 'Moderate', 3: 'Hard', 4: 'Very hard', 5: 'Extreme' };

/** grade classes: <5, 5-10, 10-15, 15-20, 20-30, >30 % */
export const GRADE_COL = ['#6FBF73', '#E8D44D', '#F29B38', '#E5484D', '#9B1C31', '#4A0D1F'];
export const GRADE_LBL = ['< 5%', '5–10%', '10–15%', '15–20%', '20–30%', '> 30%'];
export const gradeClass = (g: number) => { const a = Math.abs(g); return a < .05 ? 0 : a < .10 ? 1 : a < .15 ? 2 : a < .20 ? 3 : a < .30 ? 4 : 5; };

export const SURF_COL = ['#C2410C', '#A16207', '#64748B', '#1E293B', '#A855F7'];
export const SURF_LBL = ['Trail', 'Dirt track', 'Minor road', 'Major road', 'Off network'];

export const GROUPS: { id: string; label: string }[] = [
  { id: 'all', label: 'All' }, { id: 'orig', label: 'Segments' }, { id: 'var', label: 'Variations' },
  { id: 'ultra', label: 'Ultra / races' }, { id: 'scen', label: 'Scenic' }, { id: 'vk', label: 'VK' }, { id: 'ridge', label: 'Ridge' },
];

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, any> = {}, ...kids: (Node | string | null | undefined | false)[]) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
    else if (k === 'html') el.innerHTML = v;
    else if (k === 'class') el.className = v;
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  for (const c of kids) if (c != null && c !== false) el.append(c);
  return el;
}

let toastTimer = 0;
export function toast(msg: string, kind: 'info' | 'error' | 'ok' = 'info', ms = 3200) {
  const t = $('#toast');
  t.textContent = msg;
  t.className = `show ${kind}`;
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (t.className = ''), ms);
}

export function debounce<A extends unknown[]>(fn: (...a: A) => void, ms: number) {
  let t = 0;
  return (...a: A) => { clearTimeout(t); t = window.setTimeout(() => fn(...a), ms); };
}

export function bboxOf(pts: [number, number][]): [[number, number], [number, number]] {
  let s = 90, w = 180, n = -90, e = -180;
  for (const [la, lo] of pts) { s = Math.min(s, la); n = Math.max(n, la); w = Math.min(w, lo); e = Math.max(e, lo); }
  return [[w, s], [e, n]];
}

export function slug(s: string) {
  return s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'route';
}

export function engineMs(ms: number) {
  const el = $('#engine');
  if (el) el.textContent = `engine ${ms < 10 ? ms.toFixed(1) : Math.round(ms)} ms`;
}
