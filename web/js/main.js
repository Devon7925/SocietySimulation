// The application shell: loads the simulation, keeps time, owns the selection
// and the open panels, and passes each new frame to the canvas.
import { Sim } from '../sim.js';
import { h, fill, setText, fmt, makeCalendar, Emitter, nextPaint, clamp } from './util.js';
import { TownView } from './view.js';
import { activityLabel, placeKind } from './words.js';
import { drawFigure, daylight, FLAG } from './draw.js';
import { PersonPanel } from './panels/person.js';
import { PlacePanel } from './panels/place.js';
import { LawSheet } from './panels/law.js';
import { GovernmentSheet } from './panels/government.js';
import { RecordsSheet } from './panels/records.js';
import { ChronicleSheet } from './panels/chronicle.js';
import { RosterSheet } from './panels/roster.js';
import { SettingsSheet } from './panels/settings.js';

const SPEEDS = [
  { label: 'Slow', rate: 1 / 3, hint: 'A quarter of an hour every three seconds: slow enough to watch someone walk' },
  { label: 'Steady', rate: 2, hint: 'Half an hour every second' },
  { label: 'Fast', rate: 12, hint: 'A day in eight seconds' },
  { label: 'Day a second', rate: 96, hint: 'A day every second; people jump from place to place' },
  { label: 'Turbo', turbo: true, hint: 'As fast as the page allows: many days a second, nothing animated' },
];
const SPEED_GLYPH = ['▸', '▸▸', '▸▸▸', '1d/s', 'Turbo'];

const STATS = [
  { key: 'population', label: 'People', show: (v) => fmt.int(v), pri: 1, title: 'People living in the town' },
  { key: 'wellbeing', label: 'Wellbeing', show: (v) => fmt.signed(v, 2), pri: 1, title: 'Average wellbeing, from −1 (wretched) to +1 (flourishing)' },
  { key: 'trust', label: 'Trust', show: (v) => fmt.pct(v), pri: 1, title: 'How far people regard the government as rightful' },
  { key: 'treasury', label: 'Treasury', show: (v) => fmt.num(v, 0), pri: 1, title: 'Coins in the town treasury' },
  { key: 'median_wage', label: 'Wage', show: (v) => fmt.num(v, 1), pri: 2, title: 'The middle wage, in coins a day' },
  { key: 'unemployment', label: 'Out of work', show: (v) => fmt.pct(v), pri: 2, title: 'Share of adults who want work and have none' },
  { key: 'food', label: 'Food price', show: (v) => fmt.num(v, 1), pri: 3, title: 'The cheapest price of food, in coins' },
  { key: 'protesters', label: 'Protesting', show: (v) => fmt.int(v), pri: 1, title: 'People protesting right now', alarm: (v) => v > 0 },
];

const SHEETS = {
  law: { label: 'Law', title: 'Write a law', make: (app) => new LawSheet(app), width: 640 },
  government: { label: 'Government', title: 'Government', make: (app) => new GovernmentSheet(app), width: 680 },
  records: { label: 'Records', title: 'The town over time', make: (app) => new RecordsSheet(app), width: 900 },
  chronicle: { label: 'Chronicle', title: 'Chronicle', make: (app) => new ChronicleSheet(app), width: 560 },
  people: { label: 'People', title: 'The people of the town', make: (app) => new RosterSheet(app), width: 780 },
  settings: { label: 'Town', title: 'Town and settings', make: (app) => new SettingsSheet(app), width: 560 },
};

const ICONS = {
  map: '<path d="M3 6l6-2 6 2 6-2v14l-6 2-6-2-6 2z"/><path d="M9 4v14M15 6v14"/>',
  law: '<path d="M6 4h10a2 2 0 0 1 2 2v14H8a2 2 0 0 1-2-2z"/><path d="M9 9h6M9 13h6"/>',
  government: '<path d="M3 10l9-6 9 6"/><path d="M5 10v8M9.5 10v8M14.5 10v8M19 10v8M3 20h18"/>',
  records: '<path d="M4 4v16h16"/><path d="M7 15l4-5 3 3 5-7"/>',
  chronicle: '<path d="M5 4h14v16H5z"/><path d="M8 8h8M8 12h8M8 16h5"/>',
  people: '<circle cx="9" cy="8" r="3"/><path d="M3 20c0-3.5 2.7-6 6-6s6 2.5 6 6"/><circle cx="17" cy="9" r="2.3"/><path d="M16 14.2c3 .2 5 2.3 5 5.3"/>',
  settings: '<path d="M4 20V10l8-6 8 6v10z"/><path d="M10 20v-6h4v6"/>',
};
function icon(name) {
  const span = h('span', { class: 'icon', 'aria-hidden': 'true' });
  span.innerHTML = `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${ICONS[name] || ''}</svg>`;
  return span;
}

