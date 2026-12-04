// Writing a law: in English through the clerk, or by hand in the statute's own
// JSON. Either way the simulation checks the draft, describes it clause by
// clause, forecasts it on the pool, and only then is it put to the town.
import { h, put, clear, fmt, pct, section, personLink, toast } from '../dom.js';
import { forecastWords } from './government.js';

const TEMPLATE = {
  title: 'Old Age Stipend',
  summary: 'The treasury pays every resident aged sixty or more two coins a day.',
  jurisdiction: '',
  clauses: [{ type: 'transfer', label: 'stipend', amount: '2', period: 'day', who: 'age >= 60' }],
};

// The draft and the conversation outlive the panel being closed.
const S = { history: [], text: JSON.stringify(TEMPLATE, null, 2), check: null, forecast: null, result: null, busy: '', ask: '' };

export function render(app, el) {
  const clerk = app.clerk && app.clerk.clerk;
  const body = h('div.law');
  put(clear(el), body);
  standing(app).then((x) => { if (x) body.prepend(x); });
  put(body, 
    h('div.law-cols',
      h('div.law-col', section('Ask the clerk', clerk ? conversation(app, el) : h('p.empty', app.clerk && app.clerk.model ? 'The clerk needs an API key: start the server with ANTHROPIC_API_KEY set. You can still write the statute by hand.' : 'No clerk is running here. Write the statute by hand on the right.'))),
      h('div.law-col', section('The statute', editor(app, el)), results(app, el)),
    ),
  );
}

/** Whether the player may propose here at all; if not, what they can do about it. */
async function standing(app) {
  const g = await app.client.try({ cmd: 'government' });
  if (!g) return null;
  const town = g.jurisdictions.find((j) => j.parent == null) || g.jurisdictions[0];
  if (town.you_may_propose || town.you_may_decree) return h('div.you-box', town.you_may_decree ? 'You may decree laws here: what you propose is enacted at once.' : `You may propose laws here. ${town.procedure.slice(1).join(' ')}`);
  return h('div.you-box.out', h('b', 'You cannot propose laws as you stand.'), ` ${town.procedure.join(' ')} You can still draft, check and forecast. `,
    !g.player.possessing ? h('button.btn.primary', { type: 'button', on: { click: () => app.possessRandom() } }, 'Live as a random townsperson') : null);
}

function conversation(app, el) {
  const log = h('div.chat', S.history.map((t) => (t.role === 'user'
    ? h('div.msg.me', t.text)
    : h('div.msg.clerk', t.reply || '', t.verdict ? h('div.sub', t.verdict) : null))));
  const input = h('textarea.ask', { rows: 4, placeholder: 'Say what the law should do, in plain words. For example: "Anyone over sixty gets two coins a day from the treasury, paid for by a tax of a tenth on the takings of every shop."' });
  input.value = S.ask;
  input.addEventListener('input', () => { S.ask = input.value; });
  const send = h('button.btn.primary', { type: 'button', disabled: !!S.busy, on: { click: () => ask(app, el, input.value.trim()) } }, S.busy === 'clerk' ? 'The clerk is writing…' : 'Send');
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) send.click(); });
  return h('div', log, input, h('div.row', send,
    S.history.length ? h('button.btn', { type: 'button', on: { click: () => { S.history = []; S.snapshot = S.manual = null; render(app, el); } } }, 'Start over') : null,
    h('span.sub', ` ${app.clerk.model}`)));
}

async function ask(app, el, text) {
  if (S.busy) return;
  const last = S.history[S.history.length - 1];
  if (!text && !(last && last.role === 'assistant' && last.verdict)) return;
  if (text) S.history.push({ role: 'user', text });
  S.ask = '';
  S.busy = 'clerk';
  render(app, el);
  try {
    // The snapshot and manual are taken once per conversation and sent unchanged with every turn, so the
    // request's prefix stays the same and the server's prompt cache holds.
    if (S.history.length <= 1 || !S.snapshot) {
      S.snapshot = (await app.client.call({ cmd: 'brief' })).brief;
      S.manual = (await app.client.call({ cmd: 'manual' })).manual;
    }
    const r = await fetch('/api/draft', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ history: S.history.map(({ role, text: t, raw, verdict }) => ({ role, text: t, raw, verdict })), snapshot: S.snapshot, manual: S.manual }) });
    const out = await r.json();
    if (!r.ok) throw new Error(out.error || `the server said ${r.status}`);
    const turn = { role: 'assistant', raw: out.raw || undefined, text: out.reply, reply: out.reply };
    S.history.push(turn);
    if (out.statute) {
      S.text = JSON.stringify(out.statute, null, 2);
      S.forecast = null; S.result = null;
      const v = await check(app);
      // What the simulation said becomes the tool result of the clerk's next turn.
      turn.verdict = v.errors.length ? `The simulation refused the draft: ${v.errors.join('; ')}` : `The simulation accepted the draft. It reads: ${v.lines.join(' ')}`;
      S.busy = '';
      if (v.errors.length && S.history.filter((t) => t.role === 'assistant').length < 8) { render(app, el); return ask(app, el, ''); }
    }
  } catch (e) {
    toast(String(e.message || e), 'bad');
    if (text) { S.history.pop(); S.ask = text; }
  }
  S.busy = '';
  render(app, el);
}

