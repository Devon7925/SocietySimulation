// The constitution as written, parties and elections, bills and their stages,
// statutes in force in plain English, the chronicle, and unrest.
import { h, put, clear, fmt, pct, section, kv, tabs, table, bar, personLink, sparkline, toast } from '../dom.js';

let tab = 'constitution';
let el0 = null;
let chronicleKind = '';

export function render(app, el) {
  el0 = el;
  const body = h('div.tab-body');
  put(clear(el), tabs([['constitution', 'Constitution'], ['elections', 'Parties and elections'], ['bills', 'Bills'], ['statutes', 'Laws in force'], ['chronicle', 'Chronicle'], ['unrest', 'Unrest']], tab, (k) => { tab = k; render(app, el); }), body);
  put(body, h('p.empty', 'Asking…'));
  ({ constitution, elections, bills, statutes, chronicle, unrest })[tab](app, body).catch((e) => put(clear(body), h('p.empty', String(e.message || e))));
}
export function onDay(app) { if (el0 && app.panel === 'government') render(app, el0); }

const holder = (app, x) => (!x ? h('i', 'vacant') : x.player ? h('b.you', 'You') : personLink(app, { id: x.person, name: x.name }));

async function constitution(app, el) {
  const g = await app.client.call({ cmd: 'government' });
  const pl = g.player;
  const youOut = !pl.offices.length && !pl.possessing;
  const jurs = g.jurisdictions;
  const town = jurs.find((j) => j.parent == null) || jurs[0];
  const districts = jurs.filter((j) => j.parent != null);
  put(clear(el), 
    h('div.you-box' + (youOut ? '.out' : ''),
      h('b', pl.offices.length ? `You hold: ${pl.offices.join(', ')}.` : pl.possessing ? `You live as ${pl.possessing.name}.` : 'You hold no office: you are an observer.'),
      pl.deposed ? h('span', ' You were deposed.') : null,
      youOut ? h('button.btn.primary', { type: 'button', on: { click: () => app.possessRandom() } }, 'Live as a random townsperson') : null,
      pl.possessing ? h('button.btn', { type: 'button', on: { click: () => app.showPerson(pl.possessing.id, true) } }, 'Follow yourself') : null,
    ),
    pending(app, g),
    section(`How ${town.name} makes its laws`, h('ul.proc', town.procedure.map((s) => h('li', s))), h('div.sub', 'To change the constitution itself:'), h('ul.proc', town.amend.map((s) => h('li', s))),
      kv([['Courts', courtWords(town.court)], ['Treasury', fmt(town.treasury)], ['You may propose', town.you_may_propose ? 'yes' : 'no'], ['You may decree', town.you_may_decree ? 'yes' : 'no']])),
    section('Offices', table(g.offices, [
      { label: 'Office', get: (o) => h('span', h('b', o.name), h('div.sub', o.jurisdiction)) }, { label: 'Held by', get: (o) => holder(app, o.holder) },
      { label: 'How chosen', get: (o) => o.selection }, { label: 'Powers', get: (o) => o.powers.join(', ') || '–' },
      { label: 'Term', get: (o) => (o.term_days ? `${o.term_days} days${o.term_ends != null ? `, ends day ${o.term_ends + 1}` : ''}${o.term_limit ? `, at most ${o.term_limit}` : ''}` : 'for life') },
      { label: 'Salary', num: true, get: (o) => fmt(o.salary, 1) }, { label: 'Removal', get: (o) => o.removal.join('; ') || '–' },
    ], { compact: true })),
    g.bodies.length ? section('Bodies', g.bodies.map((b) => h('div.body-card',
      h('div.row', h('b', b.name), h('span.sub', ` ${b.jurisdiction} · ${b.members.length} of ${b.seats} seats filled · term ${b.term_days || 'life'}${b.term_ends != null ? `, next election by day ${b.term_ends + 1}` : ''}`)),
      seatChart(b),
      table(b.groups, [{ label: 'Seat group', get: (x) => x.name || 'all seats' }, { label: 'Seats', num: true, get: (x) => String(x.seats) }, { label: 'Chosen', get: (x) => x.selection }, { label: 'Constituency', get: (x) => constituencyWords(x.constituency) }, { label: '', get: (x) => [x.compensatory ? 'tops up to the list vote' : '', x.classes ? `${x.classes} classes` : ''].filter(Boolean).join(', ') }], { compact: true }),
      h('div.members', b.members.map((m) => h('span.member', holder(app, m.member), m.party ? h('span.sub', ` ${m.party}`) : null, m.district ? h('span.sub', ` (${m.district})`) : null))),
    ))) : null,
    g.agencies.length ? section('Agencies of the state', table(g.agencies, [{ label: 'Agency', get: (a) => h('b', a.name) }, { label: 'Of', get: (a) => a.jurisdiction }, { label: 'Tasks', get: (a) => (a.def.tasks || []).map((t) => t.task).join(', ') }, { label: 'Staff', num: true, get: (a) => `${a.staff}/${a.def.staff}` }, { label: 'Budget', num: true, get: (a) => fmt(a.def.budget, 1) }, { label: 'Till', num: true, get: (a) => fmt(a.till) }, { label: 'Head', get: (a) => a.def.head }], { compact: true, onRow: (a) => app.showFirm(a.firm) })) : null,
    districts.length ? section('Districts', table(districts, [{ label: 'District', get: (j) => j.name }, { label: 'Of', get: (j) => jurs.find((x) => x.id === j.parent)?.name || '' }, { label: 'Lawmaking', get: (j) => (j.has_legislature ? j.procedure.join(' ') : 'governed from above') }, { label: 'Treasury', num: true, get: (j) => fmt(j.treasury) }], { compact: true })) : null,
    g.instruments.length ? section('Instruments', h('ul', g.instruments.map((i) => h('li', `${i.jurisdiction}: ${i.def.kind || JSON.stringify(i.def)}`)))) : null,
  );
}