const SAVE_KEY = 'society.save';
const SAVE_META_KEY = 'society.save.meta';

class App {
  constructor() {
    this.events = new Emitter();
    this.sim = null;
    this.statics = null;
    this.cal = makeCalendar({});
    this.frame = null;
    this.server = { clerk: false, model: '', manual: false, reachable: false };
    this.names = new Map();
    this.selected = null;
    this.following = false;
    this.speed = 1;
    this.paused = false;
    this.broken = false;
    this.acc = 0;
    this.chunk = 12;
    this.sheets = {};
    this.sheet = null;
    this.inspector = null;
    this.gov = null;
    this.chron = { entries: [], lastSlot: 0, seenAtLast: 0, serial: 0 };
    this._last = { day: -1, tickSlot: -1, tickAt: 0, govAt: 0, namesAt: 0, staticsAt: 0, chronAt: 0, chronKey: '' };
    this.dom = {
      town: document.getElementById('town-name'), date: document.getElementById('date'), clock: document.getElementById('clock'),
      dial: document.getElementById('dial'), speeds: document.getElementById('speeds'), stats: document.getElementById('stats'),
      power: document.getElementById('power'), rail: document.getElementById('rail'), stage: document.getElementById('stage'),
      sheet: document.getElementById('sheet'), sheetTitle: document.getElementById('sheet-title'), sheetBody: document.getElementById('sheet-body'),
      inspector: document.getElementById('inspector'), toasts: document.getElementById('toasts'), busy: document.getElementById('busy'),
      busyText: document.getElementById('busy-text'), boot: document.getElementById('boot'), bootText: document.getElementById('boot-text'),
      followChip: document.getElementById('follow-chip'), hoverTip: document.getElementById('hover-tip'), ticker: document.getElementById('ticker'),
      mapTools: document.getElementById('map-tools'), legend: document.getElementById('legend'), fastNote: document.getElementById('fast-note'),
    };
    this.view = new TownView(document.getElementById('map'), {
      nameOf: (id) => this.nameOf(id),
      onPick: (hit) => { if (hit) this.select(hit, { focus: false }); },
      onHover: (hit, x, y) => this._hover(hit, x, y),
      onUserPan: () => this.setFollow(false),
      onUnknownPlace: () => this.refreshStatics(true),
    });
    this._buildChrome();
  }

  // ---------------------------------------------------------------- boot

  async boot() {
    try {
      this.sim = await Sim.load('pkg/society.wasm');
    } catch (err) {
      setText(this.dom.bootText, 'The simulation could not be loaded. Build it with "npm run build", restart the server, and reload this page.');
      this.dom.boot.classList.add('failed');
      console.error(err);
      return;
    }
    await this.checkServer();
    const params = new URLSearchParams(location.search);
    const seed = Number(params.get('seed')) || 1 + Math.floor(Math.random() * 999999);
    if (!this.newTown(seed)) {
      setText(this.dom.bootText, 'The simulation loaded but would not found a town. See the browser console for details.');
      this.dom.boot.classList.add('failed');
      return;
    }
    this.dom.boot.hidden = true;
    const meta = this.savedMeta();
    if (meta) {
      this.toast(`A saved town is kept in this browser: ${meta.town}, day ${meta.day + 1}.`, 'info', {
        action: { label: 'Load it', run: () => this.loadFromBrowser() }, ms: 12000,
      });
    }
    requestAnimationFrame((t) => this._loop(t));
    window.addEventListener('resize', () => this._layout());
  }

  async checkServer() {
    try {
      const res = await fetch('/api/status', { cache: 'no-store' });
      if (!res.ok) throw new Error(String(res.status));
      const s = await res.json();
      this.server = { clerk: Boolean(s.clerk), model: s.model || '', manual: Boolean(s.manual), reachable: true };
    } catch {
      this.server = { clerk: false, model: '', manual: false, reachable: false };
    }
    this.events.emit('server', this.server);
    return this.server;
  }

  // ----------------------------------------------------- the simulation

  /** Send a command; always returns the reply object ({ ok: false, error } on failure). */
  ask(cmd) {
    if (!this.sim) return { ok: false, error: 'The simulation is not loaded.' };
    if (this.broken) return { ok: false, error: 'The simulation has stopped. Reload the page to start again.' };
    try {
      return this.sim.raw(cmd);
    } catch (err) {
      this._crash(err);
      return { ok: false, error: 'The simulation stopped unexpectedly.' };
    }
  }

