// The codex: this world's goods and how they are made, its discoveries (as
// the town guesses at them), its practices and buildings, its calendar and
// dangers. Everything here is read from the codex the simulation sends; the
// tech graph shows guesses and only the grants that are plain.
import { h, clear, fmt, pct, section, kv, tabs, glyph, goodChip, table, cap, bar } from '../dom.js';
import { recipeLine, swatch } from './place.js';
import { glyphColour, hsl, indexColour } from '../look.js';

let tab = 'goods';
let selGood = null;
let selTech = null;

export function render(app, el) {
  const body = h('div.tab-body');
  const draw = () => {
    clear(el).append(tabs([['goods', 'Goods and making'], ['techs', 'Discoveries'], ['practices', 'Practices'], ['buildings', 'Buildings'], ['world', 'Calendar, culture and dangers']], tab, (k) => { tab = k; draw(); }), body);
    clear(body);
    ({ goods, techs, practices, buildings, world })[tab](app, body);
  };
  draw();
}
export function onDay() {}

const visible = (list) => list.filter((x) => !x.hidden);

// ------------------------------------------------------------ goods
/** Who makes what from what: indexes over the recipes and practices. */
function webOf(c) {
  const made = new Map(), usedIn = new Map(), toolIn = new Map(), consumedBy = new Map(), kitOf = new Map();
  const push = (m, k, v) => { if (!m.has(k)) m.set(k, []); m.get(k).push(v); };
  for (const r of visible(c.recipes)) {
    for (const [g] of r.outputs) push(made, g, r);
    for (const [g] of r.inputs) push(usedIn, g, r);
    for (const [g] of r.tools || []) push(toolIn, g, r);
  }
  for (const p of visible(c.practices)) {
    for (const [g] of p.inputs) push(consumedBy, g, p);
    for (const g of p.kit || []) push(kitOf, g, p);
  }
  return { made, usedIn, toolIn, consumedBy, kitOf };
}

function goods(app, el) {
  const c = app.codex;
  const web = webOf(c);
  const prices = app._market;
  if (!prices) app.client.try({ cmd: 'market' }).then((m) => { if (m) { app._market = m; if (tab === 'goods' && app.panel === 'codex') { render(app, document.getElementById('sheet-body')); } } });
  const detail = h('div.good-detail');
  const graph = goodsGraph(app, web, (g) => { selGood = g; showGood(app, web, detail); redraw(); });
  const redraw = graph.redraw;
  const filter = h('input.search', { type: 'search', placeholder: 'Find a good…', on: { input: (e) => { const q = e.target.value.toLowerCase(); const g = c.goods.find((x) => x.name.toLowerCase().startsWith(q)); if (q && g) { selGood = g.id; showGood(app, web, detail); redraw(); } } } });
  el.append(h('p.sub', `${c.goods.length} goods, ${visible(c.recipes).length} known or guessed-at ways of making them. Columns are steps from the land; lines run from what goes in to what comes out. Pick a good to see how it is made and what it is for, what can stand in for it and what goes with it.`),
    h('div.split', h('div.graph-wrap', filter, graph.canvas), detail));
  if (selGood == null) selGood = c.goods.find((g) => g.class === 'consumable')?.id ?? 0;
  showGood(app, web, detail);
  redraw();
}

