// The new-game screen: seed, size, strangeness and how the town starts out governed.
import { h, put, clear } from '../dom.js';

const SIZES = [[300, 'A hamlet', '300 people: quick to run, easy to know'], [2000, 'A town', '2,000 people: the size the simulation is tuned for'], [10000, 'A city', '10,000 people: a few seconds a simulated day']];

export const GOVERNMENTS = [
  ['sovereign', 'You are Sovereign', 'You hold every power: you decree, command the watch, pardon, judge and appoint. Nobody chose you; nobody can unseat you except by rising against you.'],
  ['mayor', 'An elected mayor and council', 'You start as Mayor. A council of seven is elected at large; laws need its majority and your assent, and it can override you with two thirds. You face election every four weeks.'],
  ['republic', 'A republic of the council', 'A council of seven, three seats by plurality and four topped up by list vote, makes the law and appoints a Speaker. You start with no office: an observer, or one of them.'],
  ['assembly', 'Rule by referendum', 'Anyone may put a law to the town with the signatures of a twentieth of adults; every law is decided by a vote of all adults. You start with no office.'],
];

/** The founding constitution for a choice above, as a statute the Sovereign decrees on the first morning. */
export function constitution(kind, st) {
  const abolish = { type: 'abolish', name: 'Sovereign' };
  switch (kind) {
    case 'mayor': return {
      title: 'The Charter of the Mayoralty', summary: 'An elected mayor and council of seven; laws pass by the council and the mayor’s assent.', jurisdiction: '',
      clauses: [
        { type: 'office', name: 'Mayor', powers: ['command', 'pardon', 'appoint'], selection: { by: 'election', method: 'plurality' }, term_days: 28, salary: 3, holder: 'player', removal: [{ step: 'body', name: 'Council', threshold: 0.667 }], removal_by: [{ who: 'body', name: 'Council' }] },
        { type: 'body', name: 'Council', seats: 7, term_days: 28, salary: 1.5, selection: { by: 'election', method: 'plurality' } },
        { type: 'procedure', proposers: [{ who: 'office', name: 'Mayor' }, { who: 'body', name: 'Council' }], steps: [{ step: 'body', name: 'Council', threshold: 0.5 }, { step: 'assent', office: 'Mayor' }], veto: { office: 'Mayor', overrides: [['Council', 0.667]] } },
        { type: 'procedure', constitutional: true, proposers: [{ who: 'office', name: 'Mayor' }, { who: 'body', name: 'Council' }], steps: [{ step: 'body', name: 'Council', threshold: 0.667 }, { step: 'assent', office: 'Mayor' }] },
        abolish,
      ],
    };
    case 'republic': return {
      title: 'The Republic Act', summary: 'An elected council of seven, three by plurality and four by list, makes the law; it appoints a Speaker.', jurisdiction: '',
      clauses: [
        { type: 'body', name: 'Council', term_days: 56, salary: 2, groups: [
          { name: 'plurality seats', seats: 3, selection: { by: 'election' }, constituency: { kind: 'at_large' } },
          { name: 'list seats', seats: 4, compensatory: true, selection: { by: 'election', method: { proportional: { formula: 'sainte_lague', threshold: 0.05 } } } }] },
        { type: 'office', name: 'Speaker', powers: ['command'], selection: { by: 'appointment', appointer: 'Council' }, removal: [{ step: 'body', name: 'Council' }], removal_by: [{ who: 'body', name: 'Council' }] },
        { type: 'procedure', proposers: [{ who: 'body', name: 'Council' }, { who: 'initiative', signatures: 0.2 }], steps: [{ step: 'body', name: 'Council' }], veto: { office: 'Speaker', overrides: [['Council', 0.667]] } },
        { type: 'procedure', constitutional: true, proposers: [{ who: 'body', name: 'Council' }], steps: [{ step: 'body', name: 'Council', threshold: 0.667 }, { step: 'referendum', threshold: 0.5 }] },
        abolish,
      ],
    };
    case 'assembly': return {
      title: 'The Assembly of All', summary: 'Any adult may put a law to the town with signatures from a twentieth of adults; every law is decided by a vote of all adults.', jurisdiction: '',
      clauses: [
        { type: 'procedure', proposers: [{ who: 'initiative', franchise: 'is_adult', signatures: 0.05 }], steps: [{ step: 'referendum', franchise: 'is_adult', threshold: 0.5 }] },
        { type: 'procedure', constitutional: true, proposers: [{ who: 'initiative', franchise: 'is_adult', signatures: 0.1 }], steps: [{ step: 'referendum', franchise: 'is_adult', threshold: 0.6 }] },
        { type: 'office', name: 'Steward', powers: ['command'], selection: { by: 'lottery', pool: 'is_adult' }, term_days: 28 },
        abolish,
      ],
    };
    default: return null;
  }
}

