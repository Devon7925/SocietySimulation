// One forecaster of the pool (see worker.js). Each batch arrives with the
// compiled module and a copy of the simulation's memory: a fresh instance takes
// that memory up, and so stands exactly where the town stood, snapshot of the
// moment each job is as of included. It computes the jobs and sends each answer
// back; the instance is then dropped.
import { Sim } from '../sim.js';

self.onmessage = async (e) => {
  const m = e.data;
  if (m.type !== 'compute') return;
  const failed = [];
  let sim = null;
  try {
    sim = await Sim.load(m.module);
    sim.restore(m.memory);
  } catch (err) {
    self.postMessage({ type: 'done', failed: m.jobs, error: String(err) });
    return;
  }
  for (const job of m.jobs) {
    const t0 = performance.now();
    const r = sim.raw({ cmd: 'forecast_compute', job });
    if (r.ok) self.postMessage({ type: 'result', job, forecast: r.forecast, ms: performance.now() - t0 });
    else failed.push(job);
  }
  sim = null;
  self.postMessage({ type: 'done', failed });
};
