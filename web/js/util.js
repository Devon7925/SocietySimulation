// Small shared helpers: DOM construction, number and time formatting, hashing.

/**
 * Build an element. `props` may carry class, text, title, dataset, style (object),
 * on<event> handlers, and plain attributes. Children may be nodes, strings, arrays or null.
 * Text always goes in as text nodes, never as markup.
 */
export function h(tag, props, ...children) {
  const el = document.createElement(tag);
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v == null || v === false) continue;
      if (k === 'class') el.className = v;
      else if (k === 'text') el.textContent = v;
      else if (k === 'style' && typeof v === 'object') Object.assign(el.style, v);
      else if (k === 'dataset') Object.assign(el.dataset, v);
      else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2).toLowerCase(), v);
      else if (k === 'value' || k === 'checked' || k === 'disabled' || k === 'hidden' || k === 'open') el[k] = v;
      else el.setAttribute(k, v === true ? '' : v);
    }
  }
  append(el, children);
  return el;
}

export function append(el, children) {
  for (const c of children) {
    if (c == null || c === false) continue;
    if (Array.isArray(c)) append(el, c);
    else el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

export function clear(el) {
  while (el.firstChild) el.removeChild(el.firstChild);
  return el;
}

/** Replace an element's children. */
export function fill(el, ...children) {
  clear(el);
  return append(el, children);
}

/** Set text only when it changed, so refreshes do not disturb selection or layout. */
export function setText(el, text) {
  const s = text == null ? '' : String(text);
  if (el.textContent !== s) el.textContent = s;
}

/**
 * Keep a container's children in step with a list of items without rebuilding
 * what is already there. `create(item)` returns a node; `update(node, item)` refreshes it.
 */
export function syncList(parent, items, keyOf, create, update) {
  const have = new Map();
  for (const child of Array.from(parent.children)) have.set(child.dataset.key, child);
  let prev = null;
  for (const item of items) {
    const key = String(keyOf(item));
    let node = have.get(key);
    if (node) have.delete(key);
    else { node = create(item); node.dataset.key = key; }
    if (update) update(node, item);
    const want = prev ? prev.nextSibling : parent.firstChild;
    if (node !== want) parent.insertBefore(node, want);
    prev = node;
  }
  for (const node of have.values()) node.remove();
}

export const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);
export const lerp = (a, b, t) => a + (b - a) * t;

/** A stable 32-bit hash of up to three integers. */
export function hash32(a, b = 0, c = 0) {
  let x = (Math.imul(a | 0, 0x9e3779b1) ^ Math.imul((b | 0) + 0x7f4a7c15, 0x85ebca6b) ^ Math.imul((c | 0) + 0x165667b1, 0xc2b2ae35)) | 0;
  x ^= x >>> 16; x = Math.imul(x, 0x7feb352d);
  x ^= x >>> 15; x = Math.imul(x, 0x846ca68b);
  x ^= x >>> 16;
  return x >>> 0;
}
/** The same hash as a number in 0..1. */
export const hash01 = (a, b = 0, c = 0) => hash32(a, b, c) / 4294967296;

// ---------------------------------------------------------------- numbers

const isNum = (n) => typeof n === 'number' && Number.isFinite(n);

export const fmt = {
  /** A count or amount: whole above 100, one decimal below. */
  num(n, digits) {
    if (!isNum(n)) return '–';
    const a = Math.abs(n);
    const d = digits != null ? digits : a >= 100 ? 0 : a >= 10 ? 1 : a === Math.round(a) ? 0 : a < 1 ? 2 : 1;
    if (a >= 100000) return compact(n).replace('-', '−');
    return n.toLocaleString('en-GB', { minimumFractionDigits: 0, maximumFractionDigits: d }).replace('-', '−');
  },
  int(n) { return isNum(n) ? Math.round(n).toLocaleString('en-GB') : '–'; },
  coins(n) {
    if (!isNum(n)) return '–';
    return fmt.num(n) + (Math.abs(n) === 1 ? ' coin' : ' coins');
  },
  perDay(n) { return isNum(n) ? `${fmt.num(n)} a day` : '–'; },
  pct(n, digits = 0) { return isNum(n) ? `${(n * 100).toFixed(digits)}%` : '–'; },
  signed(n, digits = 2) {
    if (!isNum(n)) return '–';
    const r = n.toFixed(digits);
    if (Number(r) === 0) return (0).toFixed(digits);
    return (n > 0 ? '+' : '−') + Math.abs(n).toFixed(digits);
  },
  ordinal(n) {
    const v = Math.round(n);
    const s = ['th', 'st', 'nd', 'rd'];
    const m = v % 100;
    return v + (s[(m - 20) % 10] || s[m] || s[0]);
  },
};
function compact(n) {
  const a = Math.abs(n);
  if (a >= 1e9) return (n / 1e9).toFixed(1) + 'B';
  if (a >= 1e6) return (n / 1e6).toFixed(1) + 'M';
  return (n / 1e3).toFixed(0) + 'K';
}

export function plural(n, one, many) {
  return `${fmt.int(n)} ${Math.round(n) === 1 ? one : many || one + 's'}`;
}

/** "public_labor" -> "Public labor". */
export function words(s) {
  const t = String(s == null ? '' : s).replace(/_/g, ' ').trim();
  return t ? t[0].toUpperCase() + t.slice(1) : '';
}
export const lower = (s) => String(s == null ? '' : s).replace(/_/g, ' ').trim();

// ------------------------------------------------------------------- time

/** Calendar helpers bound to the constants the simulation reports. */
export function makeCalendar(statics) {
  const perDay = statics.slots_per_day || 96;
  const perYear = statics.days_per_year || 28;
  const weekdays = statics.weekdays && statics.weekdays.length ? statics.weekdays : ['Day'];
  const perHour = perDay / 24;
  const cal = {
    perDay, perYear, weekdays,
    day: (slot) => Math.floor(slot / perDay),
    clock(slot) {
      const s = ((slot % perDay) + perDay) % perDay;
      const hh = Math.floor(s / perHour);
      const mm = Math.round(((s / perHour) - hh) * 60);
      return `${String(hh).padStart(2, '0')}:${String(mm).padStart(2, '0')}`;
    },
    hour: (slot) => (((slot % perDay) + perDay) % perDay) / perHour,
    weekday: (day) => weekdays[((day % weekdays.length) + weekdays.length) % weekdays.length],
    year: (day) => Math.floor(day / perYear) + 1,
    /** "Day 12" - days are shown counting from 1. */
    dayLabel: (day) => `Day ${day + 1}`,
    /** "Today", "Yesterday" or "Day 9, Midweek". */
    relDay(day, today) {
      if (day === today) return `Today · ${cal.weekday(day)}`;
      if (day === today - 1) return `Yesterday · ${cal.weekday(day)}`;
      return `Day ${day + 1} · ${cal.weekday(day)}`;
    },
    /** A moment: "day 12 at 14:30". */
    moment: (slot) => `day ${cal.day(slot) + 1} at ${cal.clock(slot)}`,
    /** How long from `now` until `slot`, in words. */
    until(slot, now) {
      const d = slot - now;
      if (d <= 0) return 'now';
      if (d < perHour) return 'within the hour';
      if (d < perDay) return `in ${Math.round(d / perHour)} hours`;
      const days = Math.round(d / perDay);
      return `in ${days} day${days === 1 ? '' : 's'}`;
    },
    /** Age of a span of days in words: "3 days", "2 years". */
    span(days) {
      if (days >= perYear * 2) return `${Math.floor(days / perYear)} years`;
      return `${days} day${days === 1 ? '' : 's'}`;
    },
  };
  return cal;
}

/** Wait for the browser to paint (so a "working" state is visible before a long call). */
export function nextPaint() {
  return new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
}

/** Tiny event emitter. */
export class Emitter {
  constructor() { this.map = new Map(); }
  on(name, fn) {
    if (!this.map.has(name)) this.map.set(name, new Set());
    this.map.get(name).add(fn);
    return () => this.map.get(name).delete(fn);
  }
  emit(name, arg) {
    const set = this.map.get(name);
    if (!set) return;
    for (const fn of Array.from(set)) {
      try { fn(arg); } catch (err) { console.error(err); }
    }
  }
}

/**
 * A statute's condition or amount, made a little easier to read: names lose
 * their underscores and the logical signs become words. The formula itself is
 * left as the simulation gave it.
 */
export function readableRule(expr) {
  return String(expr)
    .replace(/&&/g, ' and ').replace(/\|\|/g, ' or ')
    .replace(/!=/g, ' is not ').replace(/==/g, ' is ')
    .replace(/>=/g, ' ≥ ').replace(/<=/g, ' ≤ ')
    .replace(/!\s*(?=[A-Za-z(])/g, 'not ')
    .replace(/([A-Za-z0-9])_(?=[A-Za-z0-9])/g, '$1 ')
    .replace(/\s+/g, ' ').trim();
}

/**
 * Render the simulation's wording, in which conditions and amounts appear as
 * `backticked` or [bracketed] formulas: those become small formula chips.
 */
export function withRules(text) {
  const s = String(text == null ? '' : text);
  const out = [];
  let buf = '';
  const chip = (expr) => {
    if (buf) { out.push(buf); buf = ''; }
    out.push(h('code', { class: 'rule', title: `As written in the statute: ${expr}`, text: readableRule(expr) }));
  };
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === '`') {
      const j = s.indexOf('`', i + 1);
      if (j > i) { chip(s.slice(i + 1, j)); i = j; continue; }
    } else if (c === '[') {
      // Find the matching bracket, skipping over quoted strings and inner lists.
      let depth = 0, j = i, quote = '';
      for (; j < s.length; j++) {
        const d = s[j];
        if (quote) { if (d === quote) quote = ''; continue; }
        if (d === '"') quote = d;
        else if (d === '[') depth++;
        else if (d === ']' && --depth === 0) break;
      }
      if (j < s.length && j > i + 1) { chip(s.slice(i + 1, j)); i = j; continue; }
    }
    buf += c;
  }
  if (buf) out.push(buf);
  return out;
}
