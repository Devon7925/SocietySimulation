// The page: boots the simulation's worker, shows the new-game screen, and
// wires the town view, the top bar, the inspector and the workspaces.
import { SimClient } from './rpc.js';
import { TownMap } from './map.js';
import { h, put, clear, fmt, pct, clock, when, toast } from './dom.js';
import { ACTIVITY_COLOURS, ACTIVITY_WORDS, activityKey, keyColour, keyLabel, keyWords } from './look.js';
import * as person from './panels/person.js';
import * as place from './panels/place.js';
import * as codexPanel from './panels/codex.js';
import * as economy from './panels/economy.js';
import * as government from './panels/government.js';
import * as law from './panels/law.js';
import * as people from './panels/people.js';
import * as newgame from './panels/newgame.js';

const $ = (id) => document.getElementById(id);

const SPEEDS = [
  { v: 0, label: '❚❚', title: 'Pause (space)' },
  { v: 0.1, label: '¹⁄₁₀', title: 'A tenth of a day a second' },
  { v: 0.25, label: '¼', title: 'A quarter of a day a second' },
  { v: 1, label: '1', title: 'A day a second' },
  { v: 4, label: '4', title: 'Four days a second' },
  { v: Infinity, label: 'max', title: 'As fast as the simulation can go' },
];

const PANELS = {
  people: { title: 'People', mod: people },
  codex: { title: 'The codex of this world', mod: codexPanel },
  economy: { title: 'Economy', mod: economy },
  government: { title: 'Government', mod: government },
  law: { title: 'Write a law', mod: law },
};

class App {
  constructor() {
    this.client = new SimClient();
    this.st = null;
    this.codex = null;
    this.frame = null;
    this.perf = null;
    this.speed = 0;
    this.panel = null;
    this.inspecting = null;
    this.day = -1;
    this.lastTop = 0;
    this.lastInspect = 0;
    this.jobs = { running: 0 };
    this.map = new TownMap($('map'), {
      onPick: (p) => this.picked(p),
      onView: (rect, follow) => this.client.setView(rect, follow),
      onHover: (x, sx, sy) => this.hovered(x, sx, sy),
    });
    this.client.onFrame = (f, ppl, perf) => this.onFrame(f, ppl, perf);
    this.client.onJobs = (j) => { this.jobs = j; };
    this.client.onLog = (m) => { if (m.level === 'error') toast(m.text, 'bad'); else console.warn(m.text); };
    this.buildChrome();
  }

  // ------------------------------------------------------------ boot
  async boot() {
    try {
      const status = await fetch('/api/status').then((r) => r.json()).catch(() => ({}));
      this.clerk = status;
      await this.client.init('../pkg/society.wasm');
    } catch (err) {
      document.body.append(h('div.fatal', 'The simulation could not be loaded: ', String(err.message || err), '. Run "npm run build" and reload.'));
      return;
    }
    const q = new URLSearchParams(location.search);
    if (q.get('seed')) {
      await this.found({ seed: Number(q.get('seed')), population: Number(q.get('pop') || 2000), strangeness: Number(q.get('strange') || 0.5), government: q.get('gov') || 'sovereign', settle: Number(q.get('settle') || 0), speed: Number(q.get('speed') ?? 0.25) });
    } else {
      this.newGame();
    }
  }

  newGame() { newgame.show(this, $('newgame')); }

  /** Found a town with the new-game options, set its government, and start the clock. */
  async found(opt) {
    this.setSpeed(0);
    const box = $('newgame');
    box.hidden = false;
    put(clear(box), h('div.ng-card.working', h('span.spinner'), h('div', h('b', 'Founding the town…'), h('p', `Generating seed ${opt.seed}'s world, laying out a town of ${opt.population.toLocaleString()} and settling them in. A large town takes a little while.`))));
    try {
      const t0 = performance.now();
      const st = await this.client.call({ cmd: 'new', seed: opt.seed, population: opt.population, gen: { goods: opt.goods || 100, strangeness: opt.strangeness }, settle: opt.settle || 0 });
      this.foundMs = performance.now() - t0;
      if (opt.government && opt.government !== 'sovereign') {
        const statute = newgame.constitution(opt.government, st);
        const r = await this.client.call({ cmd: 'propose', statute, text: statute.summary });
        if (!r.enacted) toast('The new constitution was introduced as a bill and must pass its procedure.', '');
      }
      this.setStatic(st);
      box.hidden = true;
      this.setSpeed(opt.speed ?? 0.25);
    } catch (err) {
      put(clear(box), h('div.ng-card', h('b', 'The town could not be founded'), h('p', String(err.message || err)), h('button.btn', { on: { click: () => this.newGame() } }, 'Back')));
    }
  }

