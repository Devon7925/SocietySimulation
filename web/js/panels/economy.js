// Markets, firms, banks and loans, land and housing.
import { h, clear, fmt, pct, section, kv, tabs, goodChip, table, bar, sparkline } from '../dom.js';
import { ownerText } from './place.js';

let tab = 'markets';
let sortKey = 'sold';
let firmFilter = '';
let el0 = null;

export function render(app, el) {
  el0 = el;
  const body = h('div.tab-body');
  clear(el).append(tabs([['markets', 'Markets'], ['firms', 'Firms'], ['finance', 'Banks and loans'], ['land', 'Land and housing'], ['trends', 'Trends']], tab, (k) => { tab = k; render(app, el); }), body);
  body.append(h('p.empty', 'Asking…'));
  ({ markets, firms, finance, land, trends })[tab](app, body).catch((e) => clear(body).append(h('p.empty', String(e.message || e))));
}
export function onDay(app) { if (el0 && app.panel === 'economy' && tab !== 'firms') render(app, el0); }

async function markets(app, el) {
  const m = await app.client.call({ cmd: 'market' });
  app._market = m;
  const c = app.codex;
  const rows = m.goods.filter((g) => g.sellers.length || g.sold > 0).map((g) => {
    const top = g.sellers.slice().sort((a, b) => b.sold - a.sold)[0];
    const total = g.sellers.reduce((a, s) => a + s.sold, 0);
    return { ...g, top, topShare: total > 0 && top ? top.sold / total : g.sellers.length === 1 ? 1 : 0, base: c.goods[g.good]?.base_price || 0 };
  });
  const sorters = { sold: (a, b) => b.sold * b.price - a.sold * a.price, conc: (a, b) => b.concentration - a.concentration, name: (a, b) => a.name.localeCompare(b.name), markup: (a, b) => b.price / (b.base || 1) - a.price / (a.base || 1) };
  rows.sort(sorters[sortKey] || sorters.sold);
  const power = rows.filter((r) => r.concentration > 0.5 && r.sold > 0).length;
  clear(el).append(
    h('p.sub', `${rows.length} goods are on sale; ${power} are sold mostly by one seller (concentration above 0.5: the sum of squared shares of yesterday's sales). Wages are per hour by craft. ${m.traders_in ? 'The traders are in town.' : 'The traders are away.'} ${m.gigs} gigs posted.`),
    h('div.row', 'Sort by ', ['sold', 'conc', 'markup', 'name'].map((k) => h('button.btn.small' + (k === sortKey ? '.on' : ''), { type: 'button', on: { click: () => { sortKey = k; markets(app, el); } } }, { sold: 'turnover', conc: 'market power', markup: 'price over founding', name: 'name' }[k]))),
    table(rows, [
      { label: 'Good', get: (r) => goodChip(app, r.good) },
      { label: 'Class', get: (r) => r.class },
      { label: 'Price', num: true, get: (r) => fmt(r.price, 2) },
      { label: 'vs founding', num: true, title: 'price over the founding reckoning', get: (r) => (r.base ? `×${fmt(r.price / r.base, 2)}` : '–') },
      { label: 'Sold', num: true, get: (r) => fmt(r.sold, 1) },
      { label: 'Sellers', num: true, get: (r) => String(r.sellers.length) },
      { label: 'Concentration', get: (r) => h('span', bar(r.concentration, { colour: r.concentration > 0.5 ? 'var(--neg)' : 'var(--pos)', width: 70 }), ` ${fmt(r.concentration, 2)}`) },
      { label: 'Largest seller', get: (r) => (r.top ? h('span', h('a', { href: '#', on: { click: (e) => { e.preventDefault(); e.stopPropagation(); app.showFirm(r.top.firm); } } }, r.top.name), ` ${pct(r.topShare)}`) : '–') },
    ], { compact: true }),
    section('Wages by craft', table(m.wages.filter((w) => w.wage > 0), [{ label: 'Craft', get: (w) => w.craft }, { label: 'Median wage', num: true, get: (w) => `${fmt(w.wage, 2)}/h` }], { compact: true })),
  );
}