  /** Send a command; on failure tell the player and return null. */
  call(cmd, what) {
    const reply = this.ask(cmd);
    if (reply.ok) return reply;
    if (!this.broken) this.toast(what ? `${what}: ${reply.error}` : reply.error || 'The simulation refused that.', 'bad');
    return null;
  }

  _crash(err) {
    if (this.broken) return;
    this.broken = true;
    this.paused = true;
    console.error(err);
    this._syncSpeeds();
    this.toast(`The simulation stopped unexpectedly (${err && err.message ? err.message : 'unknown error'}). Reload the page to start again; any town saved in this browser is untouched.`, 'bad', {
      sticky: true, action: { label: 'Reload', run: () => location.reload() },
    });
  }

  newTown(seed, settings) {
    const cmd = { cmd: 'new', seed };
    if (settings) cmd.settings = settings;
    const st = this.call(cmd, 'Could not found a town');
    if (!st) return false;
    this._adopt(st);
    return true;
  }

  loadSave(text) {
    const st = this.call({ cmd: 'load', save: text }, 'Could not load that save');
    if (!st) return false;
    this._adopt(st);
    return true;
  }

  _adopt(statics) {
    this.statics = statics;
    this.cal = makeCalendar(statics);
    this.names = new Map();
    this.selected = null;
    this.following = false;
    this.acc = 0;
    this.gov = null;
    this.chron = { entries: [], lastSlot: 0, seenAtLast: 0, serial: this.chron.serial + 1 };
    this._last = { day: -1, tickSlot: -1, tickAt: 0, govAt: 0, namesAt: 0, staticsAt: performance.now(), chronAt: 0, chronKey: '' };
    this._staticsSig = signature(statics);
    this.view.selected = null;
    this.view.followId = null;
    this.view.setStatics(statics);
    this._showInspector(null);
    const frame = this.call({ cmd: 'frame' });
    if (frame) this._takeFrame(frame, true);
    this.refreshNames(true);
    this.refreshGov(true);
    this.pullChronicle(true);
    this._paintTop();
    this._layout();
    this.events.emit('world');
    this._syncFollowChip();
  }

  /** Re-read the map and places: buildings can be added while the town lives. */
  refreshStatics(force) {
    const now = performance.now();
    if (!force && now - this._last.staticsAt < 8000) return;
    if (force && now - this._last.staticsAt < 500) return;
    this._last.staticsAt = now;
    const st = this.ask({ cmd: 'static' });
    if (!st.ok) return;
    const sig = signature(st);
    if (sig === this._staticsSig) return;
    this._staticsSig = sig;
    this.statics = st;
    this.view.setStatics(st, true);
    if (this.frame) this.view.setFrame(this.frame, true);
    this.events.emit('statics');
  }

  /** After any command that changes the world outside the clock: re-read the frame and tell the panels. */
  changed() {
    const cmd = { cmd: 'frame' };
    if (this.selected && this.selected.type === 'person') cmd.follow = this.selected.id;
    const f = this.ask(cmd);
    if (f.ok) this._takeFrame(f, false);
    this.refreshGov(true);
    this.pullChronicle(true);
    this._paintTop();
    this._last.tickSlot = -1;
    this.events.emit('changed');
  }

  _takeFrame(frame, snap) {
    this.frame = frame;
    this.view.playerId = frame.possessing != null ? frame.possessing : null;
    this.view.setFrame(frame, snap);
    this._frameDirty = true;
  }

  _step(n) {
    const cmd = { cmd: 'step', slots: n };
    if (this.selected && this.selected.type === 'person') cmd.follow = this.selected.id;
    const f = this.ask(cmd);
    if (!f.ok) {
      if (!this.broken) { this.paused = true; this._syncSpeeds(); this.toast(`Time has stopped: ${f.error}`, 'bad'); }
      return null;
    }
    return f;
  }

  // --------------------------------------------------------------- clock

