// Writing law. The player talks to the clerk in plain English; the clerk
// answers with a statute; the simulation checks it and says, clause by clause,
// what it would do. Without a clerk, a statute can be written by hand and goes
// through exactly the same checks.
import { h, fill, setText, withRules } from '../util.js';
import { tabs, note, button, spinner, shareBar } from '../ui.js';
import { billStateText } from '../words.js';
import { opinionSpread } from './shared.js';

const MAX_CORRECTIONS = 2;

// ------------------------------------------------------------ draft card

/**
 * A checked draft: what the simulation says it does, how it would become law,
 * and the buttons to forecast it and to enact or propose it.
 */
export function draftCard(app, { statute, validation, words }) {
  const v = validation;
  const jurName = v.jurisdiction || statute.jurisdiction || (app.frame && app.frame.town) || 'the town';
  const jur = app.gov && (app.gov.jurisdictions || []).find((j) => j.name === jurName);
  const lines = v.lines || [];
  const card = h('article', { class: 'draft' });
  const result = h('div', { class: 'draft-result' });
  const forecastEl = h('div', { class: 'draft-forecast' });

  // How it would become law.
  let route, actLabel = null;
  if (v.decree) {
    route = note('info', h('strong', { text: 'By decree. ' }), `You hold the power of decree in ${jurName}: this becomes law the moment you enact it.`);
    actLabel = 'Enact by decree';
  } else if (v.may_propose) {
    const steps = jur ? (v.constitutional ? jur.amend : jur.procedure) || [] : [];
    route = note('info', h('strong', { text: 'Through the lawmaking procedure. ' }),
      `You may propose this in ${jurName}, but you cannot enact it alone.${v.constitutional ? ' It changes how the town is governed, so it follows the procedure for such changes.' : ''}`,
      steps.length ? h('ul', { class: 'steps' }, steps.map((s) => h('li', null, withRules(s)))) : null);
    actLabel = 'Propose it';
  } else {
    route = note('warn', h('strong', { text: 'You cannot make this law. ' }),
      `You have neither the power of decree nor the right to propose laws in ${jurName}.`,
      app.frame && !app.frame.in_office && app.frame.possessing == null ? ' You hold no office; you could live as a townsperson and use whatever rights they have (see Government).' : '');
  }

  const forecastBtn = button('Forecast', async () => {
    forecastBtn.disabled = true;
    fill(forecastEl, h('div', { class: 'working' }, spinner(), 'Forecasting: the town is being run forward with and without this law. This can take a second or two…'));
    const r = await app.busy('Forecasting…', () => app.ask({ cmd: 'forecast', statute }));
    forecastBtn.disabled = false;
    if (!r.ok) { fill(forecastEl, note('bad', `The forecast could not be made: ${r.error}`)); return; }
    const sp = r.spread;
    const names = (list) => list.map((p, i) => [i ? ', ' : '', app.personLink(p.id, p.name)]);
    fill(forecastEl, forecastView(r.summary, 'What the forecast says'),
      sp ? h('div', { class: 'forecast' },
        h('p', null, `Of the adults, ${sp.better} would be better off, ${sp.worse} worse off, and ${sp.unmoved} would hardly notice.`),
        sp.winners.length ? h('p', null, 'Gaining most: ', names(sp.winners), '.') : null,
        sp.losers.length ? h('p', null, 'Losing most: ', names(sp.losers), '.') : null) : null,
      h('p', { class: 'hint', text: 'How each person actually reads the forecast, and so how they would vote, is known once the law is put before the town.' }));
    setText(forecastBtn, 'Forecast again');
  }, '', 'Run the town forward with and without this law and compare');

  const actBtn = actLabel ? button(actLabel, async () => {
    actBtn.disabled = true;
    const cmd = { cmd: 'propose', statute };
    if (words) cmd.text = words;
    const r = await app.busy(v.decree ? 'Enacting…' : 'Introducing the bill…', () => app.ask(cmd));
    if (!r.ok) {
      actBtn.disabled = false;
      fill(result, note('bad', `${v.decree ? 'It could not be enacted' : 'It could not be proposed'}: ${r.error}`));
      return;
    }
    app.changed();
    const bill = r.bill_view;
    forecastBtn.hidden = true;
    // Now that it is before the town, each person has a view of it.
    const views = bill && bill.statute != null ? h('div', null, h('div', { class: 'sub-title', text: 'How the town divides on it' }), opinionSpread(app, bill.statute, { refresh: true })) : null;
    if (r.enacted) {
      setText(actBtn, 'Enacted');
      fill(result, note('good', h('strong', { text: 'Enacted. ' }), 'It is now in force. ',
        button('See the statute book', () => app.openSheet('government', { tab: 'laws' }), 'small')), views);
    } else {
      setText(actBtn, 'Proposed');
      fill(result, note('good', h('strong', { text: 'Introduced as a bill. ' }),
        bill ? `${billStateText(bill.state, app.cal, app.frame.slot)}. ` : '',
        bill && bill.history && bill.history.length ? h('ul', { class: 'steps' }, bill.history.map((s) => h('li', { text: s }))) : null,
        button('Follow it in Government', () => app.openSheet('government', { tab: 'bills' }), 'small')), views);
    }
  }, 'primary') : null;

  fill(card,
    h('header', { class: 'draft-head' },
      h('h3', { class: 'draft-title', text: statute.title || 'Untitled statute' }),
      h('div', { class: 'badges' },
        h('span', { class: 'badge plain', text: `Applies in ${jurName}` }),
        v.constitutional ? h('span', { class: 'badge office', title: 'It changes offices, bodies or how laws are made', text: 'Changes the constitution' }) : null)),
    statute.summary ? h('p', { class: 'draft-summary', text: statute.summary }) : null,
    h('div', { class: 'sub-title', text: 'What it does, clause by clause' }),
    lines.length
      ? h('ol', { class: 'clauses' }, lines.map((l) => h('li', null, withRules(l))))
      : note('warn', 'The simulation accepted the draft but gave no description of it. You can still read the statute as written, below.'),
    (statute.unmodeled || []).length ? h('div', { class: 'unmodeled' },
      h('div', { class: 'sub-title', text: 'Left out: the simulation cannot do this' }),
      h('ul', null, statute.unmodeled.map((u) => h('li', { text: u })))) : null,
    statute.notes ? h('div', { class: 'clerk-notes' }, h('div', { class: 'sub-title', text: 'The clerk’s notes' }), h('p', { text: statute.notes })) : null,
    route,
    h('div', { class: 'draft-actions' }, forecastBtn, actBtn),
    forecastEl, result,
    h('details', { class: 'raw' }, h('summary', { text: 'The statute as written for the simulation' }), h('pre', { text: JSON.stringify(statute, null, 2) })));
  return card;
}