async function firms(app, el) {
  const r = await app.client.call({ cmd: 'firms' });
  const c = app.codex;
  let list = r.firms;
  const q = firmFilter.toLowerCase();
  if (q) list = list.filter((f) => f.name.toLowerCase().includes(q) || f.makes.some((g) => c.goods[g]?.name.includes(q)));
  list.sort((a, b) => b.staff - a.staff || b.revenue - a.revenue);
  const banks = r.firms.filter((f) => f.bank).length, agencies = r.firms.filter((f) => f.agency).length;
  const losing = r.firms.filter((f) => f.avg_profit < 0).length;
  const shown = list.slice(0, 300);
  clear(el).append(
    h('p.sub', `${r.firms.length} firms open: ${agencies} agencies of the state, ${banks} banks, ${losing} losing money on average. A firm is whoever runs some lines at some sites with some staff.`),
    h('input.search', { type: 'search', value: firmFilter, placeholder: 'Find a firm, or what it makes…', on: { change: (e) => { firmFilter = e.target.value; firms(app, el); } } }),
    table(shown, [
      { label: 'Firm', get: (f) => h('span', h('b', f.name), f.agency ? h('span.badge', 'state') : null, f.bank ? h('span.badge', 'bank') : null) },
      { label: 'Kind', get: (f) => f.kind },
      { label: 'Makes', get: (f) => h('span.chips', f.makes.slice(0, 4).map((g) => goodChip(app, g))) },
      { label: 'Lines', num: true, get: (f) => String(f.lines.length) },
      { label: 'Staff', num: true, get: (f) => String(f.staff) },
      { label: 'Wants', num: true, get: (f) => (f.wanted ? String(f.wanted) : '') },
      { label: 'Revenue', num: true, get: (f) => fmt(f.revenue) },
      { label: 'Profit', num: true, get: (f) => h('span', { style: { color: f.profit < 0 ? 'var(--neg)' : '' } }, fmt(f.profit)) },
      { label: 'Till', num: true, get: (f) => fmt(f.cash) },
    ], { compact: true, onRow: (f) => app.showFirm(f.id) }),
    list.length > shown.length ? h('p.sub', `and ${list.length - shown.length} more: narrow the search.`) : null,
  );
}

async function finance(app, el) {
  const r = await app.client.call({ cmd: 'finance' });
  clear(el).append(
    kv([['Coin in the town', fmt(r.money_supply)], ['Deposits', fmt(r.deposits)], ['Lent out', fmt(r.lent)], ['Loans open', `${r.open_loans} (${r.missed} behind on payments)`]]),
    section('Banks', table(r.banks, [
      { label: 'Bank', get: (b) => h('b', b.name) }, { label: 'Owes depositors', num: true, get: (b) => fmt(b.owed) }, { label: 'Depositors', num: true, get: (b) => String(b.depositors) },
      { label: 'Till', num: true, get: (b) => fmt(b.cash) }, { label: 'Cover', num: true, title: 'till over deposits: what it could pay out at once', get: (b) => (b.owed > 0 ? pct(b.cash / b.owed) : '–') },
      { label: 'Lent', num: true, get: (b) => `${fmt(b.lent)} (${b.loans})` }, { label: 'Pays', num: true, get: (b) => `${(b.pays * 100).toFixed(3)}%/d` }, { label: 'Charges', num: true, get: (b) => `${(b.charges * 100).toFixed(3)}%/d` },
    ], { compact: true, empty: 'No bank: nobody here keeps accounts yet.', onRow: (b) => app.showFirm(b.firm) })),
    section('Largest loans', table(r.loans, [
      { label: 'Lender', get: (l) => ownerText(app, l.lender) }, { label: 'Borrower', get: (l) => ownerText(app, l.borrower) }, { label: 'Owed', num: true, get: (l) => fmt(l.principal) },
      { label: 'Rate', num: true, get: (l) => `${(l.rate * 100).toFixed(3)}%/d` }, { label: 'Weekly', num: true, get: (l) => fmt(l.weekly_due, 2) }, { label: 'Missed', num: true, get: (l) => (l.missed ? h('b', { style: { color: 'var(--neg)' } }, String(l.missed)) : '') },
      { label: 'Secured', get: (l) => (l.secured != null ? 'on a building' : '') }, { label: 'Since', num: true, get: (l) => `day ${l.since + 1}` },
    ], { compact: true, empty: 'Nobody owes anybody.' })),
  );
}

