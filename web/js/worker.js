// The simulation's own thread. The page never touches the wasm: it sends
// messages here and gets replies and frames back, so however long a slot takes
// to simulate, the page stays responsive.
//
// Messages from the page:
//   {type:'init', wasm}                      -> {type:'ready', pool}
//   {type:'call', id, cmd}                   -> {type:'reply', id, ok, value | error}
//   {type:'speed', daysPerSecond}            0 pauses; Infinity runs as fast as it can
//   {type:'view', rect:[x,y,w,h], follow}    what the next frames should list
//   {type:'step', id, slots}                 step now, whatever the speed -> reply
//   {type:'forecast', id, statute, due_in}   ask for a forecast and wait for it -> reply {summary, spread}
// Messages to the page:
//   {type:'frame', frame, people: Int32Array, perf}   at most ~30 a second while running
//   {type:'jobs', pending, running}                   forecasts being computed on the pool
//
// Forecasts: the world is put in hosted mode (`forecast_host`), so a forecast asked for during a step is not
// computed inline. A pool of further workers, each a fresh instance of the same module, is handed a copy of
// this instance's memory and computes the job there (`forecast_compute`); the result comes back here and is
// handed in (`forecast_deliver`). The clock waits at a job's due slot for the pool to answer (up to
// POOL_PATIENCE); a job the pool still has not answered then is computed inline by the simulation itself, so the
// pool only ever makes things faster, never different.
import { Sim } from '../sim.js';

let sim = null;
let speed = 0;               // days per second
let view = null;             // [x, y, w, h]
let follow = null;
let running = false;
let budget = 0;              // slots owed to the clock
let lastTick = 0;
let lastFrameAt = 0;
let lastFrame = null;
const perf = { slotMs: 0, dayMs: 0, dayStart: 0, daySlots: 0, frameMs: 0, slotsPerSec: 0, rateWindow: [] };

// ---------------------------------------------------------------- the pool
const pool = [];
const dispatched = new Set();
const gaveUp = new Set(); // jobs the pool could not compute: left to the simulation, at their due slot
const dueOf = new Map();  // dispatched job -> the slot its result is wanted by
const POOL_PATIENCE = 30000;
let curSlot = 0;
let waitingSince = 0;
let poolSize = 1;

function startPool(n) {
  poolSize = n;
  for (let i = 0; i < n; i++) {
    const wk = new Worker(new URL('./forecast-worker.js', import.meta.url), { type: 'module' });
    const slot = { wk, busy: false };
    wk.onmessage = (e) => onPoolMessage(slot, e.data);
    wk.onerror = (e) => { slot.busy = false; post({ type: 'log', level: 'warn', text: `forecast worker failed: ${e.message || e}` }); };
    pool.push(slot);
  }
}

function onPoolMessage(slot, m) {
  if (m.type === 'result') {
    dispatched.delete(m.job);
    dueOf.delete(m.job);
    if (m.forecast) {
      // A job may meanwhile have been computed inline (it fell due first); deliver says so, and nothing is lost.
      sim.raw({ cmd: 'forecast_deliver', job: m.job, forecast: m.forecast });
    }
  } else if (m.type === 'done') {
    slot.busy = false;
    for (const j of m.failed || []) { dispatched.delete(j); dueOf.delete(j); gaveUp.add(j); }
    postJobs();
    dispatchJobs();
  }
}

/** Hand any jobs nobody is computing to an idle pool worker, with a copy of the world as it now stands. */
function dispatchJobs() {
  if (!pool.length || !sim) return;
  const idle = pool.find((s) => !s.busy);
  if (!idle) return;
  const pend = sim.raw({ cmd: 'forecast_pending' });
  if (!pend.ok) return;
  const jobs = pend.jobs.filter((j) => !dispatched.has(j[0]) && !gaveUp.has(j[0])).map((j) => { if (j[2] != null) dueOf.set(j[0], j[2]); return j[0]; });
  if (!jobs.length) return;
  // One worker takes a batch: copying the memory is the costly part, so share it among the jobs of the moment.
  const batch = jobs.slice(0, Math.max(1, Math.ceil(jobs.length / pool.filter((s) => !s.busy).length)));
  for (const j of batch) dispatched.add(j);
  idle.busy = true;
  const memory = sim.snapshot();
  idle.wk.postMessage({ type: 'compute', module: sim.module, memory, jobs: batch }, [memory]);
  postJobs();
}