function pending(app, g) {
  const seats = g.appointments.seats, sts = g.appointments.statuses;
  const waiting = g.bills.filter((b) => b.awaiting_you);
  if (!seats.length && !sts.length && !waiting.length) return null;
  return section('Waiting on you',
    waiting.map((b) => billCard(app, b)),
    seats.map((s) => h('div.note', `The ${s.name} is yours to fill (${s.by}). Pick someone from their page: open a person and use "Appoint".`)),
    sts.map((s) => h('div.note', `"${s.title}" asks you to confer "${s.status}" on ${s.vacancies} people.`)),
  );
}

function courtWords(c) {
  if (!c) return '–';
  const m = { summary: 'summary: the enforcer decides', judge: `a judge (${c.office || 'an office'})`, jury: `a jury of ${c.size || '?'}`, bench: `a bench (${c.body || 'a body'})` }[c.mode] || c.mode;
  return `${m}${c.review ? '; may strike laws that offend rights' : ''}`;
}
function constituencyWords(c) {
  if (!c) return 'at large';
  switch (c.kind) {
    case 'at_large': return 'at large';
    case 'each_district': return `each district${c.under ? ' of ' + c.under : ''}, ${c.seats_each || 1} each`;
    case 'named': return (c.districts || []).join(', ');
    case 'apportioned': return `shared among districts by ${c.by || 'people'}`;
    default: return c.kind;
  }
}

