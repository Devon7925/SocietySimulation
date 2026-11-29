// The rules of the world itself (not of the town's government), and the
// keeping of towns: found a new one, save, load, download, upload.
import { h, fill, setText, fmt } from '../util.js';
import { section, button, confirmButton, note, seg } from '../ui.js';

const FORECAST_MODES = [
  { value: 'fork', label: 'By foresight', title: 'People judge a proposal by a forecast: the town run forward with and without it' },
  { value: 'blend', label: 'By foresight, as far as schooling allows', title: 'People trust a forecast only as far as their education lets them follow it, and lean on experience for the rest' },
  { value: 'experience', label: 'By experience only', title: 'No foresight: people judge by how changes have treated them so far, and proposals by their most direct effect' },
];

export class SettingsSheet {
  constructor(app) {
    this.app = app;
    this.worldEl = h('div');
    this.saveInfo = h('p', { class: 'muted' });
    this.seedInput = h('input', { class: 'input short', type: 'number', min: '1', step: '1', 'aria-label': 'Seed for the new town' });
    this.file = h('input', { type: 'file', accept: '.json,application/json,text/plain', hidden: true, onchange: () => this._upload() });
    this.autoInfo = h('div', { class: 'choice-hint' });
    this.autoSeg = seg([{ value: true, label: 'On' }, { value: false, label: 'Off' }], app.autosaveOn(), (v) => { app.setAutosave(v); this._info(); }, 'Save automatically');
    this.autoLoad = confirmButton('Load it', 'Replace the town on screen with the automatic save?', () => { app.loadFromBrowser('auto'); this._info(); }, 'small');
    this.autoRow = h('div', { class: 'choice' },
      h('div', { class: 'choice-text' }, h('div', { class: 'choice-label', text: 'Save automatically' }), this.autoInfo),
      h('div', { class: 'row' }, this.autoLoad, this.autoSeg));
    app.events.on('saved', () => { if (app.sheetOpen('settings')) this._info(); });
    this.el = h('div', { class: 'settings' },
      section('This town',
        this.saveInfo,
        h('div', { class: 'row wrap' },
          button('Save in this browser', () => { app.saveToBrowser(); this._info(); }, 'primary'),
          confirmButton('Load the saved town', 'Replace the town on screen with the saved one?', () => { app.loadFromBrowser(); this._info(); }),
          button('Download as a file', () => this._download()),
          button('Load from a file…', () => this.file.click()),
          this.file),
        h('p', { class: 'hint', text: 'A save holds the whole town: every person, purse, law and diary. The browser keeps one save of yours and one automatic save; files can be kept anywhere.' }),
        this.autoRow),
      section('Found a new town',
        h('p', { text: 'A new town is drawn from a number, its seed: the same seed always founds the same town, with the same people.' }),
        h('div', { class: 'row wrap' },
          h('label', { class: 'field-label', text: 'Seed' }), this.seedInput,
          button('Pick one at random', () => { this.seedInput.value = String(1 + Math.floor(Math.random() * 999999)); }, 'ghost'),
          confirmButton('Found the town', 'Leave this town and found a new one? Unsaved history is lost.', () => this._new(), 'danger'))),
      section('How the world works', this.worldEl));
    app.events.on('world', () => { if (app.sheetOpen('settings')) this.show(); });
  }

  show() {
    this._info();
    if (!this.seedInput.value) this.seedInput.value = String((this.app.statics && this.app.statics.seed) || 1);
    this._world();
  }

  _info() {
    const app = this.app;
    const meta = app.savedMeta();
    const here = app.frame ? `${app.frame.town}, day ${app.frame.day + 1}${app.statics && app.statics.seed != null ? ` (founded from seed ${app.statics.seed})` : ''}` : '';
    setText(this.saveInfo, `On screen: ${here}. ${meta ? `Saved by you: ${meta.town}, day ${meta.day + 1}, kept ${new Date(meta.at).toLocaleString()}.` : 'You have not saved a town in this browser yet.'}`);
    const auto = app.savedMeta('auto');
    setText(this.autoInfo, `Every ${7} days of town time, so a closed tab does not lose the town. ${auto ? `Latest: ${auto.town}, day ${auto.day + 1}, kept ${new Date(auto.at).toLocaleString()}.` : 'Nothing has been saved automatically yet.'}`);
    this.autoLoad.hidden = !auto;
  }

  _new() {
    const app = this.app;
    const seed = Math.max(1, Math.floor(Number(this.seedInput.value) || 1));
    const keep = this.settings ? { ...this.settings } : undefined;
    app.busy('Founding the town…', () => app.newTown(seed, keep)).then((ok) => {
      if (ok) { app.toast(`${app.frame.town} is founded.`, 'good'); app.closeSheet(); }
    });
  }