function goodsGraph(app, web, onPick) {
  const c = app.codex;
  const tiers = new Map();
  for (const g of c.goods) { const t = g.class === 'service' ? 99 : g.tier; if (!tiers.has(t)) tiers.set(t, []); tiers.get(t).push(g); }
  const cols = [...tiers.keys()].sort((a, b) => a - b);
  const order = ['raw', 'material', 'tool', 'consumable', 'durable', 'service'];
  for (const t of cols) tiers.get(t).sort((a, b) => order.indexOf(a.class) - order.indexOf(b.class) || a.name.localeCompare(b.name));
  const rowH = 17, colW = 150, top = 22;
  const W = cols.length * colW + 20, H = top + Math.max(...cols.map((t) => tiers.get(t).length)) * rowH + 10;
  const pos = new Map();
  cols.forEach((t, i) => tiers.get(t).forEach((g, j) => pos.set(g.id, [12 + i * colW, top + j * rowH + rowH / 2])));
  const canvas = h('canvas.goods-graph', { width: W * 2, height: H * 2, style: { width: W + 'px', height: H + 'px' } });
  const ctx = canvas.getContext('2d');
  canvas.addEventListener('click', (e) => {
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left, y = e.clientY - r.top;
    for (const [id, [px, py]] of pos) if (x >= px - 4 && x <= px + colW - 20 && Math.abs(y - py) < rowH / 2) { onPick(id); return; }
  });
  const redraw = () => {
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.font = '10px system-ui'; ctx.fillStyle = '#8f8d86';
    cols.forEach((t, i) => ctx.fillText(t === 99 ? 'services' : t === 0 ? 'from the land' : `step ${t}`, 12 + i * colW, 12));
    // Which goods and recipes touch the selected one, upstream and down.
    const near = new Set();
    const hot = new Set();
    if (selGood != null) {
      near.add(selGood);
      for (const r of web.made.get(selGood) || []) { hot.add(r); for (const [g] of r.inputs) near.add(g); }
      for (const r of [...(web.usedIn.get(selGood) || []), ...(web.toolIn.get(selGood) || [])]) { hot.add(r); for (const [g] of r.outputs) near.add(g); }
    }
    for (const r of visible(c.recipes)) {
      const on = hot.has(r);
      ctx.strokeStyle = on ? 'rgba(216,178,92,0.9)' : 'rgba(160,160,150,0.10)';
      ctx.lineWidth = on ? 1.5 : 1;
      for (const [o] of r.outputs) for (const [i] of [...r.inputs, ...(r.tools || [])]) {
        const a = pos.get(i), b = pos.get(o);
        if (!a || !b) continue;
        const ax = a[0] + colW - 26, bx = b[0] - 2;
        ctx.beginPath(); ctx.moveTo(ax, a[1]); ctx.bezierCurveTo(ax + 40, a[1], bx - 40, b[1], bx, b[1]); ctx.stroke();
      }
    }
    for (const g of c.goods) {
      const [x, y] = pos.get(g.id);
      const dim = selGood != null && !near.has(g.id);
      ctx.globalAlpha = dim ? 0.35 : 1;
      ctx.fillStyle = glyphColour(g.glyph);
      ctx.beginPath(); ctx.arc(x + 4, y, 4, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = g.id === selGood ? '#d8b25c' : '#e8e6df';
      ctx.font = g.id === selGood ? 'bold 11px system-ui' : '11px system-ui';
      ctx.fillText(g.name.length > 18 ? g.name.slice(0, 17) + '…' : g.name, x + 12, y + 4);
      ctx.globalAlpha = 1;
    }
  };
  return { canvas, redraw };
}

function showGood(app, web, el) {
  const c = app.codex;
  const g = c.goods[selGood];
  if (!g) return;
  const pick = (id) => { selGood = id; render(app, document.getElementById('sheet-body')); };
  const m = app._market?.goods?.[g.id];
  const made = web.made.get(g.id) || [];
  const used = web.usedIn.get(g.id) || [];
  const tool = web.toolIn.get(g.id) || [];
  const cons = web.consumedBy.get(g.id) || [];
  const kit = web.kitOf.get(g.id) || [];
  // Substitutes: goods that serve the same wants through practices, nearest in flavour first; complements: goods a practice or recipe needs alongside it.
  const wantsOf = (gid) => { const s = new Set(); for (const p of web.consumedBy.get(gid) || []) for (const [w] of p.yields) s.add(w); return s; };
  const mine = wantsOf(g.id);
  const dist = (a, b) => Math.hypot(...a.taste.map((v, i) => v - b.taste[i]));
  const subs = mine.size ? c.goods.filter((o) => o.id !== g.id && o.class === g.class && [...wantsOf(o.id)].some((w) => mine.has(w))).sort((a, b) => dist(a, g) - dist(b, g)).slice(0, 8) : [];
  const comp = new Map();
  for (const p of [...cons, ...kit.map((x) => x)]) for (const [o] of p.inputs) if (o !== g.id) comp.set(o, (comp.get(o) || 0) + 1);
  for (const p of cons) for (const o of p.kit || []) if (o !== g.id) comp.set(o, (comp.get(o) || 0) + 1);
  for (const r of used) for (const [o] of r.inputs) if (o !== g.id) comp.set(o, (comp.get(o) || 0) + 1);
  const comps = [...comp.entries()].sort((a, b) => b[1] - a[1]).slice(0, 8).map(([id]) => id);
  const effects = (g.effects || []).map(effectWords).join('; ');
  clear(el).append(
    h('div.good-head', glyph(g.glyph, 34), h('div', h('h3', cap(g.name)), h('div.sub', `${g.gloss} · ${g.class}, by the ${g.unit}`))),
    kv([
      ['Price now', m ? `${fmt(m.price, 2)} (${m.sellers.length} seller${m.sellers.length === 1 ? '' : 's'}, ${fmt(m.sold, 1)} sold yesterday)` : '…'],
      ['Reckoned at founding', `${fmt(g.base_price, 2)}: ${fmt(g.labour_hours, 2)} hours of labour`],
      ['Outside', g.tradeable ? `the traders carry it at about ${fmt(g.outside_price, 2)}` : 'not traded with the outside'],
      g.perish ? ['Keeps', `loses ${pct(g.perish, 1)} a day`] : null,
      g.life_days ? ['Lasts', `${fmt(g.life_days, 0)} days`] : null,
      g.vice > 0.05 ? ['A vice', bar(g.vice, { colour: 'var(--serious)', width: 60 })] : null,
      effects ? ['Effects', effects] : null,
    ]),
    section(`Made by (${made.length})`, made.length ? h('ul.recipes', made.map((r) => h('li', h('b', r.name), r.tech != null ? h('span.badge', c.techs[r.tech]?.known ? 'found' : 'undiscovered') : null, h('div', recipeLine(app, r, pick)), h('div.sub', `at a ${c.buildings[r.building]?.name || '?'}${r.season && r.season.some((x) => x !== 1) ? ' · by season ' + r.season.map((x) => fmt(x, 1)).join('/') : ''}`)))) : h('p.empty', g.class === 'raw' ? 'Taken from the land.' : 'Nothing known makes it: it comes from the traders, or not at all.')),
    used.length || tool.length ? section(`Goes into (${used.length + tool.length})`, h('ul.recipes', [...used, ...tool].slice(0, 20).map((r) => h('li', h('b', r.name), tool.includes(r) ? h('span.badge', 'as a tool') : null, h('div', recipeLine(app, r, pick)))))) : null,
    cons.length || kit.length ? section('What people do with it', h('ul.recipes', [...cons, ...kit].map((p) => h('li', h('b', p.name), kit.includes(p) ? h('span.badge', 'kit') : null, h('div.sub', p.yields.map(([w, v]) => `${w} +${fmt(v, 0)}`).join(', '), ` · ${venueWords(app, p.venue)}`))))) : null,
    section('Stands in for it', subs.length ? h('div.chips', subs.map((s) => goodChip(app, s.id, pick))) : h('p.empty', 'Nothing close.')),
    section('Goes with it', comps.length ? h('div.chips', comps.map((s) => goodChip(app, s, pick))) : h('p.empty', 'Nothing in particular.')),
    m && m.sellers.length ? section('Sellers', table(m.sellers.slice().sort((a, b) => b.sold - a.sold).slice(0, 12), [
      { label: 'Firm', get: (s) => h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.showFirm(s.firm); } } }, s.name) },
      { label: 'Price', num: true, get: (s) => fmt(s.price, 2) }, { label: 'Sold', num: true, get: (s) => fmt(s.sold, 1) }], { compact: true })) : null,
  );
}