/** A half-circle of seats, coloured by party (members standing alone by their seat group), with a legend. */
function seatChart(b) {
  const n = Math.max(1, b.seats);
  const rows = Math.max(1, Math.round(Math.sqrt(n / 4)));
  const R0 = 22, step = 13, dot = Math.min(5, 60 / Math.sqrt(n) + 1.5);
  const W = 2 * (R0 + step * (rows - 1)) + 20, H = R0 + step * (rows - 1) + 16;
  const c = h('canvas.seats', { width: W * 2, height: H * 2, style: { width: W + 'px', height: H + 'px' } });
  const ctx = c.getContext('2d');
  ctx.scale(2, 2);
  const keyOf = (m) => (m.member && m.member.player ? 'You' : m.party || `${(b.groups[m.group] && b.groups[m.group].name) || 'seat'} (no party)`);
  const keys = [...new Set(b.members.map(keyOf))];
  const colourOf = (k) => (k === 'You' ? '#d8b25c' : `hsl(${(keys.indexOf(k) * 137.5 + 200) % 360},55%,58%)`);
  // Seats per row in proportion to the row's length; filled from the left, row by row of angle.
  const radii = Array.from({ length: rows }, (_, r) => R0 + r * step);
  const total = radii.reduce((x, y) => x + y, 0);
  const spots = [];
  let left = n;
  radii.forEach((rad, r) => {
    const k = r === rows - 1 ? left : Math.round((n * rad) / total);
    left -= k;
    for (let i = 0; i < k; i++) { const a = Math.PI - (k === 1 ? Math.PI / 2 : (i / (k - 1)) * Math.PI); spots.push({ a, x: W / 2 + Math.cos(a) * rad, y: H - 6 - Math.sin(a) * rad }); }
  });
  spots.sort((p, q) => q.a - p.a);
  const members = b.members.slice().sort((x, y) => keys.indexOf(keyOf(x)) - keys.indexOf(keyOf(y)));
  spots.forEach((p, i) => {
    const m = members[i];
    ctx.fillStyle = m ? colourOf(keyOf(m)) : '#3a3a37';
    ctx.beginPath(); ctx.arc(p.x, p.y, dot, 0, Math.PI * 2); ctx.fill();
  });
  const counts = {};
  for (const m of b.members) counts[keyOf(m)] = (counts[keyOf(m)] || 0) + 1;
  return h('div.row', c, h('div.seat-legend', keys.map((k) => h('div', h('i', { style: { background: colourOf(k) } }), `${k} ${counts[k]}`)),
    b.members.length < n ? h('div', h('i', { style: { background: '#3a3a37' } }), `empty ${n - b.members.length}`) : null));
}

async function elections(app, el) {
  const g = await app.client.call({ cmd: 'government' });
  put(clear(el), 
    section('Elections under way', g.elections.length ? g.elections.map((e) => h('div.body-card',
      h('div.row', h('b', `${e.seat}${e.district ? ' for ' + e.district : ''}`), h('span.sub', ` ${e.seats} seat${e.seats > 1 ? 's' : ''} · ${methodWords(e.method)} · ${e.phase === 'nominations' ? 'nominations open' : e.phase === 'polling' ? 'polling' : 'second round'}, poll on day ${e.poll_day + 1}`)),
      h('div.sub', `${e.electorate ? `${e.voted} of ${e.electorate} have voted (${pct(e.voted / Math.max(1, e.electorate))})` : 'the roll is drawn when the polls open'}`),
      h('ul.cands', e.candidates.map((c) => h('li', personLink(app, c), c.party ? h('span.sub', ` (${c.party})`) : h('span.sub', ' (alone)')))),
    )) : h('p.empty', 'No election is under way.')),
    section('Parties', table(g.parties, [
      { label: 'Party', get: (p) => h('span', h('b', p.name), p.by_law ? h('span.sub', ' (by law)') : null, p.registered === false ? h('span.sub', ' (not registered)') : null) },
      { label: 'Leader', get: (p) => personLink(app, p.leader) }, { label: 'Members', num: true, get: (p) => String(p.members) },
      { label: 'Seats', get: (p) => (p.seats || []).map((s) => `${s.body} ${s.seats}/${s.of}`).join(', ') },
      { label: 'Platform', get: (p) => (p.platform ? p.platform.title : '') },
      { label: 'Founded', num: true, get: (p) => `day ${p.founded_day + 1}` }], { compact: true, empty: 'No parties: everyone stands alone.' })),
    partyLaw(g.party_law),
    (g.coalitions && g.coalitions.length) || (g.formations && g.formations.length) ? section('Governments by investiture', h('div',
      (g.coalitions || []).map((c) => h('div.body-card',
        h('div.row', h('b', `${c.office}: `), personLink(app, c.head), h('span.sub', c.caretaker ? ' (caretaker)' : ` · ${c.blocs.join(', ')} · ${c.seats} of ${c.of} seats in the ${c.body}`)),
        c.posts.length ? h('div.sub', c.posts.map((p) => `${p.office}: ${p.holder && p.holder.name ? p.holder.name : 'vacant'} (${p.bloc})`).join(' · ')) : null,
        c.programme.length ? h('div.sub', 'Programme: ' + c.programme.map((x) => `${x.view > 0 ? 'keep' : 'undo'} "${x.title}"`).join(', ')) : null)),
      (g.formations || []).map((f) => h('div.sub', `Forming a government for ${f.office}: attempt ${f.attempt + 1}, next on day ${f.next_day + 1}${f.tried.length ? `; tried: ${f.tried.join(', ')}` : ''}`)))) : null,
    section('Results and doings', h('ol.chron', g.politics.map((c) => h('li', h('span.when', app.when(c.slot)), c.text)))),
  );
}
function partyLaw(l) {
  if (!l) return null;
  const bits = [];
  if (l.min_members || l.min_days) bits.push(`registration: ${l.min_members || 0} members, ${l.min_days || 0} days`);
  if (l.ban && l.ban.length) bits.push(`banned: ${l.ban.join(', ')}`);
  if (l.only && l.only.length) bits.push(`only lawful: ${l.only.join(', ')}`);
  if (l.stand === 'parties') bits.push("only parties' nominees may stand");
  if (l.vet) bits.push(`candidates vetted by the ${l.vet}`);
  return bits.length ? h('p.sub', `The law of parties: ${bits.join('; ')}.`) : null;
}
function methodWords(m) {
  if (!m) return '';
  if (typeof m === 'string') return m;
  if (m.proportional) return `list vote (${m.proportional.formula || 'proportional'})`;
  return Object.keys(m)[0];
}

