// A place: who owns it, who lives or works there, who is there now, and the
// books of the business that occupies it.
import { h, fill, setText, fmt, syncList } from '../util.js';
import { kv, section, empty, figures } from '../ui.js';
import { placeKind } from '../words.js';
import { directOrder } from './shared.js';

export class PlacePanel {
  constructor(app, id) {
    this.app = app;
    this.id = id;
    this.nameEl = h('h2', { class: 'insp-name' });
    this.subEl = h('div', { class: 'insp-sub' });
    this.body = h('div', { class: 'insp-body' });
    this.presentEl = h('ul', { class: 'people-list present' });
    this.presentTitle = h('h3', { class: 'sec-title' });
    this.orderEl = h('div');
    this.el = h('div', { class: 'insp place-panel' },
      h('header', { class: 'insp-head' },
        h('div', { class: 'insp-titles' }, this.nameEl, this.subEl),
        h('button', { class: 'icon-btn', type: 'button', title: 'Close', 'aria-label': 'Close', onclick: () => app.select(null) }, '✕')),
      h('div', { class: 'insp-scroll' }, this.body, h('section', { class: 'sec' }, this.presentTitle, this.presentEl), this.orderEl));
    this.offs = [app.events.on('tick', () => this.refresh()), app.events.on('changed', () => this.refresh()), app.events.on('gov', () => this._orders())];
    this._orders();
    this.refresh();
  }

  destroy() { for (const off of this.offs) off(); }

  /** If any enforcement unit answers to the player, they may post it here. */
  _orders() {
    const app = this.app;
    const key = app.myUnits().map((u) => u.name).join('|');
    if (key === this._orderKey) return;
    this._orderKey = key;
    fill(this.orderEl, key ? h('section', { class: 'sec' }, h('h3', { class: 'sec-title', text: 'Your orders' }),
      h('p', { class: 'hint', text: 'An enforcement unit that answers to you can be posted here.' }), directOrder(app, { place: this.id })) : null);
  }

  refresh() {
    const app = this.app;
    const d = app.ask({ cmd: 'place', id: this.id });
    if (!d.ok) { fill(this.body, empty(`Nothing can be shown for this place: ${d.error}`)); return; }
    setText(this.nameEl, d.name);
    setText(this.subEl, `${placeKind(d.kind)} in ${d.ward}`);
    // Who is here changes every few minutes; the rest only when the facts change.
    const present = d.present || [];
    setText(this.presentTitle, present.length ? `Here now (${present.length})` : 'Here now');
    if (!present.length) fill(this.presentEl, h('li', { class: 'empty', text: 'Nobody.' }));
    else {
      if (this.presentEl.firstChild && !this.presentEl.firstChild.dataset.key) fill(this.presentEl);
      syncList(this.presentEl, present, (p) => p.id,
        (p) => h('li', null, app.personLink(p.id, p.name), h('span', { class: 'muted doing-line' })),
        (node, p) => setText(node.lastChild, p.doing ? ` — ${p.doing}` : ''));
    }
    const sig = JSON.stringify([d.owner, d.value, d.rent, d.rented, d.firm, d.residents]);
    if (sig === this._sig) return;
    this._sig = sig;
    const f = d.firm;
    const owner = d.owner || {};
    const isHome = d.kind === 'home';
    const parts = [
      section('The property', kv([
        ['Owner', `${owner.name ? owner.name[0].toUpperCase() + owner.name.slice(1) : 'Nobody'}${owner.kind === 'state' ? ' (public property)' : ''}`],
        ['Worth', d.value ? fmt.coins(d.value) : null],
        ['Let', isHome ? (d.rented ? `To tenants at ${fmt.perDay(d.rent)}` : 'Not let: lived in by its owners, or empty') : null],
      ])),
    ];
    if (isHome || (d.residents || []).length) {
      parts.push(section('Who lives here', (d.residents || []).length
        ? h('ul', { class: 'people-list' }, d.residents.map((r) => h('li', null, app.personLink(r.id, r.name))))
        : empty('Nobody lives here.')));
    }
    if (f) {
      const y = f.yesterday || {};
      const state = !f.open ? 'Closed' : f.suspended ? 'Shut while trading would be unlawful' : f.illicit != null ? 'Trading in defiance of the law' : 'Open';
      const profit = (y.revenue || 0) - (y.wages || 0) - (y.input_cost || 0) - (y.tax || 0);
      parts.push(section(f.name === d.name ? 'The business' : f.name,
        kv([
          ['State', h('span', { class: !f.open || f.suspended ? 'text-warn' : f.illicit != null ? 'text-bad' : '' }, state)],
          ['Owned by', f.owner && f.owner.name ? f.owner.name : null],
          ['Run by', f.manager ? app.personLink(f.manager.id, f.manager.name) : 'Nobody'],
          ['Makes', f.output || null],
        ]),
        figures([
          ['Cash', fmt.num(f.cash, 0), 'Coins the business holds'],
          f.output ? ['In stock', fmt.num(f.stock, 1), `Unsold ${f.output}`] : null,
          f.price ? ['Price', fmt.num(f.price, 2), 'What it charges, in coins'] : null,
          ['Wage offered', fmt.num(f.wage_offer, 1), 'Coins a day offered to new hands'],
          ['Open posts', `${fmt.int(f.vacancies)}`, `Posts unfilled, of ${fmt.int(f.capacity)} places in all`],
        ]),
        h('div', { class: 'sub-title', text: 'Yesterday’s books' }),
        h('table', { class: 'ledger' }, h('tbody', null,
          ledgerRow('Sold', `${fmt.num(y.sold || 0, 1)} for ${fmt.coins(y.revenue || 0)}`),
          y.produced ? ledgerRow('Made', fmt.num(y.produced, 1)) : null,
          ledgerRow('Wages paid', fmt.coins(-(y.wages || 0))),
          y.input_cost ? ledgerRow('Materials bought', fmt.coins(-y.input_cost)) : null,
          y.tax ? ledgerRow('Tax', fmt.coins(-y.tax)) : null,
          ledgerRow('Left over', fmt.coins(profit), profit < 0 ? 'neg' : 'pos'))),
        kv([
          ['Usual sales', `${fmt.num(f.avg_sales, 1)} a day`],
          ['Usual profit', fmt.perDay(f.avg_profit)],
          ['Materials on hand', f.input > 0.05 ? fmt.num(f.input, 1) : null],
        ]),
        h('div', { class: 'sub-title', text: `Who works here (${(f.workers || []).length})` }),
        (f.workers || []).length
          ? h('ul', { class: 'people-list' }, f.workers.map((w) => h('li', null, app.personLink(w.id, w.name), h('span', { class: 'muted', text: w.wage ? ` ${fmt.perDay(w.wage)}` : f.manager && f.manager.id === w.id ? ' owner' : '' }))))
          : empty('Nobody works here.')));
    }
    fill(this.body, parts);
  }
}

function ledgerRow(label, value, cls) {
  return h('tr', { class: cls || '' }, h('th', { scope: 'row', text: label }), h('td', { text: value }));
}
