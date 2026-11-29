// Government: what power the player has (if any), the institutions of the
// town and its wards, the statute book, and bills on their way through.
import { h, fill, fmt, syncList, withRules, plural } from '../util.js';
import { tabs, note, button, confirmButton, kv, section, empty, figures, seg, dmeter, shareBar } from '../ui.js';
import { powerLabel, powerHint, courtText, shiftText, instrumentText, instrumentRule, billStateText, statuteStatus, fieldLabel } from '../words.js';
import { civicChoices } from './civic.js';
import { forecastView } from './law.js';
import { peoplePicker, opinionSpread, directOrder } from './shared.js';

const cap = (s) => (s ? s[0].toUpperCase() + s.slice(1) : '');

export class GovernmentSheet {
  constructor(app) {
    this.app = app;
    this.sig = {};
    this.tabs = tabs([
      { id: 'you', label: 'Your position', build: (el) => { this.pendingEl = h('div'); this.youEl = h('div'); el.append(this.pendingEl, this.youEl); } },
      { id: 'institutions', label: 'Institutions', build: (el) => { this.instEl = el; } },
      { id: 'laws', label: 'Statute book', build: (el) => { this.lawsEl = el; this.lawList = h('div', { class: 'cards' }); this.lawNote = h('div'); el.append(this.lawNote, this.lawList); } },
      { id: 'bills', label: 'Bills', build: (el) => { this.billsEl = el; this.billList = h('div', { class: 'cards' }); this.billNote = h('div'); el.append(this.billNote, this.billList); } },
    ], { onShow: () => this.refresh(true) });
    this.el = h('div', { class: 'government' }, this.tabs.el);
    app.events.on('gov', () => { if (app.sheetOpen('government')) this.refresh(); });
    app.events.on('tick', () => { if (app.sheetOpen('government') && this.tabs.current() === 'laws') this._laws(); });
    app.events.on('world', () => { this.sig = {}; });
  }

  show(arg) {
    if (arg && arg.tab) this.tabs.show(arg.tab);
    this.app.refreshGov(true);
    this.refresh(true);
  }

  refresh(force) {
    const g = this.app.gov;
    if (!g) return;
    const open = (g.bills || []).filter((b) => b.state && b.state.state !== 'passed' && b.state.state !== 'failed').length;
    this.tabs.setCount('bills', open);
    const ap = g.appointments || {};
    this.tabs.setCount('you', (ap.seats || []).length + (ap.statuses || []).length);
    if (this.pendingEl) this._pending(g);
    const tab = this.tabs.current();
    if (tab === 'you' && this.youEl) this._you(g, force);
    else if (tab === 'institutions' && this.instEl) this._institutions(g);
    else if (tab === 'laws' && this.lawsEl) this._laws();
    else if (tab === 'bills' && this.billsEl) this._bills(g);
  }

  // -------------------------------------------------------------- you

