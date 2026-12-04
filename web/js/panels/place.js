// Places, parcels, buildings and firms in the inspector.
import { h, clear, fmt, section, kv, personLink, table, goodChip, cap } from '../dom.js';
import { buildingLook, drawBuilding, ACTIVITY_COLOURS } from '../look.js';

export function ownerText(app, o) {
  if (!o || o.kind === 'none') return 'nobody';
  if (o.kind === 'firm') return h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.showFirm(o.id); } } }, o.name);
  return `${o.name}${o.kind === 'state' ? ' (the state)' : ''}`;
}

/** A small picture of a building type, drawn from its seeds as the map draws it. */
export function swatch(type, w = 46, hgt = 30) {
  const c = h('canvas.swatch', { width: w * 2, height: hgt * 2, style: { width: w + 'px', height: hgt + 'px' } });
  const ctx = c.getContext('2d');
  ctx.scale(2, 2);
  ctx.fillStyle = '#4e6040'; ctx.fillRect(0, 0, w, hgt);
  drawBuilding(ctx, buildingLook(type), 4, 3, w - 8, hgt - 6, 9, 1);
  return c;
}

function tenureText(t) {
  if (!t) return '';
  switch (t.tenure) {
    case 'vacant': return 'empty';
    case 'held': return 'used by the owner';
    case 'lease': return `let at ${fmt(t.rent, 2)} a day${t.arrears > 0 ? `, ${fmt(t.arrears)} in arrears` : ''}`;
    case 'nightly': return 'let by the night';
    default: return t.tenure;
  }
}

function buildingSection(app, b) {
  const type = app.codex.buildings[b.type];
  const units = b.units || [];
  const counts = {};
  for (const u of units) { const k = `${u.kind}: ${tenureText(u.tenure)}`; counts[k] = (counts[k] || 0) + 1; }
  return section('The building',
    h('div.row', swatch(type), h('div', h('b', type ? cap(type.name) : b.type_name), h('div.sub', `${b.class} · ${b.storeys} storey${b.storeys > 1 ? 's' : ''}${type?.gloss ? ' · ' + type.gloss : ''}`))),
    kv([
      ['Owner', ownerText(app, b.owner)], ['Condition', `${Math.round(b.condition * 100)}%`], ['Value', fmt(b.value)], ['Built', `day ${b.built_day + 1}`],
      b.firms.length ? ['Firms here', h('span', b.firms.map((f, i) => [i ? ', ' : '', h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.showFirm(f.id); } } }, f.name)]))] : null,
    ]),
    units.length ? h('ul.units', Object.entries(counts).map(([k, n]) => h('li', `${n} × ${k}`))) : null,
  );
}

export async function renderPlace(app, el, id) {
  const p = await app.client.try({ cmd: 'place', id });
  if (!p) { clear(el).append(h('p.empty', 'Nothing there.')); return; }
  const parcel = p.building ? await app.client.try({ cmd: 'parcel', id: p.building.parcel }) : null;
  clear(el).append(
    h('header.insp-head', h('div.insp-title', h('h2', p.name), h('div.sub', `${p.kind}${p.public ? ' · open to all' : ''} · ${p.district}`))),
    section(`Here now: ${p.count}`, h('ul.present', p.present.slice(0, 60).map((x) => h('li', h('span.dot', { style: { background: ACTIVITY_COLOURS[app.st.activities[x.activity]] || '#aaa' } }), personLink(app, x), h('span.sub', ` ${x.doing || ''}`)))), p.count > 60 ? h('p.sub', `and ${p.count - 60} more`) : null),
    p.building ? buildingSection(app, p.building) : null,
    parcel ? parcelSection(app, parcel) : null,
  );
}

function parcelSection(app, p) {
  const z = p.zone || {};
  return section('The plot',
    kv([
      ['District', p.district], ['Owner', ownerText(app, p.owner)], ['Land value', `${fmt(p.land_value)} (${fmt(p.land_value / Math.max(1, p.rect[2] * p.rect[3]), 2)} a tile)`],
      p.for_sale != null ? ['For sale', `asking ${fmt(p.for_sale)}`] : null,
      ['Zone', z.zone || (z.allow_classes || z.forbid_classes || z.max_storeys ? 'restricted' : 'none: anything may be built')],
      z.max_storeys ? ['Storeys at most', String(z.max_storeys)] : null,
      ['Size', `${p.rect[2]} × ${p.rect[3]} tiles`],
    ]),
    p.resources.length ? h('div', h('div.sub', 'The land holds:'), h('ul.units', p.resources.map((r) => h('li', `${r.name}: ${fmt(r.amount, 1)} of ${fmt(r.cap, 1)}`)))) : null,
  );
}

