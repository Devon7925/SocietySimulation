// Line charts for the town's records, drawn as SVG. One y-axis per chart,
// thin lines, a legend whenever there is more than one series, a crosshair
// that reads every series at the day under the pointer, and a table view of
// the same numbers.
import { h, fill, clamp } from './util.js';

const NS = 'http://www.w3.org/2000/svg';
function s(tag, attrs, ...kids) {
  const el = document.createElementNS(NS, tag);
  if (attrs) for (const [k, v] of Object.entries(attrs)) if (v != null) el.setAttribute(k, v);
  for (const k of kids) if (k != null) el.append(k);
  return el;
}

/** Categorical series colours for the dark surface, always used in this order. */
export const SERIES = ['#3987e5', '#d95926', '#199e70', '#c98500', '#d55181'];

/** Round tick values covering [lo, hi]. */
export function niceTicks(lo, hi, want = 4, minStep = 0) {
  if (!(hi > lo)) { hi = lo + 1; }
  const raw = Math.max((hi - lo) / want, minStep);
  const mag = 10 ** Math.floor(Math.log10(raw));
  const step = (minStep >= 1 ? [1, 2, 5, 10] : [1, 2, 2.5, 5, 10]).map((m) => m * mag).find((m) => m >= raw - 1e-9) || raw;
  const a = Math.floor(lo / step) * step, b = Math.ceil(hi / step) * step;
  const ticks = [];
  for (let v = a; v <= b + step * 1e-6; v += step) ticks.push(Math.abs(v) < step * 1e-9 ? 0 : Number(v.toPrecision(12)));
  return ticks;
}

function axisNumber(v, step, kind, top) {
  if (kind === 'pct') return `${(v * 100).toFixed(step < 0.01 ? 1 : 0)}%`;
  // One style for the whole axis: thousands as K only when the axis reaches ten thousand.
  if (top >= 10000) return `${(v / 1000).toFixed(step >= 1000 ? 0 : 1)}K`;
  let digits = 0;
  while (digits < 3 && Math.abs(step * 10 ** digits - Math.round(step * 10 ** digits)) > 1e-6) digits++;
  return v.toLocaleString('en-GB', { minimumFractionDigits: digits, maximumFractionDigits: digits });
}

export function valueText(v, kind) {
  if (v == null || !Number.isFinite(v)) return '–';
  if (kind === 'pct') return `${(v * 100).toFixed(1)}%`;
  if (kind === 'signed') return `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toFixed(2)}`;
  if (kind === 'count') return Math.round(v).toLocaleString('en-GB');
  const a = Math.abs(v);
  return v.toLocaleString('en-GB', { maximumFractionDigits: a >= 100 ? 0 : a >= 10 ? 1 : 2 });
}

/**
 * A chart card. `def` = { title, subtitle, kind ('num' | 'pct' | 'count' | 'signed'), zero (include zero), series: [{ key, label }] }.
 * Call update({ days, values: { key: number[] } }) with new data.
 */