function postJobs() {
  post({ type: 'jobs', running: dispatched.size, busy: pool.filter((s) => s.busy).length, pool: pool.length });
}

// ---------------------------------------------------------------- frames
function post(m, transfer) { self.postMessage(m, transfer || []); }

function sendFrame() {
  const t0 = performance.now();
  const cmd = { cmd: 'frame', bin: true };
  if (view) cmd.view = view.map((v) => Math.round(v));
  if (follow != null) cmd.follow = follow;
  const f = sim.raw(cmd);
  if (!f.ok) return;
  const people = sim.bin();
  perf.frameMs = performance.now() - t0;
  lastFrame = f;
  curSlot = f.slot;
  lastFrameAt = performance.now();
  post({ type: 'frame', frame: f, people, perf: { slotMs: perf.slotMs, dayMs: perf.dayMs, frameMs: perf.frameMs, slotsPerSec: perf.slotsPerSec, speed } }, [people.buffer]);
}

function stepOne() {
  const t0 = performance.now();
  const r = sim.raw({ cmd: 'step', slots: 1 });
  const dt = performance.now() - t0;
  perf.slotMs = perf.slotMs ? perf.slotMs * 0.9 + dt * 0.1 : dt;
  perf.daySlots += dt;
  const now = performance.now();
  perf.rateWindow.push(now);
  while (perf.rateWindow.length && now - perf.rateWindow[0] > 2000) perf.rateWindow.shift();
  perf.slotsPerSec = perf.rateWindow.length / 2;
  if (!r.ok) { post({ type: 'log', level: 'error', text: r.error }); return null; }
  curSlot = r.slot;
  if (r.slot % 96 === 0) { perf.dayMs = perf.daySlots; perf.daySlots = 0; }
  if (r.forecasts_pending > 0) dispatchJobs();
  return r;
}

// A yield that does not wait the 4 ms a nested setTimeout does.
const channel = new MessageChannel();
const waiters = [];
channel.port1.onmessage = () => { const w = waiters.shift(); if (w) w(); };
const yieldNow = () => new Promise((r) => { waiters.push(r); channel.port2.postMessage(0); });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** True while a job on the pool falls due with the next step: the clock waits for its answer rather than have the
 * simulation compute it a second time inline. After POOL_PATIENCE the job is left to the simulation. */
function poolOwesNext() {
  let owed = false;
  for (const [job, due] of dueOf) if (dispatched.has(job) && curSlot + 1 >= due) owed = true;
  if (!owed) { waitingSince = 0; return false; }
  const now = performance.now();
  if (!waitingSince) waitingSince = now;
  if (now - waitingSince < POOL_PATIENCE) return true;
  for (const [job, due] of dueOf) if (curSlot + 1 >= due) { gaveUp.add(job); dueOf.delete(job); }
  waitingSince = 0;
  return false;
}

async function loop() {
  if (running) return;
  running = true;
  lastTick = performance.now();
  budget = 0;
  while (speed > 0 && sim) {
    const now = performance.now();
    const rate = speed * 96; // slots a second
    budget = Math.min(budget + ((now - lastTick) / 1000) * rate, Math.max(2, rate / 10));
    lastTick = now;
    if (poolOwesNext()) {
      if (now - lastFrameAt > 100) sendFrame();
      await sleep(3);
    } else if (budget >= 1 || !isFinite(rate)) {
      budget -= 1;
      if (!stepOne()) { speed = 0; break; }
      if (now - lastFrameAt > 33) sendFrame();
      await yieldNow();
    } else {
      if (now - lastFrameAt > 100) sendFrame();
      await sleep(Math.max(1, Math.min(30, ((1 - budget) / rate) * 1000)));
    }
  }
  running = false;
  if (sim) sendFrame();
}

