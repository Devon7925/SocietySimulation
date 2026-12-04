// Thin wrapper around the simulation's WebAssembly module. Works in a browser
// page, in a Web Worker and in Node. The module speaks JSON:
// sim.call({ cmd: 'step', slots: 4 }). A `frame` asked with `bin: true` leaves
// the people in a flat Int32Array, read with sim.bin().

const enc = new TextEncoder();
const dec = new TextDecoder();

export class Sim {
  constructor(instance, module = null) {
    this.x = instance.exports;
    this.module = module;
  }

  /** Load from a URL (browser, worker) or from bytes (Node), or from a compiled WebAssembly.Module. */
  static async load(source) {
    if (source instanceof WebAssembly.Module) {
      return new Sim(await WebAssembly.instantiate(source, {}), source);
    }
    let bytes = source;
    if (typeof source === 'string' || source instanceof URL) {
      const res = await fetch(source);
      if (!res.ok) throw new Error(`could not fetch the simulation (${res.status})`);
      bytes = await res.arrayBuffer();
    }
    const { instance, module } = await WebAssembly.instantiate(bytes, {});
    return new Sim(instance, module);
  }

  /** Send one command; returns the parsed reply. Throws if the simulation reports an error. */
  call(command) {
    const reply = this.raw(command);
    if (!reply.ok) throw new Error(reply.error || 'simulation error');
    return reply;
  }

  /** Like call(), but returns { ok: false, error } instead of throwing. */
  raw(command) {
    return JSON.parse(this.text(JSON.stringify(command)));
  }

  /** Send a command already in JSON text and get the reply as text (no parsing). */
  text(json) {
    const bytes = enc.encode(json);
    const ptr = this.x.alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
    this.x.call(ptr, bytes.length);
    this.x.dealloc(ptr, bytes.length);
    return dec.decode(new Uint8Array(this.x.memory.buffer, this.x.out_ptr(), this.x.out_len()));
  }

  /** The people of the last `frame {bin: true}`: a copy, eight numbers a person. */
  bin() {
    if (!this.x.bin_ptr) return new Int32Array(0);
    const n = this.x.bin_len();
    return new Int32Array(this.x.memory.buffer, this.x.bin_ptr(), n).slice();
  }

  /** A copy of the whole of the module's memory: the world as it stands, for a second instance to take up. */
  snapshot() {
    return this.x.memory.buffer.slice(0);
  }

  /**
   * Make this instance's memory a copy of another's (see snapshot()). Only between calls, and only for
   * instances of the same module: the world, its allocator and every static then stand as they stood there.
   */
  restore(buffer) {
    const mem = this.x.memory;
    const need = buffer.byteLength - mem.buffer.byteLength;
    if (need > 0) mem.grow(Math.ceil(need / 65536));
    new Uint8Array(mem.buffer).set(new Uint8Array(buffer));
  }
}
