// Everyone in the town, as a sortable table. Click a row to follow that person.
import { h, fill, setText, fmt, syncList, plural } from '../util.js';
import { dmeter, meter, empty } from '../ui.js';

const COLS = [
  { key: 'name', label: 'Name', get: (p) => p.name, text: true },
  { key: 'age', label: 'Age', get: (p) => p.age, num: true },
  { key: 'job', label: 'Work', get: (p) => (p.job === 'none' ? 'no work' : p.job), text: true },
  { key: 'ward', label: 'Ward', get: (p) => p.ward || 'homeless', text: true },
  { key: 'wellbeing', label: 'Wellbeing', get: (p) => p.wellbeing, num: true, title: 'From −1 (wretched) to +1 (flourishing)' },
  { key: 'trust', label: 'Trust', get: (p) => p.trust, num: true, title: 'How far they regard the government as rightful' },
  { key: 'wealth', label: 'Household wealth', get: (p) => p.wealth, num: true, title: 'Money and property of their household, in coins' },
  { key: 'office', label: 'Office', get: (p) => p.office || '', text: true },
];

export class RosterSheet {
  constructor(app) {
    this.app = app;
    this.sort = { key: 'name', dir: 1 };
    this.query = '';
    this.search = h('input', { class: 'input', type: 'search', placeholder: 'Find a name, a trade, a ward…', 'aria-label': 'Find people', oninput: () => { this.query = this.search.value.trim().toLowerCase(); this.render(); } });
    this.count = h('span', { class: 'hint' });
    this.headRow = h('tr');
    this.tbody = h('tbody');
    this.noneEl = h('div');
    this.el = h('div', { class: 'roster' },
      h('div', { class: 'filter-row' }, this.search, this.count),
      h('div', { class: 'table-wrap' }, h('table', { class: 'table' }, h('thead', null, this.headRow), this.tbody)),
      this.noneEl);
    this._head();
    app.events.on('tick', () => { if (app.sheetOpen('people')) this.refresh(); });
    app.events.on('world', () => { if (app.sheetOpen('people')) this.refresh(); });
    app.events.on('select', () => { if (app.sheetOpen('people')) this._mark(); });
  }

  show() { this.refresh(); }

  _head() {
    fill(this.headRow, COLS.map((c) => {
      const on = this.sort.key === c.key;
      return h('th', { scope: 'col', class: c.num ? 'num' : '', 'aria-sort': on ? (this.sort.dir > 0 ? 'ascending' : 'descending') : 'none' },
        h('button', { class: 'th-btn', type: 'button', title: c.title || `Sort by ${c.label.toLowerCase()}`, onclick: () => {
          if (this.sort.key === c.key) this.sort.dir = -this.sort.dir;
          else this.sort = { key: c.key, dir: c.num && c.key !== 'age' ? -1 : 1 };
          this._head(); this.render();
        } }, c.label, h('span', { class: 'sort-mark', text: on ? (this.sort.dir > 0 ? ' ▲' : ' ▼') : '' })));
    }));
  }

  refresh() {
    this.app.refreshNames(true);
    this.render();
  }

  render() {
    const app = this.app;
    const people = (app.roster || []).slice();
    const col = COLS.find((c) => c.key === this.sort.key) || COLS[0];
    const q = this.query;
    const rows = people.filter((p) => !q || `${p.name} ${p.job} ${p.ward} ${p.office || ''}`.toLowerCase().includes(q));
    rows.sort((a, b) => {
      const x = col.get(a), y = col.get(b);
      const c = col.text ? String(x).localeCompare(String(y)) : (x || 0) - (y || 0);
      return (c || a.name.localeCompare(b.name)) * this.sort.dir;
    });
    setText(this.count, q ? `${rows.length} of ${plural(people.length, 'person', 'people')}` : plural(people.length, 'person', 'people'));
    fill(this.noneEl, rows.length ? null : empty(people.length ? 'Nobody matches.' : 'There is nobody in the town.'));
    syncList(this.tbody, rows, (p) => p.id, (p) => {
      const cells = { wb: dmeter(0), wbv: h('span', { class: 'part-value' }), tr: meter(0, 'care'), trv: h('span', { class: 'part-value' }) };
      const tr = h('tr', { class: 'row-link', tabindex: '0', onclick: () => app.select({ type: 'person', id: p.id }), onkeydown: (e) => { if (e.key === 'Enter') app.select({ type: 'person', id: p.id }); } },
        h('td', { class: 'name' }), h('td', { class: 'num' }), h('td'), h('td'),
        h('td', { class: 'num meter-cell' }, cells.wb, cells.wbv), h('td', { class: 'num meter-cell' }, cells.tr, cells.trv), h('td', { class: 'num' }), h('td'));
      tr.cells_ = cells;
      return tr;
    }, (tr, p) => {
      const td = tr.children;
      setText(td[0], p.name);
      setText(td[1], fmt.int(p.age));
      setText(td[2], p.job === 'none' ? 'no work' : p.job);
      setText(td[3], p.ward || 'homeless');
      tr.cells_.wb.update(p.wellbeing); setText(tr.cells_.wbv, fmt.signed(p.wellbeing, 2));
      tr.cells_.tr.update(p.trust); setText(tr.cells_.trv, fmt.pct(p.trust));
      setText(td[6], fmt.num(p.wealth, 0));
      setText(td[7], p.office || '');
      tr.classList.toggle('on', Boolean(app.selected && app.selected.type === 'person' && app.selected.id === p.id));
      tr.classList.toggle('you', Boolean(app.frame && app.frame.possessing === p.id));
    });
  }

  _mark() {
    const app = this.app;
    for (const tr of this.tbody.children) tr.classList.toggle('on', Boolean(app.selected && app.selected.type === 'person' && String(app.selected.id) === tr.dataset.key));
  }
}