  _you(g) {
    const app = this.app;
    const pl = g.player || {};
    const roster = pl.possessing || (pl.offices || []).length ? null : (app.roster || []).filter((p) => p.job !== 'child').map((p) => [p.id, p.name]);
    const sig = JSON.stringify([pl, (g.jurisdictions || []).map((j) => [j.name, j.you_may_decree, j.you_may_propose, j.you_may_amend]), (g.offices || []).map((o) => [o.name, o.holder, o.powers]), (g.bills || []).map((b) => [b.id, b.you_may_vote, b.state && b.state.state]), roster ? roster.length : 0]);
    if (sig === this.sig.you) return;
    this.sig.you = sig;
    const mine = (g.offices || []).filter((o) => o.holder && (pl.possessing ? o.holder.person === pl.possessing.id : o.holder.player));
    // Jurisdictions where the player's rights are the same are listed together.
    const byRight = new Map();
    for (const j of g.jurisdictions || []) {
      const can = [];
      if (j.you_may_decree) can.push('enact and repeal laws alone, by decree');
      if (j.you_may_propose) can.push('propose laws');
      if (j.you_may_amend) can.push('propose changes to how it is governed');
      if (!can.length) continue;
      const key = can.join('; ');
      if (!byRight.has(key)) byRight.set(key, []);
      byRight.get(key).push(j.name);
    }
    const all = (g.jurisdictions || []).length;
    const rights = Array.from(byRight, ([can, names]) => h('li', null,
      h('strong', { text: `${names.length === all && all > 1 ? `Everywhere (${names[0]} and its ${names.length - 1} wards)` : names.join(', ')}: ` }), `you may ${can}.`));
    const nowhere = (g.jurisdictions || []).filter((j) => !j.you_may_decree && !j.you_may_propose && !j.you_may_amend).map((j) => j.name);
    if (rights.length && nowhere.length) rights.push(h('li', null, h('strong', { text: `${nowhere.join(', ')}: ` }), 'you may not make or propose laws.'));
    const parts = [];
    if (pl.possessing) {
      parts.push(note('info', h('strong', { text: `You are living as ${pl.possessing.name}. ` }),
        'You have this person’s rights and no others: their vote, their right to stand for office, and any office they hold. You keep them until they die or you step back.',
        h('div', { class: 'row' },
          button('Show them', () => app.select({ type: 'person', id: pl.possessing.id }), 'small'),
          button('Step back and only watch', () => this._possess(null), 'small ghost'))));
    } else if (mine.length) {
      parts.push(note('good', h('strong', { text: `You hold office: ${mine.map((o) => `${o.name} of ${o.jurisdiction}`).join(', ')}.` })));
    } else {
      parts.push(note('warn', h('strong', { text: 'You hold no office. ' }), 'You have no power to make, change or strike down any law. The town governs itself without you.'));
    }
    if (pl.deposed) parts.push(h('p', { class: 'muted deposed', text: `You have been removed from office ${pl.deposed === 1 ? 'once' : `${pl.deposed} times`}.` }));

    parts.push(section('What you can do',
      mine.length ? h('ul', { class: 'plain-list' }, mine.map((o) => h('li', null, h('strong', { text: `${o.name}: ` }),
        (o.powers || []).length ? (o.powers || []).map((p) => `${powerLabel(p).toLowerCase()} (${powerHint(p)})`).join('; ') : 'an office with no special powers', '.'))) : null,
      rights.length ? h('ul', { class: 'plain-list' }, rights) : h('p', { text: pl.possessing ? 'As this person you may not make or propose laws anywhere. You can still vote where they have a vote, stand for office, protest, or leave.' : 'Nothing, in law. You may watch, and you may choose to live as one of the townspeople.' })));

    if (pl.possessing) {
      parts.push(section(`Choices you make for ${pl.possessing.name}`, civicChoices(app)));
    } else if (!mine.length) {
      const pick = h('select', { class: 'select', 'aria-label': 'Choose a townsperson' }, (roster || []).map(([id, name]) => h('option', { value: String(id), text: name })));
      parts.push(section('Live as a townsperson',
        h('p', { text: 'With no office you can step into the life of one adult. You then act through them: their vote on bills, their candidacy for office, whether they protest, rebel or leave. If they win an office, it is yours to use.' }),
        h('div', { class: 'row' },
          button('Become someone at random', () => this._possessRandom(), 'primary'),
          h('span', { class: 'muted', text: 'or choose' }), pick,
          button('Become them', () => { if (pick.value !== '') this._possess(Number(pick.value)); })),
        h('p', { class: 'hint', text: 'You can also open anyone on the map and choose “Live as this person”.' })));
    }
    fill(this.youEl, parts);
  }