// ---------------------------------------------------------------- forecasts for the player
async function forecast(statute, dueIn) {
  const req = sim.raw({ cmd: 'forecast', statute, due_in: dueIn });
  if (!req.ok) throw new Error(req.error);
  const job = req.job;
  dispatchJobs();
  // Wait for the pool (or for the town to reach the due slot on its own, if it is running).
  const t0 = performance.now();
  for (;;) {
    const r = sim.raw({ cmd: 'forecast_result', job });
    if (r.ok && r.ready) return { job, ...r };
    const pending = sim.raw({ cmd: 'forecast_pending' }).jobs.some((j) => j[0] === job);
    if ((!pending || performance.now() - t0 > 120000) && speed === 0 && !poolOwesNext()) {
      // Answered (or the pool is too slow): walk the clock to the due slot; a job still unanswered then is computed inline.
      const frame = stepOne();
      if (!frame) throw new Error('the town could not go on');
      sendFrame();
      continue;
    }
    await sleep(150);
  }
}

// ---------------------------------------------------------------- messages
self.onmessage = async (e) => {
  const m = e.data;
  try {
    switch (m.type) {
      case 'init': {
        sim = await Sim.load(new URL(m.wasm, self.location.href));
        const cores = (self.navigator && navigator.hardwareConcurrency) || 2;
        startPool(m.pool != null ? m.pool : Math.max(1, Math.min(3, cores - 2)));
        post({ type: 'ready', pool: pool.length });
        break;
      }
      case 'call': {
        const t0 = performance.now();
        const r = sim ? sim.raw(m.cmd) : { ok: false, error: 'the simulation is not loaded' };
        const ms = performance.now() - t0;
        if (r.ok && (m.cmd.cmd === 'new' || m.cmd.cmd === 'load')) {
          sim.raw({ cmd: 'forecast_host', on: pool.length > 0 });
          dispatched.clear(); dueOf.clear(); gaveUp.clear();
          curSlot = r.slot ?? 0;
        }
        post({ type: 'reply', id: m.id, ok: r.ok, value: r.ok ? r : undefined, error: r.ok ? undefined : r.error, ms });
        if (r.ok && m.cmd.cmd !== 'frame' && /^(new|load|step|propose|repeal|assent|possess|possess_random|appoint|confer|direct|settings)$/.test(m.cmd.cmd)) sendFrame();
        break;
      }
      case 'speed':
        speed = m.daysPerSecond;
        if (speed > 0) loop();
        else if (sim && lastFrame) sendFrame();
        break;
      case 'view':
        view = m.rect;
        follow = m.follow ?? null;
        if (!running && sim && lastFrame) sendFrame();
        break;
      case 'step': {
        const t0 = performance.now();
        let r = null;
        for (let i = 0; i < m.slots; i++) {
          while (poolOwesNext()) await sleep(3);
          r = stepOne(); if (!r) break; if (i % 8 === 7) await yieldNow();
        }
        sendFrame();
        post({ type: 'reply', id: m.id, ok: !!r, value: r, ms: performance.now() - t0 });
        break;
      }
      case 'forecast': {
        const t0 = performance.now();
        const r = await forecast(m.statute, m.due_in ?? 2);
        post({ type: 'reply', id: m.id, ok: true, value: r, ms: performance.now() - t0 });
        break;
      }
    }
  } catch (err) {
    if (m.id != null) post({ type: 'reply', id: m.id, ok: false, error: String(err && err.message || err) });
    else post({ type: 'log', level: 'error', text: String(err && err.message || err) });
  }
};
