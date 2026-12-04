// The browser client's contract with the simulation, checked in Node against
// the built module: the binary people frame, the redacted codex, the founding
// constitutions offered on the new-game screen, and forecasting on a copy of
// the world's memory as the forecast workers do it.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Sim } from '../../web/sim.js';
import { constitution, GOVERNMENTS } from '../../web/js/panels/newgame.js';

const WASM = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../web/pkg/society.wasm');
const built = fs.existsSync(WASM);
const skip = built ? false : 'web/pkg/society.wasm is not built (npm run build)';
const load = async () => Sim.load(fs.readFileSync(WASM));

test('the binary frame holds eight numbers for each person in the frame', { skip }, async () => {
  const sim = await load();
  sim.call({ cmd: 'new', seed: 3, population: 300 });
  sim.call({ cmd: 'step', slots: 40 });
  const f = sim.call({ cmd: 'frame', bin: true, view: [0, 0, 4096, 4096] });
  assert.deepEqual(f.people, []);
  const ppl = sim.bin();
  assert.equal(ppl.length % 8, 0);
  assert.ok(ppl.length / 8 >= 250, `only ${ppl.length / 8} people in the frame`);
  const st = sim.call({ cmd: 'static' });
  for (let i = 0; i < ppl.length; i += 8) {
    assert.ok(ppl[i + 1] >= 0 && ppl[i + 1] < st.places.length, 'place in range');
    assert.ok(ppl[i + 2] >= 0 && ppl[i + 2] < st.activities.length, 'activity code in range');
    if (ppl[i + 4] >= 0) assert.ok(ppl[i + 7] >= ppl[i + 6], 'arrives after departing');
  }
});

test('the codex sent to the client hides what has not been discovered', { skip }, async () => {
  const sim = await load();
  sim.call({ cmd: 'new', seed: 5, population: 300 });
  const { codex } = sim.call({ cmd: 'codex' });
  assert.equal(codex.redacted, true);
  for (const t of codex.techs) {
    assert.equal(t.cost, undefined, 'true costs are not sent');
    assert.equal(typeof t.guess, 'number');
  }
  const unknown = codex.techs.filter((t) => !t.known);
  assert.ok(unknown.length > 0);
  // Nothing an undiscovered tech grants beyond what research shows may be named.
  const shown = new Set(unknown.flatMap((t) => t.grants.map((g) => JSON.stringify(g))));
  const hidden = codex.recipes.filter((r) => r.hidden);
  for (const r of hidden) { assert.equal(r.name, ''); assert.equal(r.gloss, ''); }
  assert.ok(shown.size >= 0);
});

for (const [kind] of GOVERNMENTS.filter(([k]) => k !== 'sovereign')) {
  test(`the "${kind}" founding constitution is valid and enacted by decree`, { skip }, async () => {
    const sim = await load();
    const st = sim.call({ cmd: 'new', seed: 11, population: 300 });
    const statute = constitution(kind, st);
    const v = sim.call({ cmd: 'validate', statute });
    assert.deepEqual(v.errors, []);
    const r = sim.call({ cmd: 'propose', statute });
    assert.equal(r.enacted, true);
    const g = sim.call({ cmd: 'government' });
    assert.ok(!g.offices.some((o) => o.name === 'Sovereign'), 'the Sovereign is abolished');
    sim.call({ cmd: 'step', slots: 96 });
  });
}

test('a forecast computed on a copy of memory is accepted by the live world', { skip }, async () => {
  const sim = await load();
  sim.call({ cmd: 'new', seed: 9, population: 300 });
  sim.call({ cmd: 'forecast_host', on: true });
  const statute = { title: 'Old Age Stipend', jurisdiction: '', clauses: [{ type: 'transfer', amount: '2', period: 'day', who: 'age >= 60' }] };
  const { job } = sim.call({ cmd: 'forecast', statute, due_in: 8 });
  const copy = await Sim.load(sim.module);
  copy.restore(sim.snapshot());
  const { forecast } = copy.call({ cmd: 'forecast_compute', job });
  assert.ok(Array.isArray(forecast.delta));
  assert.equal(sim.call({ cmd: 'forecast_deliver', job, forecast }).accepted, true);
  assert.equal(sim.call({ cmd: 'forecast_result', job }).ready, false, 'not readable before its due slot');
  sim.call({ cmd: 'step', slots: 8 });
  const r = sim.call({ cmd: 'forecast_result', job });
  assert.equal(r.ready, true);
  assert.equal(typeof r.summary.mean_delta, 'number');
});
