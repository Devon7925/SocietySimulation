// Everyone in the town, searchable and sortable; a row opens the person.
import { h, put, clear, fmt, table } from '../dom.js';

const S = { q: '', sort: 'wellbeing', dir: 1, page: 0, rows: null, day: -1 };
const PAGE = 150;
const HOUSING = { owner: 'owns', renter: 'rents', guest: 'guest', lodger: 'lodger', rough: 'rough' };

async function load(app) {
  const day = Math.floor((app.frame?.slot || 0) / 96);
  if (S.rows && S.day === day) return S.rows;
  const rows = [];
  for (let off = 0; ; off += 2000) {
    const r = await app.client.call({ cmd: 'roster', offset: off, limit: 2000 });
    rows.push(...r.people);
    if (r.people.length < 2000) break;
  }
  S.rows = rows; S.day = day;
  return rows;
}

export async function render(app, el) {
  const rows = await load(app);
  const q = S.q.toLowerCase();
  const list = rows.filter((p) => !q || p.name.toLowerCase().includes(q) || (p.job || '').toLowerCase().includes(q) || (p.district || '').toLowerCase().includes(q) || (p.office || '').toLowerCase().includes(q) || (p.party || '').toLowerCase().includes(q));
  const key = S.sort;
  list.sort((a, b) => { const x = a[key], y = b[key]; return (typeof x === 'string' ? String(x).localeCompare(String(y)) : (x ?? -1e9) - (y ?? -1e9)) * S.dir; });
  const pages = Math.max(1, Math.ceil(list.length / PAGE));
  S.page = Math.min(S.page, pages - 1);
  const search = h('input.search', { type: 'search', placeholder: 'Search by name, work, district, office or party', value: S.q });
  search.addEventListener('input', () => { S.q = search.value; S.page = 0; clearTimeout(S.t); S.t = setTimeout(() => render(app, el).then(() => { const s = el.querySelector('.search'); s.focus(); s.setSelectionRange(s.value.length, s.value.length); }), 200); });
  const head = (k, label) => h('button.btn.small' + (S.sort === k ? '.on' : ''), { type: 'button', on: { click: () => { S.dir = S.sort === k ? -S.dir : -1; S.sort = k; render(app, el); } } }, label + (S.sort === k ? (S.dir > 0 ? ' ↑' : ' ↓') : ''));
  put(clear(el), 
    h('div.row', search, h('span.sub', ` ${list.length} of ${rows.length}`)),
    h('div.row', h('span.sub', 'Sort: '), head('name', 'name'), head('age', 'age'), head('wellbeing', 'wellbeing'), head('wealth', 'wealth'), head('trust', 'trust'), head('engagements', 'engagements')),
    table(list.slice(S.page * PAGE, (S.page + 1) * PAGE), [
      { label: 'Name', get: (p) => h('b', p.name) }, { label: 'Age', num: true, get: (p) => String(p.age) }, { label: 'Work', get: (p) => `${p.job}${p.engagements > 1 ? ` +${p.engagements - 1}` : ''}` },
      { label: 'District', get: (p) => p.district }, { label: 'Home', get: (p) => HOUSING[p.tenure] || p.tenure || p.housing }, { label: 'Wealth', num: true, get: (p) => fmt(p.wealth) },
      { label: 'Wellbeing', num: true, get: (p) => fmt(p.wellbeing, 1) }, { label: 'Trust', num: true, get: (p) => fmt(p.trust, 2) }, { label: 'Office', get: (p) => p.office || '' }, { label: 'Party', get: (p) => p.party || '' },
    ], { compact: true, onRow: (p) => app.showPerson(p.id) }),
    pages > 1 ? h('div.row', h('button.btn.small', { type: 'button', disabled: S.page === 0, on: { click: () => { S.page--; render(app, el); } } }, '←'), h('span.sub', ` page ${S.page + 1} of ${pages} `),
      h('button.btn.small', { type: 'button', disabled: S.page >= pages - 1, on: { click: () => { S.page++; render(app, el); } } }, '→')) : null,
  );
}