/** A forecast summary in words and one bar. */
export function forecastView(s, title) {
  if (!s) return null;
  const delta = s.mean_delta || 0;
  return h('div', { class: 'forecast' },
    title ? h('div', { class: 'sub-title', text: title }) : null,
    h('p', null, `Over ${s.horizon_days ? `the next ${s.horizon_days} days` : 'the period forecast'}, average wellbeing `,
      h('strong', { text: Math.abs(delta) < 0.005 ? 'barely moves' : `${delta > 0 ? 'rises' : 'falls'} by ${Math.abs(delta).toFixed(2)}` }),
      ' (on a scale from −1 to +1).'),
    shareBar(s.share_better || 0, s.share_worse || 0),
    (s.notes || []).length ? h('ul', { class: 'forecast-notes' }, s.notes.map((n) => h('li', { text: n }))) : null,
    h('p', { class: 'hint', text: 'A forecast is the town run forward from today, not a promise. The townspeople read forecasts too, each imperfectly.' }));
}

// ---------------------------------------------------------------- sheet

export class LawSheet {
  constructor(app) {
    this.app = app;
    this.wire = [];        // the conversation as the clerk's server expects it
    this.snapshot = '';    // the town as it stood when this conversation began
    this.words = [];       // what the player has typed, for the statute's record
    this.pending = false;
    this.thread = h('div', { class: 'thread', 'aria-live': 'polite' });
    this.status = h('div', { class: 'thread-status', hidden: true });
    this.input = h('textarea', { class: 'composer-input', rows: 2, placeholder: 'Write a law in plain English. For example: “Every household pays a tenth of what it earns above 20 coins a day, and the money goes to those over sixty.”', 'aria-label': 'Your law, in plain English' });
    this.sendBtn = button('Send to the clerk', () => this._submit(), 'primary');
    this.input.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); this._submit(); } });
    this.clerkPane = h('div', { class: 'clerk' });
    this.editorPane = h('div', { class: 'editor' });
    this.tabs = tabs([
      { id: 'clerk', label: 'Ask the clerk', build: (el) => el.append(this.clerkPane) },
      { id: 'hand', label: 'Write it by hand', build: (el) => { el.append(this.editorPane); this._buildEditor(); } },
    ], { initial: 'clerk' });
    this.el = h('div', { class: 'law' }, this.tabs.el);
    this._renderClerk();
    app.events.on('server', () => this._renderClerk());
    app.events.on('world', () => { this._reset(); this._renderClerk(); });
  }

  show(arg) {
    if (arg && arg.tab) this.tabs.show(arg.tab);
    else if (!this.app.server.clerk && !this._shownOnce) this.tabs.show('hand');
    this._shownOnce = true;
    if (this.tabs.current() === 'clerk' && this.app.server.clerk) this.input.focus();
  }

  _reset() {
    this.wire = [];
    this.snapshot = '';
    this.words = [];
    this.pending = false;
    fill(this.thread);
    this.status.hidden = true;
  }

  _renderClerk() {
    const app = this.app;
    if (!app.server.clerk) {
      fill(this.clerkPane,
        note('warn', h('strong', { text: 'There is no law clerk. ' }),
          app.server.reachable
            ? 'The server was started without an API key, so laws cannot be drafted from plain English here. Start it with ANTHROPIC_API_KEY set to bring the clerk in.'
            : 'The game’s server could not be reached, so laws cannot be drafted from plain English just now.'),
        h('p', null, 'You can still make law: write the statute yourself, or paste one in, and the simulation will check it and explain it exactly as it would a clerk’s draft.'),
        h('div', { class: 'row' },
          button('Write a statute by hand', () => this.tabs.show('hand'), 'primary'),
          button('Look for the clerk again', async () => { const s = await app.checkServer(); if (!s.clerk) app.toast('Still no clerk.', 'warn'); }, 'ghost')));
      return;
    }
    if (!app.server.manual) {
      fill(this.clerkPane, note('warn', h('strong', { text: 'The clerk has no manual. ' }), 'The server could not read the simulation’s reference for drafting. Build the simulation (“npm run build”) and restart the server.'),
        button('Write a statute by hand', () => this.tabs.show('hand')));
      return;
    }
    if (!this.thread.children.length) this._intro();
    fill(this.clerkPane,
      this.thread, this.status,
      h('div', { class: 'composer' }, this.input,
        h('div', { class: 'composer-row' },
          h('span', { class: 'hint', text: 'Enter to send · Shift+Enter for a new line' }),
          button('Start afresh', () => { this._reset(); this._intro(); }, 'ghost small', 'Forget this conversation and begin a new one'),
          this.sendBtn)));
  }

  _intro() {
    fill(this.thread, h('div', { class: 'msg clerk intro' }, h('div', { class: 'msg-who', text: 'The clerk' }),
      h('p', { text: 'Tell me the law you want, in your own words. I will put it into a form the town can run, and the simulation will tell you exactly what each clause does before anything takes effect. I draft what you ask for, wise or not; what the townspeople make of it is up to them.' })));
  }

  _add(node) {
    this.thread.append(node);
    node.scrollIntoView({ block: 'end', behavior: 'smooth' });
    return node;
  }

  _setStatus(text) {
    if (!text) { this.status.hidden = true; return; }
    fill(this.status, spinner(), h('span', { text }));
    this.status.hidden = false;
    this.status.scrollIntoView({ block: 'end' });
  }

  _setPending(on) {
    this.pending = on;
    this.sendBtn.disabled = on;
    this.input.disabled = on;
    if (!on) { this._setStatus(''); this.input.focus(); }
  }

  async _submit() {
    const text = this.input.value.trim();
    if (!text || this.pending) return;
    const app = this.app;
    if (!this.wire.length) {
      // The clerk sees the town as it stands when the conversation begins.
      const b = app.ask({ cmd: 'brief' });
      if (!b.ok) { app.toast(`The town’s records could not be gathered for the clerk: ${b.error}`, 'bad'); return; }
      this.snapshot = b.brief || '';
    }
    this.input.value = '';
    this.words.push(text);
    this.wire.push({ role: 'user', text });
    this._add(h('div', { class: 'msg you' }, h('div', { class: 'msg-who', text: 'You' }), h('p', { text })));
    await this._converse();
  }

  async _post() {
    let res;
    const ctl = new AbortController();
    const timer = setTimeout(() => ctl.abort(), 240000);
    try {
      res = await fetch('/api/draft', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ history: this.wire, snapshot: this.snapshot }), signal: ctl.signal });
    } catch (err) {
      throw new Error(err && err.name === 'AbortError' ? 'The clerk took too long to answer.' : 'The server could not be reached. Is it still running?');
    } finally {
      clearTimeout(timer);
    }
    let body = null;
    try { body = await res.json(); } catch { /* not JSON */ }
    if (!res.ok) throw new Error(body && body.error ? body.error : `The server answered with an error (${res.status}).`);
    if (!body) throw new Error('The server sent an answer that could not be read.');
    return body;
  }

  /** Ask the clerk, check any draft with the simulation, and let the clerk correct itself up to twice. */
  async _converse() {
    const app = this.app;
    this._setPending(true);
    try {
      for (let attempt = 0; attempt <= MAX_CORRECTIONS; attempt++) {
        this._setStatus(attempt === 0 ? 'The clerk is drafting…' : `The simulation found problems with the draft. The clerk is correcting it (${attempt} of ${MAX_CORRECTIONS})…`);
        let out;
        try {
          out = await this._post();
        } catch (err) {
          this._add(h('div', { class: 'msg system' }, note('bad', err.message), button('Try again', (e) => { e.target.closest('.msg').remove(); this._converse(); }, 'small')));
          return;
        }
        if (!Array.isArray(out.raw) || out.stop_reason === 'refusal') {
          // Nothing to replay to the clerk: drop the request so the conversation can go on.
          if (this.wire.length && this.wire[this.wire.length - 1].role === 'user') { this.wire.pop(); this.words.pop(); }
          this._add(clerkMsg(out.reply || 'The clerk gave no answer.'));
          return;
        }
        const turn = { role: 'assistant', raw: out.raw };
        this.wire.push(turn);
        const submitted = out.raw.some((b) => b && b.type === 'tool_use');
        if (!out.statute) {
          if (!submitted) { this._add(clerkMsg(out.reply || 'The clerk gave no answer.')); return; }
          turn.verdict = 'No statute was received. Submit the complete statute as a JSON object under "statute".';
          if (attempt < MAX_CORRECTIONS) continue;
          this._add(clerkMsg(out.reply, note('bad', 'The clerk tried to submit a draft but it did not arrive in a usable form. Try asking again, perhaps more simply.')));
          return;
        }
        this._setStatus('Checking the draft with the simulation…');
        const v = app.ask({ cmd: 'validate', statute: out.statute });
        if (!v.ok) {
          turn.verdict = `The simulation could not check the draft: ${v.error}`;
          this._add(clerkMsg(out.reply, note('bad', `The simulation could not check the clerk’s draft: ${v.error}`)));
          return;
        }
        const errors = v.errors || [];
        if (errors.length) {
          turn.verdict = `The simulation rejected this draft. Correct these problems and submit it again:\n${errors.map((e) => `- ${e}`).join('\n')}`;
          if (attempt < MAX_CORRECTIONS) {
            this._add(h('details', { class: 'msg rejected' },
              h('summary', { text: `A draft was sent back to the clerk: the simulation found ${errors.length === 1 ? 'a problem' : `${errors.length} problems`} with it.` }),
              h('ul', null, errors.map((e) => h('li', { text: e })))));
            continue;
          }
          this._add(clerkMsg(out.reply, note('bad', h('strong', { text: 'The simulation still rejects the draft. ' }),
            'The clerk could not correct it in two tries. You can rephrase the law, or tell the clerk how to fix it.',
            h('ul', null, errors.map((e) => h('li', { text: e }))))));
          return;
        }
        const lines = v.lines || [];
        turn.verdict = `The simulation accepted this draft and has shown it to the player.${lines.length ? ` It reads it as:\n${lines.map((l) => `- ${l}`).join('\n')}` : ''}\n${v.decree ? 'The player can enact it by decree.' : v.may_propose ? 'The player may propose it; it must then pass the lawmaking procedure.' : 'The player has no power to enact or propose it.'}`;
        this._add(clerkMsg(out.reply, draftCard(app, { statute: out.statute, validation: v, words: this.words.join('\n\n') })));
        return;
      }
    } finally {
      this._setPending(false);
    }
  }

  // --------------------------------------------------------- by hand

  _buildEditor() {
    const app = this.app;
    const examples = exampleStatutes(app);
    this.area = h('textarea', { class: 'statute-input', spellcheck: 'false', rows: 18, 'aria-label': 'A statute, written as JSON' });
    this.area.value = JSON.stringify(examples[0].statute, null, 2);
    this.checkOut = h('div', { class: 'editor-out' });
    const pick = h('select', { class: 'select', 'aria-label': 'Worked examples', onchange: () => {
      const ex = exampleStatutes(app)[Number(pick.value)];
      if (ex) { this.area.value = JSON.stringify(ex.statute, null, 2); fill(this.checkOut); setText(about, ex.about); }
    } }, examples.map((ex, i) => h('option', { value: String(i), text: ex.name })));
    const about = h('p', { class: 'hint', text: examples[0].about });
    fill(this.editorPane,
      h('p', null, 'A statute is a title and a list of clauses. Each clause has a type and a few fields; conditions and amounts are short formulas over what the town keeps on record about a person, a sale or a place. Start from an example and change it, or paste a statute in.'),
      h('div', { class: 'row' }, h('label', { class: 'field-label', text: 'Worked examples' }), pick),
      about,
      this.area,
      h('div', { class: 'row' },
        button('Check it with the simulation', () => this._check(), 'primary'),
        h('span', { class: 'hint', text: 'Nothing takes effect until you enact or propose it.' })),
      this.checkOut);
  }

  _check() {
    const app = this.app;
    let statute;
    try {
      statute = JSON.parse(this.area.value);
    } catch (err) {
      fill(this.checkOut, note('bad', h('strong', { text: 'This is not well-formed JSON. ' }), String(err.message || err)));
      return;
    }
    if (!statute || typeof statute !== 'object' || Array.isArray(statute)) {
      fill(this.checkOut, note('bad', 'A statute must be a JSON object with a title and a list of clauses.'));
      return;
    }
    const v = app.ask({ cmd: 'validate', statute });
    if (!v.ok) { fill(this.checkOut, note('bad', `The simulation could not check it: ${v.error}`)); return; }
    if ((v.errors || []).length) {
      fill(this.checkOut, note('bad', h('strong', { text: `The simulation found ${v.errors.length === 1 ? 'a problem' : `${v.errors.length} problems`}.` }), h('ul', null, v.errors.map((e) => h('li', { text: e })))));
      return;
    }
    fill(this.checkOut, draftCard(app, { statute, validation: v, words: typeof statute.text === 'string' ? statute.text : '' }));
    this.checkOut.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }
}