  _loop(now) {
    requestAnimationFrame((t) => this._loop(t));
    const dt = Math.min(0.25, (now - (this._lastNow || now)) / 1000);
    this._lastNow = now;
    if (!this.frame || !this.statics) return;
    const sp = SPEEDS[this.speed];
    const running = !this.paused && !this.broken && !this._busy;
    this.view.animate = !sp.turbo && sp.rate <= 12;
    if (running) {
      if (sp.turbo) {
        const t0 = performance.now();
        let f = null, calls = 0;
        while (performance.now() - t0 < 12 && calls < 4) {
          const c0 = performance.now();
          const g = this._step(this.chunk);
          if (!g) break;
          f = g; calls++;
          const ms = performance.now() - c0;
          this.chunk = clamp(Math.round(this.chunk * (ms > 0.25 ? 4 / ms : 2)), 4, this.cal.perDay);
        }
        this.acc = 0;
        if (f) this._takeFrame(f, true);
      } else {
        this.acc += dt * sp.rate;
        const n = Math.min(Math.floor(this.acc), this.cal.perDay);
        if (n > 0) {
          this.acc -= Math.floor(this.acc);
          const f = this._step(n);
          if (f) this._takeFrame(f, !this.view.animate);
        }
      }
    }
    // A frame describes the town at the end of the slot before `frame.slot`: a walk that
    // set out during that slot is first seen now. So the picture runs one slot behind the
    // frame and catches up to it just as the next one arrives.
    if (this.view.animate) this.view.time = this.frame.slot - 1 + clamp(this.acc, 0, 0.999);
    else this.view.time = this.frame.slot;

    if (this._frameDirty) {
      this._frameDirty = false;
      this._paintTop();
      this.events.emit('frame', this.frame);
      if (this.frame.day !== this._last.day) {
        this._last.day = this.frame.day;
        this.refreshNames();
        this.events.emit('day', this.frame.day);
      }
      const key = `${this.frame.chronicle_len}:${this.frame.last_chronicle_slot}`;
      if (key !== this._last.chronKey && now - this._last.chronAt > 400) {
        this._last.chronKey = key;
        this._last.chronAt = now;
        this.pullChronicle();
      }
    }
    // Panels refresh on a slow beat, and only when time has moved.
    if (now - this._last.tickAt > 600) {
      this._last.tickAt = now;
      if (this.frame.slot !== this._last.tickSlot) {
        this._last.tickSlot = this.frame.slot;
        this.events.emit('tick', this.frame);
      }
      if (now - this._last.govAt > 2000) this.refreshGov();
      if (running) this.refreshStatics(false);
      this.dom.fastNote.hidden = !(running && sp.turbo);
    }
    this.view.draw(now);
    this._paintDial();
  }

  setSpeed(i) {
    this.speed = clamp(i, 0, SPEEDS.length - 1);
    this.paused = false;
    this.acc = 0;
    this._syncSpeeds();
  }
  togglePause() {
    if (this.broken) return;
    this.paused = !this.paused;
    this._syncSpeeds();
  }

  // ---------------------------------------------------------- top bar