  /** Seats and statuses that are the player's to give. Nothing fills them until the player does. */
  _pending(g) {
    const app = this.app;
    const ap = g.appointments || {};
    const seats = ap.seats || [], statuses = ap.statuses || [];
    const sig = JSON.stringify([seats, statuses]);
    if (sig === this.sig.pending) return;
    this.sig.pending = sig;
    if (!seats.length && !statuses.length) { fill(this.pendingEl); return; }
    const cards = [];
    for (const a of seats) {
      const picker = peoplePicker(app, { max: 1 });
      const out = h('div');
      cards.push(h('article', { class: 'card pending' },
        h('header', { class: 'card-head' }, h('h4', { text: a.kind === 'body' ? `Name a member of the ${a.name}` : `Name the ${a.name}` })),
        h('p', { text: `This seat is in the gift of the ${a.by}, and so it is yours to fill. It has stood empty since day ${a.since_day + 1}.` }),
        picker.el,
        h('div', { class: 'card-actions' }, button('Appoint', () => {
          const ids = picker.ids();
          if (!ids.length) { fill(out, note('warn', 'Choose someone first.')); return; }
          const r = app.ask({ cmd: 'appoint', kind: a.kind, id: a.id, person: ids[0] });
          if (!r.ok) { fill(out, note('bad', `The appointment could not be made: ${r.error}`)); return; }
          app.toast(`${app.nameOf(ids[0])} has been appointed.`, 'good');
          app.changed();
        }, 'primary')),
        out));
    }
    for (const a of statuses) {
      const picker = peoplePicker(app, { max: a.vacancies > 0 ? a.vacancies : 0 });
      const out = h('div');
      const what = String(a.status).replace(/_/g, ' ');
      cards.push(h('article', { class: 'card pending' },
        h('header', { class: 'card-head' }, h('h4', { text: `Confer the standing of “${what}”` })),
        h('p', { text: `Under “${a.title || 'a statute'}” the ${a.office} confers this standing, and so the choice is yours${a.vacancies > 0 ? `: ${plural(a.vacancies, 'place')} to fill` : ', on as many as you like'}.` }),
        picker.el,
        h('div', { class: 'card-actions' }, button('Confer it', () => {
          const ids = picker.ids();
          if (!ids.length) { fill(out, note('warn', 'Choose at least one person first.')); return; }
          const r = app.ask({ cmd: 'confer', statute: a.statute, clause: a.clause, people: ids });
          if (!r.ok) { fill(out, note('bad', `It could not be conferred: ${r.error}`)); return; }
          app.toast(`The standing of “${what}” was conferred on ${plural(r.appointed ?? ids.length, 'person', 'people')}.`, 'good');
          this.sig.pending = '';
          app.changed();
        }, 'primary')),
        out));
    }
    fill(this.pendingEl, section('Waiting on your decision',
      note('warn', h('strong', { text: 'These are yours alone to decide. ' }), 'Nobody else will fill them, and what depends on them waits until you do.'),
      h('div', { class: 'cards' }, cards)));
  }

  _possess(id) {
    const app = this.app;
    const r = app.ask({ cmd: 'possess', id });
    if (!r.ok) { app.toast(id == null ? `You could not step back: ${r.error}` : `You cannot live as this person: ${r.error}`, 'bad'); return; }
    app.changed();
    if (id != null && r.possessing === id) app.select({ type: 'person', id });
    else if (id != null) app.toast('The simulation did not put you in that person’s place.', 'warn');
  }

  _possessRandom() {
    const app = this.app;
    const r = app.ask({ cmd: 'possess_random' });
    if (!r.ok) { app.toast(`You could not take up a life: ${r.error}`, 'bad'); return; }
    app.changed();
    if (r.possessing != null) {
      app.toast(`You are now living as ${r.name || 'a townsperson'}.`, 'good');
      app.select({ type: 'person', id: r.possessing });
    }
  }

  // ----------------------------------------------------- institutions

