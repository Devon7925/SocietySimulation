// The clerk's conversation is rebuilt from the browser's record on every
// request; these checks pin down the shape the API requires.
import test from 'node:test';
import assert from 'node:assert/strict';
import { buildMessages } from '../drafter.js';

const draft = (id) => ({ type: 'tool_use', id, name: 'submit_statute', input: { statute: { title: 'x', clauses: [] } } });

test('the first user turn carries the town snapshot', () => {
  const m = buildMessages([{ role: 'user', text: 'Ban ale.' }], 'SNAPSHOT');
  assert.equal(m.length, 1);
  assert.equal(m[0].role, 'user');
  assert.match(m[0].content[0].text, /<town_snapshot>\nSNAPSHOT/);
  assert.equal(m[0].content[1].text, 'Ban ale.');
});

test('a draft awaiting its verdict is answered with a tool result alone', () => {
  const m = buildMessages([
    { role: 'user', text: 'Ban ale.' },
    { role: 'assistant', raw: [{ type: 'text', text: 'Here.' }, draft('t1')], verdict: 'Rejected: unknown variable.' },
  ], 'S');
  assert.deepEqual(m.map((x) => x.role), ['user', 'assistant', 'user']);
  assert.deepEqual(m[2].content, [{ type: 'tool_result', tool_use_id: 't1', content: 'Rejected: unknown variable.' }]);
});

test('the verdict opens the next user turn, before the player\'s words', () => {
  const m = buildMessages([
    { role: 'user', text: 'Ban ale.' },
    { role: 'assistant', raw: [draft('t1')], verdict: 'Accepted.' },
    { role: 'user', text: 'Make the fine 10.' },
  ], 'S');
  assert.deepEqual(m[2].content.map((b) => b.type), ['tool_result', 'text']);
  assert.equal(m[2].content[1].text, 'Make the fine 10.');
});

test('assistant turns are replayed exactly as the model produced them', () => {
  const raw = [{ type: 'thinking', thinking: '', signature: 'sig' }, { type: 'text', text: 'A question first: which ward?' }];
  const m = buildMessages([{ role: 'user', text: 'Tax the east.' }, { role: 'assistant', raw }, { role: 'user', text: 'Eastmarket.' }], 'S');
  assert.equal(m[1].content, raw);
  assert.deepEqual(m[2].content.map((b) => b.type), ['text']);
  // The snapshot is sent once, not with every turn.
  assert.ok(!m[2].content[0].text.includes('town_snapshot'));
});