export async function renderParcel(app, el, id) {
  const p = await app.client.try({ cmd: 'parcel', id });
  if (!p) { clear(el).append(h('p.empty', 'No plot there.')); return; }
  clear(el).append(h('header.insp-head', h('div.insp-title', h('h2', `Plot ${p.id}`), h('div.sub', p.district))), p.building ? buildingSection(app, p.building) : h('p.sub', 'Empty ground.'), parcelSection(app, p));
}

export async function renderFirm(app, el, id) {
  const f = await app.client.try({ cmd: 'firm', id });
  if (!f) { clear(el).append(h('p.empty', 'No such firm.')); return; }
  const c = app.codex;
  const coin = app.coin();
  const y = f.yesterday || {};
  const profit = (y.revenue || 0) + (y.subsidy || 0) - (y.wages || 0) - (y.input_cost || 0) - (y.rent || 0) - (y.interest || 0) - (y.upkeep || 0) - (y.tax || 0);
  clear(el).append(
    h('header.insp-head', h('div.insp-title', h('h2', f.name), h('div.sub', `${f.kind}${f.jurisdiction ? ' of ' + f.jurisdiction : ''} · since day ${f.founded_day + 1}${f.open ? '' : ' · closed'}`))),
    section('Who', kv([
      ['Owners', h('span', f.owners.map((o, i) => [i ? ', ' : '', ownerText(app, o.owner), ` ${Math.round(o.share * 100)}%`]))],
      ['Manager', f.manager ? personLink(app, f.manager) : '–'],
      ['Staff', String(f.staff.length)],
      f.wanted.length ? ['Wants hands', f.wanted.map((w) => `${w.hands} ${w.craft}`).join(', ')] : null,
    ]), h('div.members', f.staff.slice(0, 30).map((s) => h('span.member', personLink(app, s))))),
    section('Lines', f.lines.length ? h('ul.lines', f.lines.map((l) => { const r = c.recipes[l.recipe]; return h('li', h('b', l.name || r?.name || '?'), ` ×${l.stations} at `, h('a', { href: '#', on: { click: (e) => { e.preventDefault(); const s = f.sites.find((x) => x.building === l.site); if (s) { app.goToPlace(s.place); } } } }, f.sites.find((x) => x.building === l.site)?.name || 'a site'), r && !r.hidden ? h('div.recipe', recipeLine(app, r)) : null); })) : h('p.empty', 'No lines.')),
    section('Prices and wages', h('div.chips', f.prices.map((p) => h('span.chip', goodChip(app, p.good), ` ${fmt(p.value, 2)}`))), f.wages.length ? h('div.sub', f.wages.map((w) => `${w.craft} ${fmt(w.wage, 2)}/h`).join(' · ')) : null),
    section('Books, yesterday', kv([
      ['Revenue', fmt(y.revenue)], ['Wages', fmt(y.wages)], ['Inputs', fmt(y.input_cost)], ['Rent', fmt(y.rent)], ['Interest', fmt(y.interest)], ['Tax', fmt(y.tax)],
      ['Profit', h('b', { style: { color: profit < 0 ? 'var(--neg)' : 'var(--pos)' } }, fmt(profit))], ['Average profit', fmt(f.avg_profit)], ['Till', `${fmt(f.cash)} ${coin}`],
    ])),
    f.bank ? section('Bank', kv([['Owes depositors', fmt(f.bank.owed)], ['Depositors', String(f.bank.depositors)], ['Pays', `${(f.bank.pays * 100).toFixed(3)}% a day`], ['Charges', `${(f.bank.charges * 100).toFixed(3)}% a day`]])) : null,
    f.stock.length ? section('Stock', h('div.chips', f.stock.slice(0, 20).map((s) => h('span.chip', goodChip(app, s.good), ` ${fmt(s.quantity, 1)}`)))) : null,
    f.mandate ? section('Mandate', h('pre.json', JSON.stringify(f.mandate, null, 1))) : null,
  );
}

/** inputs (+ tools, hours of crafts) -> outputs, as chips. */
export function recipeLine(app, r, onGood) {
  const c = app.codex;
  const goods = (list) => list.map(([g, q], i) => [i ? ' + ' : '', h('span', fmt(q, q < 1 ? 2 : 1), ' '), goodChip(app, g, onGood)]);
  return h('span.rline',
    r.site ? h('span.chip.res', `${c.resources[r.site[0]]?.name || '?'} ${fmt(r.site[1], 1)}`) : null,
    r.site && r.inputs.length ? ' + ' : null,
    goods(r.inputs),
    r.tools && r.tools.length ? h('span.sub', ' with ', goods(r.tools)) : null,
    h('span.sub', ' · ', r.labour.map(([s, hrs]) => `${fmt(hrs, 1)}h ${c.skills[s]?.name || '?'}`).join(', '), ' → '),
    goods(r.outputs),
  );
}

export { table };
