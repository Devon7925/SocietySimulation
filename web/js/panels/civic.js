// The choices the player makes for the townsperson they are living as: how to
// vote, whether to stand for office, protest, rebel or leave. Anything left
// alone stays that person's own decision.
import { h, withRules } from '../util.js';
import { seg, empty } from '../ui.js';

const TRI = (yes, no) => [
  { value: true, label: yes },
  { value: false, label: no },
  { value: null, label: 'Their own choice', title: 'Leave it to them: they decide as they would without you' },
];

export function civicChoices(app) {
  const g = app.gov;
  if (!g || !g.player) return empty('The government’s records are not available just now.');
  const src = g.player.overrides || {};
  const o = {
    votes: (src.votes || []).map((v) => [v[0], v[1]]),
    stand: (src.stand || []).map((v) => [v[0], v[1]]),
    protest: src.protest ?? null, rebel: src.rebel ?? null, emigrate: src.emigrate ?? null,
  };
  const send = () => {
    const r = app.ask({ cmd: 'override', overrides: o });
    if (!r.ok) app.toast(`That choice could not be recorded: ${r.error}`, 'bad');
    app.refreshGov(true);
  };
  const row = (label, hint, control) => h('div', { class: 'choice' }, h('div', { class: 'choice-text' }, h('div', { class: 'choice-label' }, label), hint ? h('div', { class: 'choice-hint' }, hint) : null), control);
  const pairGet = (list, key) => { const f = list.find((v) => v[0] === key); return f ? f[1] : null; };
  const pairSet = (list, key, val) => {
    const i = list.findIndex((v) => v[0] === key);
    if (val == null) { if (i >= 0) list.splice(i, 1); } else if (i >= 0) list[i][1] = val; else list.push([key, val]);
  };

  const out = h('div', { class: 'choices' });
  const bills = (g.bills || []).filter((b) => b.you_may_vote);
  out.append(h('div', { class: 'sub-title', text: 'Votes' }));
  if (bills.length) {
    for (const b of bills) {
      out.append(row(b.title, `${b.kind === 'repeal' ? 'A bill to repeal this law' : 'A bill'} in ${b.jurisdiction}`,
        seg(TRI('For', 'Against'), pairGet(o.votes, b.id), (v) => { pairSet(o.votes, b.id, v); send(); }, `Vote on ${b.title}`)));
    }
  } else {
    out.append(empty('No bill is open that this person may vote on.'));
  }
  out.append(h('div', { class: 'sub-title', text: 'Standing for office' }));
  const offices = g.offices || [];
  if (offices.length) {
    for (const of of offices) {
      out.append(row(`${of.name} of ${of.jurisdiction}`, withRules(`${of.selection[0].toUpperCase()}${of.selection.slice(1)}. Held by ${of.holder ? of.holder.name : 'nobody'}.`),
        seg(TRI('Stand', 'Do not stand'), pairGet(o.stand, of.name), (v) => { pairSet(o.stand, of.name, v); send(); }, `Stand for ${of.name}`)));
    }
  } else {
    out.append(empty('There are no offices to stand for.'));
  }
  out.append(h('div', { class: 'sub-title', text: 'In the streets' }));
  out.append(row('Protest', 'Join the protest in the plaza when there is one, whatever the risk.', seg(TRI('Protest', 'Stay away'), o.protest, (v) => { o.protest = v; send(); }, 'Protest')));
  out.append(row('Rebel', 'Take part if an uprising begins.', seg(TRI('Join', 'Keep out'), o.rebel, (v) => { o.rebel = v; send(); }, 'Rebel')));
  out.append(row('Leave the town', 'Pack up and go for good.', seg(TRI('Leave', 'Stay'), o.emigrate, (v) => { o.emigrate = v; send(); }, 'Leave the town')));
  return out;
}
