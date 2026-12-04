// Following one person: their day, wants, wellbeing, thoughts and diary,
// household, home and tenure, engagements, friends and kin.
import { h, put, clear, fmt, bar, section, kv, personLink, hourOf, cap, toast } from '../dom.js';
import { ACTIVITY_WORDS, keyColour } from '../look.js';

const TENURE = { owner: 'owns their home', renter: 'rents their home', guest: 'staying as guests', lodger: 'lodging by the night', rough: 'sleeping rough' };

export async function render(app, el, id) {
  put(clear(el), h('p.empty', 'Looking…'));
  await update(app, el, id, null, true);
}

export async function update(app, el, id, frame, first = false) {
  const p = await app.client.try({ cmd: 'person', id });
  if (!app.inspecting || app.inspecting.kind !== 'person' || app.inspecting.id !== id) return;
  if (!p) { put(clear(el), h('p.empty', 'Nobody by that number.')); return; }
  const scroll = el.scrollTop;
  put(clear(el), view(app, p));
  if (!first) el.scrollTop = scroll;
}

function view(app, p) {
  const coin = app.coin();
  const following = app.map.following === p.id;
  const possessing = app.frame && app.frame.possessing === p.id;
  const act = p.activity ? (typeof p.activity === 'string' ? p.activity : Object.keys(p.activity)[0]) : 'idle';
  const actName = (act || 'idle').toLowerCase();
  const key = actName === 'practice' ? 'p:' + ((app.map.practiceWant || [])[p.activity.practice] || 'other') : actName;
  const head = h('header.insp-head',
    h('div.insp-title', h('h2', p.name), h('div.sub', `${Math.floor(p.age)} · ${p.sex}${p.immigrant ? ' · came from elsewhere' : ''}${!p.alive ? ' · dead' : !p.present ? ' · gone from the town' : ''}`)),
    h('div.insp-actions',
      h('button.btn' + (following ? '.on' : ''), { type: 'button', title: 'Keep the camera on them', on: { click: () => { app.follow(following ? null : p.id); app.showPerson(p.id); } } }, following ? 'Following' : 'Follow'),
      p.is_child || possessing ? null : h('button.btn', { type: 'button', title: 'Live as this person: you vote, stand and propose as they may', on: { click: async () => {
        try { await app.client.call({ cmd: 'possess', id: p.id }); app.possessName = p.name; toast(`You are now ${p.name}.`); app.showPerson(p.id); } catch (e) { toast(e.message, 'bad'); }
      } } }, 'Live as them')),
  );
  const now = h('div.now',
    h('span.dot', { style: { background: keyColour(key) } }),
    h('div', h('b', p.doing || cap(ACTIVITY_WORDS[actName] || actName)), h('div.sub', p.travel ? `walking, from ${app.st.places[p.travel.from]?.name || '?'} to ${app.st.places[p.travel.to]?.name || '?'}` : `at `, p.travel ? null : h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.goToPlace(p.place.id); app.showPlace(p.place.id); } } }, p.place.name))),
  );
  const thought = p.thought ? h('blockquote.thought', `“${p.thought}”`) : null;
  return h('div.person',
    head, now, thought,
    section('Their day', dayStrip(app, p)),
    section('Wants', h('div.wants', Object.entries(p.wants).map(([k, v]) => h('div.want', h('span.wl', k), bar(v / 100, { colour: v < 25 ? 'var(--neg)' : v < 50 ? 'var(--warn)' : 'var(--good)', width: 120 }), h('span.wv', fmt(v, 0)))))),
    section('Wellbeing', h('div.wb-total', h('b', fmt(p.wellbeing.total, 1)), h('span.sub', ' overall')), parts(p.wellbeing.parts)),
    section('Household', household(app, p, coin)),
    section('Work', work(app, p, coin)),
    section('Kin and friends', kin(app, p)),
    civic(app, p),
    section('Diary', h('ol.diary', p.diary.slice(0, 40).map((d) => h('li', h('span.when', app.when(d.slot)), h('span.kind.k-' + d.kind, d.kind), d.text)))),
    section('Character', prefs(p)),
  );
}

