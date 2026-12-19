'use strict';
// Wrapper around sdk/sim.wasm (via sim_client.js) tailored to this bot.
// - real world instance: probe / step for collision and hit prediction
// - wall-only instance: trace_bullet with all tanks dead -> pure bullet bounce path
const path = require('node:path');
const { SimClient } = require('./sim_client.js');

const BULLET_SPEED = 4.5; // units/tick (world = units * S/50)
const FWD_SPEED = 4.0;
const REV_SPEED = 2.5;
const KEY = { F: 1, B: 2, L: 4, R: 8, FIRE: 16 };

class SimWrap {
  constructor(wasmPath) {
    const w = wasmPath || path.join(__dirname, 'sim.wasm');
    this.sim = new SimClient(w);
    this.wall = new SimClient(w);
    this.loadedTick = null; // tick currently loaded in this.sim, null if advanced
    this.wallTick = null;
    this.realRound = null;
  }

  _loadReal(obs) {
    this.sim.load_obs(obs);
    this.loadedTick = obs.tick;
    this.realRound = obs.round;
  }

  _ensureWall(obs) {
    const key = obs.round + ':' + obs.tick;
    if (this.wallTick !== key) {
      const w = {
        maze: obs.maze,
        tanks: obs.tanks.map(t => ({ id: t.id, x: t.x, y: t.y, angle: t.angle, alive: false, weapon: t.weapon || 'bullet', equipment: null, live_bullets: 0, mines_left: 0, control_locked: false })),
        bullets: [], projectiles: [], mines: [], lasers: [], death_rays: [], crates: [],
        phase: 'playing', round: obs.round,
      };
      this.wall.load_obs(w);
      this.wallTick = key;
    }
  }

  // pure wall-bounce trace from a bullet spawn point (muzzle). points: [start, bounce..., end]
  trace(obs, x, y, vx, vy, maxTicks, owner = -1) {
    this._ensureWall(obs);
    return this.wall.trace_bullet(x, y, vx, vy, owner, maxTicks);
  }

  // Run probe on the real world from obs (auto-loads current state; probe itself does not mutate).
  probe(obs, plans, watch = -1) {
    if (this.loadedTick !== obs.tick || this.realRound !== obs.round) this._loadReal(obs);
    return this.sim.probe(plans, watch);
  }

  // Execute a plan from obs state (advances the sim world), returns final state.
  rollout(obs, rows) {
    this._loadReal(obs);
    let st = null;
    for (const row of rows) st = this.sim.step(row);
    this.loadedTick = null;
    return st;
  }

  // Predict tank trajectories for given key bytes over `ticks` ticks, one per hypothesis.
  // Returns array over hypotheses of [{x,y,angle,alive} per tick 1..ticks].
  // Raw fast path: single load_obs + save/restore slot + reused input buffer + tanks-only JSON parse.
  predict(obs, hyps, ticks, myKeys = null) {
    const e = this.sim.e;
    const n = obs.tanks.length;
    if (!this._inPtr) this._inPtr = e.sim_alloc(32) >>> 0;
    const inPtr = this._inPtr;
    this.sim.load_obs(obs);
    this.sim.save_slot(0);
    this.loadedTick = null;
    const out = [];
    const row = new Uint8Array(32);
    for (const hyp of hyps) {
      e.sim_restore_slot(0);
      row.fill(0);
      row[hyp.id] = hyp.key & 31;
      new Uint8Array(e.memory.buffer, inPtr, n).set(row.subarray(0, n));
      const traj = [];
      for (let t = 0; t < ticks; t++) {
        e.sim_step(inPtr, n);
        const l = e.sim_out_len() >>> 0;
        const s = Buffer.from(e.memory.buffer, e.sim_out_ptr() >>> 0, l).toString('utf8');
        const b = s.indexOf('"tanks":[') + 8;
        const end = s.indexOf(']', b);
        const tanks = JSON.parse(s.slice(b, end + 1));
        let tk = null;
        for (let z = 0; z < tanks.length; z++) if (tanks[z].id === hyp.id) { tk = tanks[z]; break; }
        traj.push(tk ? { x: tk.x, y: tk.y, angle: tk.angle, alive: tk.alive } : { x: -1e9, y: -1e9, angle: 0, alive: false });
      }
      out.push(traj);
    }
    this.loadedTick = null;
    return out;
  }
}

module.exports = { SimWrap, KEY, BULLET_SPEED, FWD_SPEED, REV_SPEED };