  _institutions(g) {
    const app = this.app;
    const round = (n) => Math.round(n);
    const sig = JSON.stringify([(g.jurisdictions || []).map((j) => [j.name, round(j.treasury), round(j.amenity), j.court, j.procedure, j.amend]), g.offices, g.bodies, g.units, g.instruments, g.tech, g.statuses, g.assessments, app.myUnits().map((u) => u.name)]);
    if (sig === this.sig.inst) return;
    this.sig.inst = sig;
    const actor = (a) => (!a ? h('span', { class: 'muted', text: 'vacant' }) : a.player ? h('strong', { text: 'You' }) : app.personLink(a.person, a.name));
    const term = (days, ends) => (days ? `${app.cal.span(days)}${ends != null ? `; the present term ends on day ${ends + 1}` : ''}` : 'For life, or until removed');

    const jurs = (g.jurisdictions || []).map((j) => h('article', { class: 'card' },
      h('header', { class: 'card-head' }, h('h4', { text: j.name }), h('span', { class: 'badge plain', text: j.parent == null ? 'The town' : 'Ward' })),
      figures([
        ['Treasury', fmt.num(j.treasury, 0), 'Coins held'],
        j.amenity ? ['Public amenities', `${fmt.num(j.amenity, 0)} of 100`, 'Built up by public works'] : null,
      ]),
      h('div', { class: 'sub-title', text: 'How laws are made' }),
      h('ul', { class: 'steps' }, (j.procedure || []).map((s) => h('li', null, withRules(s)))),
      j.has_legislature && JSON.stringify(j.amend) !== JSON.stringify(j.procedure)
        ? h('div', null, h('div', { class: 'sub-title', text: 'How its offices and procedures are changed' }), h('ul', { class: 'steps' }, (j.amend || []).map((s) => h('li', null, withRules(s)))))
        : j.has_legislature ? h('p', { class: 'hint', text: 'Changes to offices and procedures follow the same steps.' }) : null,
      h('div', { class: 'sub-title', text: 'How guilt is decided' }),
      h('p', { text: courtText(j.court) })));

    const offices = (g.offices || []).map((o) => h('article', { class: 'card' },
      h('header', { class: 'card-head' }, h('h4', { text: o.name }), h('span', { class: 'badge plain', text: o.jurisdiction })),
      kv([
        ['Held by', h('span', null, actor(o.holder), o.holder && o.since_day != null ? h('span', { class: 'muted', text: ` since day ${o.since_day + 1}` }) : null)],
        ['Powers', (o.powers || []).length ? h('ul', { class: 'plain-list tight' }, o.powers.map((p) => h('li', null, h('strong', { text: powerLabel(p) }), ` — ${powerHint(p)}`))) : 'None of its own'],
        ['Chosen', h('span', null, withRules(cap(o.selection)))],
        ['Term', term(o.term_days, o.term_ends)],
        ['Salary', o.salary ? fmt.perDay(o.salary) : 'Unpaid'],
        ['Open to', o.eligibility ? h('span', null, 'those for whom ', withRules('`' + o.eligibility + '`')) : null],
      ])));

    const bodies = (g.bodies || []).map((b) => h('article', { class: 'card' },
      h('header', { class: 'card-head' }, h('h4', { text: b.name }), h('span', { class: 'badge plain', text: b.jurisdiction })),
      kv([
        ['Seats', `${fmt.int(b.seats)} (${(b.members || []).length} filled)`],
        ['Chosen', h('span', null, withRules(cap(b.selection)))],
        ['Term', term(b.term_days, b.term_ends)],
        ['Salary', b.salary ? `${fmt.perDay(b.salary)} each` : 'Unpaid'],
      ]),
      h('div', { class: 'sub-title', text: 'Members' }),
      (b.members || []).length ? h('ul', { class: 'people-list cols' }, b.members.map((m) => h('li', null, actor(m)))) : empty('No members yet.')));

    const commanded = new Set(app.myUnits().map((u) => u.name));
    const units = (g.units || []).map((u) => {
      const d = u.def || {};
      const pay = [`${fmt.perDay(d.wage)} each`];
      if (d.fine_share) pay.push(`${fmt.pct(d.fine_share)} of each fine they bring in`);
      if (d.bounty) pay.push(`${fmt.coins(d.bounty)} for each conviction`);
      if (d.quota_per_week) pay.push(`expected to make ${fmt.num(d.quota_per_week)} convictions a week${d.quota_penalty ? `, docked ${fmt.coins(d.quota_penalty)} for each one short` : ''}`);
      return h('article', { class: 'card' },
        h('header', { class: 'card-head' }, h('h4', { text: u.name }), h('span', { class: 'badge plain', text: u.jurisdiction })),
        kv([
          ['Strength', `${(u.staff || []).length} serving of ${fmt.int(d.staff)} posts${d.armed === false ? ', unarmed' : ', armed'}`],
          ['Paid', pay.join('; ')],
          ['On duty', shiftText(d.shift)],
          ['Patrols', d.posts && d.posts !== 'true' ? h('span', null, 'places for which ', withRules('`' + d.posts + '`')) : 'Everywhere'],
          ['Enforces', (d.mandate || []).length ? d.mandate.join(', ') : 'Every statute of its jurisdiction'],
          ['Answers to', d.commander ? `The ${d.commander}` : 'Nobody: they follow the statute book as they see fit'],
        ]),
        h('div', { class: 'sub-title', text: 'Serving now' }),
        (u.staff || []).length ? h('ul', { class: 'people-list cols' }, u.staff.map((m) => h('li', null, app.personLink(m.id, m.name)))) : empty('Nobody: none has been hired, or they have left.'),
        commanded.has(u.name) ? h('div', null, h('div', { class: 'sub-title', text: 'Your orders: they answer to you' }), directOrder(app, { unit: u })) : null);
    });
    const instruments = (g.instruments || []).map((i) => h('li', null, h('strong', { text: `${i.jurisdiction}: ` }), instrumentText(i.def),
      instrumentRule(i.def) ? h('span', null, ' Applies where ', withRules('`' + instrumentRule(i.def) + '`'), '.') : null));

    const tech = (g.tech || []).map((t) => [fieldLabel(t.field), `×${(t.level || 1).toFixed(2)}`]);
    fill(this.instEl,
      section('The town and its wards', h('div', { class: 'cards' }, jurs)),
      section('Offices', offices.length ? h('div', { class: 'cards' }, offices) : empty('There are no offices: nobody holds any formal power.')),
      section('Councils and assemblies', bodies.length ? h('div', { class: 'cards' }, bodies) : empty('There are none. A statute can create one.')),
      section('Enforcement', units.length ? h('div', { class: 'cards' }, units) : empty('There is no enforcement unit: nobody is paid to uphold the law.'),
        instruments.length ? h('div', null, h('div', { class: 'sub-title', text: 'Tools of detection' }), h('ul', { class: 'plain-list' }, instruments)) : null),
      (g.statuses || []).length ? section('Legal statuses in use', h('p', { text: g.statuses.map((s) => s.replace(/_/g, ' ')).join(', ') })) : null,
      (g.assessments || []).length ? section('Official assessments', h('p', { text: g.assessments.map((s) => s.replace(/_/g, ' ')).join(', ') }),
        h('p', { class: 'hint', text: 'Examinations the clerks carry out. A person’s results are on their record, under Law in their panel.' })) : null,
      section('What the town knows',
        h('p', { class: 'hint', text: 'Each field of knowledge multiplies what the town can do in it. Research funded by statute raises these, slowly and unevenly.' }),
        figures(tech.map(([label, value]) => [label, value]))));
  }

