// Pieces used by more than one panel: choosing townspeople from a list, the
// spread of opinion on a law, and giving an order to an enforcement unit.
import { h, fill, setText, fmt, plural } from '../util.js';
import { note, empty, button, shareBar } from '../ui.js';

/**
 * A searchable list of adults to choose from. `max` = 1 for a single choice,
 * a larger number for a limit, 0 for no limit. Returns { el, ids(), clear() }.
 */
export function peoplePicker(app, { max = 1, onChange } = {}) {
  const chosen = new Set();
  const search = h('input', { class: 'input', type: 'search', placeholder: 'Find a name, a trade, a ward…', 'aria-label': 'Find a person' });
  const list = h('div', { class: 'picker-list', role: 'listbox', 'aria-multiselectable': max === 1 ? 'false' : 'true' });
  const count = h('span', { class: 'hint' });
  const el = h('div', { class: 'picker' }, h('div', { class: 'row' }, search, count), list);
  const draw = () => {
    const q = search.value.trim().toLowerCase();
    const people = (app.roster || []).filter((p) => p.job !== 'child').filter((p) => !q || `${p.name} ${p.job} ${p.ward} ${p.office || ''}`.toLowerCase().includes(q))
      .sort((a, b) => a.name.localeCompare(b.name));
    fill(list, people.length ? people.map((p) => {
      const on = chosen.has(p.id);
      return h('button', { class: `picker-row${on ? ' on' : ''}`, type: 'button', role: 'option', 'aria-selected': on ? 'true' : 'false', onclick: () => {
        if (chosen.has(p.id)) chosen.delete(p.id);
        else {
          if (max === 1) chosen.clear();
          else if (max > 1 && chosen.size >= max) { app.toast(`No more than ${max} may be chosen.`, 'warn'); return; }
          chosen.add(p.id);
        }
        draw();
        if (onChange) onChange(Array.from(chosen));
      } },
        h('span', { class: 'picker-mark', text: on ? '✓' : '' }),
        h('span', { class: 'picker-name', text: p.name }),
        h('span', { class: 'muted', text: `${fmt.int(p.age)} · ${p.job === 'none' ? 'no work' : p.job}${p.office ? ` · ${p.office}` : ''} · ${p.ward || 'homeless'}` }));
    }) : empty('Nobody matches.'));
    setText(count, max === 1 ? (chosen.size ? '1 chosen' : 'Choose one') : `${chosen.size} chosen${max > 1 ? ` of up to ${max}` : ''}`);
  };
  search.addEventListener('input', draw);
  draw();
  return { el, ids: () => Array.from(chosen), clear: () => { chosen.clear(); draw(); } };
}

const LEAN = 0.1; // views weaker than this either way count as indifferent

/**
 * How the town divides on a statute or bill: shares for, against and indifferent,
 * the spread of views, and who feels most strongly each way.
 */
export function opinionSpread(app, statuteId, { refresh = false } = {}) {
  const r = app.ask({ cmd: 'opinions', id: statuteId, refresh });
  if (!r.ok) return note('bad', `The town’s views could not be read: ${r.error}`);
  const ops = (r.opinions || []).filter((o) => Array.isArray(o) && Number.isFinite(o[1]));
  if (!ops.length) return empty('Nobody has formed a view of this yet.');
  const n = ops.length;
  const yes = ops.filter((o) => o[1] > LEAN).length, no = ops.filter((o) => o[1] < -LEAN).length;
  // The spread: nine bands from strongly against to strongly for.
  const bins = new Array(9).fill(0);
  for (const o of ops) bins[Math.min(8, Math.max(0, Math.floor(((o[1] + 1) / 2) * 9)))]++;
  const top = Math.max(1, ...bins);
  const sorted = ops.slice().sort((a, b) => b[1] - a[1]);
  app.learnNames(sorted.slice(0, 4).concat(sorted.slice(-4)).map((o) => o[0]));
  const who = (list) => (list.length ? h('ul', { class: 'people-list' }, list.map((o) => h('li', null, app.personLink(o[0]), h('span', { class: 'muted', text: ` ${fmt.signed(o[1], 2)}` })))) : empty('Nobody.'));
  return h('div', { class: 'spread' },
    shareBar(yes / n, no / n, ['for', 'against', 'indifferent']),
    h('div', { class: 'spread-hist', role: 'img', 'aria-label': `Views of ${plural(n, 'adult')}, from strongly against on the left to strongly for on the right` },
      bins.map((c, i) => h('i', { class: i < 4 ? 'neg' : i > 4 ? 'pos' : 'mid', title: `${plural(c, 'person', 'people')}`, style: { height: `${Math.max(c ? 6 : 2, (c / top) * 100)}%` } }))),
    h('div', { class: 'spread-axis' }, h('span', { text: 'strongly against' }), h('span', { text: `${plural(n, 'adult')} with a view` }), h('span', { text: 'strongly for' })),
    h('div', { class: 'spread-who' },
      h('div', null, h('div', { class: 'sub-title', text: 'Most in favour' }), who(sorted.filter((o) => o[1] > LEAN).slice(0, 4))),
      h('div', null, h('div', { class: 'sub-title', text: 'Most against' }), who(sorted.filter((o) => o[1] < -LEAN).slice(-4).reverse()))));
}

/**
 * A control to post an enforcement unit the player commands at a place.
 * Give `unit` and let the player choose the place, or `place` and let them choose the unit.
 */
export function directOrder(app, { unit, place } = {}) {
  const units = unit ? [unit] : app.myUnits();
  if (!units.length) return null;
  const unitPick = unit ? null : h('select', { class: 'select', 'aria-label': 'Which unit' }, units.map((u) => h('option', { value: u.name, text: u.name })));
  const places = ((app.statics && app.statics.places) || []).filter((p) => p.kind !== 'gate').slice().sort((a, b) => a.name.localeCompare(b.name));
  const placePick = place != null ? null : h('select', { class: 'select', 'aria-label': 'Which place' }, places.map((p) => h('option', { value: String(p.id), text: p.name })));
  const days = h('select', { class: 'select', 'aria-label': 'For how long' }, [[1, 'for a day'], [3, 'for three days'], [7, 'for a week'], [28, 'for a year']].map(([v, t]) => h('option', { value: String(v), text: t, selected: v === 3 })));
  const out = h('div');
  const go = () => {
    const name = unit ? unit.name : unitPick.value;
    const pid = place != null ? place : Number(placePick.value);
    const r = app.ask({ cmd: 'direct', unit: name, place: pid, days: Number(days.value) });
    const p = app.placeById(pid);
    if (!r.ok) { fill(out, note('bad', `The order could not be given: ${r.error}`)); return; }
    fill(out, note('good', `The ${name} will be posted at ${p ? p.name : 'that place'} ${days.options[days.selectedIndex].text}.`));
    app.changed();
  };
  return h('div', { class: 'order' },
    h('div', { class: 'row wrap' },
      h('span', { text: unit ? 'Post them at' : 'Post' }), unitPick, placePick, place != null ? h('span', { text: 'here' }) : null, days,
      button('Give the order', go, 'small')),
    out);
}