  _buildChrome() {
    // Speeds.
    this.pauseBtn = h('button', { class: 'speed pause', type: 'button', title: 'Pause or resume (space)', onclick: () => this.togglePause() }, '❚❚');
    this.speedBtns = SPEEDS.map((s, i) => h('button', { class: 'speed', type: 'button', title: `${s.label}: ${s.hint} (key ${i + 1})`, 'aria-label': s.label, onclick: () => this.setSpeed(i) }, SPEED_GLYPH[i]));
    fill(this.dom.speeds, this.pauseBtn, this.speedBtns);
    this._syncSpeeds();
    // Stats.
    this.statEls = STATS.map((s) => {
      const value = h('span', { class: 'stat-value', text: '–' });
      const el = h('div', { class: 'stat', title: s.title, dataset: { pri: String(s.pri) } }, h('span', { class: 'stat-label', text: s.label }), value);
      return { def: s, el, value };
    });
    fill(this.dom.stats, this.statEls.map((s) => s.el));
    this.dom.power.addEventListener('click', () => this.openSheet('government', { tab: 'you' }));
    // Rail.
    this.railBtns = {};
    const town = h('button', { class: 'rail-btn', type: 'button', title: 'The town map', onclick: () => this.closeSheet() }, icon('map'), h('span', { text: 'Map' }));
    this.railBtns.map = town;
    const items = [town];
    for (const [name, def] of Object.entries(SHEETS)) {
      const badge = h('span', { class: 'rail-badge', hidden: true });
      const b = h('button', { class: 'rail-btn', type: 'button', title: def.title, onclick: () => (this.sheet === name ? this.closeSheet() : this.openSheet(name)) }, icon(name === 'people' ? 'people' : name), h('span', { text: def.label }), badge);
      b.badge = badge;
      this.railBtns[name] = b;
      items.push(b);
    }
    fill(this.dom.rail, items);
    this._syncRail();
    document.getElementById('sheet-close').addEventListener('click', () => this.closeSheet());
    // Map tools.
    const legendBtn = h('button', { class: 'tool', type: 'button', title: 'Who is who on the map', onclick: () => { this.dom.legend.hidden = !this.dom.legend.hidden; } }, 'Key');
    fill(this.dom.mapTools,
      h('button', { class: 'tool', type: 'button', title: 'Zoom in (+)', 'aria-label': 'Zoom in', onclick: () => this.view.zoomBy(1.4) }, '+'),
      h('button', { class: 'tool', type: 'button', title: 'Zoom out (−)', 'aria-label': 'Zoom out', onclick: () => this.view.zoomBy(1 / 1.4) }, '−'),
      h('button', { class: 'tool wide', type: 'button', title: 'Show the whole town', onclick: () => { this.setFollow(false); this.view.fit(); } }, 'Whole town'),
      legendBtn);
    this._buildLegend();
    this.dom.ticker.addEventListener('click', () => this.openSheet('chronicle'));
    // Keys.
    window.addEventListener('keydown', (e) => {
      const t = e.target;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === ' ') { if (t && t.tagName === 'BUTTON') return; e.preventDefault(); this.togglePause(); }
      else if (e.key >= '1' && e.key <= String(SPEEDS.length)) this.setSpeed(Number(e.key) - 1);
      else if (e.key === 'Escape') { if (this.sheet) this.closeSheet(); else if (this.selected) this.select(null); }
      else if (e.key === '+' || e.key === '=') this.view.zoomBy(1.3);
      else if (e.key === '-' || e.key === '_') this.view.zoomBy(1 / 1.3);
      else if (e.key === 'f' && this.selected && this.selected.type === 'person') this.setFollow(!this.following);
    });
  }

  _buildLegend() {
    const rows = [
      ['Adult', 0], ['Child', FLAG.CHILD], ['Elder', FLAG.ELDER], ['Enforcer', FLAG.ENFORCER],
      ['Protesting', FLAG.PROTEST], ['In revolt', FLAG.REBEL], ['Jailed', FLAG.JAILED], ['Asleep', 0, true],
    ];
    const items = rows.map(([label, flags, asleep], i) => {
      const c = h('canvas', { width: 60, height: 60 });
      const ctx = c.getContext('2d');
      ctx.scale(2, 2);
      const carrying = flags & (FLAG.PROTEST | FLAG.REBEL);
      drawFigure(ctx, asleep ? 12 : carrying ? 11 : 15, asleep ? 21 : 27, carrying ? 22 : 26, { id: 3 + i * 7, flags: flags | (i % 2 ? FLAG.FEMALE : 0), asleep: Boolean(asleep), moving: false, phase: 0 });
      return h('div', { class: 'legend-row' }, c, h('span', { text: label }));
    });
    fill(this.dom.legend, h('div', { class: 'legend-title', text: 'Who is who' }), items,
      h('div', { class: 'legend-note', text: 'A gold ring marks the person you are living as. Dashed lines divide the wards.' }));
  }

  _syncSpeeds() {
    this.pauseBtn.classList.toggle('on', this.paused);
    this.pauseBtn.textContent = this.paused ? '▶' : '❚❚';
    this.pauseBtn.setAttribute('aria-label', this.paused ? 'Resume' : 'Pause');
    this.speedBtns.forEach((b, i) => { b.classList.toggle('on', i === this.speed); b.classList.toggle('idle', this.paused); });
  }

  _paintTop() {
    const f = this.frame;
    if (!f) return;
    setText(this.dom.town, f.town || (this.statics && this.statics.town) || '');
    setText(this.dom.date, `Day ${f.day + 1} · ${this.cal.weekday(f.day)} · Year ${this.cal.year(f.day)}`);
    setText(this.dom.clock, this.cal.clock(f.slot));
    if (f.town && document.title !== f.town) document.title = `${f.town} — Society Simulation`;
    const stats = f.stats || {};
    for (const s of this.statEls) {
      const v = stats[s.def.key];
      setText(s.value, typeof v === 'number' ? s.def.show(v) : '–');
      if (s.def.alarm) s.el.classList.toggle('alarm', typeof v === 'number' && s.def.alarm(v));
    }
    this._paintPower();
  }

  _paintPower() {
    const f = this.frame;
    if (!f) return;
    let text, cls;
    const player = this.gov && this.gov.player;
    if (f.possessing != null) { text = `Living as ${this.nameOf(f.possessing) || 'a townsperson'}`; cls = 'person'; }
    else if (f.in_office) { text = player && player.offices && player.offices.length ? `You are ${player.offices.join(', ')}` : 'You hold office'; cls = 'office'; }
    else { text = 'You hold no office'; cls = 'none'; }
    setText(this.dom.power, text);
    this.dom.power.className = `power ${cls}`;
  }

  _paintDial() {
    const hour = this.cal.hour(this.view.time);
    const key = Math.round(hour * 12);
    if (key === this._dialKey) return;
    this._dialKey = key;
    const c = this.dom.dial, ctx = c.getContext('2d');
    const W = c.width, r = W / 2;
    const d = daylight(hour);
    ctx.clearRect(0, 0, W, W);
    ctx.save();
    ctx.beginPath(); ctx.arc(r, r, r - 2, 0, 7); ctx.clip();
    const mix = (a, b) => Math.round(a + (b - a) * d);
    ctx.fillStyle = `rgb(${mix(28, 104)},${mix(36, 158)},${mix(70, 214)})`;
    ctx.fillRect(0, 0, W, W);
    // The sun crosses from six in the morning to six at night; the moon the other half.
    const sunA = Math.PI * (1 - (hour - 6) / 12), moonA = Math.PI * (1 - (((hour + 6) % 24)) / 12);
    const body = (a, colour, size) => {
      if (Math.sin(a) < -0.15) return;
      ctx.fillStyle = colour;
      ctx.beginPath(); ctx.arc(r + Math.cos(a) * r * 0.58, r * 1.25 - Math.sin(a) * r * 0.85, size, 0, 7); ctx.fill();
    };
    body(sunA, '#ffd66b', r * 0.26);
    body(moonA, '#e6ebf5', r * 0.2);
    ctx.fillStyle = d > 0.5 ? '#5d7a4c' : '#27332b';
    ctx.fillRect(0, r * 1.36, W, W);
    ctx.restore();
    ctx.strokeStyle = 'rgba(255,255,255,0.18)'; ctx.lineWidth = 2;
    ctx.beginPath(); ctx.arc(r, r, r - 2, 0, 7); ctx.stroke();
  }

  // ------------------------------------------------------- names, gov

  nameOf(id) {
    const n = this.names.get(id);
    if (n) return n.name;
    if (id == null || !this.sim || this.broken) return '';
    // Not in the roster: someone who has died or left. Their record still holds their name.
    const r = this.ask({ cmd: 'person', id });
    const name = r.ok && r.name ? r.name : '';
    this.names.set(id, { id, name, gone: true });
    return name;
  }

  refreshNames(force) {
    const now = performance.now();
    if (!force && now - this._last.namesAt < 1000) return;
    this._last.namesAt = now;
    const r = this.ask({ cmd: 'roster' });
    if (!r.ok || !Array.isArray(r.people)) return;
    const here = new Set();
    for (const p of r.people) { this.names.set(p.id, p); here.add(p.id); }
    for (const [id, p] of this.names) if (!here.has(id) && !p.gone) this.names.set(id, { id, name: p.name, gone: true });
    this.roster = r.people;
  }

  refreshGov(force) {
    const now = performance.now();
    if (!force && this.gov && this.frame && this._govSlot === this.frame.slot) return;
    this._last.govAt = now;
    const g = this.ask({ cmd: 'government' });
    if (!g.ok) return;
    this.gov = g;
    this._govSlot = this.frame ? this.frame.slot : -1;
    const waiting = (g.bills || []).filter((b) => b.awaiting_you || b.you_may_vote).length;
    const badge = this.railBtns.government.badge;
    badge.hidden = !waiting;
    setText(badge, waiting ? String(waiting) : '');
    badge.title = waiting ? 'Bills waiting on you' : '';
    if (waiting && waiting !== this._waitingBills && (g.bills || []).some((b) => b.awaiting_you)) {
      this.toast('A bill is waiting for your assent or veto.', 'info', { action: { label: 'See it', run: () => this.openSheet('government', { tab: 'bills' }) } });
    }
    this._waitingBills = waiting;
    this._paintPower();
    this.events.emit('gov', g);
  }

  /** Fetch chronicle entries newer than those already held. */
  pullChronicle(force) {
    const c = this.chron;
    const r = this.ask({ cmd: 'chronicle', since: c.lastSlot });
    if (!r.ok || !Array.isArray(r.entries)) return;
    let skip = c.seenAtLast;
    const fresh = [];
    for (const e of r.entries) {
      if (e.slot === c.lastSlot && skip > 0) { skip--; continue; }
      fresh.push(e);
    }
    if (!fresh.length) return;
    for (const e of fresh) {
      c.entries.push(e);
      if (e.slot === c.lastSlot) c.seenAtLast++;
      else { c.lastSlot = e.slot; c.seenAtLast = 1; }
    }
    if (c.entries.length > 2000) c.entries.splice(0, c.entries.length - 2000);
    this.events.emit('chronicle', fresh);
    const sp = SPEEDS[this.speed];
    const first = c.entries.length === fresh.length;
    if (!force && !first && !(sp.turbo && !this.paused)) this._tick(fresh[fresh.length - 1]);
  }

  _tick(entry) {
    const t = this.dom.ticker;
    fill(t, h('span', { class: 'ticker-kind', text: 'News' }), h('span', { class: 'ticker-text', text: entry.text }));
    t.hidden = false;
    t.title = 'Open the chronicle';
    clearTimeout(this._tickerTimer);
    this._tickerTimer = setTimeout(() => { t.hidden = true; }, 9000);
  }

  // ------------------------------------------------- selection, panels

  /** Select a person or place (or nothing). `focus` moves the camera there. */
  select(ref, { focus = true, follow = true } = {}) {
    if (!ref) {
      this.selected = null;
      this.view.selected = null;
      this.setFollow(false);
      this._showInspector(null);
      this.events.emit('select', null);
      return;
    }
    this.selected = { type: ref.type, id: ref.id };
    this.view.selected = this.selected;
    if (ref.type === 'person') {
      this._showInspector('person', ref.id);
      this.setFollow(follow && this.view.people.has(ref.id), focus);
    } else {
      this.setFollow(false);
      this._showInspector('place', ref.id);
      const p = this.view.town && this.view.town.places.get(ref.id);
      if (focus && p) this.view.lookAt(p.kind === 'forest' ? p.door.x : p.x + p.w / 2, p.kind === 'forest' ? p.door.y : p.y + p.h / 2, 16);
    }
    this.events.emit('select', this.selected);
  }

  setFollow(on, snap = false) {
    const can = on && this.selected && this.selected.type === 'person';
    this.following = Boolean(can);
    this.view.follow(can ? this.selected.id : null, snap);
    this._syncFollowChip();
    this.events.emit('follow', this.following);
  }

  _syncFollowChip() {
    const chip = this.dom.followChip;
    if (!this.following || !this.selected) { chip.hidden = true; return; }
    fill(chip, h('span', { class: 'follow-dot' }), h('span', { text: `Following ${this.nameOf(this.selected.id) || 'someone'}` }),
      h('button', { class: 'chip-btn', type: 'button', onclick: () => this.setFollow(false) }, 'Stop'));
    chip.hidden = false;
  }

  _showInspector(type, id) {
    if (this.inspector) { this.inspector.destroy(); this.inspector = null; }
    const el = this.dom.inspector;
    if (!type) { el.hidden = true; fill(el); this._layout(); return; }
    this.inspector = type === 'person' ? new PersonPanel(this, id) : new PlacePanel(this, id);
    fill(el, this.inspector.el);
    el.hidden = false;
    this._layout();
  }

  openSheet(name, arg) {
    const def = SHEETS[name];
    if (!def) return;
    if (!this.sheets[name]) this.sheets[name] = def.make(this);
    const sheet = this.sheets[name];
    if (this.sheet && this.sheet !== name && this.sheets[this.sheet].hide) this.sheets[this.sheet].hide();
    this.sheet = name;
    setText(this.dom.sheetTitle, def.title);
    this.dom.sheet.style.setProperty('--sheet-w', `${def.width}px`);
    fill(this.dom.sheetBody, sheet.el);
    this.dom.sheet.hidden = false;
    this.dom.sheet.dataset.sheet = name;
    this._syncRail();
    this._layout();
    if (sheet.show) sheet.show(arg || {});
  }

  closeSheet() {
    if (this.sheet && this.sheets[this.sheet].hide) this.sheets[this.sheet].hide();
    this.sheet = null;
    this.dom.sheet.hidden = true;
    this._syncRail();
    this._layout();
  }

  sheetOpen(name) { return this.sheet === name; }

  _syncRail() {
    for (const [name, b] of Object.entries(this.railBtns)) b.classList.toggle('on', name === (this.sheet || 'map'));
  }

  /** Tell the canvas how much of it is covered, so "centre" means the visible middle. */
  _layout() {
    const inspW = this.dom.inspector.hidden ? 0 : this.dom.inspector.offsetWidth;
    this.dom.stage.style.setProperty('--right-inset', `${inspW}px`);
    const sheetW = this.dom.sheet.hidden ? 0 : this.dom.sheet.offsetWidth;
    this.dom.stage.style.setProperty('--left-inset', `${sheetW}px`);
    this.view.insets = { left: sheetW, right: inspW };
    this.dom.stage.classList.toggle('cramped', this.dom.stage.clientWidth - sheetW - inspW < 520);
  }

  _hover(hit, x, y) {
    const tip = this.dom.hoverTip;
    if (!hit) { tip.hidden = true; return; }
    let text = '';
    if (hit.type === 'person') {
      const p = this.view.people.get(hit.id);
      const name = this.nameOf(hit.id);
      text = p ? `${name || 'Someone'} · ${p.walk ? 'walking' : activityLabel(p.act)}` : name;
    } else {
      const p = this.view.town.places.get(hit.id);
      const kind = p ? placeKind(p.kind).toLowerCase() : '';
      text = p ? (p.name.toLowerCase().includes(kind) ? p.name : `${p.name} · ${kind}`) : '';
    }
    if (!text) { tip.hidden = true; return; }
    setText(tip, text);
    tip.hidden = false;
    const w = tip.offsetWidth;
    tip.style.left = `${clamp(x + 14, 4, this.view.cssW - w - 4)}px`;
    tip.style.top = `${Math.max(4, y - 30)}px`;
  }

  // -------------------------------------------------------- links

  personLink(id, name, extra) {
    return h('button', { class: 'link', type: 'button', title: 'Follow this person', onclick: (e) => { e.stopPropagation(); this.select({ type: 'person', id }); } }, name || this.nameOf(id) || 'someone', extra || null);
  }
  placeLink(id, name) {
    return h('button', { class: 'link', type: 'button', title: 'Show this place', onclick: (e) => { e.stopPropagation(); this.select({ type: 'place', id }); } }, name);
  }
  /** The place a firm of this name occupies, if the map has one. */
  placeNamed(name) {
    if (!this.statics || !name) return null;
    return (this.statics.places || []).find((p) => p.name === name) || null;
  }

  // -------------------------------------------------- feedback to player

  toast(text, kind = 'info', { action, sticky, ms = 6500 } = {}) {
    const el = h('div', { class: `toast ${kind}`, role: kind === 'bad' ? 'alert' : 'status' }, h('span', { class: 'toast-text', text }));
    const close = () => el.remove();
    if (action) el.append(h('button', { class: 'btn small', type: 'button', onclick: () => { close(); action.run(); } }, action.label));
    el.append(h('button', { class: 'icon-btn small', type: 'button', 'aria-label': 'Dismiss', onclick: close }, '✕'));
    this.dom.toasts.append(el);
    while (this.dom.toasts.children.length > 4) this.dom.toasts.firstChild.remove();
    if (!sticky) setTimeout(close, ms);
    return el;
  }

  /** Run something slow with a visible "working" state; the page paints before the work begins. */
  async busy(text, fn) {
    this._busy = true;
    setText(this.dom.busyText, text);
    this.dom.busy.hidden = false;
    await nextPaint();
    try {
      return fn();
    } finally {
      this.dom.busy.hidden = true;
      this._busy = false;
      this._lastNow = performance.now();
    }
  }

  // ------------------------------------------------------------- saves

  savedMeta() {
    try {
      const raw = localStorage.getItem(SAVE_META_KEY);
      return raw && localStorage.getItem(SAVE_KEY) ? JSON.parse(raw) : null;
    } catch { return null; }
  }
  /** The whole town as a string, or null (with a message) if the simulation will not give one. */
  saveText() {
    const r = this.call({ cmd: 'save' }, 'Could not save');
    return r && typeof r.save === 'string' ? r.save : null;
  }
  saveToBrowser() {
    const text = this.saveText();
    if (text == null) return false;
    try {
      localStorage.setItem(SAVE_KEY, text);
      localStorage.setItem(SAVE_META_KEY, JSON.stringify({ town: this.frame.town, day: this.frame.day, at: Date.now() }));
    } catch {
      this.toast('The browser would not keep the save (it may be out of room). Download it as a file instead.', 'bad');
      return false;
    }
    this.toast(`Saved ${this.frame.town}, day ${this.frame.day + 1}, in this browser.`, 'good');
    return true;
  }
  loadFromBrowser() {
    let text = null;
    try { text = localStorage.getItem(SAVE_KEY); } catch { /* storage unavailable */ }
    if (!text) { this.toast('There is no saved town in this browser.', 'warn'); return false; }
    const ok = this.loadSave(text);
    if (ok) this.toast(`Loaded ${this.frame.town}, day ${this.frame.day + 1}.`, 'good');
    return ok;
  }
}

function signature(st) {
  const places = st.places || [];
  let s = places.length * 31 + (st.map ? st.map.w * 7 + st.map.h : 0);
  for (const p of places) s = (s * 33 + p.id + (p.rect ? p.rect[0] * 3 + p.rect[1] * 5 : 0) + (p.name ? p.name.length : 0)) % 2147483647;
  const tiles = st.map && st.map.tiles ? st.map.tiles : [];
  for (let i = 0; i < tiles.length; i += 7) s = (s * 31 + tiles[i]) % 2147483647;
  return s;
}

const app = new App();
// For debugging and for test scripts: the running application.
window.society = app;
app.boot();