  // ------------------------------------------------------ statute book

  _laws() {
    const app = this.app;
    const r = app.ask({ cmd: 'statutes' });
    if (!r.ok) { fill(this.lawNote, note('bad', `The statute book could not be read: ${r.error}`)); return; }
    const all = r.statutes || [];
    const active = all.filter((s) => s.status === 'active');
    const rest = all.filter((s) => s.status !== 'active');
    const key = `${active.length}:${rest.length}`;
    if (key !== this.sig.lawNote) {
      this.sig.lawNote = key;
      fill(this.lawNote, !all.length ? empty('The statute book is empty: there are no laws at all.')
        : h('p', { class: 'muted', text: `${plural(active.length, 'statute')} in force${rest.length ? `, ${rest.length} no longer` : ''}.` }));
    }
    const ordered = active.concat(rest);
    syncList(this.lawList, ordered, (s) => s.id, (s) => this._lawCard(s), (node, s) => node.update(s));
  }

  _lawCard(s0) {
    const head = h('header', { class: 'card-head' });
    const dyn = h('div');
    const stats = h('div');
    const actions = h('div', { class: 'card-actions' });
    const out = h('div');
    const spreadBody = h('div');
    const spread = h('details', { class: 'raw' }, h('summary', { text: 'How the town divides on it' }), spreadBody);
    let spreadDay = -1;
    const drawSpread = () => {
      if (!spread.open) return;
      const day = this.app.frame ? this.app.frame.day : 0;
      if (day === spreadDay) return;
      spreadDay = day;
      fill(spreadBody, opinionSpread(this.app, s0.id));
    };
    spread.addEventListener('toggle', drawSpread);
    const card = h('article', { class: 'card statute' }, head, dyn, stats, spread, actions, out);
    let sigA = '', sigB = '', wasActive = null;
    card.update = (s) => {
      const a = JSON.stringify([s.title, s.status, s.jurisdiction, s.enacted_day, s.repealed_day, s.passed_by, s.sponsor, s.summary, s.lines, s.unmodeled, s.notes]);
      if (a !== sigA) {
        sigA = a;
        const active = s.status === 'active';
        card.classList.toggle('inactive', !active);
        fill(head, h('h4', { text: s.title }),
          h('span', { class: 'badge plain', text: s.jurisdiction }),
          h('span', { class: `badge ${active ? 'good' : 'plain'}`, text: statuteStatus(s.status) }));
        const meta = [];
        if (s.enacted_day != null) meta.push(`In force since day ${s.enacted_day + 1}`);
        if (s.passed_by) meta.push(`made law by ${s.passed_by}`);
        if (s.sponsor) meta.push(`put forward by ${s.sponsor.player ? 'you' : s.sponsor.name}`);
        if (s.repealed_day != null) meta.push(`repealed on day ${s.repealed_day + 1}`);
        fill(dyn,
          meta.length ? h('p', { class: 'muted meta', text: `${meta.join(' · ')}.` }) : null,
          s.summary ? h('p', { class: 'draft-summary', text: s.summary }) : null,
          (s.lines || []).length ? h('ol', { class: 'clauses' }, s.lines.map((l) => h('li', null, withRules(l)))) : null,
          (s.unmodeled || []).length ? h('div', { class: 'unmodeled' }, h('div', { class: 'sub-title', text: 'Left out: the simulation cannot do this' }), h('ul', null, s.unmodeled.map((u) => h('li', { text: u })))) : null,
          s.text ? h('details', { class: 'raw' }, h('summary', { text: 'The words it was proposed in' }), h('p', { text: s.text })) : null);
        if (wasActive !== active) {
          wasActive = active;
          fill(actions, active ? confirmButton('Repeal', 'Strike this law from the book?', () => this._repeal(s.id, s.title, out), 'small danger') : null);
        }
      }
      spread.hidden = s.status !== 'active';
      drawSpread();
      const st = s.stats || {};
      const b = JSON.stringify([Math.round(st.revenue), Math.round(st.paid_out), st.offences, st.refrained, st.reported, st.punished, Math.round(st.fines), Math.round(st.evaded), st.bribes, st.ignored, Math.round((st.flout_rate || 0) * 100), Math.round((st.approval || 0) * 50)]);
      if (b !== sigB && s.status === 'active') {
        sigB = b;
        const fig = [
          st.revenue ? ['Collected', fmt.num(st.revenue, 0), 'Coins taken in taxes, fees and fines since it began'] : null,
          st.paid_out ? ['Paid out', fmt.num(st.paid_out, 0), 'Coins it has paid to people'] : null,
          st.offences || st.refrained ? ['Broken', fmt.int(st.offences), 'Times it has been broken'] : null,
          st.offences || st.refrained ? ['Held back', fmt.int(st.refrained), 'Times someone wanted to break it and did not'] : null,
          st.offences ? ['Reported', fmt.int(st.reported), 'Offences someone reported'] : null,
          st.offences ? ['Punished', fmt.int(st.punished), 'Offences that ended in punishment'] : null,
          st.ignored ? ['Let pass', fmt.int(st.ignored), 'Times an enforcer saw it broken and did nothing'] : null,
          st.bribes ? ['Bribes', fmt.int(st.bribes), 'Times a bribe changed hands'] : null,
          st.evaded ? ['Evaded', fmt.num(st.evaded, 0), 'Coins of tax hidden and never recovered'] : null,
          st.offences || st.refrained ? ['Flouted', fmt.pct(st.flout_rate || 0), 'Share of occasions on which it is broken rather than kept'] : null,
        ].filter(Boolean);
        fill(stats,
          h('div', { class: 'approval' }, h('span', { class: 'approval-label', text: 'What people make of it' }), dmeter(st.approval || 0), h('span', { class: 'part-value', text: fmt.signed(st.approval || 0, 2) })),
          fig.length ? figures(fig) : h('p', { class: 'hint', text: 'Nothing to count yet.' }));
      }
    };
    card.update(s0);
    return card;
  }

