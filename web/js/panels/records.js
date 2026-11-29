// The town over time: charts drawn from the simulation's daily records.
import { h, fill, fmt } from '../util.js';
import { seg, figures, empty, note } from '../ui.js';
import { chartCard, smallMultiples } from '../chart.js';
import { prefLabel, prefHint } from '../words.js';

const CHARTS = [
  { title: 'People', subtitle: 'Everyone living in the town', kind: 'count', zero: false, series: [{ key: 'population', label: 'People' }] },
  { title: 'Wellbeing and trust', subtitle: 'Average wellbeing (−1 to +1) and trust in the government (0 to 1)', kind: 'num', series: [{ key: 'wellbeing', label: 'Wellbeing' }, { key: 'trust', label: 'Trust' }] },
  { title: 'Wages and prices', subtitle: 'The middle wage in coins a day, and the cheapest price of each good in coins', kind: 'num', series: [{ key: 'median_wage', label: 'Wage' }, { key: 'food', label: 'Food' }, { key: 'wood', label: 'Wood' }, { key: 'wares', label: 'Wares' }, { key: 'ale', label: 'Ale' }] },
  { title: 'Household wealth', subtitle: 'The middle household’s money and property, in coins', kind: 'num', series: [{ key: 'median_wealth', label: 'Wealth' }] },
  { title: 'Unemployment and inequality', subtitle: 'Share of adults out of work, and how unequally wealth is held (0% equal, 100% all in one household’s hands)', kind: 'pct', series: [{ key: 'unemployment', label: 'Out of work' }, { key: 'gini', label: 'Inequality' }] },
  { title: 'Treasury', subtitle: 'Coins held by the town', kind: 'num', series: [{ key: 'treasury', label: 'Treasury' }] },
  { title: 'Treasury flows', subtitle: 'Coins taken in and paid out each day', kind: 'num', series: [{ key: 'revenue', label: 'Taken in' }, { key: 'spending', label: 'Paid out' }] },
  { title: 'Offences and punishments', subtitle: 'Counted each day', kind: 'count', series: [{ key: 'offences', label: 'Offences' }, { key: 'punished', label: 'Punished' }, { key: 'bribes', label: 'Bribes' }] },
  { title: 'Protest and want', subtitle: 'People protesting, and people without a home', kind: 'count', series: [{ key: 'protesters', label: 'Protesting' }, { key: 'homeless', label: 'Homeless' }] },
  { title: 'Coins in circulation', subtitle: 'All the money in the town', kind: 'num', zero: false, series: [{ key: 'money_supply', label: 'Coins' }] },
];

export class RecordsSheet {
  constructor(app) {
    this.app = app;
    this.range = 'all';
    this.lastDay = -1;
    this.history = null;
    this.rangeSeg = seg([
      { value: 'all', label: 'All' },
      { value: 'year', label: 'Last year', title: `The last ${app.cal.perYear} days` },
      { value: 'week', label: 'Last week', title: 'The last 7 days' },
    ], this.range, (v) => { this.range = v; this._draw(); }, 'Span of days');
    this.todayEl = h('div', { class: 'records-today' });
    this.noteEl = h('div');
    this.cards = CHARTS.map((def) => chartCard(def));
    this.prefCard = null;
    this.grid = h('div', { class: 'chart-grid' }, this.cards);
    this.el = h('div', { class: 'records' },
      h('div', { class: 'filter-row' }, h('span', { class: 'field-label', text: 'Show' }), this.rangeSeg, h('span', { class: 'hint', text: 'One point a day. Hover a chart to read a day.' })),
      this.noteEl, this.todayEl, this.grid);
    app.events.on('tick', () => { if (app.sheetOpen('records')) this.refresh(); });
    app.events.on('world', () => { this.lastDay = -1; this.history = null; if (app.sheetOpen('records')) this.refresh(true); });
    if (typeof ResizeObserver !== 'undefined') {
      this.ro = new ResizeObserver(() => { for (const c of this.cards) c.relayout(); if (this.prefCard) this.prefCard.relayout(); });
      this.ro.observe(this.grid);
    }
  }

  show() { this.refresh(true); requestAnimationFrame(() => this._draw()); }

  refresh(force) {
    const app = this.app;
    const day = app.frame ? app.frame.day : 0;
    if (!force && day === this.lastDay) return;
    const r = app.ask({ cmd: 'history' });
    if (!r.ok) { fill(this.noteEl, note('bad', `The town’s records could not be read: ${r.error}`)); return; }
    this.lastDay = day;
    this.history = r;
    this._draw();
  }

  _draw() {
    const hst = this.history;
    if (!hst) return;
    const days = hst.day || [];
    fill(this.noteEl, days.length < 2 ? empty('The records begin at the end of the first day. Let time run and the charts will fill.') : null);
    const n = days.length;
    const span = this.range === 'week' ? 7 : this.range === 'year' ? this.app.cal.perYear : n;
    const from = Math.max(0, n - span);
    const cut = (arr) => (Array.isArray(arr) ? arr.slice(from) : []);
    const view = { days: cut(days), values: {} };
    for (const key of Object.keys(hst)) if (Array.isArray(hst[key]) && key !== 'day' && key !== 'prefs') view.values[key] = cut(hst[key]);
    for (const c of this.cards) c.update(view);
    // The sixteen preferences, as small multiples on one scale.
    const prefs = Array.isArray(hst.prefs) ? hst.prefs : [];
    if (prefs.length) {
      if (!this.prefCard) {
        this.prefCard = smallMultiples({
          title: 'What the town wants',
          subtitle: 'The average of each of the sixteen preferences across adults, as change since the first day shown (all on one scale). These move only as people are born, raised, schooled, arrive and die — over generations.',
          items: prefs.map((p) => ({ key: p.name, label: prefLabel(p.name), hint: prefHint(p.name) })),
        });
        this.grid.append(this.prefCard);
      }
      const pv = { days: view.days, values: {} };
      for (const p of prefs) pv.values[p.name] = cut(p.mean);
      this.prefCard.update(pv);
    }
    const now = hst.now || {};
    fill(this.todayEl, figures([
      ['Adults', fmt.int(now.adults), 'People aged sixteen or more'],
      ['Usual income', fmt.num(now.median_income, 1), 'The middle income, coins a day'],
      ['Cost of living', fmt.num(now.cost_of_living, 1), 'Coins a day to keep one person fed and supplied'],
      ['Usual rent', fmt.num(now.median_rent, 1), 'The middle rent, coins a day'],
      ['A drink', fmt.num(now.drink_price, 1), 'A cup at the tavern, in coins'],
      ['Clinic visit', fmt.num(now.clinic_price, 1), 'In coins'],
      ['Day of school', fmt.num(now.school_price, 1), 'In coins'],
      ['Enforcers', fmt.int(now.enforcers), 'People employed to enforce the law'],
    ]));
  }
}
