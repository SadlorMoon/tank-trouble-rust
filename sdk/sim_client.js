'use strict';
// Synchronous, instance-local Node wrapper for the same sim.wasm C ABI as sim_client.py.
// No npm dependencies. Construct once, then reuse for multiple observations.
const fs = require('node:fs');
const path = require('node:path');

class SimClient {
  constructor(wasm = path.join(__dirname, 'sim.wasm')) {
    const module = new WebAssembly.Module(fs.readFileSync(wasm));
    this.e = new WebAssembly.Instance(module, {}).exports;
  }
  _out() {
    const n = this.e.sim_out_len() >>> 0;
    if (!n) return {};
    // Take a fresh view AFTER the call: the module may have grown its memory.
    return JSON.parse(Buffer.from(this.e.memory.buffer, this.e.sim_out_ptr() >>> 0, n).toString('utf8'));
  }
  _with(bytes, fn) {
    const n = bytes.byteLength;
    const p = n ? this.e.sim_alloc(n) >>> 0 : 0;
    try {
      if (n) new Uint8Array(this.e.memory.buffer, p, n).set(bytes);
      return fn(p, n);
    } finally {
      if (n) this.e.sim_dealloc(p, n);
    }
  }
  rules() { this.e.sim_rules_json(); return this._out(); }
  // The ABI consumes phase + phase_ticks_left together, without JS re-counting ticks.
  load_obs(obs) {
    const data = obs instanceof Uint8Array ? obs : Buffer.from(typeof obs === 'string' ? obs : JSON.stringify(obs), 'utf8');
    const ok = this._with(data, (p, n) => this.e.sim_load_obs(p, n));
    const out = this._out();
    if (ok !== 1) throw new Error('sim_load_obs failed: ' + JSON.stringify(out));
    return out;
  }
  save_slot(slot) { return this.e.sim_save_slot(slot) === 1; }
  restore_slot(slot) { return this.e.sim_restore_slot(slot) === 1; }
  step(keys) {
    this._with(Uint8Array.from(keys, k => k & 31), (p, n) => this.e.sim_step(p, n));
    return this._out();
  }
  step_n(keys, ticks) {
    this._with(Uint8Array.from(keys, k => k & 31), (p, n) => this.e.sim_step_n(p, n, ticks));
    return this._out();
  }
  state() { this.e.sim_state_json(); return this._out(); }
  trace_bullet(x, y, vx, vy, owner = -1, max_ticks = 120) {
    this.e.sim_trace_bullet(x, y, vx, vy, owner, max_ticks);
    return this._out();
  }
}
module.exports = { SimClient };
