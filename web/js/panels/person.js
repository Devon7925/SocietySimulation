// One person's life: what they are doing and thinking, what they need, who
// they live with, what they want and how it is going, and their diary.
import { h, fill, setText, fmt, syncList, clamp } from '../util.js';
import { meter, dmeter, scale, kv, section, empty, tabs, button } from '../ui.js';
import { prefLabel, prefHint, prefPoles, diaryTone, sexWord } from '../words.js';
import { drawFigure, FLAG } from '../draw.js';
import { civicChoices } from './civic.js';

const NEEDS = [
  ['hunger', 'Fed', (v) => 1 - v / 100],
  ['energy', 'Rested', (v) => v / 100],
  ['social', 'Company', (v) => v / 100],
  ['fun', 'Fun', (v) => v / 100],
  ['health', 'Health', (v) => v / 100],
];
const needTone = (x) => (x < 0.25 ? 'bad' : x < 0.5 ? 'warn' : 'good');

export class PersonPanel {
  constructor(app, id) {
    this.app = app;
    this.id = id;
    this.data = null;
    this.diarySig = '';
    this._build();
    this.offs = [
      app.events.on('tick', () => this.refresh()),
      app.events.on('changed', () => this.refresh()),
      app.events.on('frame', (f) => this._live(f)),
      app.events.on('follow', () => this._syncFollow()),
    ];
    this.refresh();
  }

  destroy() { for (const off of this.offs) off(); }

  _build() {
    const app = this.app;
    this.portrait = h('canvas', { class: 'portrait', width: 112, height: 112 });
    this.nameEl = h('h2', { class: 'insp-name' });
    this.subEl = h('div', { class: 'insp-sub' });
    this.badges = h('div', { class: 'badges' });
    this.followBtn = button('Follow', () => app.setFollow(!app.following, true), 'small');
    this.liveBtn = button('Live as this person', () => this._possess(), 'small', 'Give up watching from above and live as this townsperson, with their rights and no others');
    this.doingEl = h('div', { class: 'doing' });
    this.thoughtEl = h('blockquote', { class: 'thought' });
    this.whereEl = h('div', { class: 'where' });
    this.withEl = h('div', { class: 'where with' });
    this.purseEl = h('div', { class: 'where purse' });
    this.needEls = NEEDS.map(([key, label]) => {
      const m = meter(0, 'good');
      return { key, m, el: h('div', { class: 'need', title: label }, h('span', { class: 'need-label', text: label }), m) };
    });
    this.gone = h('div', { class: 'gone', hidden: true });

    const head = h('header', { class: 'insp-head' },
      h('div', { class: 'insp-id' }, this.portrait, h('div', { class: 'insp-titles' }, this.nameEl, this.subEl, this.badges)),
      h('button', { class: 'icon-btn', type: 'button', title: 'Close', 'aria-label': 'Close', onclick: () => app.select(null) }, '✕'));
    const now = h('div', { class: 'now' },
      this.gone,
      h('div', { class: 'now-label', text: 'Right now' }),
      this.doingEl, this.thoughtEl, this.whereEl, this.withEl, this.purseEl,
      h('div', { class: 'needs' }, this.needEls.map((n) => n.el)),
      h('div', { class: 'insp-actions' }, this.followBtn, this.liveBtn));

    this.tabs = tabs([
      { id: 'diary', label: 'Diary', build: (el) => this._buildDiary(el) },
      { id: 'mind', label: 'Wellbeing', build: (el) => this._buildMind(el) },
      { id: 'means', label: 'Home & work', build: (el) => { this.meansEl = el; } },
      { id: 'ties', label: 'People', build: (el) => { this.tiesEl = el; } },
      { id: 'law', label: 'Law', build: (el) => { this.lawEl = el; } },
    ], { onShow: () => this._render(), initial: app._personTab || 'diary' });
    this.tabs.bar.addEventListener('click', () => { app._personTab = this.tabs.current(); });
    this.el = h('div', { class: 'insp person-panel' }, head, now, this.tabs.el);
  }

