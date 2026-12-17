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
  // IMPORTANT: keys[i] controls obs.tanks[i] (list index, NOT tank.id).
  step(keys) {
    this._with(Uint8Array.from(keys, k => k & 31), (p, n) => this.e.sim_step(p, n));
    return this._out();
  }
  step_n(keys, ticks) {
    this._with(Uint8Array.from(keys, k => k & 31), (p, n) => this.e.sim_step_n(p, n, ticks));
    return this._out();
  }
  state() { this.e.sim_state_json(); return this._out(); }
  // Preview one normal bullet with the tanks standing still. ticks_left is the bullet's
  // remaining life from the observation (250 = fired this tick): the preview stops when it
  // runs out, and only a 250 bullet spares its owner. `points` is capped at 64 vertices.
  trace_bullet(x, y, vx, vy, owner = -1, max_ticks = 120, ticks_left = 250) {
    if (ticks_left === 250) {
      this.e.sim_trace_bullet(x, y, vx, vy, owner, max_ticks);
    } else {
      if (!this.e.sim_trace_bullet_aged) throw new Error('this sim.wasm has no sim_trace_bullet_aged (needs sim_abi_version 3)');
      this.e.sim_trace_bullet_aged(x, y, vx, vy, owner, max_ticks, ticks_left);
    }
    return this._out();
  }
  // Lightweight variant of trace_bullet: omits `points` for fast multi-angle sweeps.
  trace_bullet_hit(x, y, vx, vy, owner = -1, max_ticks = 120, ticks_left = 250) {
    if (ticks_left === 250 && this.e.sim_trace_bullet_hit) {
      this.e.sim_trace_bullet_hit(x, y, vx, vy, owner, max_ticks);
      return this._out();
    }
    if (ticks_left !== 250 && this.e.sim_trace_bullet_aged_hit) {
      this.e.sim_trace_bullet_aged_hit(x, y, vx, vy, owner, max_ticks, ticks_left);
      return this._out();
    }
    return this.trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left);
  }
  // Try several key plans from the loaded state without changing it. plans[i][tick] is a row
  // of key bytes indexed by obs.tanks list order (NOT tank.id); `watch` is a tank.id.
  probe(plans, watch = -1) {
    if (!this.e.sim_probe) throw new Error('this sim.wasm has no sim_probe (needs sim_abi_version 2)');
    const ticks = plans.length ? plans[0].length : 0;
    if (!ticks || plans.some(p => p.length !== ticks)) {
      throw new Error('probe needs at least one plan, all with the same number of ticks');
    }
    const stride = Math.max(1, ...plans.flatMap(p => p.map(row => row.length)));
    const raw = new Uint8Array(plans.length * ticks * stride);
    let i = 0;
    for (const plan of plans) for (const row of plan) {
      row.forEach((k, j) => { raw[i + j] = k & 31; });
      i += stride;
    }
    this._with(raw, (p, n) => this.e.sim_probe(p, n, stride, ticks, watch));
    const out = this._out();
    if (!out.ok) throw new Error('sim_probe failed: ' + JSON.stringify(out));
    return out.results;
  }
}
module.exports = { SimClient };