  async _repeal(id, title, out) {
    const app = this.app;
    const r = await app.busy('Repealing…', () => app.ask({ cmd: 'repeal', id }));
    if (!r.ok) { fill(out, note('bad', `“${title}” could not be repealed: ${r.error}`)); return; }
    app.changed();
    fill(out, r.repealed
      ? note('good', `“${title}” has been repealed.`)
      : note('info', `A bill to repeal “${title}” has been introduced. `, button('See the bills', () => this.tabs.show('bills'), 'small')));
    this._laws();
  }

  // ------------------------------------------------------------- bills

  _bills(g) {
    const bills = g.bills || [];
    const key = String(bills.length);
    if (key !== this.sig.billNote) {
      this.sig.billNote = key;
      fill(this.billNote, bills.length ? null : empty('No bills have been put forward. When you or a townsperson in office proposes a law that must pass a vote or win assent, it appears here.'));
    }
    // What waits on the player first, then what is still moving, then what is settled; newest first within each.
    const rank = (b) => (b.awaiting_you ? 0 : b.you_may_vote ? 1 : b.state && b.state.state !== 'passed' && b.state.state !== 'failed' ? 2 : 3);
    const ordered = bills.slice().sort((a, b) => rank(a) - rank(b) || b.id - a.id);
    syncList(this.billList, ordered, (b) => b.id, (b) => this._billCard(b), (node, b) => node.update(b, g));
  }