export function venueWords(app, v) {
  if (!v) return '';
  if (typeof v === 'string') return { home: 'at home', visit: 'visiting', outdoors: 'out of doors', anywhere: 'anywhere' }[v] || v;
  if (v.at != null) return `at a ${app.codex.buildings[v.at]?.name || '?'}`;
  return JSON.stringify(v);
}

export function effectWords(e) {
  const x = (f) => `×${fmt(f, 2)}`;
  const d = (n) => (n ? ` for ${fmt(n, 0)} days` : '');
  switch (e.effect) {
    case 'want_rate': return `${e.want} builds ${x(e.factor)}${d(e.days)}`;
    case 'heal': return e.points >= 0 ? `heals ${fmt(e.points, 0)}` : `harms ${fmt(-e.points, 0)}`;
    case 'mortality': return `chance of death ${x(e.factor)}${d(e.days)}`;
    case 'fertility': return `fertility ${x(e.factor)}${d(e.days)}`;
    case 'disposition': return `shifts a disposition by ${fmt(e.shift, 2)}${d(e.days)}${e.heritable ? ', heritably' : ''}`;
    case 'vigour': return `works ${x(e.factor)}${d(e.days)}`;
    case 'aptitude': return `learns ${x(e.factor)}${d(e.days)}`;
    case 'pace': return `walks ${x(e.factor)}${d(e.days)}`;
    case 'might': return `might ${x(e.factor)}${d(e.days)}`;
    case 'watch': return `offences noticed ${x(e.factor)}`;
    case 'candour': return `courts err ${x(e.factor)}`;
    case 'foresight': return `forecasts' noise ${x(e.factor)}${d(e.days)}`;
    case 'bounty': return `land-work yields ${x(e.factor)}`;
    case 'keeping': return `stocks perish ${x(e.factor)}`;
    case 'amenity': return `the neighbourhood is ${e.factor >= 1 ? 'pleasanter' : 'less pleasant'} (${x(e.factor)})`;
    case 'shield': return `a hazard's harm ${x(e.factor)}`;
    case 'contagion': return `sickness spreads ${x(e.factor)}`;
    default: return e.effect;
  }
}

