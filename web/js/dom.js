// Small helpers for building the page: elements, numbers, tables, bars.
import { glyphURL } from './look.js';

/** h('div.cls#id', {attrs, on: {click}}, ...children) */
export function h(tag, attrs, ...kids) {
  const [name, ...rest] = tag.split(/(?=[.#])/);
  const el = document.createElement(name || 'div');
  for (const r of rest) { if (r[0] === '.') el.classList.add(r.slice(1)); else if (r[0] === '#') el.id = r.slice(1); }
  if (attrs && (typeof attrs !== 'object' || attrs instanceof Node || Array.isArray(attrs))) { kids.unshift(attrs); attrs = null; }
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v == null || v === false) continue;
      if (k === 'on') for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
      else if (k === 'style' && typeof v === 'object') Object.assign(el.style, v);
      else if (k === 'html') el.innerHTML = v;
      else if (k in el && k !== 'list' && typeof v !== 'string') el[k] = v;
      else el.setAttribute(k, v === true ? '' : v);
    }
  }
  append(el, kids);
  return el;
}
function append(el, kids) {
  for (const k of kids) {
    if (k == null || k === false) continue;
    if (Array.isArray(k)) append(el, k);
    else el.append(k instanceof Node ? k : document.createTextNode(String(k)));
  }
}
/** Append children to an element, flattening arrays and skipping null and false, as h() does. */
export function put(el, ...kids) { append(el, kids); return el; }
export const clear = (el) => { while (el.firstChild) el.removeChild(el.firstChild); return el; };

// ------------------------------------------------------------ numbers and time
export const SLOTS = 96;
export function fmt(x, d = 1) {
  if (x == null || Number.isNaN(x)) return '–';
  const a = Math.abs(x);
  if (a >= 1e6) return (x / 1e6).toFixed(1) + 'M';
  if (a >= 1e4) return (x / 1e3).toFixed(1) + 'k';
  if (a >= 100) return Math.round(x).toLocaleString();
  return x.toFixed(a < 1 && a > 0 ? Math.max(d, 2) : d);
}
export const pct = (x, d = 0) => (x == null ? '–' : (x * 100).toFixed(d) + '%');
export function clock(slot) { const m = (slot % SLOTS) * 15; return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`; }
export function hourOf(slotOfDay) { const m = slotOfDay * 15; return `${String(Math.floor(m / 60) % 24).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`; }
export function dayOf(slot) { return Math.floor(slot / SLOTS); }
export function when(app, slot) {
  const day = dayOf(slot);
  const wd = app.codex?.culture?.weekdays?.[day % 7] || '';
  return `${wd ? wd + ' ' : ''}day ${day + 1}, ${clock(slot)}`;
}
export const cap = (s) => (s ? s[0].toUpperCase() + s.slice(1) : '');

// ------------------------------------------------------------ pieces
/** A table from rows: cols = [{label, get(row) -> node|string, num?, cls?}] */
export function table(rows, cols, opts = {}) {
  const t = h('table.tbl' + (opts.compact ? '.compact' : ''));
  const head = h('tr', cols.map((c) => h('th' + (c.num ? '.num' : ''), { title: c.title || null }, c.label)));
  t.append(h('thead', head));
  const body = h('tbody');
  for (const r of rows) {
    const tr = h('tr', cols.map((c) => h('td' + (c.num ? '.num' : '') + (c.cls ? '.' + c.cls : ''), c.get(r))));
    if (opts.onRow) { tr.classList.add('link'); tr.addEventListener('click', () => opts.onRow(r)); }
    body.append(tr);
  }
  t.append(body);
  if (!rows.length && opts.empty) return h('p.empty', opts.empty);
  return t;
}
/** A horizontal bar 0..1, optionally signed. */
export function bar(v, { signed = false, colour = null, width = 80 } = {}) {
  const el = h('span.bar', { style: { width: width + 'px' } });
  const x = Math.max(-1, Math.min(1, v || 0));
  const fill = h('span.bar-fill');
  if (signed) {
    fill.style.left = x < 0 ? `${50 + x * 50}%` : '50%';
    fill.style.width = `${Math.abs(x) * 50}%`;
    fill.style.background = x < 0 ? 'var(--neg)' : 'var(--pos)';
    el.classList.add('signed');
  } else { fill.style.width = `${Math.max(0, x) * 100}%`; if (colour) fill.style.background = colour; }
  el.append(fill);
  return el;
}
export function glyph(g, size = 16) { return g ? h('img.glyph', { src: glyphURL(g, size), width: size, height: size, alt: '' }) : h('span.glyph'); }
export function goodChip(app, id, onClick) {
  const g = app.codex?.goods?.[id];
  if (!g) return h('span.chip', '?');
  return h('span.chip' + (onClick ? '.link' : ''), { title: g.gloss, on: onClick ? { click: (e) => { e.stopPropagation(); onClick(id); } } : null }, glyph(g.glyph, 14), g.name);
}
export function personLink(app, ref) {
  if (!ref) return '–';
  const id = ref.id ?? ref.person;
  return h('a.plink', { href: '#', on: { click: (e) => { e.preventDefault(); app.showPerson(id); } } }, ref.name || `#${id}`);
}
export function section(title, ...kids) { return h('section.sec', h('h3', title), ...kids); }
export function kv(pairs) { return h('dl.kv', pairs.filter(Boolean).map(([k, v]) => [h('dt', k), h('dd', v)])); }
export function tabs(names, current, onPick) {
  return h('nav.tabs', names.map(([key, label]) => h('button.tab' + (key === current ? '.on' : ''), { type: 'button', on: { click: () => onPick(key) } }, label)));
}
export function sparkline(values, { width = 120, height = 26, colour = '#d8b25c' } = {}) {
  const c = h('canvas.spark', { width: width * 2, height: height * 2, style: { width: width + 'px', height: height + 'px' } });
  const ctx = c.getContext('2d');
  const v = values.filter((x) => Number.isFinite(x));
  if (v.length < 2) return c;
  const lo = Math.min(...v), hi = Math.max(...v);
  ctx.strokeStyle = colour; ctx.lineWidth = 2;
  ctx.beginPath();
  values.forEach((x, i) => { const px = (i / (values.length - 1)) * width * 2, py = height * 2 - 2 - ((x - lo) / Math.max(1e-9, hi - lo)) * (height * 2 - 4); if (i) ctx.lineTo(px, py); else ctx.moveTo(px, py); });
  ctx.stroke();
  return c;
}
export function toast(text, kind = '') {
  const box = document.getElementById('toasts');
  const t = h('div.toast' + (kind ? '.' + kind : ''), text);
  box.append(t);
  setTimeout(() => t.classList.add('out'), 4200);
  setTimeout(() => t.remove(), 5000);
}