/** A day of 96 slots: engagements that fall today, gigs, and what the diary says happened, with the present marked. */
function dayStrip(app, p) {
  const W = 360, H = 46;
  const c = h('canvas.daystrip', { width: W * 2, height: H * 2, style: { width: W + 'px', height: H + 'px' } });
  const ctx = c.getContext('2d');
  ctx.scale(2, 2);
  ctx.fillStyle = '#20201e'; ctx.fillRect(0, 12, W, 18);
  const x = (slot) => (slot / 96) * W;
  const rise = app.codex.culture.rise ?? 6, sup = app.codex.culture.sup ?? 18;
  ctx.fillStyle = 'rgba(88,102,168,0.35)';
  ctx.fillRect(0, 12, x(rise * 4), 18); ctx.fillRect(x((sup + 4) * 4), 12, W - x((sup + 4) * 4), 18);
  for (const s of p.schedule) {
    if (!s.today) continue;
    ctx.fillStyle = s.kind === 'casual' ? '#8ad65a' : s.kind === 'seasonal' ? '#3fae8a' : '#4fc47a';
    const a = x(s.from), b = x(s.from + s.slots);
    if (b <= W) ctx.fillRect(a, 14, b - a, 14); else { ctx.fillRect(a, 14, W - a, 14); ctx.fillRect(0, 14, b - W, 14); }
  }
  const today = Math.floor(p.slot / 96);
  for (const g of p.gigs) { if (g.day !== today) continue; ctx.fillStyle = '#c8f07a'; ctx.fillRect(x(g.from), 14, x(g.slots), 14); }
  for (const d of p.today) { ctx.fillStyle = '#e6d25a'; ctx.fillRect(x(d.slot % 96) - 1, 8, 2, 26); }
  ctx.fillStyle = '#f0efec'; const nx = x(p.slot % 96); ctx.beginPath(); ctx.moveTo(nx - 4, 4); ctx.lineTo(nx + 4, 4); ctx.lineTo(nx, 11); ctx.fill(); ctx.fillRect(nx - 0.5, 11, 1, 20);
  ctx.fillStyle = '#8f8d86'; ctx.font = '9px system-ui'; ctx.textAlign = 'center';
  for (let hr = 0; hr <= 24; hr += 6) ctx.fillText(String(hr).padStart(2, '0'), Math.min(W - 6, Math.max(6, x(hr * 4))), 42);
  const notes = p.today.map((d) => h('li', h('span.when', hourOf(d.slot % 96)), d.text));
  const jobs = p.schedule.filter((s) => s.today).map((s) => `${hourOf(s.from)}–${hourOf((s.from + s.slots) % 96)} ${s.kind} work`);
  return h('div', c, h('div.sub', jobs.length ? `Today: ${jobs.join('; ')}.` : p.is_child ? 'A child: no engagements.' : 'No work falls today.'), notes.length ? h('ol.diary.today', notes) : null);
}

function parts(partsObj) {
  const entries = Object.entries(partsObj);
  const max = Math.max(1e-6, ...entries.map(([, v]) => Math.abs(v)));
  return h('div.parts', entries.map(([k, v]) => h('div.part', h('span.wl', k), bar(v / max, { signed: true, width: 110 }), h('span.wv', fmt(v, 1)))));
}

function household(app, p, coin) {
  const hh = p.household;
  const home = hh.home;
  return h('div',
    kv([
      ['Household', hh.name],
      ['Housing', h('span.tenure.t-' + p.tenure, TENURE[p.tenure] || p.tenure)],
      home ? ['Home', h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.goToPlace(home.place); app.showPlace(home.place); } } }, home.name), ` (${home.district})`] : null,
      ['Purse', `${fmt(hh.money)} ${coin}`], ['Wealth', `${fmt(hh.wealth)} (rank ${hh.rank})`],
      hh.deposits ? ['Deposits', fmt(hh.deposits)] : null,
      hh.guests.length ? ['Guests', `${hh.guests.length} household${hh.guests.length > 1 ? 's' : ''}`] : null,
      hh.buildings.length ? ['Owns', `${hh.buildings.length} building${hh.buildings.length > 1 ? 's' : ''}, ${hh.parcels.length} plot${hh.parcels.length > 1 ? 's' : ''}`] : null,
      hh.firms.length ? ['Shares in', `${hh.firms.length} firm${hh.firms.length > 1 ? 's' : ''}`] : null,
    ]),
    h('div.members', hh.members.map((m) => h('span.member', personLink(app, m), ` ${m.age}`))),
    hh.stock.length ? h('div.stock', hh.stock.slice(0, 12).map((s) => h('span.chip', `${s.name} ${fmt(s.quantity, 1)}`))) : null,
  );
}

