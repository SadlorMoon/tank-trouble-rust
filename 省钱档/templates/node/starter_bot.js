'use strict';
// Zero-dependency Node.js Bot Starter wired to sdk/sim.wasm (Tank Trouble Pure-4399 SDK v1).
// Run directly : ./bin/tank_arena.exe --bot "cmd:node templates/node/starter_bot.js" --bot laika --rounds 5
// When freezing: copy sdk/sim.wasm and sdk/sim_client.js into your bot directory alongside bot.js.

const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');

function loadSimClient() {
  for (const rel of ['./sim_client.js', '../../sdk/sim_client.js']) {
    const p = path.resolve(__dirname, rel);
    if (fs.existsSync(p)) {
      return require(p).SimClient;
    }
  }
  throw new Error('sim_client.js not found beside starter_bot.js or in ../../sdk/');
}

const SimClient = loadSimClient();
// Construct & warm up WASM once at process startup so tick 0 never pays compile/JIT latency.
const sim = new SimClient();
sim.rules();

let prevFire = false;

function decide(obs) {
  // Note: private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs.me.
  const myTank = obs.tanks.find(t => t.id === obs.my_id);
  const me = myTank ? { ...myTank, ...(obs.me || {}) } : null;
  const out = {
    round: obs.round,
    tick: obs.tick,
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
    thought: '待命中',
  };
  if (!me || !me.alive) {
    prevFire = false;
    return out;
  }

  // Load observation into the zero-cheat simulator (supports trace_bullet / probe / step_n).
  sim.load_obs(obs);

  const enemies = obs.tanks.filter(
    t => t.alive && t.id !== obs.my_id && (me.team == null || t.team !== me.team),
  );
  if (!enemies.length) {
    prevFire = false;
    return out;
  }
  enemies.sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y));
  const target = enemies[0];
  const want = Math.atan2(target.y - me.y, target.x - me.x);
  let diff = want - me.angle;
  while (diff > Math.PI) diff -= Math.PI * 2;
  while (diff < -Math.PI) diff += Math.PI * 2;

  out.left = diff < -0.1;
  out.right = diff > 0.1;
  out.forward = Math.abs(diff) < 0.7;

  // Example: use sim.trace_bullet to avoid immediate self-kill before firing a normal bullet.
  // Note: trace_bullet models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
  let safeShot = false;
  if (Math.abs(diff) < 0.18 && !prevFire) {
    const muzzle = 18;
    const speed = 300;
    const tr = sim.trace_bullet(
      me.x + Math.cos(me.angle) * muzzle,
      me.y + Math.sin(me.angle) * muzzle,
      Math.cos(me.angle) * speed,
      Math.sin(me.angle) * speed,
      obs.my_id,
      60,
      250,
    );
    safeShot = tr.hit !== obs.my_id;
  }
  out.fire = safeShot;
  out.thought = safeShot ? '试射中' : '转向接敌';
  prevFire = out.fire;
  return out;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', line => {
  if (!line) return;
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  if (msg.type === 'end') {
    rl.close();
    process.exit(0);
  }
  if (msg.type !== 'tick') return;
  process.stdout.write(JSON.stringify(decide(msg)) + '\n');
});
