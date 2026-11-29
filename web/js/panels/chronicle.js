// The town's chronicle: what has happened, newest first, by day. Names of the
// people involved can be clicked to follow them.
import { h, fill } from '../util.js';
import { empty } from '../ui.js';
import { chronicleKind } from '../words.js';

const SHOWN = 400;

export class ChronicleSheet {
  constructor(app) {
    this.app = app;
    this.filter = new Set();   // kinds switched off
    this.kinds = [];
    this.filters = h('div', { class: 'filter-row wrap' });
    this.list = h('div', { class: 'chron' });
    this.el = h('div', { class: 'chronicle' }, this.filters, this.list);
    this.dirty = true;
    app.events.on('chronicle', () => { this.dirty = true; if (app.sheetOpen('chronicle')) this._soon(); });
    app.events.on('world', () => { this.dirty = true; this.kinds = []; if (app.sheetOpen('chronicle')) this.render(); });
    app.events.on('day', () => { if (app.sheetOpen('chronicle')) { this.dirty = true; this._soon(); } });
  }

  show() { this.app.pullChronicle(true); this.render(); }

  _soon() {
    if (this._timer) return;
    this._timer = setTimeout(() => { this._timer = null; if (this.dirty) this.render(); }, 500);
  }

  render() {
    this.dirty = false;
    const app = this.app, cal = app.cal;
    const all = app.chron.entries;
    // Filter chips for the kinds seen so far.
    const kinds = Array.from(new Set(all.map((e) => e.kind))).sort();
    if (kinds.join() !== this.kinds.join()) {
      this.kinds = kinds;
      fill(this.filters, h('span', { class: 'field-label', text: 'Show' }), kinds.map((k) => {
        const b = h('button', { class: `chip-toggle kind-${k}`, type: 'button', 'aria-pressed': this.filter.has(k) ? 'false' : 'true', onclick: () => {
          if (this.filter.has(k)) this.filter.delete(k); else this.filter.add(k);
          b.setAttribute('aria-pressed', this.filter.has(k) ? 'false' : 'true');
          this.render();
        } }, h('i', { class: 'kind-dot' }), chronicleKind(k));
        return b;
      }));
    }
    const shown = all.filter((e) => !this.filter.has(e.kind)).slice(-SHOWN).reverse();
    // Nothing new to show: leave the list alone, so a link being clicked is not pulled from under the pointer.
    const sig = `${app.chron.serial}:${shown.length}:${shown.length ? shown[0].slot + shown[0].text : ''}:${app.frame ? app.frame.day : 0}:${Array.from(this.filter).join()}`;
    if (sig === this._sig) return;
    this._sig = sig;
    if (!shown.length) { fill(this.list, empty(all.length ? 'Nothing of the kinds chosen has happened yet.' : 'Nothing has been recorded yet.')); return; }
    const today = app.frame ? app.frame.day : 0;
    const out = [];
    let day = null, ol = null;
    for (const e of shown) {
      const d = cal.day(e.slot);
      if (d !== day) {
        day = d;
        ol = h('ol', { class: 'chron-list' });
        out.push(h('section', { class: 'chron-day' }, h('h4', { class: 'diary-date', text: cal.relDay(d, today) }), ol));
      }
      ol.append(h('li', { class: `chron-item kind-${e.kind}` },
        h('time', { class: 'diary-time', text: cal.clock(e.slot) }),
        h('span', { class: 'chron-kind' }, h('i', { class: 'kind-dot' }), chronicleKind(e.kind)),
        h('span', { class: 'chron-text' }, this._linked(e))));
    }
    const top = this.list.scrollTop;
    fill(this.list, out, all.length > SHOWN ? h('p', { class: 'hint', text: `The latest ${SHOWN} entries are shown.` }) : null);
    this.list.scrollTop = top;
  }

  /** The entry's text with the names of the people it concerns made into links. */
  _linked(e) {
    const app = this.app;
    const people = (e.persons || []).map((id) => ({ id, name: app.nameOf(id) })).filter((p) => p.name).sort((a, b) => b.name.length - a.name.length);
    let parts = [e.text];
    const used = new Set();
    for (const p of people) {
      const next = [];
      for (const part of parts) {
        if (typeof part !== 'string') { next.push(part); continue; }
        const i = part.indexOf(p.name);
        if (i < 0 || used.has(p.id)) { next.push(part); continue; }
        used.add(p.id);
        if (i > 0) next.push(part.slice(0, i));
        next.push(app.personLink(p.id, p.name));
        if (i + p.name.length < part.length) next.push(part.slice(i + p.name.length));
      }
      parts = next;
    }
    const rest = people.filter((p) => !used.has(p.id));
    if (rest.length) {
      parts.push(' ', h('span', { class: 'chron-also' }, '(', rest.map((p, i) => [i ? ', ' : '', app.personLink(p.id, p.name)]), ')'));
    }
    if (e.statute != null) parts.push(' ', h('button', { class: 'link', type: 'button', onclick: () => app.openSheet('government', { tab: 'laws' }) }, 'See the statute book'));
    return parts;
  }
}