// ------------------------------------------------------------ techs
function depthOf(c) {
  const d = new Map();
  const visit = (t, guard = 0) => {
    if (d.has(t.id)) return d.get(t.id);
    if (guard > 64) return 0;
    const v = t.requires.length ? 1 + Math.max(...t.requires.map((r) => visit(c.techs[r], guard + 1))) : 0;
    d.set(t.id, v);
    return v;
  };
  for (const t of c.techs) visit(t);
  return d;
}

export function grantWords(app, g) {
  const c = app.codex;
  switch (g.grants) {
    case 'recipe': { const r = c.recipes[g.recipe]; return r && !r.hidden ? `a way of making ${r.outputs.map(([o]) => c.goods[o]?.name).join(' and ')} (${r.name})` : 'a way of making something'; }
    case 'practice': return `a new practice: ${c.practices[g.practice]?.name || '?'}`;
    case 'building': return `a new building: ${c.buildings[g.building]?.name || '?'}`;
    case 'yield': return `${fmt((g.factor - 1) * 100, 0)}% more from ${c.recipes[g.recipe]?.name || '?'}`;
    case 'thrift': return `${c.recipes[g.recipe]?.name || '?'} with ${fmt((1 - g.factor) * 100, 0)}% less ${c.goods[g.good]?.name || '?'}`;
    case 'capability': return `the town's ${g.capability} +${g.levels}`;
    case 'shield': return `the ${c.hazards[g.hazard]?.name || '?'} blunted (harm ×${fmt(g.factor, 2)})`;
    case 'standing': return `from then on, town-wide: ${effectWords(g.effect)}`;
    default: return g.grants;
  }
}