  setStatic(st) {
    this.st = st;
    this.codex = st.codex;
    $('town-name').textContent = st.town;
    this.map.setStatic(st);
    this.refreshLayers();
    this.closeInspector();
    if (this.panel) this.openPanel(this.panel);
  }

  async refreshCodex() { const r = await this.client.try({ cmd: 'codex' }); if (r) { this.codex = r.codex; this.st.codex = r.codex; } }
  async refreshLayers() { const L = await this.client.try({ cmd: 'layers' }); if (L) { this.layers = L; this.map.setLayers(L); this.drawLegend(); } }

  // ------------------------------------------------------------ chrome
  buildChrome() {
    const sp = $('speeds');
    for (const s of SPEEDS) put(sp, h('button.speed' + (s.v === 0 ? '.pause' : ''), { type: 'button', title: s.title, 'data-v': String(s.v), on: { click: () => this.setSpeed(s.v) } }, s.label));
    const rail = $('rail');
    const items = [['town', '▦', 'Town'], ['people', '☺', 'People'], ['codex', '❖', 'Codex'], ['economy', '⚖', 'Economy'], ['government', '⌂', 'Govern'], ['law', '✎', 'Laws'], ['new', '✦', 'New']];
    for (const [key, icon, label] of items) {
      put(rail, h('button.rail-btn', { type: 'button', 'data-k': key, on: { click: () => (key === 'town' ? this.closePanel() : key === 'new' ? this.newGame() : this.openPanel(key)) } }, h('span.rail-ico', icon), label));
    }
    $('sheet-close').addEventListener('click', () => this.closePanel());
    $('insp-close').addEventListener('click', () => this.closeInspector());
    $('power').addEventListener('click', () => this.openPanel('government'));
    document.addEventListener('keydown', (e) => {
      if (e.target.closest('input, textarea, select')) return;
      if (e.key === 'Escape') { if (this.panel) this.closePanel(); else this.closeInspector(); }
      if (e.key === ' ') { e.preventDefault(); this.setSpeed(this.speed ? 0 : this.lastSpeed || 0.25); }
    });
    // Map tools: overlays, the activity legend, zoom.
    const tools = $('map-tools');
    const ov = h('select#overlay', { title: 'Overlay', on: { change: () => this.setOverlay() } },
      [['none', 'No overlay'], ['districts', 'Districts'], ['zoning', 'Zoning'], ['value', 'Land value'], ['disorder', 'Disorder'], ['hazard', 'Hazard reach'], ['ownership', 'Ownership'], ['vacancy', 'Vacancy and sales']].map(([v, l]) => h('option', { value: v }, l)));
    const hz = h('select#hazard', { hidden: true, title: 'Which hazard', on: { change: () => this.setOverlay() } });
    put(tools, ov, hz,
      h('button.tool', { type: 'button', title: 'Zoom in', on: { click: () => this.map.zoomTo(this.map.cx, this.map.cy, Math.min(48, this.map.scale * 1.6)) } }, '+'),
      h('button.tool', { type: 'button', title: 'Zoom out', on: { click: () => this.map.zoomTo(this.map.cx, this.map.cy, Math.max(0.4, this.map.scale / 1.6)) } }, '−'),
      h('button.tool', { type: 'button', title: 'The whole town', on: { click: () => { this.map.following = null; this.map.fit(); } } }, '⤢'));
  }

  setOverlay() {
    const name = $('overlay').value;
    const hz = $('hazard');
    hz.hidden = name !== 'hazard';
    if (name === 'hazard' && !hz.options.length) {
      put(hz, h('option', { value: '' }, 'every hazard'), ...this.codex.hazards.map((x) => h('option', { value: String(x.id) }, x.name)));
    }
    this.map.setOverlay(name, { hazard: hz.value === '' ? null : Number(hz.value) });
    this.drawLegend();
  }

  drawLegend() {
    const el = clear($('legend'));
    const acts = this.st ? this.st.activities : Object.keys(ACTIVITY_COLOURS);
    const counts = {};
    const P = this.map.people;
    const pw = this.map.practiceWant || [];
    for (let i = 0; i < P.length; i += 8) { const a = activityKey(acts, P[i + 2], P[i + 3], pw); counts[a] = (counts[a] || 0) + 1; }
    const keys = Object.keys(counts).sort((a, b) => counts[b] - counts[a]);
    const list = h('div.legend-acts', keys.map((a) => h('button.lg' + (this.map.hidden.has(a) ? '.off' : ''), {
      type: 'button', title: `${keyWords(a)}: click to hide or show`,
      on: { click: () => { if (this.map.hidden.has(a)) this.map.hidden.delete(a); else this.map.hidden.add(a); this.drawLegend(); } },
    }, h('i', { style: { background: keyColour(a) } }), `${keyLabel(a)} ${counts[a]}`)));
    put(el, list);
    if (this.map.legend) put(el, h('div.legend-ov', this.map.legend.map((x) => h('div', h('i', { style: { background: x.colour, border: x.colour === 'transparent' ? '1px solid #666' : '' } }), x.label))));
  }