  _download() {
    const app = this.app;
    const text = app.saveText();
    if (text == null) return;
    const blob = new Blob([text], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = h('a', { href: url, download: `${(app.frame.town || 'town').toLowerCase().replace(/[^a-z0-9]+/g, '-')}-day-${app.frame.day + 1}.json` });
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  }

  async _upload() {
    const app = this.app;
    const f = this.file.files && this.file.files[0];
    this.file.value = '';
    if (!f) return;
    let text;
    try { text = await f.text(); } catch { app.toast('That file could not be read.', 'bad'); return; }
    const ok = await app.busy('Loading the town…', () => app.loadSave(text));
    if (ok) { app.toast(`Loaded ${app.frame.town}, day ${app.frame.day + 1}.`, 'good'); this._info(); }
  }

  _world() {
    const app = this.app;
    const r = app.ask({ cmd: 'settings' });
    if (!r.ok) { fill(this.worldEl, note('bad', `The world’s settings could not be read: ${r.error}`)); return; }
    const st = JSON.parse(JSON.stringify(r.settings || {}));
    this.settings = st;
    const apply = () => {
      const a = app.ask({ cmd: 'settings', set: st });
      if (!a.ok) { app.toast(`That setting was refused: ${a.error}`, 'bad'); this._world(); return; }
      this.settings = a.settings || st;
    };
    const slider = (value, min, max, step, show, onChange) => {
      const out = h('span', { class: 'slider-value', text: show(value) });
      const input = h('input', { type: 'range', min: String(min), max: String(max), step: String(step), value: String(value),
        oninput: () => setText(out, show(Number(input.value))),
        onchange: () => onChange(Number(input.value)) });
      return h('span', { class: 'slider' }, input, out);
    };
    const row = (label, hint, control) => h('div', { class: 'choice' }, h('div', { class: 'choice-text' }, h('div', { class: 'choice-label', text: label }), h('div', { class: 'choice-hint', text: hint })), control);
    const yesNo = (value, onChange, label) => seg([{ value: true, label: 'Yes' }, { value: false, label: 'No' }], Boolean(value), onChange, label);
    const fc = st.forecast || { mode: 'experience' };
    const horizon = h('div');
    const drawHorizon = () => {
      const f = st.forecast;
      fill(horizon, f && f.mode !== 'experience' ? [
        row('How far ahead they look', 'Days the town is run forward to judge a proposal. Longer sees more and takes longer to compute.',
          slider(f.horizon_days || 21, 3, 84, 1, (v) => `${v} days`, (v) => { f.horizon_days = v; apply(); })),
        row('Runs per forecast', 'More runs average out luck; each one costs time.',
          slider(f.samples || 1, 1, 4, 1, (v) => String(v), (v) => { f.samples = v; apply(); })),
      ] : null);
    };
    const mode = h('select', { class: 'select', 'aria-label': 'How people foresee consequences', onchange: () => {
      const prev = st.forecast || {};
      st.forecast = mode.value === 'experience' ? { mode: 'experience' } : { mode: mode.value, horizon_days: prev.horizon_days || 21, samples: prev.samples || 1 };
      apply(); drawHorizon();
    } }, FORECAST_MODES.map((m) => h('option', { value: m.value, text: m.label, title: m.title, selected: m.value === fc.mode })));
    if (!FORECAST_MODES.some((m) => m.value === fc.mode)) mode.append(h('option', { value: fc.mode, text: String(fc.mode).replace(/_/g, ' '), selected: true }));
    fill(this.worldEl,
      h('p', { class: 'hint', text: 'These are facts about the world, not laws: no statute can change them, and the townspeople do not know they exist. They take effect at once.' }),
      row('Nature and nurture', 'How much of a child’s preferences come from their parents by birth. The rest comes from upbringing, schooling, friends and chance.',
        slider(st.heritability ?? 0.5, 0, 1, 0.05, (v) => `${fmt.pct(v)} inherited`, (v) => { st.heritability = v; apply(); })),
      h('div', { class: 'choice stack' }, h('div', { class: 'choice-text' },
        h('div', { class: 'choice-label', text: 'How people judge what they have not lived through' }),
        h('ul', { class: 'plain-list tight choice-hint' }, FORECAST_MODES.map((m) => h('li', null, h('strong', { text: `${m.label}: ` }), `${m.title[0].toLowerCase()}${m.title.slice(1)}.`)))), mode),
      horizon,
      row('How badly people misread a forecast', 'The spread of each person’s error. Schooling shrinks it.',
        slider(st.forecast_noise ?? 0.35, 0, 1, 0.05, (v) => (v === 0 ? 'none' : v.toFixed(2)), (v) => { st.forecast_noise = v; apply(); })),
      row('Townspeople make laws', 'Whether townspeople who hold office draft and propose bills of their own.',
        yesNo(st.npc_legislation, (v) => { st.npc_legislation = v; apply(); }, 'Townspeople make laws')),
      row('Newcomers', 'Whether people from elsewhere move in when the town looks better than where they are.',
        yesNo(st.immigration, (v) => { st.immigration = v; apply(); }, 'Newcomers')));
    drawHorizon();
  }
}