  _billCard(b0) {
    const app = this.app;
    const dyn = h('div');
    const spread = h('div');
    const actions = h('div', { class: 'card-actions' });
    const out = h('div');
    const card = h('article', { class: 'card bill' }, dyn, spread, actions, out);
    let sig = '', actSig = '', spreadKey = '';
    card.update = (b, g) => {
      // The town's views, read afresh each day while the bill is alive.
      const alive = b.state && b.state.state !== 'passed' && b.state.state !== 'failed';
      const key = alive ? `${app.frame ? app.frame.day : 0}:${b.state.state}` : 'done';
      if (key !== spreadKey) {
        spreadKey = key;
        fill(spread, alive && b.statute != null ? [h('div', { class: 'sub-title', text: 'How the town divides on it' }), opinionSpread(app, b.statute)] : null);
      }
      const s = JSON.stringify([b.state, b.history, b.forecast, b.step, b.title, b.lines]);
      if (s !== sig) {
        sig = s;
        const st = b.state || {};
        const live = st.state !== 'passed' && st.state !== 'failed';
        card.classList.toggle('inactive', !live);
        const office = st.state === 'assent' && g ? (g.offices || []).find((o) => o.id === st.office) : null;
        const total = (st.yes || 0) + (st.no || 0);
        fill(dyn,
          h('header', { class: 'card-head' }, h('h4', { text: b.title }),
            h('span', { class: 'badge plain', text: b.kind === 'repeal' ? 'To repeal a law' : 'A new law' }),
            h('span', { class: 'badge plain', text: b.jurisdiction }),
            b.constitutional ? h('span', { class: 'badge office', text: 'Changes the constitution' }) : null),
          h('p', { class: 'muted meta', text: `Put forward by ${b.sponsor ? (b.sponsor.player ? 'you' : b.sponsor.name) : 'nobody'} on day ${b.introduced_day + 1}.` }),
          h('p', { class: `bill-state ${st.state === 'passed' ? 'text-good' : st.state === 'failed' ? 'text-bad' : ''}`, text: `${billStateText(st, app.cal, app.frame ? app.frame.slot : 0, office && office.name)}.` }),
          st.state === 'voting' ? (total > 0 ? shareBar((st.yes || 0) / total, (st.no || 0) / total, ['for', 'against', '']) : h('p', { class: 'hint', text: 'No votes have been cast yet.' })) : null,
          b.summary && b.summary !== (b.lines || []).join(' ') ? h('p', { class: 'draft-summary' }, withRules(b.summary)) : null,
          (b.lines || []).length ? h('details', { class: 'raw', open: live }, h('summary', { text: b.kind === 'repeal' ? 'What the law it would strike does' : 'What it would do' }), h('ol', { class: 'clauses' }, b.lines.map((l) => h('li', null, withRules(l))))) : null,
          b.forecast ? forecastView(b.forecast, 'The forecast the town is reading') : null,
          (b.history || []).length ? h('div', null, h('div', { class: 'sub-title', text: 'Its passage so far' }), h('ol', { class: 'history' }, b.history.map((x) => h('li', { text: x })))) : null);
      }
      const votes = (g && g.player && g.player.overrides && g.player.overrides.votes) || [];
      const mine = votes.find((v) => v[0] === b.id);
      const a = JSON.stringify([b.awaiting_you, b.you_may_vote, mine]);
      if (a !== actSig) {
        actSig = a;
        fill(actions,
          b.awaiting_you ? [
            h('span', { class: 'choice-label', text: 'This bill awaits you:' }),
            button('Give assent', () => this._assent(b.id, true, out), 'primary small'),
            button('Veto', () => this._assent(b.id, false, out), 'danger small'),
          ] : null,
          b.you_may_vote ? [
            h('span', { class: 'choice-label', text: 'Your vote:' }),
            seg([{ value: true, label: 'For' }, { value: false, label: 'Against' }, { value: null, label: 'Their own choice' }], mine ? mine[1] : null, (v) => this._vote(b.id, v), 'Your vote'),
          ] : null);
      }
    };
    card.update(b0, app.gov);
    return card;
  }

  async _assent(bill, approve, out) {
    const app = this.app;
    const r = await app.busy(approve ? 'Giving assent…' : 'Recording the veto…', () => app.ask({ cmd: 'assent', bill, approve }));
    if (!r.ok) { fill(out, note('bad', `That could not be done: ${r.error}`)); return; }
    fill(out, note('good', approve ? 'You gave your assent.' : 'You vetoed the bill.'));
    app.changed();
  }

  _vote(bill, value) {
    const app = this.app;
    const src = (app.gov && app.gov.player && app.gov.player.overrides) || {};
    const votes = (src.votes || []).filter((v) => v[0] !== bill).map((v) => [v[0], v[1]]);
    if (value != null) votes.push([bill, value]);
    const o = { votes, stand: src.stand || [], protest: src.protest ?? null, rebel: src.rebel ?? null, emigrate: src.emigrate ?? null };
    const r = app.ask({ cmd: 'override', overrides: o });
    if (!r.ok) app.toast(`Your vote could not be recorded: ${r.error}`, 'bad');
    app.refreshGov(true);
  }
}