function editor(app, el) {
  const ta = h('textarea.json-edit', { rows: 16, spellcheck: false });
  ta.value = S.text;
  ta.addEventListener('input', () => { S.text = ta.value; S.check = null; S.forecast = null; S.result = null; });
  const act = (label, fn, primary = false) => h('button.btn' + (primary ? '.primary' : ''), { type: 'button', disabled: !!S.busy, on: { click: async () => { await fn(); render(app, el); } } }, label);
  return h('div',
    ta,
    h('div.row',
      act('Check', () => check(app)),
      act(S.busy === 'forecast' ? 'Forecasting…' : 'Forecast', () => doForecast(app, el)),
      act('Propose', () => propose(app), true),
      h('button.btn.small', { type: 'button', title: 'Start from a simple example', on: { click: () => { S.text = JSON.stringify(TEMPLATE, null, 2); S.check = S.forecast = S.result = null; render(app, el); } } }, 'Example'),
      h('button.btn.small', { type: 'button', title: 'The format, as the clerk is given it', on: { click: () => showManual(app) } }, 'Manual'),
    ));
}

function parse() {
  try { return { statute: JSON.parse(S.text) }; } catch (e) { return { error: `Not valid JSON: ${e.message}` }; }
}

async function check(app) {
  const p = parse();
  if (p.error) { S.check = { errors: [p.error], lines: [] }; return S.check; }
  S.check = await app.client.call({ cmd: 'validate', statute: p.statute });
  return S.check;
}

async function doForecast(app, el) {
  const v = await check(app);
  if (v.errors.length) return;
  S.busy = 'forecast';
  render(app, el);
  try {
    const t0 = performance.now();
    S.forecast = await app.client.forecast(parse().statute);
    S.forecast.ms = performance.now() - t0;
  } catch (e) { toast(String(e.message || e), 'bad'); }
  S.busy = '';
}

async function propose(app) {
  const v = await check(app);
  if (v.errors.length) return;
  try {
    const r = await app.client.call({ cmd: 'propose', statute: parse().statute });
    S.result = r;
    toast(r.enacted ? 'Enacted.' : 'Introduced as a bill.');
    app.refreshLayers?.();
  } catch (e) { S.result = { error: String(e.message || e) }; }
}

function results(app) {
  const c = S.check, f = S.forecast, r = S.result;
  return h('div',
    c ? section(c.errors.length ? 'It will not run' : 'What it does',
      c.errors.length ? h('ul.errors', c.errors.map((e) => h('li', e))) : h('ul.lines', c.lines.map((l) => h('li', l))),
      c.errors.length ? null : h('div.sub', `${c.jurisdiction}${c.constitutional ? ' · constitutional: follows the amending procedure' : ''} · ${c.decree ? 'you may decree it: it takes effect at once' : c.may_propose ? 'you may propose it: it goes through the procedure' : 'you may not propose it as you stand'}`)) : null,
    f ? section('Forecast', forecastWords(f.summary), spread(app, f.spread), h('div.sub', `computed in ${fmt(f.ms / 1000, 1)} s on the forecast workers; a guess, run on the people as they are now`)) : null,
    r ? section('Result', r.error ? h('p.bad', r.error) : h('div', h('p', r.enacted ? 'It is law.' : 'It is before the town as a bill.'), r.bill_view ? h('div.sub', `Stage: ${r.bill_view.state.state}. `, (r.bill_view.history || []).join(' ')) : null,
      h('button.btn', { type: 'button', on: { click: () => app.openPanel('government') } }, 'See it in Government'))) : null,
  );
}

function spread(app, s) {
  if (!s) return null;
  const n = s.better + s.worse + s.unmoved || 1;
  return h('div',
    h('div.spread', h('span.sp-b', { style: { flex: s.better / n } }), h('span.sp-u', { style: { flex: s.unmoved / n } }), h('span.sp-w', { style: { flex: s.worse / n } })),
    h('div.sub', `${s.better} better off, ${s.unmoved} unmoved, ${s.worse} worse (${pct(s.worse / n)})`),
    h('div.cols',
      h('div', h('b', 'Gain most'), h('ul', s.winners.map((x) => h('li', personLink(app, x), ` +${fmt(x.delta, 2)}`)))),
      h('div', h('b', 'Lose most'), h('ul', s.losers.map((x) => h('li', personLink(app, x), ` ${fmt(x.delta, 2)}`))))),
  );
}

async function showManual(app) {
  const m = (await app.client.call({ cmd: 'manual' })).manual;
  const w = window.open('', '_blank');
  if (w) { w.document.title = 'Statute manual'; const pre = w.document.createElement('pre'); pre.style.whiteSpace = 'pre-wrap'; pre.textContent = m; w.document.body.append(pre); }
}