async function land(app, el) {
  const r = await app.client.call({ cmd: 'land' });
  const hc = r.housing || {};
  const total = (hc.owned || 0) + (hc.leased || 0) + (hc.guest || 0) + (hc.nightly || 0) + (hc.rough || 0);
  const share = (n) => h('span', bar(total ? n / total : 0, { width: 90 }), ` ${n} (${pct(total ? n / total : 0)})`);
  clear(el).append(
    h('div.cols',
      section('How households are housed', kv([['Own their home', share(hc.owned || 0)], ['Rent', share(hc.leased || 0)], ['Guests of others', share(hc.guest || 0)], ['Lodge by the night', share(hc.nightly || 0)], ['Sleep rough', share(hc.rough || 0)]])),
      section('The market for homes', kv([['Median rent', `${fmt(r.median_rent, 2)} a day`], ['Empty dwellings', String(r.vacant_dwellings)], ['Plots for sale', String(r.for_sale.length)]])),
    ),
    section('By district', table(r.districts, [
      { label: 'District', get: (d) => h('b', d.name) }, { label: 'Plots', num: true, get: (d) => `${d.built}/${d.parcels} built` },
      { label: 'Land a tile', num: true, get: (d) => fmt(d.value_per_tile, 2) }, { label: 'Dwellings', num: true, get: (d) => String(d.dwellings) },
      { label: 'Empty', num: true, get: (d) => (d.dwellings ? `${d.vacant} (${pct(d.vacant / d.dwellings)})` : '–') }, { label: 'Let', num: true, get: (d) => String(d.leased) },
      { label: 'Median rent', num: true, get: (d) => (d.leased ? fmt(d.median_rent, 2) : '–') }, { label: 'Rooms free', num: true, get: (d) => (d.rooms ? `${d.rooms_free}/${d.rooms}` : '–') },
      { label: 'For sale', num: true, get: (d) => String(d.for_sale) }, { label: 'Disorder', get: (d) => bar(d.disorder, { colour: 'var(--neg)', width: 50 }) },
    ], { compact: true })),
    h('div.cols',
      section('Cheapest to let', table(r.to_let.slice(0, 20), [{ label: 'Where', get: (u) => h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.goToPlace(u.place); app.showPlace(u.place); } } }, u.name) }, { label: 'District', get: (u) => u.district }, { label: 'Asks', num: true, get: (u) => fmt(u.ask, 2) }, { label: 'Quality', num: true, get: (u) => fmt(u.quality, 2) }], { compact: true, empty: 'Nothing to let.' })),
      section('Cheapest for sale', table(r.for_sale.slice(0, 20), [{ label: 'Plot', get: (p) => h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.showParcel(p.parcel); } } }, p.building || `plot ${p.parcel}`) }, { label: 'District', get: (p) => p.district }, { label: 'Owner', get: (p) => ownerText(app, p.owner) }, { label: 'Asks', num: true, get: (p) => fmt(p.ask) }, { label: 'Days', num: true, get: (p) => String(p.idle_days) }], { compact: true, empty: 'Nothing for sale.' })),
    ),
  );
}

async function trends(app, el) {
  const hst = await app.client.call({ cmd: 'history' });
  const rows = [['population', 'People'], ['wellbeing', 'Mean wellbeing'], ['trust', 'Trust in government'], ['median_wage', 'Median wage'], ['median_wealth', 'Median wealth'], ['median_rent', 'Median rent'], ['cost_of_living', 'Cost of living'], ['unemployment', 'Out of work'], ['gini', 'Gini of wealth'], ['treasury', 'Treasury'], ['revenue', 'Revenue'], ['spending', 'Spending'], ['firms', 'Firms'], ['rough', 'Sleeping rough'], ['offences', 'Offences'], ['protesters', 'Protesters'], ['money_supply', 'Coin'], ['lent', 'Lent']];
  clear(el).append(
    h('p.sub', `Day by day since the founding (${hst.day.length} days).`),
    h('div.trends', rows.map(([k, label]) => { const v = hst[k] || []; return h('div.trend', h('span', label), sparkline(v, { width: 160 }), h('b', fmt(v[v.length - 1], 2))); })),
    section('Prices of the most traded goods', h('div.trends', hst.goods.map((g) => ({ ...g, last: g.price[g.price.length - 1] || 0 })).filter((g) => g.last > 0).slice(0, 24).map((g) => h('div.trend', goodChip(app, g.good), sparkline(g.price, { width: 160, colour: '#7f9cf5' }), h('b', fmt(g.last, 2)))))),
  );
}