function techs(app, el) {
  const c = app.codex;
  const depth = depthOf(c);
  const cols = Math.max(0, ...depth.values()) + 1;
  const byField = c.fields.map((f) => c.techs.filter((t) => t.field === f.id));
  const colW = 130, rowH = 22, top = 8, fieldGap = 14;
  // Rows: within each field, the techs of each depth stack.
  const pos = new Map();
  let y = top;
  const bands = [];
  byField.forEach((list, fi) => {
    const counts = new Array(cols).fill(0);
    for (const t of list) { const d = depth.get(t.id); pos.set(t.id, [150 + d * colW, y + counts[d] * rowH]); counts[d]++; }
    const hgt = Math.max(1, ...counts) * rowH;
    bands.push([fi, y, hgt]);
    y += hgt + fieldGap;
  });
  const W = 150 + cols * colW + 20, H = y;
  const canvas = h('canvas.tech-graph', { width: W * 2, height: H * 2, style: { width: W + 'px', height: H + 'px' } });
  const ctx = canvas.getContext('2d');
  const detail = h('div.tech-detail');
  const draw = () => {
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    ctx.clearRect(0, 0, W, H);
    for (const [fi, by, bh] of bands) {
      ctx.fillStyle = indexColour(fi, 30, 18, 0.5); ctx.fillRect(0, by - 4, W, bh + 4);
      ctx.fillStyle = indexColour(fi, 50, 70); ctx.font = 'bold 11px system-ui';
      ctx.fillText(c.fields[fi].name, 8, by + 12);
    }
    for (const t of c.techs) {
      const [bx, by] = pos.get(t.id);
      for (const r of t.requires) {
        const [ax, ay] = pos.get(r);
        const on = selTech === t.id || selTech === r;
        ctx.strokeStyle = on ? 'rgba(216,178,92,0.95)' : 'rgba(170,170,160,0.22)'; ctx.lineWidth = on ? 1.6 : 1;
        ctx.beginPath(); ctx.moveTo(ax + colW - 16, ay + 8); ctx.bezierCurveTo(ax + colW, ay + 8, bx - 14, by + 8, bx, by + 8); ctx.stroke();
      }
    }
    for (const t of c.techs) {
      const [x, yy] = pos.get(t.id);
      const w = colW - 18;
      ctx.fillStyle = t.known ? 'rgba(79,196,122,0.85)' : t.available ? 'rgba(216,178,92,0.18)' : 'rgba(255,255,255,0.05)';
      ctx.fillRect(x, yy, w, 17);
      if (!t.known && t.progress > 0) { ctx.fillStyle = 'rgba(216,178,92,0.55)'; ctx.fillRect(x, yy + 14, w * Math.min(1, t.progress / Math.max(1e-6, t.guess)), 3); }
      ctx.strokeStyle = t.id === selTech ? '#fff' : t.available ? 'rgba(216,178,92,0.9)' : 'rgba(255,255,255,0.15)';
      ctx.strokeRect(x + 0.5, yy + 0.5, w - 1, 16);
      ctx.fillStyle = t.known ? '#0d1a10' : t.available ? '#f0efec' : '#9a988f';
      ctx.font = '10.5px system-ui';
      ctx.fillText(t.name.length > 19 ? t.name.slice(0, 18) + '…' : t.name, x + 4, yy + 12);
    }
  };
  canvas.addEventListener('click', (e) => {
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left, yy = e.clientY - r.top;
    for (const [id, [px, py]] of pos) if (x >= px && x <= px + colW - 18 && yy >= py && yy <= py + 17) { selTech = id; draw(); showTech(app, detail); return; }
  });
  const known = c.techs.filter((t) => t.known).length, avail = c.techs.filter((t) => t.available).length;
  el.append(
    h('p.sub', `${known} of ${c.techs.length} found; ${avail} could be studied now. What a discovery will take is the scholars' guess, and only what is plain of it is shown: the rest is learned by finding it. Gold outline: may be studied now; green: found; the bar is work done against the guess.`),
    h('div.split', h('div.graph-wrap', canvas), detail),
  );
  if (selTech == null) selTech = c.techs.find((t) => t.available)?.id ?? 0;
  draw();
  showTech(app, detail);
}

function showTech(app, el) {
  const c = app.codex;
  const t = c.techs[selTech];
  if (!t) return;
  const field = c.fields[t.field];
  clear(el).append(
    h('h3', cap(t.name)), h('div.sub', `${field?.name || ''}: ${field?.gloss || ''}`),
    h('p.gloss', cap(t.gloss)),
    kv([
      ['State', t.known ? 'found' : t.available ? 'may be studied now' : 'needs what comes before it'],
      ['The scholars guess', `${fmt(t.guess, 0)} scholar-days`],
      ['Done so far', h('span', `${fmt(t.progress, 1)} `, t.known ? null : bar(Math.min(1, t.progress / Math.max(1e-6, t.guess)), { width: 80 }))],
      ['Studied by', c.skills[field?.scholars]?.role || '?'],
      t.materials.length ? ['Uses up', h('span', t.materials.map(([g, q], i) => [i ? ', ' : '', `${fmt(q, 2)} `, goodChip(app, g)]))] : null,
      t.requires.length ? ['Needs', t.requires.map((r) => c.techs[r].name).join(', ')] : null,
    ]),
    section(t.known ? 'What it gave' : 'What is plain of what it would give', t.grants.length ? h('ul.grants', t.grants.map((g) => h('li', grantWords(app, g)))) : h('p.empty', `Nothing is plain yet: only that it is something in ${field?.name || 'its field'}.`), t.known ? null : h('p.sub', 'There may be more besides: what a discovery holds is only partly plain before it is made.')),
  );
}