function billCard(app, b) {
  const card = h('div.bill-card',
    h('div.row', h('b', b.title), h('span.badge', b.kind), b.constitutional ? h('span.badge', 'constitutional') : null, h('span.sub', ` ${b.jurisdiction} · from ${b.sponsor?.name || '?'} · day ${b.introduced_day + 1}`)),
    h('div.stage', `Stage: ${stateWords(b.state)}`),
    b.summary ? h('p', b.summary) : null,
    h('ul.lines', (b.lines || []).map((l) => h('li', l))),
    b.forecast ? forecastWords(b.forecast) : null,
    (b.history || []).length ? h('ol.chron', b.history.map((x) => h('li', x))) : null,
    b.awaiting_you ? h('div.row', h('button.btn.primary', { type: 'button', on: { click: async () => { try { await app.client.call({ cmd: 'assent', bill: b.id, approve: true }); toast('Assented.'); app.openPanel('government'); } catch (e) { toast(e.message, 'bad'); } } } }, 'Assent'),
      h('button.btn', { type: 'button', on: { click: async () => { try { await app.client.call({ cmd: 'assent', bill: b.id, approve: false }); toast('Refused.'); app.openPanel('government'); } catch (e) { toast(e.message, 'bad'); } } } }, 'Refuse')) : null,
  );
  return card;
}
function stateWords(s) {
  if (!s) return '';
  switch (s.state) {
    case 'queued': return 'waiting for its next step';
    case 'voting': return `voting: ${fmt(s.yes, 0)} for, ${fmt(s.no, 0)} against so far (${(s.voted || []).length} voted)`;
    case 'assent': return 'waiting on assent';
    case 'passed': return 'passed';
    case 'failed': return `failed: ${s.reason}`;
    default: return s.state || String(s);
  }
}
export function forecastWords(f) {
  if (!f) return null;
  return h('div.forecast', h('b', `Forecast over ${f.horizon_days} days: `), `mean wellbeing ${f.mean_delta >= 0 ? '+' : ''}${fmt(f.mean_delta, 2)}; ${pct(f.share_better)} better off, ${pct(f.share_worse)} worse.`,
    (f.notes || []).length ? h('ul', f.notes.map((n) => h('li', n))) : null);
}

async function bills(app, el) {
  const g = await app.client.call({ cmd: 'government' });
  const open = g.bills.filter((b) => !['passed', 'failed'].includes(b.state?.state));
  const done = g.bills.filter((b) => !open.includes(b));
  put(clear(el), 
    section(`Before the town (${open.length})`, open.length ? open.map((b) => billCard(app, b)) : h('p.empty', 'No bill is in progress.')),
    section('Lately decided', done.slice(0, 20).map((b) => billCard(app, b))),
  );
}