export function show(app, box) {
  box.hidden = false;
  const opt = { seed: Math.floor(Math.random() * 1e6), population: 2000, strangeness: 0.5, goods: 100, government: 'sovereign', settle: 0, speed: 0.25 };
  const seed = h('input#ng-seed', { type: 'number', value: String(opt.seed), min: '0', on: { input: (e) => { opt.seed = Number(e.target.value) || 0; } } });
  const sizes = h('div.choice-row', SIZES.map(([n, label, note]) => h('label.choice', h('input', { type: 'radio', name: 'ng-pop', value: String(n), checked: n === opt.population, on: { change: () => { opt.population = n; } } }), h('b', label), h('small', note))));
  const strangeOut = h('output', '0.50');
  const strange = h('input', { type: 'range', min: '0', max: '1', step: '0.05', value: '0.5', on: { input: (e) => { opt.strangeness = Number(e.target.value); strangeOut.textContent = opt.strangeness.toFixed(2); } } });
  const goods = h('select', { on: { change: (e) => { opt.goods = Number(e.target.value); } } }, [[60, 'A plain world (about 60 goods)'], [100, 'A full world (about 100)'], [160, 'A rich world (about 160)']].map(([v, l]) => h('option', { value: String(v), selected: v === 100 }, l)));
  const govs = h('div.choice-col', GOVERNMENTS.map(([k, label, note]) => h('label.choice', h('input', { type: 'radio', name: 'ng-gov', value: k, checked: k === opt.government, on: { change: () => { opt.government = k; } } }), h('b', label), h('small', note))));
  const settle = h('select', { on: { change: (e) => { opt.settle = Number(e.target.value); } } }, [[0, 'Begin on the founding day'], [7, 'Let them live a week first'], [28, 'Let them live a year first']].map(([v, l]) => h('option', { value: String(v) }, l)));
  const card = h('div.ng-card',
    h('h1', 'A new town'),
    h('p.lede', 'Every seed is a different world: its goods, crafts, buildings, pastimes, discoveries and dangers are generated, and so is the town. You write its laws in plain English; its people respond as suits them.'),
    h('div.ng-grid',
      h('label.field', h('span', 'Seed'), h('div.row', seed, h('button.btn', { type: 'button', on: { click: () => { opt.seed = Math.floor(Math.random() * 1e6); seed.value = String(opt.seed); } } }, 'Another'))),
      h('label.field', h('span', 'Strangeness'), h('div.row', strange, strangeOut), h('small', 'How far this world reaches past the mundane: odd effects, odd dangers.')),
      h('label.field', h('span', 'Richness'), goods),
      h('label.field', h('span', 'Start'), settle),
    ),
    h('div.field', h('span', 'Population'), sizes),
    h('div.field', h('span', 'Government at the founding'), govs),
    h('div.ng-actions',
      app.st ? h('button.btn', { type: 'button', on: { click: () => { box.hidden = true; } } }, 'Cancel') : null,
      h('button.btn.primary#ng-go', { type: 'button', on: { click: () => app.found({ ...opt }) } }, 'Found the town')),
  );
  put(clear(box), card);
}