function work(app, p, coin) {
  if (!p.jobs.length && !p.gigs.length) return h('p.empty', p.is_child ? 'A child.' : 'No engagements: idle, or living otherwise.');
  const rows = p.jobs.map((j) => h('li.job',
    h('div', h('a', { href: '#', on: { click: (e) => { e.preventDefault(); app.showFirm(j.firm); } } }, j.firm_name || `firm ${j.firm}`), j.owner ? h('span.badge', 'own firm') : null),
    h('div.sub', `${j.role} (${j.craft}) · ${fmt(j.wage, 2)} ${coin}/h · ${j.terms.terms || ''} · ${fmt(j.hours_per_week, 0)} h/week · since day ${j.since + 1}`)));
  const gigs = p.gigs.map((g) => h('li.job', h('div', `Gig: ${g.craft} at ${g.place_name}`), h('div.sub', `day ${g.day + 1}, ${hourOf(g.from)}, ${g.slots / 4} h, pays ${fmt(g.pay)}`)));
  const skills = p.skills.filter((s) => s.mastery > 0.05).sort((a, b) => b.mastery - a.mastery).slice(0, 6);
  return h('div', h('ul.jobs', rows, gigs), skills.length ? h('div.sub', 'Skills: ', skills.map((s) => `${s.craft} ${Math.round(s.mastery * 100)}%`).join(', ')) : null,
    h('div.sub', `Income about ${fmt(p.income.avg, 1)} ${coin} a day${p.income.unearned_avg > 0.05 ? ` (${fmt(p.income.unearned_avg, 1)} unearned)` : ''}; today so far: wages ${fmt(p.income.wage, 1)}, other ${fmt(p.income.profit + p.income.rent + p.income.interest + p.income.transfer + p.income.other, 1)}, tax ${fmt(p.income.tax, 1)} · schooling ${pct0(p.education)}`));
}
const pct0 = (x) => `${Math.round((x || 0) * 100)}%`;

function kin(app, p) {
  const rel = (label, r) => (r ? h('li', h('span.rel', label), personLink(app, r), r.alive ? '' : ' (dead)') : null);
  return h('ul.kin',
    rel('spouse', p.spouse), rel('mother', p.mother), rel('father', p.father),
    p.children.map((c) => rel(`child, ${c.age}`, c)),
    p.friends.map((f) => h('li', h('span.rel', 'friend'), personLink(app, f), ' ', bar(f.affinity, { width: 50 }))),
  );
}

function civic(app, p) {
  const bits = [];
  if (p.offices.length) bits.push(['Offices', p.offices.join(', ')]);
  if (p.bodies.length) bits.push(['Seats', p.bodies.join(', ')]);
  if (p.party) bits.push(['Party', p.party]);
  if (p.statuses.length) bits.push(['Statuses', p.statuses.join(', ')]);
  if (p.convictions) bits.push(['Convictions', String(p.convictions)]);
  if (p.protesting) bits.push(['Now', 'out in protest']);
  if (p.rebelling) bits.push(['Now', 'in revolt']);
  bits.push(['Trust in government', pct0(p.trust)]);
  const ops = p.opinions.slice(0, 8).map((o) => h('div.part', h('span.wl', o.title), bar(o.opinion, { signed: true, width: 90 })));
  return section('In public life', kv(bits), ops.length ? h('div.parts', h('div.sub', 'What they think of the laws:'), ops) : null);
}

function prefs(p) {
  const e = Object.entries(p.prefs);
  // Preferences run 0..1 about a middle of 0.5: shown as how far each leans, and which way.
  return h('div.parts', e.map(([k, v]) => h('div.part', h('span.wl', k), bar((v - 0.5) * 2, { signed: true, width: 110 }), h('span.wv', fmt(v, 2)))));
}