export function chartCard(def) {
  const legend = h('div', { class: 'chart-legend' });
  const plot = h('div', { class: 'chart-plot' });
  const table = h('div', { class: 'chart-table', hidden: true });
  const tip = h('div', { class: 'chart-tip', hidden: true });
  const toggle = h('button', { class: 'chart-toggle', type: 'button', title: 'Show these numbers as a table', onclick: () => {
    const on = table.hidden;
    table.hidden = !on; plot.hidden = on;
    toggle.textContent = on ? 'Chart' : 'Table';
    if (on) renderTable();
  } }, 'Table');
  const el = h('article', { class: 'chart' },
    h('header', { class: 'chart-head' }, h('div', null, h('h4', { text: def.title }), def.subtitle ? h('p', { class: 'chart-sub', text: def.subtitle }) : null), toggle),
    legend, h('div', { class: 'chart-area' }, plot, tip), table);
  let data = null;
  let width = 0;
  const many = def.series.length > 1;
  const colour = (i) => SERIES[i % SERIES.length];

  function renderLegend() {
    if (!many) { legend.hidden = true; return; }
    fill(legend, def.series.map((sr, i) => {
      const vals = data ? data.values[sr.key] || [] : [];
      return h('span', { class: 'legend-item' }, h('i', { class: 'line-key', style: { background: colour(i) } }), h('span', { class: 'legend-name', text: sr.label }),
        h('span', { class: 'legend-value', text: valueText(vals[vals.length - 1], def.kind) }));
    }));
  }

  function renderTable() {
    if (table.hidden || !data) return;
    const n = data.days.length;
    const from = Math.max(0, n - 120);
    const rows = [];
    for (let i = n - 1; i >= from; i--) {
      rows.push(h('tr', null, h('th', { scope: 'row', text: `Day ${data.days[i] + 1}` }), def.series.map((sr) => h('td', { text: valueText((data.values[sr.key] || [])[i], def.kind) }))));
    }
    fill(table, h('table', null,
      h('thead', null, h('tr', null, h('th', { scope: 'col', text: 'Day' }), def.series.map((sr) => h('th', { scope: 'col', text: sr.label })))),
      h('tbody', null, rows)),
      from > 0 ? h('p', { class: 'hint', text: 'The latest 120 days are listed.' }) : null);
  }

  function render() {
    if (!data || plot.hidden) return;
    const W = Math.max(220, Math.floor(plot.clientWidth || width || 300));
    width = W;
    const H = 168;
    const n = data.days.length;
    const m = { l: 44, r: many ? 14 : 58, t: 10, b: 24 };
    const pw = W - m.l - m.r, ph = H - m.t - m.b;
    let lo = Infinity, hi = -Infinity;
    for (const sr of def.series) for (const v of data.values[sr.key] || []) { if (Number.isFinite(v)) { if (v < lo) lo = v; if (v > hi) hi = v; } }
    if (!Number.isFinite(lo)) { lo = 0; hi = 1; }
    if (def.zero !== false) { lo = Math.min(lo, 0); hi = Math.max(hi, 0); }
    if (hi - lo < 1e-9) { hi = lo + (def.kind === 'pct' ? 0.1 : Math.max(1, Math.abs(lo) * 0.2)); }
    if (def.kind === 'count' && hi - lo < 4) { lo = Math.floor(lo); hi = Math.max(Math.ceil(hi), lo + 4); }
    const ticks = niceTicks(lo, hi, 4, def.kind === 'count' ? 1 : 0);
    const y0 = ticks[0], y1 = ticks[ticks.length - 1];
    const step = ticks.length > 1 ? ticks[1] - ticks[0] : 1;
    const X = (i) => m.l + (n <= 1 ? pw / 2 : (i / (n - 1)) * pw);
    const Y = (v) => m.t + ph - ((v - y0) / (y1 - y0)) * ph;
    const svg = s('svg', { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': `${def.title}: ${def.series.map((sr) => `${sr.label} ${valueText((data.values[sr.key] || [])[n - 1], def.kind)}`).join(', ')}` });
    // Grid and y labels.
    for (const t of ticks) {
      const yy = Math.round(Y(t)) + 0.5;
      svg.append(s('line', { x1: m.l, x2: W - m.r, y1: yy, y2: yy, class: t === 0 ? 'axis' : 'grid' }));
      const label = s('text', { x: m.l - 6, y: yy + 3.5, class: 'tick', 'text-anchor': 'end' });
      label.textContent = axisNumber(t, step, def.kind, Math.max(Math.abs(y0), Math.abs(y1)));
      svg.append(label);
    }
    // X labels: a handful of days.
    if (n > 0) {
      const count = Math.min(n, Math.max(2, Math.floor(pw / 90)));
      const seen = new Set();
      for (let k = 0; k < count; k++) {
        const i = count === 1 ? 0 : Math.round((k / (count - 1)) * (n - 1));
        if (seen.has(i)) continue;
        seen.add(i);
        const label = s('text', { x: X(i), y: H - 6, class: 'tick', 'text-anchor': k === 0 ? 'start' : k === count - 1 ? 'end' : 'middle' });
        label.textContent = `Day ${data.days[i] + 1}`;
        svg.append(label);
      }
    }
    // Lines, thinned to about one point per pixel.
    const stride = Math.max(1, Math.ceil(n / Math.max(1, pw)));
    const ends = [];
    def.series.forEach((sr, si) => {
      const vals = data.values[sr.key] || [];
      let d = '';
      for (let i = 0; i < n; i += stride) {
        let sum = 0, c = 0;
        for (let j = i; j < Math.min(n, i + stride); j++) if (Number.isFinite(vals[j])) { sum += vals[j]; c++; }
        if (!c) continue;
        const mid = Math.min(n - 1, i + (stride - 1) / 2);
        d += `${d ? 'L' : 'M'}${X(mid).toFixed(1)},${Y(sum / c).toFixed(1)}`;
      }
      const last = vals[n - 1];
      if (Number.isFinite(last) && n > 1 && stride > 1) d += `L${X(n - 1).toFixed(1)},${Y(last).toFixed(1)}`;
      if (d) svg.append(s('path', { d, class: 'line', stroke: colour(si) }));
      if (Number.isFinite(last)) {
        svg.append(s('circle', { cx: X(n - 1), cy: Y(last), r: 4, fill: colour(si), class: 'end-dot' }));
        ends.push({ y: Y(last), text: valueText(last, def.kind) });
      }
    });
    // A single series is labelled at its end; several are named in the legend.
    if (!many && ends.length) {
      const label = s('text', { x: X(n - 1) + 9, y: clamp(ends[0].y + 4, m.t + 8, H - m.b), class: 'end-label' });
      label.textContent = ends[0].text;
      svg.append(label);
    }
    // Crosshair layer.
    const hair = s('line', { y1: m.t, y2: m.t + ph, class: 'hair', visibility: 'hidden' });
    const dots = def.series.map((sr, si) => s('circle', { r: 4, fill: colour(si), class: 'end-dot', visibility: 'hidden' }));
    svg.append(hair, ...dots);
    const hit = s('rect', { x: m.l, y: m.t, width: pw, height: ph, fill: 'transparent' });
    svg.append(hit);
    const show = (clientX) => {
      if (n === 0) return;
      const r = svg.getBoundingClientRect();
      const i = clamp(Math.round(((clientX - r.left - m.l) / pw) * (n - 1)), 0, n - 1);
      const x = X(i);
      hair.setAttribute('x1', x); hair.setAttribute('x2', x); hair.setAttribute('visibility', 'visible');
      const rows = [];
      def.series.forEach((sr, si) => {
        const v = (data.values[sr.key] || [])[i];
        if (Number.isFinite(v)) { dots[si].setAttribute('cx', x); dots[si].setAttribute('cy', Y(v)); dots[si].setAttribute('visibility', 'visible'); } else dots[si].setAttribute('visibility', 'hidden');
        rows.push(h('div', { class: 'tip-row' }, h('i', { class: 'line-key', style: { background: colour(si) } }), h('strong', { text: valueText(v, def.kind) }), h('span', { text: sr.label })));
      });
      fill(tip, h('div', { class: 'tip-day', text: `Day ${data.days[i] + 1}` }), rows);
      tip.hidden = false;
      const tw = tip.offsetWidth;
      tip.style.left = `${clamp(x + 12 + tw > W ? x - tw - 12 : x + 12, 0, Math.max(0, W - tw))}px`;
      tip.style.top = `${m.t}px`;
    };
    const hide = () => { hair.setAttribute('visibility', 'hidden'); for (const d of dots) d.setAttribute('visibility', 'hidden'); tip.hidden = true; };
    hit.addEventListener('pointermove', (e) => show(e.clientX));
    hit.addEventListener('pointerdown', (e) => show(e.clientX));
    hit.addEventListener('pointerleave', hide);
    fill(plot, svg);
    tip.hidden = true;
  }

  el.update = (d) => { data = d; renderLegend(); render(); renderTable(); };
  el.relayout = () => { if (data && Math.abs((plot.clientWidth || 0) - width) > 4) render(); };
  return el;
}

/**
 * Small multiples: one tiny chart per series, all on the same scale, each showing
 * change since the first day in view. `items` = [{ key, label, hint }].
 * update({ days, values: { key: number[] } }).
 */
export function smallMultiples(def) {
  const grid = h('div', { class: 'multiples' });
  const table = h('div', { class: 'chart-table', hidden: true });
  const tip = h('div', { class: 'chart-tip', hidden: true });
  const toggle = h('button', { class: 'chart-toggle', type: 'button', title: 'Show these numbers as a table', onclick: () => {
    const on = table.hidden;
    table.hidden = !on; grid.hidden = on;
    toggle.textContent = on ? 'Charts' : 'Table';
    if (on) renderTable();
  } }, 'Table');
  const el = h('article', { class: 'chart wide' },
    h('header', { class: 'chart-head' }, h('div', null, h('h4', { text: def.title }), h('p', { class: 'chart-sub', text: def.subtitle })), toggle),
    h('div', { class: 'chart-area' }, grid, tip), table);
  let data = null;
  const cells = new Map();

  function renderTable() {
    if (table.hidden || !data) return;
    fill(table, h('table', null,
      h('thead', null, h('tr', null, h('th', { scope: 'col', text: 'Preference' }), h('th', { scope: 'col', text: 'At the start' }), h('th', { scope: 'col', text: 'Now' }), h('th', { scope: 'col', text: 'Change' }))),
      h('tbody', null, def.items.map((it) => {
        const v = data.values[it.key] || [];
        const a = v[0], b = v[v.length - 1];
        return h('tr', null, h('th', { scope: 'row', text: it.label }), h('td', { text: Number.isFinite(a) ? a.toFixed(3) : '–' }), h('td', { text: Number.isFinite(b) ? b.toFixed(3) : '–' }),
          h('td', { text: Number.isFinite(a) && Number.isFinite(b) ? `${b - a >= 0 ? '+' : '−'}${Math.abs(b - a).toFixed(3)}` : '–' }));
      }))));
  }

  function render() {
    if (!data) return;
    const n = data.days.length;
    // One scale for all: the largest move any preference has made, never less than a hundredth.
    let span = 0.01;
    for (const it of def.items) {
      const v = data.values[it.key] || [];
      const base = v[0];
      for (const x of v) if (Number.isFinite(x) && Number.isFinite(base)) span = Math.max(span, Math.abs(x - base));
    }
    span *= 1.1;
    for (const it of def.items) {
      let cell = cells.get(it.key);
      if (!cell) {
        cell = { name: h('span', { class: 'multi-name', text: it.label }), now: h('span', { class: 'multi-now' }), delta: h('span', { class: 'multi-delta' }), plot: h('div', { class: 'multi-plot' }) };
        cell.el = h('div', { class: 'multi', title: it.hint || '' }, h('div', { class: 'multi-head' }, cell.name, cell.now), cell.plot, cell.delta);
        cells.set(it.key, cell);
        grid.append(cell.el);
      }
      const v = data.values[it.key] || [];
      const base = v[0], last = v[v.length - 1];
      cell.now.textContent = Number.isFinite(last) ? last.toFixed(2) : '–';
      const dv = Number.isFinite(last) && Number.isFinite(base) ? last - base : 0;
      cell.delta.textContent = Math.abs(dv) < 0.0005 ? 'no change' : `${dv > 0 ? '+' : '−'}${Math.abs(dv).toFixed(3)} since day ${data.days[0] + 1}`;
      const W = Math.max(80, Math.floor(cell.plot.clientWidth || 150)), H = 46;
      const X = (i) => (n <= 1 ? W / 2 : 2 + (i / (n - 1)) * (W - 8));
      const Y = (x) => H / 2 - ((x - base) / span) * (H / 2 - 4);
      const stride = Math.max(1, Math.ceil(n / W));
      let d = '';
      for (let i = 0; i < n; i += stride) if (Number.isFinite(v[i])) d += `${d ? 'L' : 'M'}${X(i).toFixed(1)},${Y(v[i]).toFixed(1)}`;
      if (n > 1 && stride > 1 && Number.isFinite(last)) d += `L${X(n - 1).toFixed(1)},${Y(last).toFixed(1)}`;
      const svg = s('svg', { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': `${it.label}: ${cell.now.textContent}, ${cell.delta.textContent}` });
      svg.append(s('line', { x1: 0, x2: W, y1: H / 2 + 0.5, y2: H / 2 + 0.5, class: 'axis' }));
      if (d) svg.append(s('path', { d, class: 'line', stroke: SERIES[0] }));
      if (Number.isFinite(last)) svg.append(s('circle', { cx: X(n - 1), cy: Y(last), r: 3.5, fill: SERIES[0], class: 'end-dot' }));
      svg.addEventListener('pointermove', (e) => {
        const r = svg.getBoundingClientRect();
        const i = clamp(Math.round(((e.clientX - r.left - 2) / (W - 8)) * (n - 1)), 0, n - 1);
        fill(tip, h('div', { class: 'tip-day', text: `Day ${data.days[i] + 1}` }), h('div', { class: 'tip-row' }, h('i', { class: 'line-key', style: { background: SERIES[0] } }), h('strong', { text: Number.isFinite(v[i]) ? v[i].toFixed(3) : '–' }), h('span', { text: it.label })));
        tip.hidden = false;
        const host = grid.getBoundingClientRect();
        tip.style.left = `${clamp(e.clientX - host.left + 12, 0, Math.max(0, host.width - tip.offsetWidth))}px`;
        tip.style.top = `${r.top - host.top - 8}px`;
      });
      svg.addEventListener('pointerleave', () => { tip.hidden = true; });
      fill(cell.plot, svg);
    }
  }
  el.update = (d) => { data = d; render(); renderTable(); };
  el.relayout = () => { if (data) render(); };
  return el;
}
