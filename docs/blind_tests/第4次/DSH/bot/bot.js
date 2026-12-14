'use strict';
// Tide bot entry point: JSON-Lines protocol v1 over stdin/stdout.
const readline = require('node:readline');
const path = require('node:path');
const { SimWrap } = require('./simwrap.js');
const { Brain } = require('./brain.js');

const sim = new SimWrap(path.join(__dirname, 'sim.wasm'));
const brain = new Brain(sim, { timing: !!process.env.TIDE_DEBUG_FILE });

// optional modules (present in the snapshot)
try { const { Items } = require('./items.js'); brain.items = new Items(brain); } catch (e) { /* optional */ }
try {
  const { Team } = require('./team.js');
  const team = new Team(brain);
  brain.team = team;
  brain.sayFn = (obs, action, res) => team.say(obs, res);
} catch (e) { /* optional */ }

// ---------- warmup during the 500 ms pre-roll ----------
// Compiles hot JS paths and wasm calls so tick 0 fits the 25 ms budget.
function makeFakeObs(variant) {
  const S = 65.0;
  const walls = [];
  for (let c = 0; c < 4; c++) walls.push([c * S, 0, (c + 1) * S, 0], [c * S, 4 * S, (c + 1) * S, 4 * S]);
  for (let r = 0; r < 4; r++) walls.push([0, r * S, 0, (r + 1) * S], [4 * S, r * S, 4 * S, (r + 1) * S]);
  for (let r = 0; r < 4; r++) walls.push([S, (r + 1) * S, 2 * S, (r + 1) * S]);
  const obs = {
    protocol: 1, type: 'tick', tick: 60 + variant, round: 1, phase: 'playing',
    mode: variant === 1 ? 'brawl' : 'classic', my_id: 0, team_2v2: false,
    maze: { width: 4, height: 4, scale: S, wall_thickness: 6, walls },
    me: {
      id: 0, x: 1.5 * S, y: 1.5 * S, angle: 90, alive: true, score: 0, weapon: 'bullet',
      mines_left: 0, live_bullets: variant === 1 ? 1 : 0, max_bullets: 5, control_locked: false,
      trigger_latched: false, tank_scale: 0.55 * S / 100 * 100 / S, equipment: null,
      gatling: { active: false, spinning: false, warmup_left: 0, shots_left: 0 },
      my_frag: null, my_rc_missile: null, my_aimer: null, my_death_ray: null,
    },
    tanks: [
      { id: 0, x: 1.5 * S, y: 1.5 * S, angle: 90, alive: true, score: 0, weapon: 'bullet', mines_left: 0, live_bullets: variant === 1 ? 1 : 0, control_locked: false, equipment: null },
      { id: 1, x: 2.5 * S, y: 2.5 * S, angle: 270, alive: true, score: 0, weapon: 'bullet', mines_left: 0, live_bullets: 0, control_locked: false, equipment: null },
    ],
    bullets: [], projectiles: [], crates: [], aimers: [], lasers: [], death_rays: [], mines: [], equipment: [], events: [], team_msgs: [],
  };
  if (variant === 1) {
    obs.bullets = [{ owner: 1, x: 2.5 * S, y: 1.2 * S, vx: 0, vy: 4.4, ticks_left: 240 }];
    obs.crates = [{ x: 3.5 * S, y: 0.5 * S, weapon: 'laser', equip: null, landed: true }];
  }
  if (variant === 2) {
    // 2v2 team warmup: both enemies aimed at us (fire + otherFire scenarios), a teammate
    // row, and an incoming bullet, so team plan / aim probe / dodge probe are JIT-warm at tick 0.
    obs.team_2v2 = true;
    obs.me.team = 0; obs.me.angle = 135;
    const mk = (id, x, y, angle, team) => ({ id, x, y, angle, alive: true, score: 0, weapon: 'bullet', mines_left: 0, live_bullets: 0, control_locked: false, equipment: null, team, max_bullets: 5 });
    obs.tanks = [mk(0, 1.5 * S, 1.5 * S, 135, 0), mk(1, 2.5 * S, 1.5 * S, 90, 0), mk(2, 2.5 * S, 2.5 * S, 315, 1), mk(3, 3.5 * S, 1.5 * S, 270, 1)];
    obs.bullets = [{ owner: 2, x: 2.5 * S, y: 2.5 * S, vx: -3.1, vy: -3.1, ticks_left: 240 }];
  }
  return obs;
}
try {
  const warm = [makeFakeObs(0), makeFakeObs(1), makeFakeObs(2)];
  for (let i = 0; i < 24; i++) {
    for (const w of warm) {
      try { brain.decide(JSON.parse(JSON.stringify(w))); } catch (e) { /* warmup */ }
    }
  }
  brain.reset(); // do not leak warmup prev/round/maze state into the real first tick
  if (brain.team && brain.team.reset) brain.team.reset(); // nor team-chat commitment state
} catch (e) { /* ignore */ }

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line || !line.trim()) return;
  let obs;
  try { obs = JSON.parse(line); } catch (e) { return; }
  if (obs.type === 'end') {
    try { process.exit(0); } catch (e) { /* ignore */ }
    return;
  }
  let res;
  const t0 = process.hrtime.bigint();
  try {
    res = brain.decide(obs);
  } catch (e) {
    try { console.error('decide error:', e && e.stack ? e.stack : String(e)); } catch (e2) { /* ignore */ }
    res = {
      round: obs.round, tick: obs.tick, forward: false, backward: false,
      left: false, right: false, fire: false, thought: '待机',
    };
  }
  res.round = obs.round;
  res.tick = obs.tick;
  if (process.env.TIDE_DEBUG_FILE) {
    try {
      const ms = Number(process.hrtime.bigint() - t0) / 1e6;
      const prof = brain.prof ? Object.entries(brain.prof).map(([k, v]) => k + '=' + v.toFixed(1)).join(',') : '';
      require('node:fs').appendFileSync(process.env.TIDE_DEBUG_FILE,
        obs.round + ':' + obs.tick + ' ' + ms.toFixed(1) + 'ms ' + brain.planDebug + ' [' + (brain.lastAimDebug || '') + '] {' + prof + '} -> ' + JSON.stringify({ f: res.forward, b: res.backward, l: res.left, r: res.right, fire: res.fire }) + '\n');
    } catch (e) { /* ignore */ }
  }
  process.stdout.write(JSON.stringify(res) + '\n');
});
rl.on('close', () => { try { process.exit(0); } catch (e) { /* ignore */ } });

// Hook for offline harnesses (scratch/team/bench2.js): production behaviour is unchanged.
module.exports = { sim, brain };
