// The page's side of the message protocol with the simulation's worker (see worker.js).
export class SimClient {
  constructor() {
    this.worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
    this.next = 1;
    this.waiting = new Map();
    this.onFrame = null;
    this.onJobs = null;
    this.onLog = null;
    this.ready = new Promise((resolve, reject) => { this._ready = resolve; this._fail = reject; });
    this.worker.onmessage = (e) => this.receive(e.data);
    this.worker.onerror = (e) => { this._fail(new Error(e.message || 'the simulation worker failed')); if (this.onLog) this.onLog({ level: 'error', text: e.message }); };
  }

  init(wasm, pool) { this.worker.postMessage({ type: 'init', wasm, pool }); return this.ready; }

  receive(m) {
    switch (m.type) {
      case 'ready': this.pool = m.pool; this._ready(m); break;
      case 'reply': {
        const w = this.waiting.get(m.id);
        if (!w) return;
        this.waiting.delete(m.id);
        if (m.ok) w.resolve(m.value); else w.reject(new Error(m.error || 'simulation error'));
        break;
      }
      case 'frame': if (this.onFrame) this.onFrame(m.frame, m.people, m.perf); break;
      case 'jobs': if (this.onJobs) this.onJobs(m); break;
      case 'log': if (this.onLog) this.onLog(m); break;
    }
  }

  request(msg) {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.worker.postMessage({ ...msg, id });
    });
  }

  /** Run one simulation command: resolves with its reply, rejects with its error. */
  call(cmd) { return this.request({ type: 'call', cmd }); }
  /** Like call(), but resolves with null instead of rejecting. */
  async try(cmd) { try { return await this.call(cmd); } catch { return null; } }
  step(slots) { return this.request({ type: 'step', slots }); }
  forecast(statute, dueIn = 2) { return this.request({ type: 'forecast', statute, due_in: dueIn }); }
  setSpeed(daysPerSecond) { this.worker.postMessage({ type: 'speed', daysPerSecond }); }
  setView(rect, follow) { this.worker.postMessage({ type: 'view', rect, follow }); }
}