  refresh() {
    const r = this.app.ask({ cmd: 'person', id: this.id });
    if (!r.ok) {
      this.gone.hidden = false;
      setText(this.gone, `Nothing can be shown for this person: ${r.error}`);
      return;
    }
    this.data = r;
    this._render();
  }

  /** Between full refreshes, the frame carries the essentials for the person being watched. */
  _live(frame) {
    const f = frame && frame.follow;
    if (!f || f.id !== this.id || !this.data || !f.alive || !f.present) return;
    this._now(f.doing, f.thought, f.place, f.needs, f.money);
  }

  /**
   * Where they are, or where they are bound; who is with them; what is in the purse.
   * Read from the map itself, so it keeps step with what the player sees.
   */
  _around(placeName, money) {
    const app = this.app, view = app.view;
    const me = view.people.get(this.id);
    const walkingTo = me && me.walk ? view.town.places.get(me.walk.to) : null;
    const key = walkingTo ? `to:${walkingTo.id}` : `at:${placeName}`;
    if (key !== this._whereKey) {
      this._whereKey = key;
      if (walkingTo) fill(this.whereEl, 'On the way to ', app.placeLink(walkingTo.id, walkingTo.name));
      else {
        const d = this.data;
        const pl = d && d.place && d.place.name === placeName ? d.place : app.placeNamed(placeName);
        fill(this.whereEl, placeName ? 'At ' : '', pl ? app.placeLink(pl.id, placeName) : placeName || '');
      }
    }
    // Company: others standing in the same place.
    const with_ = [];
    if (me && !me.walk) for (const p of view.order) if (p.id !== this.id && !p.walk && p.at === me.at) with_.push(p.id);
    with_.sort((a, b) => a - b);
    const wkey = (me ? (me.walk ? 'w' : 'h') : 'x') + with_.join(',');
    if (wkey !== this._withKey) {
      this._withKey = wkey;
      if (!me || me.walk) fill(this.withEl, me ? 'Walking.' : '');
      else if (!with_.length) fill(this.withEl, 'Alone here.');
      else {
        const shown = with_.slice(0, 5);
        fill(this.withEl, 'With ', shown.map((id, i) => [i ? ', ' : '', app.personLink(id)]), with_.length > shown.length ? ` and ${with_.length - shown.length} more` : '');
      }
    }
    if (money != null) setText(this.purseEl, `Household purse: ${fmt.coins(money)}`);
  }

  _now(doing, thought, placeName, needs, money) {
    setText(this.doingEl, doing || '…');
    setText(this.thoughtEl, thought ? `“${thought}”` : '');
    this.thoughtEl.hidden = !thought;
    if (needs) {
      for (const n of this.needEls) {
        const def = NEEDS.find((d) => d[0] === n.key);
        const x = clamp(def[2](needs[n.key] ?? 0), 0, 1);
        n.m.update(x, needTone(x));
        n.el.title = `${def[1]}: ${Math.round(x * 100)} out of 100`;
      }
    }
    this._around(placeName, money);
  }

  _syncFollow() {
    const app = this.app;
    const here = app.view.people.has(this.id);
    this.followBtn.hidden = !here;
    setText(this.followBtn, app.following ? 'Stop following' : 'Follow');
    this.followBtn.classList.toggle('on', app.following);
  }