// ------------------------------------------------------------ practices
function practices(app, el) {
  const c = app.codex;
  const byWant = new Map();
  for (const p of visible(c.practices)) { const w = p.yields.length ? p.yields.slice().sort((a, b) => b[1] - a[1])[0][0] : 'other'; if (!byWant.has(w)) byWant.set(w, []); byWant.get(w).push(p); }
  const fall = c.want_fall || [];
  const wants = ['sustenance', 'rest', 'company', 'diversion', 'health', 'comfort', 'standing', 'safety'];
  el.append(h('p.sub', 'What people here do with their own time, by the want each mostly answers. Two practices for the same want are substitutes; the goods one practice needs together are complements.'));
  for (const w of [...wants, 'other']) {
    const list = byWant.get(w);
    if (!list) continue;
    const i = wants.indexOf(w);
    el.append(section(`${cap(w)}${i >= 0 && fall[i] ? ` · falls ${fmt(fall[i], 0)} a day` : ''}`, table(list, [
      { label: 'Practice', get: (p) => h('span', h('b', p.name), p.rite ? h('span.badge', 'rite') : null, p.tech != null && !c.techs[p.tech]?.known ? h('span.badge', 'undiscovered') : null) },
      { label: 'Where', get: (p) => `${venueWords(app, p.venue)}, ${p.company}` },
      { label: 'Takes', get: (p) => h('span', p.inputs.map(([g, q], k) => [k ? ' + ' : '', `${fmt(q, 2)} `, goodChip(app, g)]), (p.kit || []).length ? h('span.sub', ' kit: ', p.kit.map((g) => c.goods[g]?.name).join(', ')) : null) },
      { label: 'Gives', get: (p) => p.yields.map(([x, v]) => `${x} +${fmt(v, 0)}`).join(', ') },
      { label: 'When', get: (p) => `${fmt(p.from_hour, 0)}–${fmt(p.to_hour, 0)}h, ${p.slots / 4}h${p.rest_day_only ? ', rest days' : ''}${p.seasons?.length ? ', ' + p.seasons.map((s) => c.seasons[s]?.name).join('/') : ''}` },
      { label: 'Ages', get: (p) => `${fmt(p.min_age, 0)}–${fmt(p.max_age, 0)}` },
      { label: 'Also', get: (p) => [p.teaches ? `teaches ${c.skills[p.teaches[0]]?.name}` : '', p.vice > 0.1 ? 'a vice' : '', (p.effects || []).map(effectWords).join('; ')].filter(Boolean).join('; ') },
    ], { compact: true })));
  }
}

// ------------------------------------------------------------ buildings
function buildings(app, el) {
  const c = app.codex;
  const counts = new Map();
  for (const b of app.st.buildings) counts.set(b.type, (counts.get(b.type) || 0) + 1);
  const order = ['dwelling', 'lodging', 'works', 'ground', 'venue', 'store', 'hall', 'infra'];
  const list = visible(c.buildings).slice().sort((a, b) => order.indexOf(a.class) - order.indexOf(b.class) || a.name.localeCompare(b.name));
  el.append(h('p.sub', 'Kinds of building on this world. Each is drawn from its own seeds: no two worlds look alike.'), table(list, [
    { label: '', get: (t) => swatch(t, 40, 26) },
    { label: 'Kind', get: (t) => h('span', h('b', cap(t.name)), h('div.sub', t.gloss)) },
    { label: 'Class', get: (t) => t.class },
    { label: 'Standing', num: true, get: (t) => String(counts.get(t.id) || 0) },
    { label: 'Size', get: (t) => `${t.min_size[0]}×${t.min_size[1]} to ${t.max_size[0]}×${t.max_size[1]}, ${t.max_storeys} storey${t.max_storeys > 1 ? 's' : ''}` },
    { label: 'Built of', get: (t) => h('span', t.materials.map(([g, q], k) => [k ? ', ' : '', `${fmt(q, 1)} `, goodChip(app, g)]), h('span.sub', ` + ${fmt(t.build_hours, 0)}h ${c.skills[t.builder]?.name || ''}`)) },
    { label: 'Does', get: (t) => [(t.serves || []).map(effectWords).join('; '), t.serves?.length ? (t.reach ? `within ${t.reach} tiles` : 'town-wide') : '', t.quality ? `home quality ${fmt(t.quality, 2)}` : ''].filter(Boolean).join(' · ') },
    { label: '', get: (t) => (t.tech != null && !c.techs[t.tech]?.known ? h('span.badge', 'undiscovered') : '') },
  ], { compact: true }));
}

