// Small interface pieces shared by the panels: meters, key/value lists, tabs,
// segmented choices. Each returns an element with an `update` where it helps,
// so refreshes change numbers in place instead of rebuilding the panel.
import { h, clamp, fmt, setText, fill } from './util.js';

/** A plain 0..1 bar. `tone` picks the colour: 'plain' | 'good' | 'warn' | 'bad'. */
export function meter(value = 0, tone = 'plain') {
  const bar = h('i');
  const el = h('span', { class: `meter ${tone}`, role: 'img' }, bar);
  el.update = (v, t) => {
    const x = clamp(Number.isFinite(v) ? v : 0, 0, 1);
    bar.style.width = `${(x * 100).toFixed(1)}%`;
    if (t && !el.classList.contains(t)) el.className = `meter ${t}`;
    el.setAttribute('aria-label', `${Math.round(x * 100)} out of 100`);
  };
  el.update(value, tone);
  return el;
}

/** A bar for a value from -1 to +1, growing left (worse) or right (better) from the middle. */
export function dmeter(value = 0) {
  const bar = h('i');
  const el = h('span', { class: 'dmeter', role: 'img' }, bar);
  el.update = (v) => {
    const x = clamp(Number.isFinite(v) ? v : 0, -1, 1);
    const half = Math.abs(x) * 50;
    bar.style.width = `${half.toFixed(1)}%`;
    bar.style.left = x >= 0 ? '50%' : `${(50 - half).toFixed(1)}%`;
    bar.className = x >= 0 ? 'pos' : 'neg';
    el.setAttribute('aria-label', fmt.signed(x));
  };
  el.update(value);
  return el;
}

/** A marker on a line between two opposite words. */
export function scale(value, lowWord, highWord) {
  const dot = h('i');
  const el = h('span', { class: 'scale', title: `${lowWord} … ${highWord}` }, dot);
  el.update = (v) => { dot.style.left = `${(clamp(Number.isFinite(v) ? v : 0.5, 0, 1) * 100).toFixed(1)}%`; };
  el.update(value);
  return el;
}

/** A definition list: rows of [label, value]; value may be text or a node. Rows with a null value are skipped. */
export function kv(rows) {
  const dl = h('dl', { class: 'kv' });
  for (const row of rows) {
    if (!row || row[1] == null || row[1] === '') continue;
    dl.append(h('dt', { text: row[0] }), h('dd', null, row[1]));
  }
  return dl;
}

export function section(title, ...children) {
  return h('section', { class: 'sec' }, title ? h('h3', { class: 'sec-title', text: title }) : null, children);
}

export function empty(text) { return h('p', { class: 'empty', text }); }

/** A note box. kind: 'info' | 'good' | 'warn' | 'bad'. */
export function note(kind, ...children) {
  return h('div', { class: `note ${kind}`, role: kind === 'bad' ? 'alert' : 'note' }, children);
}

/**
 * Tabs. `defs` = [{ id, label, build() }]; a tab's content is built the first time it is shown.
 * Returns { el, show(id), current(), panes }.
 */
export function tabs(defs, { onShow, initial } = {}) {
  const bar = h('div', { class: 'tabs', role: 'tablist' });
  const body = h('div', { class: 'tab-body' });
  const panes = new Map();
  const buttons = new Map();
  let current = null;
  let ready = false; // the first tab is shown while the caller is still being built: no callback for that one
  const show = (id) => {
    if (!defs.some((d) => d.id === id)) return;
    current = id;
    for (const [k, b] of buttons) { b.classList.toggle('on', k === id); b.setAttribute('aria-selected', k === id ? 'true' : 'false'); }
    if (!panes.has(id)) {
      const pane = h('div', { class: 'tab-pane', role: 'tabpanel' });
      panes.set(id, pane);
      body.append(pane);
      const def = defs.find((d) => d.id === id);
      if (def.build) def.build(pane);
    }
    for (const [k, p] of panes) p.hidden = k !== id;
    if (onShow && ready) onShow(id, panes.get(id));
  };
  for (const d of defs) {
    const b = h('button', { class: 'tab', type: 'button', role: 'tab', onclick: () => show(d.id) }, d.label, d.count ? h('span', { class: 'count' }) : null);
    buttons.set(d.id, b);
    bar.append(b);
  }
  const api = {
    el: h('div', { class: 'tabset' }, bar, body), bar, body, panes, show,
    current: () => current,
    setCount(id, n) {
      const b = buttons.get(id);
      if (!b) return;
      let c = b.querySelector('.count');
      if (!c) { c = h('span', { class: 'count' }); b.append(c); }
      c.hidden = !n;
      setText(c, n ? String(n) : '');
    },
  };
  show(defs.some((d) => d.id === initial) ? initial : defs[0].id);
  ready = true;
  return api;
}

/**
 * A segmented choice. `options` = [{ value, label, title? }].
 * Returns an element with `.value` and `.set(value)`; calls onChange(value) on a click.
 */
export function seg(options, value, onChange, label) {
  const el = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': label });
  const buttons = options.map((o) => h('button', {
    type: 'button', role: 'radio', title: o.title, text: o.label,
    onclick: () => { if (el.value === o.value) return; el.set(o.value); onChange(o.value); },
  }));
  el.set = (v) => {
    el.value = v;
    buttons.forEach((b, i) => { const on = options[i].value === v; b.classList.toggle('on', on); b.setAttribute('aria-checked', on ? 'true' : 'false'); });
  };
  el.append(...buttons);
  el.set(value);
  return el;
}

export function button(label, onclick, cls = '', title) {
  return h('button', { class: `btn ${cls}`.trim(), type: 'button', onclick, title }, label);
}

/** A button that asks "are you sure?" in place before acting. */
export function confirmButton(label, question, onConfirm, cls = '') {
  const wrap = h('span', { class: 'confirm' });
  const idle = () => fill(wrap, button(label, ask, cls));
  function ask() {
    fill(wrap,
      h('span', { class: 'confirm-q', text: question }),
      button('Yes', () => { idle(); onConfirm(); }, 'small danger'),
      button('No', idle, 'small ghost'));
  }
  idle();
  return wrap;
}

/** A row of labelled figures (label above, value below). */
export function figures(items) {
  return h('div', { class: 'figures' }, items.filter(Boolean).map(([label, value, title]) => h('div', { class: 'figure', title }, h('span', { class: 'figure-label', text: label }), h('span', { class: 'figure-value' }, value))));
}

/** A simple spinner that keeps turning even while the page is busy computing. */
export function spinner() { return h('span', { class: 'spinner', 'aria-hidden': 'true' }); }

/** For/against/unmoved shares as one thin bar. Shares are 0..1. */
export function shareBar(better, worse, labels = ['better off', 'worse off', 'about the same']) {
  const same = clamp(1 - better - worse, 0, 1);
  const part = (v, cls) => (v > 0.001 ? h('i', { class: cls, style: { flex: `${v} 0 0` } }) : null);
  return h('div', { class: 'share' },
    h('div', { class: 'share-bar', role: 'img', 'aria-label': `${fmt.pct(better)} ${labels[0]}, ${fmt.pct(worse)} ${labels[1]}` }, part(better, 'pos'), part(same, 'mid'), part(worse, 'neg')),
    h('div', { class: 'share-key' },
      h('span', null, h('i', { class: 'key pos' }), `${fmt.pct(better)} ${labels[0]}`),
      labels[2] ? h('span', null, h('i', { class: 'key mid' }), `${fmt.pct(same)} ${labels[2]}`) : null,
      h('span', null, h('i', { class: 'key neg' }), `${fmt.pct(worse)} ${labels[1]}`)));
}
