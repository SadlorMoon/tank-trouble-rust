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

function decide(obs, rawLine) {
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
    thought: '',
  };
  if (!me || !me.alive) {
    prevFire = false;
    return out;
  }

  // Load observation into the zero-cheat simulator (supports trace_bullet / probe / step_n).
  sim.load_obs(rawLine);

  // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
  if (me.team != null && obs.tick === 0) out.say = 'ready';
  const _inbox = obs.team_msgs || [];

  const enemies = obs.tanks.filter(
    t => t.alive && t.id !== obs.my_id && (me.team == null || t.team !== me.team),
  );
  if (!enemies.length) {
    prevFire = false;
    return out;
  }
  enemies.sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y));
  const target = enemies[0];
  // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
  const goalDeg = ((Math.atan2(target.x - me.x, -(target.y - me.y)) * 180) / Math.PI + 360) % 360;
  const diff = ((goalDeg - me.angle + 540) % 360) - 180;

  out.left = diff < -6;
  out.right = diff > 6;
  out.forward = Math.abs(diff) < 40;

  // Example: use sim.trace_bullet to avoid immediate self-kill before firing a normal bullet.
  // Note: trace_bullet models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
  let safeShot = false;
  if (Math.abs(diff) < 12 && !prevFire) {
    const scale = (obs.maze && obs.maze.scale) || 64;
    const rad = (me.angle * Math.PI) / 180;
    const muzzle = 0.28125 * scale;
    const speed = 0.09 * scale;
    const tr = sim.trace_bullet_hit(
      me.x + Math.sin(rad) * muzzle,
      me.y - Math.cos(rad) * muzzle,
      Math.sin(rad) * speed,
      -Math.cos(rad) * speed,
      obs.my_id,
      60,
      250,
    );
    safeShot = tr.hit_tank !== obs.my_id;
  }
  out.fire = safeShot;
  out.thought = safeShot ? '试射' : '接敌';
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
  process.stdout.write(JSON.stringify(decide(msg, line)) + '\n');
});