// ------------------------------------------------------------ world
async function world(app, el) {
  const c = app.codex;
  const cu = c.culture;
  const coin = cu.coin || 'coins';
  const gov = await app.client.try({ cmd: 'government' });
  el.append(
    h('div.cols',
      section('Calendar', kv([
        ['Week', h('span', (cu.weekdays || []).map((d, i) => h('span.chip' + ((cu.rest_days || []).includes(i) ? '.rest' : ''), d)))],
        ['Rest days', (cu.rest_days || []).length ? cu.rest_days.map((i) => cu.weekdays[i]).join(', ') : 'none by custom'],
        ['A year', `${c.seasons.reduce((a, s) => a + s.days, 0)} days`],
      ]), table(c.seasons, [{ label: 'Season', get: (s) => s.name }, { label: 'Days', num: true, get: (s) => `${s.start + 1}–${s.start + s.days}` }, { label: 'Harshness', get: (s) => bar(s.harshness, { signed: true, width: 60 }) }, { label: 'Going', num: true, get: (s) => `×${fmt(s.going, 2)}` }], { compact: true })),
      section('Custom', kv([
        ['The people', cu.people_name || '–'], ['Their coin', coin], ['They rise', `${fmt(cu.rise, 1)}h`], ['Work', `${fmt(cu.work_from, 1)}h to ${fmt(cu.work_to, 1)}h`], ['They sup', `${fmt(cu.sup, 1)}h`], ['Meals a day', String(cu.meals)],
        ['Founding wage', `${fmt(c.base_wage, 2)} ${coin} an hour`],
      ])),
      section('Trade with the outside', kv([
        ['Who comes', c.outside.name || '–'], ['How often', `every ${c.outside.every_days} days, staying ${c.outside.stay_days}`], ['Room in their holds', `${fmt(c.outside.capacity, 1)} bulk per hundred townspeople`],
        ['Their margins', `buy at ×${fmt(c.outside.buy, 2)}, sell at ×${fmt(c.outside.sell, 2)} of the outside price`],
        ['Goods they carry', String(c.goods.filter((g) => g.tradeable).length)],
      ])),
    ),
    section('Dangers', table(c.hazards, [
      { label: 'Hazard', get: (x) => h('span', h('b', cap(x.name)), h('div.sub', x.gloss)) }, { label: 'Kind', get: (x) => x.kind },
      { label: 'Chance a day, by season', get: (x) => x.chance.map((p, i) => `${c.seasons[i]?.name || i}: ${pct(p, 1)}`).join(', ') },
      { label: 'Severity', get: (x) => bar(x.severity, { colour: 'var(--neg)', width: 60 }) }, { label: 'Lasts', num: true, get: (x) => `${x.days} days` },
      { label: 'Blunted by', get: (x) => visible(c.buildings).filter((b) => (b.serves || []).some((e) => e.effect === 'shield' && e.hazard === x.id)).map((b) => b.name).join(', ') || '–' },
    ], { compact: true })),
    section('What the land holds', h('div.chips', c.resources.map((r) => h('span.chip', { title: r.gloss }, glyph(r.glyph, 14), r.name, h('span.sub', ` ${r.renewal > 0 ? 'renews' : 'runs out'}`))))),
    gov ? section('What the town can do', h('div.caps', gov.capabilities.map((x) => h('div.cap', h('span', x.name), h('b', String(x.level)))))) : null,
    section('Crafts', h('div.chips', c.skills.map((s) => h('span.chip', { title: `${fmt(s.learn_days, 0)} days to learn; ${pct(s.bookish)} book-learning` }, `${s.name} (${s.role})`)))),
  );
}