  _render() {
    const d = this.data;
    if (!d) return;
    const app = this.app;
    const age = Math.floor(d.age);
    setText(this.nameEl, d.name);
    const isChild = Boolean(d.is_child);
    const work = d.job ? `${d.job.role}${d.job.owner ? ' and owner' : ''} at ${d.job.firm_name}` : isChild ? (d.enrolled ? 'at school' : 'child') : 'no work';
    setText(this.subEl, `${age}, ${sexWord(d.sex, d.is_child)} · ${work}`);
    this._portrait(d);
    // Badges.
    const badges = [];
    const me = app.frame && app.frame.possessing === d.id;
    if (me) badges.push(['you', 'You are living as this person']);
    for (const o of d.offices || []) badges.push(['office', o]);
    for (const b of d.bodies || []) badges.push(['office', `Member of the ${b}`]);
    for (const s of d.statuses || []) badges.push(['status', s.replace(/_/g, ' ')]);
    if (d.protesting) badges.push(['alarm', 'Protesting']);
    if (d.rebelling) badges.push(['alarm', 'In revolt']);
    if (d.jailed_until != null) badges.push(['alarm', 'In jail']);
    if (d.immigrant) badges.push(['plain', 'Newcomer']);
    syncList(this.badges, badges, (b) => b.join(':'), (b) => h('span', { class: `badge ${b[0]}`, text: b[1] }));
    // Presence.
    const away = !d.alive || !d.present;
    this.gone.hidden = !away;
    if (away) setText(this.gone, !d.alive ? `${d.first_name || d.name} has died.` : `${d.first_name || d.name} has left the town.`);
    this.el.classList.toggle('away', away);
    if (away) { this._whereKey = ''; this._withKey = ''; }
    this._now(away ? (d.alive ? 'Gone from the town' : 'Dead') : d.doing, away ? '' : d.thought, away ? '' : d.place ? d.place.name : '', d.needs, d.household ? d.household.money : null);
    this._syncFollow();
    this.liveBtn.hidden = !(app.frame && !app.frame.in_office && !me && !d.is_child && !away);

    const tab = this.tabs.current();
    if (tab === 'diary') this._diary(d);
    else if (tab === 'mind') this._mind(d);
    else if (tab === 'means' && this.meansEl) this._means(d);
    else if (tab === 'ties' && this.tiesEl) this._ties(d);
    else if (tab === 'law' && this.lawEl) this._law(d);
  }