function clerkMsg(text, ...extra) {
  const paras = String(text || '').split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
  return h('div', { class: 'msg clerk' }, h('div', { class: 'msg-who', text: 'The clerk' }), paras.map((p) => h('p', { text: p })), extra);
}

/** Worked examples, one for each of the commoner kinds of clause. Office names come from the town as it stands. */
function exampleStatutes(app) {
  const offices = (app.gov && app.gov.offices) || [];
  const office = offices.length ? offices[0].name : '';
  const wards = (app.statics && app.statics.wards) || [];
  const ward = wards.length ? wards[0].name : '';
  const wage = app.frame && app.frame.stats && app.frame.stats.median_wage ? app.frame.stats.median_wage : 9;
  const food = app.frame && app.frame.stats && app.frame.stats.food ? app.frame.stats.food : 2;
  const r1 = (n) => Math.round(n * 10) / 10;
  const list = [
    {
      name: 'A tax: the richest tenth pay on their wealth',
      about: 'A levy takes a share of some base (income, wages, profit, rent, wealth, property, sales…) from those it names. The rate is a formula, so it can rise with wealth.',
      statute: { title: 'The Tenth Part', summary: 'Households in the richest tenth pay two hundredths of their wealth each week.', jurisdiction: '', clauses: [{ type: 'levy', label: 'wealth levy', base: 'wealth', rate: 'wealth_percentile >= 90 ? 0.02 : 0', who: 'is_adult' }] },
    },
    {
      name: 'A payment: a pension for elders without work',
      about: 'A transfer pays coins from the treasury to everyone who matches, every day, week or year. If the treasury runs short, everyone is paid a share.',
      statute: { title: 'The Elders’ Pension', summary: 'Every elder without work receives a pension each day from the treasury.', jurisdiction: '', clauses: [{ type: 'transfer', label: 'pension', amount: String(r1(wage * 0.4)), period: 'day', who: 'is_elder && !employed' }] },
    },
    {
      name: 'A ban: no ale sold at night',
      about: 'A conduct clause forbids (or requires) an action for certain people in certain circumstances, with a penalty. Whether anyone obeys, reports or enforces it is up to them.',
      statute: { title: 'The Quiet Night', summary: 'No ale may be sold between ten at night and six in the morning.', jurisdiction: '', clauses: [{ type: 'conduct', label: 'night ale', mode: 'forbid', action: 'sell', who: 'true', when: 'good == "ale" && (hour >= 22 || hour < 6)', sanction: { fine: String(r1(wage)), jail_days: 0 } }] },
    },
    {
      name: 'A price rule: a ceiling on the price of food',
      about: 'A price rule sets a legal minimum or maximum for a good, for rent or for wages. Sellers decide for themselves whether to keep to it.',
      statute: { title: 'The Fair Loaf', summary: 'Food may not be sold above a fixed price.', jurisdiction: '', clauses: [{ type: 'price', label: 'food ceiling', target: 'food', max: String(r1(food * 1.1)), sanction: { fine: String(r1(wage * 2)) } }] },
    },
    {
      name: 'A duty and a subsidy: school for every child, paid for',
      about: 'A requirement binds people to do something (here, send children to school); a subsidy has the treasury pay part of a price for those who qualify.',
      statute: {
        title: 'The Schooling Act', summary: 'Children from six to thirteen must attend school; the treasury pays the fees.', jurisdiction: '',
        clauses: [
          { type: 'conduct', label: 'schooling', mode: 'require', action: 'attend_school', who: 'age >= 6 && age < 14', sanction: { fine: String(r1(wage * 0.5)), collective: true } },
          { type: 'subsidy', label: 'school fees', target: 'education', fraction: '1', who: 'true' },
        ],
      },
    },
    {
      name: 'A constitution: an elected council that makes the laws',
      about: 'Offices, bodies and the lawmaking procedure are themselves set by statute. This creates a council of five, elected by all adults, and gives it the making of laws.',
      statute: {
        title: 'The Council Charter', summary: 'A council of five, elected every year by all adults, proposes and passes the town’s laws.', jurisdiction: '',
        clauses: [
          { type: 'body', name: 'Council', seats: 5, selection: { by: 'election', method: 'plurality', franchise: 'is_adult', weight: '1', candidacy: 'is_adult' }, term_days: 28, salary: 2, eligibility: 'is_adult', by_ward: false },
          {
            type: 'procedure', constitutional: false,
            proposers: [{ who: 'body', name: 'Council' }].concat(office ? [{ who: 'office', name: office }] : []),
            steps: [{ step: 'body', name: 'Council', threshold: 0.5 }],
            veto: office ? { office, override_body: 'Council', override_threshold: 0.667 } : null,
          },
        ],
      },
    },
    {
      name: 'Enforcement: a night watch paid from its fines',
      about: 'An enforcement unit is people hired to patrol certain places. How they are paid shapes what they do: a share of each fine is an incentive, for good or ill.',
      statute: { title: 'The Night Watch', summary: 'Two watchmen patrol the streets, plaza and tavern by night, on low pay and half of every fine they bring in.', jurisdiction: '', clauses: [{ type: 'unit', name: 'Night Watch', staff: 2, wage: r1(wage * 0.6), fine_share: 0.5, posts: 'type in ["street", "plaza", "tavern"]', shift: 'night', commander: office, armed: true }] },
    },
    {
      name: 'Public works and research',
      about: 'The treasury can hire the jobless on public works and fund scholars in a field of study. Both cost coins every day.',
      statute: {
        title: 'The Works and Letters Act', summary: 'The town offers four jobs on public works and funds the study of medicine.', jurisdiction: '',
        clauses: [
          { type: 'public_works', label: 'town works', jobs: 4, wage: r1(wage * 0.9), project: 'amenities', who: 'is_adult && !employed' },
          { type: 'research', field: 'medicine', per_day: r1(wage * 1.5) },
        ],
      },
    },
    {
      name: 'A licence: only licensed brewers may make ale',
      about: 'A status is a mark on a person that other clauses can test with has(…). Here it is a licence anyone may buy, and a ban on brewing without one. People buy it only if it pays them to.',
      statute: {
        title: 'The Brewing Licence', summary: 'Only those holding a brewing licence may make ale. A licence is bought from the treasury and lasts a year.', jurisdiction: '',
        clauses: [
          { type: 'status', name: 'brewing_licence', description: 'May brew ale', gain: [{ by: 'purchase', fee: String(r1(wage * 4)), who: 'is_adult' }], lose: [{ by: 'after_days', days: 28 }] },
          { type: 'conduct', label: 'unlicensed brewing', mode: 'forbid', action: 'produce', who: '!has("brewing_licence")', when: 'good == "ale"', sanction: { fine: String(r1(wage * 3)), confiscate: true } },
        ],
      },
    },
    {
      name: 'An official assessment, and a rule that reads its result',
      about: 'The law cannot see what people want. An assessment has clerks examine them and write down a rough score, which other clauses may read with score(…). Here the town tests for industry and pays a bounty to those who score well.',
      statute: {
        title: 'The Roll of Industry', summary: 'Two clerks examine every adult for diligence once a year. Those whose recorded score is above seven tenths are paid a small bounty each day.', jurisdiction: '',
        clauses: [
          { type: 'clerks', count: 2, wage: r1(wage) },
          { type: 'assessment', name: 'industry', measures: 'diligence', who: 'is_adult', period: 'year', cost: 2, sanction: { fine: String(r1(wage * 0.5)) } },
          { type: 'transfer', label: 'bounty for industry', amount: String(r1(wage * 0.15)), period: 'day', who: 'tested("industry") && score("industry") > 0.7' },
        ],
      },
    },
  ];
  if (ward) {
    list.push({
      name: `A rule for one ward: a curfew in ${ward}`,
      about: 'A statute names where it applies. Left blank it binds the whole town; with a ward’s name it binds only what is done in that ward.',
      statute: { title: `The ${ward} Curfew`, summary: `Nobody may be out of doors in ${ward} at night.`, jurisdiction: ward, clauses: [{ type: 'conduct', label: 'curfew', mode: 'forbid', action: 'be_outside', who: 'is_adult', when: 'is_night', sanction: { fine: String(r1(wage * 0.5)) } }] },
    });
  }
  return list;
}