  setSpeed(v) {
    if (this.speed) this.lastSpeed = this.speed;
    this.speed = v;
    this.client.setSpeed(v);
    for (const b of document.querySelectorAll('.speed')) b.classList.toggle('on', Number(b.dataset.v) === v || (b.dataset.v === 'Infinity' && v === Infinity));
  }

  // ------------------------------------------------------------ frames
  onFrame(f, ppl, perf) {
    this.frame = f;
    this.perf = perf;
    this.map.setFrame(f, ppl, perf);
    const now = performance.now();
    // At most five times a second, but never leaving the last frame undrawn (when paused, it may be the only one).
    if (now - this.lastTop > 200) { this.lastTop = now; this.drawTop(); }
    else if (!this.topPending) { this.topPending = setTimeout(() => { this.topPending = null; this.lastTop = performance.now(); this.drawTop(); }, 210 - (now - this.lastTop)); }
    if (f.day !== this.day) {
      const first = this.day < 0;
      this.day = f.day;
      if (!first) { this.refreshLayers(); this.drawLegend(); if (f.techs_known !== this.techs) this.refreshCodex(); }
      this.techs = f.techs_known;
      if (this.panel && PANELS[this.panel].mod.onDay) PANELS[this.panel].mod.onDay(this);
    }
    if (this.inspecting && now - this.lastInspect > 1000) { this.lastInspect = now; this.refreshInspector(f); }
    // The legend's counts: every 1.5 s while running, and always for the last frame before a pause.
    if (now - (this.lastLegend || 0) > 1500) { this.lastLegend = now; this.drawLegend(); }
    else { clearTimeout(this.legendPending); this.legendPending = setTimeout(() => { this.lastLegend = performance.now(); this.drawLegend(); }, 400); }
  }

  drawTop() {
    const f = this.frame;
    if (!f) return;
    $('clock').textContent = clock(f.slot);
    const season = this.codex?.seasons?.[f.season]?.name;
    $('date').textContent = `${f.weekday_name || ''}${f.rest_day ? ' (rest)' : ''}, day ${f.day + 1}${season ? ' · ' + season : ''}`;
    const s = f.stats;
    const coin = this.codex?.culture?.coin || 'coins';
    const stats = [
      ['People', fmt(s.population, 0)], ['Wellbeing', fmt(s.wellbeing, 0)], ['Wage', fmt(s.median_wage, 2), `median, ${coin} an hour`], ['Out of work', pct(s.unemployment)],
      ['Treasury', fmt(s.treasury, 0)], ['Rough', fmt(s.rough, 0), 'households sleeping rough'], ['Protest', fmt(f.unrest || s.protesters, 0)], ['Bills', fmt(f.bills_open, 0)],
    ];
    put(clear($('stats')), stats.map(([l, v, t], i) => h('div.stat', { 'data-pri': i > 5 ? '3' : i > 3 ? '2' : '1', title: t || null, class: l === 'Protest' && Number(v) > 0 ? 'stat alarm' : null }, h('span.stat-label', l), h('span.stat-value', v))));
    const p = this.perf || {};
    const d = this.map.drawStats();
    const rate = p.slotsPerSec ? `${(p.slotsPerSec / 96).toFixed(2)} d/s` : 'paused';
    $('perf').textContent = `${rate} · slot ${fmt(p.slotMs, 1)}ms · day ${p.dayMs ? (p.dayMs / 1000).toFixed(2) + 's' : '–'} · draw ${d.mean.toFixed(1)}ms${this.jobs.running ? ` · ${this.jobs.running} forecast${this.jobs.running > 1 ? 's' : ''}` : ''}`;
    const pw = $('power');
    pw.className = 'power';
    if (f.in_office) { pw.classList.add('office'); pw.textContent = 'In office'; }
    else if (f.possessing != null) { pw.classList.add('person'); pw.textContent = `Living as ${this.possessName || 'a townsperson'}`; }
    else { pw.classList.add('none'); pw.textContent = 'Observer'; }
    this.drawObserver(f);
  }