  _portrait(d) {
    let flags = 0;
    if (d.is_child) flags |= FLAG.CHILD;
    if (d.sex === 'female') flags |= FLAG.FEMALE;
    if (d.job && d.job.role === 'enforcer') flags |= FLAG.ENFORCER;
    if (d.protesting) flags |= FLAG.PROTEST;
    if (d.rebelling) flags |= FLAG.REBEL;
    if (d.jailed_until != null) flags |= FLAG.JAILED;
    const live = this.app.view.people.get(d.id);
    if (live) flags = live.flags | (flags & (FLAG.PROTEST | FLAG.REBEL | FLAG.JAILED));
    const key = `${d.id}:${flags}`;
    if (key === this._portraitKey) return;
    this._portraitKey = key;
    const ctx = this.portrait.getContext('2d');
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, 112, 112);
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    drawFigure(ctx, flags & (FLAG.PROTEST | FLAG.REBEL) ? 22 : 28, 50, 46, { id: d.id, flags, asleep: false, moving: false, phase: 0 });
  }

  // ------------------------------------------------------------ diary

  _buildDiary(el) {
    this.diaryEl = h('div', { class: 'diary' });
    el.append(this.diaryEl);
  }

  _diary(d) {
    const entries = d.diary || [];
    const cal = this.app.cal;
    const today = this.app.frame ? this.app.frame.day : 0;
    const sig = `${today}:${entries.length}:${entries.length ? entries[0].slot + entries[0].text : ''}`;
    if (sig === this.diarySig) return;
    this.diarySig = sig;
    if (!entries.length) {
      fill(this.diaryEl, empty(d.is_child && d.age < 5 ? 'Too young to keep a diary.' : 'Nothing written yet. The diary fills as their days go by.'));
      return;
    }
    // Newest first, grouped by day.
    const days = [];
    for (const e of entries) {
      const day = cal.day(e.slot);
      let g = days[days.length - 1];
      if (!g || g.day !== day) { g = { day, items: [] }; days.push(g); }
      g.items.push(e);
    }
    syncList(this.diaryEl, days, (g) => g.day,
      () => h('section', { class: 'diary-day' }, h('h4', { class: 'diary-date' }), h('ol', { class: 'diary-list' })),
      (node, g) => {
        setText(node.firstChild, cal.relDay(g.day, today));
        syncList(node.lastChild, g.items, (e) => `${e.slot}:${e.text}`, (e) => h('li', { class: `diary-item ${diaryTone(e.kind)}${this._diaryShown ? ' fresh' : ''}` },
          h('time', { class: 'diary-time', text: cal.clock(e.slot) }),
          h('span', { class: 'diary-dot', title: e.kind }),
          h('span', { class: 'diary-text', text: e.text })));
      });
    this._diaryShown = true;
  }

  // -------------------------------------------------------- wellbeing

  _buildMind(el) {
    this.totalMeter = dmeter(0);
    this.totalValue = h('span', { class: 'big-value' });
    this.partRows = new Map();
    this.partsEl = h('div', { class: 'parts' },
      h('div', { class: 'parts-head' }, h('span', { text: 'Part of life' }), h('span', { text: 'How it is going' }), h('span', { text: 'How much they care' })));
    this.tempEl = h('div', { class: 'temper' });
    this.tempRows = new Map();
    el.append(
      section('Wellbeing overall',
        h('div', { class: 'total-row' }, this.totalMeter, this.totalValue),
        h('p', { class: 'hint', text: 'Each part of life below runs from −1 (going badly) to +1 (going well). Overall wellbeing weighs each part by how much this person cares about it.' })),
      section('The ten parts', this.partsEl),
      section('Temperament',
        this.tempEl,
        h('p', { class: 'hint', text: 'How they decide. Everything this person wants — a job, a drink, an office, a law — follows from these sixteen numbers and their circumstances.' })));
  }

  _mind(d) {
    const wb = d.wellbeing || {};
    this.totalMeter.update(wb.total || 0);
    setText(this.totalValue, fmt.signed(wb.total || 0));
    const parts = wb.parts || {};
    const prefs = d.prefs || {};
    // The simulation's own order (comfort first), not the alphabet.
    const order = (this.app.statics && this.app.statics.prefs) || [];
    const rank = (n) => { const i = order.indexOf(n); return i < 0 ? 99 : i; };
    for (const name of Object.keys(parts).sort((a, b) => rank(a) - rank(b))) {
      let row = this.partRows.get(name);
      if (!row) {
        row = { bar: dmeter(0), value: h('span', { class: 'part-value' }), care: meter(0, 'care') };
        row.el = h('div', { class: 'part', title: prefHint(name) },
          h('span', { class: 'part-name', text: prefLabel(name) }),
          h('span', { class: 'part-how' }, row.bar, row.value),
          h('span', { class: 'part-care' }, row.care));
        this.partRows.set(name, row);
        this.partsEl.append(row.el);
      }
      row.bar.update(parts[name]);
      setText(row.value, fmt.signed(parts[name], 2));
      row.care.update(prefs[name] ?? 0);
      row.care.title = `Cares ${Math.round((prefs[name] ?? 0) * 100)} out of 100`;
    }
    for (const name of Object.keys(prefs).sort((a, b) => rank(a) - rank(b))) {
      if (name in parts) continue;
      let row = this.tempRows.get(name);
      if (!row) {
        const [lo, hi] = prefPoles(name);
        row = { s: scale(0.5, lo, hi) };
        row.el = h('div', { class: 'temper-row', title: prefHint(name) },
          h('span', { class: 'temper-name', text: prefLabel(name) }),
          h('span', { class: 'temper-lo', text: lo }), row.s, h('span', { class: 'temper-hi', text: hi }));
        this.tempRows.set(name, row);
        this.tempEl.append(row.el);
      }
      row.s.update(prefs[name]);
    }
  }

  // ------------------------------------------------------ home & work

  _means(d) {
    const app = this.app;
    const hh = d.household || {};
    const home = hh.home;
    const stock = hh.stock || [];
    const goods = (app.statics && app.statics.goods) || [];
    const stockText = goods.map((g, i) => `${fmt.num(stock[i] || 0, 1)} ${g}`).join(' · ');
    const members = (hh.members || []).map((m) => h('li', null, m.id === d.id ? h('span', { text: `${m.name} (${m.age})` }) : app.personLink(m.id, m.name), m.id === d.id ? null : h('span', { class: 'muted', text: ` ${m.age}` })));
    const job = d.job;
    const firmPlace = job && job.place != null ? app.placeById(job.place) : null;
    const inc = d.income || {};
    const incomeRows = [['Wages', inc.wage], ['Profit', inc.profit], ['Rent received', inc.rent], ['Payments from the treasury', inc.transfer], ['Other', inc.other], ['Tax paid', inc.tax ? -inc.tax : 0]]
      .filter((r) => r[1]).map((r) => [r[0], fmt.coins(r[1])]);
    const sig = JSON.stringify([hh, job, inc, d.education, d.skill, d.enrolled]);
    if (sig === this._meansSig) return;
    this._meansSig = sig;
    fill(this.meansEl,
      section(`The ${hh.name || ''} household`,
        kv([
          ['Home', home ? h('span', null, app.placeLink(home.id, home.name), `, ${home.ward}`) : 'None: they are homeless'],
          ['Tenure', home ? (home.rented ? `Rented at ${fmt.perDay(home.rent)}` : 'They own it') : null],
          ['Rent unpaid', hh.arrears > 0 ? `${fmt.num(hh.arrears, 1)} days behind` : null],
          ['Purse', fmt.coins(hh.money)],
          ['Wealth', h('span', null, fmt.coins(hh.wealth), h('span', { class: 'muted', text: hh.rank ? ` · ${fmt.ordinal(hh.rank)} richest household` : '' }))],
          ['In the larder', stockText || null],
        ]),
        h('div', { class: 'sub-title', text: 'Lives with' }),
        members.length ? h('ul', { class: 'people-list' }, members) : empty('Nobody.')),
      section('Work and pay',
        job ? kv([
          ['Work', h('span', null, `${job.role[0].toUpperCase()}${job.role.slice(1)} at `, firmPlace ? app.placeLink(firmPlace.id, job.firm_name) : job.firm_name)],
          ['Position', job.owner ? 'Owner: lives on what the business makes' : 'Employee'],
          ['Wage', job.owner && !job.wage ? null : fmt.perDay(job.wage)],
          ['Since', app.cal.dayLabel(job.since_day).toLowerCase()],
        ]) : empty(d.is_child ? (d.enrolled ? 'A child, enrolled at school.' : 'A child, not at school.') : 'No work at present.'),
        kv([
          ['Usual income', inc.avg != null ? fmt.perDay(inc.avg) : null],
          ['Not from work', inc.unearned_avg > 0.05 ? fmt.perDay(inc.unearned_avg) : null],
        ]),
        incomeRows.length ? h('div', null, h('div', { class: 'sub-title', text: 'Today' }), kv(incomeRows)) : null,
        h('div', { class: 'bars2' },
          h('div', { class: 'bar-row' }, h('span', { text: 'Schooling' }), meter(d.education || 0, 'care')),
          h('div', { class: 'bar-row' }, h('span', { text: 'Skill at work' }), meter(d.skill || 0, 'care')))));
  }

  // ----------------------------------------------------------- people

  _ties(d) {
    const app = this.app;
    const sig = JSON.stringify([d.spouse, d.mother, d.father, d.children, d.friends]);
    if (sig === this._tiesSig) return;
    this._tiesSig = sig;
    const rel = (label, r) => (r ? [label, h('span', null, app.personLink(r.id, r.name), r.alive === false ? h('span', { class: 'muted', text: ' (dead)' }) : null)] : null);
    const kin = [rel(d.sex === 'female' ? 'Husband' : 'Wife', d.spouse), rel('Mother', d.mother), rel('Father', d.father)].filter(Boolean);
    const kids = (d.children || []).map((c) => h('li', null, app.personLink(c.id, c.name), h('span', { class: 'muted', text: c.alive === false ? ' (dead)' : ` ${c.age}` })));
    const friends = (d.friends || []).map((f) => h('li', { class: 'friend' }, app.personLink(f.id, f.name), meter(f.affinity, 'care')));
    fill(this.tiesEl,
      section('Family',
        kin.length ? kv(kin) : null,
        kids.length ? h('div', null, h('div', { class: 'sub-title', text: 'Children' }), h('ul', { class: 'people-list' }, kids)) : null,
        !kin.length && !kids.length ? empty('No close kin in the town.') : null),
      section('Friends',
        friends.length ? h('ul', { class: 'people-list friends' }, friends) : empty('No friends to speak of.'),
        friends.length ? h('p', { class: 'hint', text: 'The bar shows how close they are. A person’s sense of community follows how their friends are faring.' }) : null));
  }

  // -------------------------------------------------------------- law

  _law(d) {
    const app = this.app, cal = app.cal;
    const me = app.frame && app.frame.possessing === d.id;
    const sig = JSON.stringify([d.scores, d.trust, d.convictions, d.jailed_until, d.statuses, d.offices, d.bodies, d.opinions, d.protesting, d.rebelling, d.sterile, me, me ? app.gov && app.gov.player : 0, me ? (app.gov && app.gov.bills || []).map((b) => [b.id, b.state, b.you_may_vote]) : 0]);
    if (sig === this._lawSig) return;
    this._lawSig = sig;
    const ops = (d.opinions || []).slice().sort((a, b) => Number(b.active) - Number(a.active) || a.title.localeCompare(b.title));
    fill(this.lawEl,
      me ? section('Your choices as this person', civicChoices(app)) : null,
      section('Standing with the government',
        h('div', { class: 'bar-row wide' }, h('span', { text: 'Trust in the government' }), meter(d.trust || 0, 'care'), h('span', { class: 'bar-num', text: fmt.pct(d.trust || 0) })),
        kv([
          ['Offices', (d.offices || []).join(', ') || 'None'],
          ['Sits on', (d.bodies || []).join(', ') || null],
          ['Legal standing', (d.statuses || []).map((s) => s.replace(/_/g, ' ')).join(', ') || 'No special status'],
          ['Convictions', d.convictions ? String(d.convictions) : 'None'],
          ['In jail', d.jailed_until != null ? `until ${cal.moment(d.jailed_until)}` : null],
          ['In the streets', d.rebelling ? 'In open revolt' : d.protesting ? 'Protesting' : null],
          ['Barred from having children', d.sterile ? 'Yes' : null],
        ])),
      (d.scores || []).length ? section('Official assessments',
        h('div', { class: 'opinions' }, d.scores.map((s) => h('div', { class: 'opinion' },
          h('span', { class: 'opinion-title' }, String(s.assessment).replace(/_/g, ' '), h('span', { class: 'muted', text: ` · examined on day ${s.day + 1}` })),
          meter(s.score, 'care'),
          h('span', { class: 'part-value', text: `${Math.round(s.score * 100)}` })))),
        h('p', { class: 'hint', text: 'What the clerks wrote down, out of 100. It is the state’s guess at what this person is like, and statutes may act on it; it is not the truth.' })) : null,
      section('What they make of the laws',
        ops.length ? h('div', { class: 'opinions' }, ops.map((o) => h('div', { class: 'opinion' },
          h('span', { class: 'opinion-title' }, o.title, o.active ? null : h('span', { class: 'badge plain', text: 'proposed' })),
          dmeter(o.opinion),
          h('span', { class: 'part-value', text: fmt.signed(o.opinion, 2) }))))
          : empty('No views recorded yet. People form a view of each law in force and each bill put forward.'),
        ops.length ? h('p', { class: 'hint', text: 'From −1 (strongly against) to +1 (strongly for).' }) : null));
  }

  async _possess() {
    const app = this.app;
    const r = app.ask({ cmd: 'possess', id: this.id });
    if (!r.ok) { app.toast(`You cannot live as this person: ${r.error}`, 'bad'); return; }
    app.changed();
    if (r.possessing !== this.id) { app.toast('The simulation did not put you in this person’s place.', 'warn'); return; }
    app.toast(`You are now living as ${this.data ? this.data.name : 'this person'}. Their civic choices are under the Law tab here, and in Government.`, 'good');
    this.tabs.show('law');
  }
}