async function statutes(app, el) {
  const r = await app.client.call({ cmd: 'statutes' });
  const active = r.statutes.filter((s) => s.status === 'active');
  put(clear(el), 
    h('p.sub', `${active.length} statutes in force. Each is described from its clauses by the simulation itself.`),
    active.map((s) => h('div.bill-card',
      h('div.row', h('b', s.title), h('span.sub', ` ${s.jurisdiction} · enacted day ${s.enacted_day + 1} by ${s.passed_by || '?'}`),
        h('button.btn.small', { type: 'button', title: 'Propose its repeal through the procedure', on: { click: async () => { try { const x = await app.client.call({ cmd: 'repeal', id: s.id }); toast(x.repealed ? `"${s.title}" repealed.` : 'A bill to repeal it was introduced.'); statutes(app, el); } catch (e) { toast(e.message, 'bad'); } } } }, 'Repeal')),
      s.summary ? h('p', s.summary) : null,
      h('ul.lines', s.lines.map((l) => h('li', l))),
      s.unmodeled && s.unmodeled.length ? h('div.sub', 'Not modelled: ', s.unmodeled.join('; ')) : null,
      s.stats ? h('div.sub', `Broken ${pct(s.stats.flout_rate || 0)} of the time; approval ${fmt(s.stats.approval || 0, 2)}; ${s.stats.offences} offences, ${s.stats.punished} punished; took in ${fmt(s.stats.revenue)}, paid out ${fmt(s.stats.paid_out)}`) : null,
      (s.struck || []).length ? h('div.sub', 'Struck clauses: ', s.struck.join(', ')) : null,
    )),
  );
}

async function chronicle(app, el) {
  const r = await app.client.call({ cmd: 'chronicle', since: Math.max(0, (app.frame?.slot || 0) - 96 * 28) });
  const kinds = [...new Set(r.entries.map((e) => e.kind))];
  const list = r.entries.filter((e) => !chronicleKind || e.kind === chronicleKind).slice().reverse();
  put(clear(el), 
    h('div.row', h('button.btn.small' + (!chronicleKind ? '.on' : ''), { type: 'button', on: { click: () => { chronicleKind = ''; chronicle(app, el); } } }, 'all'), kinds.map((k) => h('button.btn.small' + (k === chronicleKind ? '.on' : ''), { type: 'button', on: { click: () => { chronicleKind = k; chronicle(app, el); } } }, k))),
    h('ol.chron', list.slice(0, 400).map((e) => h('li', h('span.when', app.when(e.slot)), h('span.kind.k-' + e.kind, e.kind), e.text))),
  );
}

async function unrest(app, el) {
  const g = await app.client.call({ cmd: 'government' });
  const hst = await app.client.call({ cmd: 'history' });
  const u = g.unrest;
  put(clear(el), 
    kv([['Out now', String(u.out_now)], ['Yesterday', pct(u.share_yesterday, 1) + ' of adults'], ['Days running', String(u.streak)], ['A rising', u.uprising != null ? `under way since day ${u.uprising + 1}` : 'none'], ['Risings so far', `${u.risings}, ${u.toppled} of which toppled the government`]]),
    section('What they stand against', table(u.causes, [{ label: 'Statute', get: (c) => c.title || `#${c.statute}` }, { label: 'Share out against it', get: (c) => h('span', bar(c.share * 5, { colour: 'var(--neg)', width: 80 }), ` ${pct(c.share, 1)}`) }], { compact: true, empty: 'Nobody is out against anything.' })),
    section('Trust and protest, day by day', h('div.trends', [['trust', 'Trust in government'], ['protesters', 'Protesters'], ['offences', 'Offences'], ['punished', 'Punished'], ['bribes', 'Bribes']].map(([k, label]) => h('div.trend', h('span', label), sparkLine(hst[k]), h('b', fmt((hst[k] || []).slice(-1)[0], 2)))))),
  );
}
function sparkLine(v) { return v && v.length ? sparkline(v) : h('span.sub', '\u2013'); }