  /** When the player holds nothing and lives as nobody, say so, and offer a life. */
  drawObserver(f) {
    const box = $('observer');
    const out = f.player_out;
    if (!out) { box.hidden = true; this.observerShown = false; return; }
    if (this.observerShown) return;
    this.observerShown = true;
    box.hidden = false;
    put(clear(box), 
      h('b', 'You hold no office.'),
      h('span', ' You can still watch, follow anyone, and write laws for others to take up. Or live among them: as a townsperson you vote, stand, protest and propose by the town’s own rules.'),
      h('button.btn.primary', { type: 'button', on: { click: () => this.possessRandom() } }, 'Live as a random townsperson'),
      h('button.btn', { type: 'button', on: { click: () => { box.hidden = true; } } }, 'Just watch'),
    );
  }

  async possessRandom() {
    try {
      const r = await this.client.call({ cmd: 'possess_random' });
      this.possessName = r.name;
      $('observer').hidden = true;
      toast(`You are now ${r.name}.`);
      this.showPerson(r.possessing, true);
    } catch (err) { toast(String(err.message || err), 'bad'); }
  }

  // ------------------------------------------------------------ map events
  picked(p) {
    if (p.person != null) this.showPerson(p.person);
    else if (p.place != null) this.showPlace(p.place);
    else if (p.parcel != null) this.showParcel(p.parcel);
  }

  hovered(x, sx, sy) {
    const tip = $('hover-tip');
    if (!x) { tip.hidden = true; return; }
    tip.hidden = false;
    tip.style.left = `${sx + 14}px`; tip.style.top = `${sy + 10}px`;
    if (x.person != null) {
      const r = x.record;
      const act = r ? activityKey(this.st.activities, r[2], r[3], this.map.practiceWant || []) : '';
      const pl = r ? this.st.places[r[4] >= 0 ? r[5] : r[1]] : null;
      tip.textContent = `#${x.person} · ${keyWords(act)}${pl ? (r[4] >= 0 ? ' to ' : ' at ') + pl.name : ''}`;
    } else if (x.building) {
      const t = this.codex.buildings[x.building.type];
      tip.textContent = `${x.building.name} · ${t ? t.name : ''} (${x.building.class || ''})`;
    }
  }

  // ------------------------------------------------------------ inspector
  showPerson(id, follow = false) {
    this.inspecting = { kind: 'person', id };
    this.map.selected = id;
    this.map.selectedPlace = null;
    if (follow) this.follow(id);
    $('inspector').hidden = false;
    this.map.coverRight = $('inspector').offsetWidth;
    person.render(this, $('insp-body'), id);
  }
  follow(id) {
    this.map.following = id;
    if (id != null && this.map.scale < 8) this.map.scale = 10;
    this.map.sendView(true);
  }
  showPlace(id) {
    this.inspecting = { kind: 'place', id };
    this.map.selectedPlace = id;
    this.map.selected = null;
    $('inspector').hidden = false;
    place.renderPlace(this, $('insp-body'), id);
  }
  showParcel(id) {
    this.inspecting = { kind: 'parcel', id };
    $('inspector').hidden = false;
    place.renderParcel(this, $('insp-body'), id);
  }
  showFirm(id) {
    this.inspecting = { kind: 'firm', id };
    $('inspector').hidden = false;
    place.renderFirm(this, $('insp-body'), id);
  }
  /** Centre the map on a place and ring it. */
  goToPlace(id) {
    const pl = this.st.places[id];
    if (!pl) return;
    this.map.following = null;
    this.map.selectedPlace = id;
    this.map.zoomTo(pl.pos[0] + 0.5, pl.pos[1] + 0.5, Math.max(this.map.scale, 12));
  }
  closeInspector() {
    this.inspecting = null;
    this.map.selected = null;
    this.map.selectedPlace = null;
    this.map.following = null;
    this.map.sendView(true);
    $('inspector').hidden = true;
    this.map.coverRight = 0;
  }
  refreshInspector(f) {
    const i = this.inspecting;
    if (!i) return;
    if (i.kind === 'person') person.update(this, $('insp-body'), i.id, f);
  }

  // ------------------------------------------------------------ workspaces
  openPanel(key) {
    const p = PANELS[key];
    if (!p || !this.st) return;
    this.panel = key;
    $('sheet').hidden = false;
    $('sheet-title').textContent = p.title;
    for (const b of document.querySelectorAll('.rail-btn')) b.classList.toggle('on', b.dataset.k === key);
    p.mod.render(this, clear($('sheet-body')));
  }
  closePanel() {
    this.panel = null;
    $('sheet').hidden = true;
    for (const b of document.querySelectorAll('.rail-btn')) b.classList.toggle('on', b.dataset.k === 'town');
  }

  coin() { return this.codex?.culture?.coin || 'coins'; }
  when(slot) { return when(this, slot); }
}

const app = new App();
window.app = app; // for the console and the browser checks
app.boot();
