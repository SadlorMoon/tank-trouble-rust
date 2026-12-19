'use strict';
const readline = require('readline');
const path = require('node:path');
const { SimClient } = require('./sim_client.js');

const sim = new SimClient(path.join(__dirname, 'sim.wasm'));

// Compile and warm up every wasm entry point during the arena's 500 ms cold start.
// This avoids first-use wasm/JIT spikes on a timed tick.
function warmupSim() {
  try {
    const tanks = [];
    for (let i = 0; i < 8; i++) {
      tanks.push({ id: i, x: 100 + (i % 4) * 120, y: 100 + Math.floor(i / 4) * 120, angle: 0, alive: true, weapon: 'bullet' });
    }
    const obs = {
      maze: { width: 8, height: 8, scale: 100, wall_thickness: 12, walls: [] },
      tanks, bullets: [], projectiles: [], mines: [], lasers: [], death_rays: [], crates: [], equipment: [],
      phase: 'playing', tick: 0, round: 1, my_id: 0,
      me: { id: 0, x: 100, y: 100, angle: 0, alive: true, weapon: 'bullet', live_bullets: 0, max_bullets: 5, trigger_latched: false }
    };
    sim.rules();
    sim.load_obs(obs);
    for (let i = 0; i < 40; i++) sim.trace_bullet(100, 72, 0, -9, 0, 120, 250);
    const plans = [];
    for (let p = 0; p < 10; p++) {
      const rows = [];
      for (let t = 0; t < 10; t++) {
        const row = new Array(8).fill(0);
        row[0] = p % 2 ? 17 : 0;
        rows.push(row);
      }
      plans.push(rows);
    }
    sim.probe(plans, -1);
    const big = [];
    for (let p = 0; p < 9; p++) {
      const rows = [];
      for (let t = 0; t < 90; t++) {
        const row = new Array(8).fill(0);
        row[0] = p % 5;
        rows.push(row);
      }
      big.push(rows);
    }
    sim.probe(big, -1);
  } catch (e) {}
}
warmupSim();

let prevFire = false;
let lastShotTick = -999;
let lastSayTick = -999;
let lastRound = null;
let grid = null;
let gridKey = '';
let hist = new Map();
let lastThought = '';
let mineMemory = [];

function norm(a) { return ((a + 180) % 360 + 360) % 360 - 180; }
function quant(a) { let q = Math.round(norm(a) / 10) * 10; q = ((q % 360) + 360) % 360; return q; }
function clamp(v, a, b) { return Math.max(a, Math.min(b, v)); }
function dist(a, b) { return Math.hypot(a.x - b.x, a.y - b.y); }
function isEnemy(me, t) {
  if (!t || !t.alive || t.id === me.id) return false;
  const mt = me.team, tt = t.team;
  if (mt !== undefined && mt !== null && tt !== undefined && tt !== null) return mt !== tt;
  return true;
}
function isTeammate(me, t) {
  if (!t || t.id === me.id) return false;
  const mt = me.team, tt = t.team;
  return mt !== undefined && mt !== null && tt !== undefined && tt !== null && mt === tt;
}

function buildGrid(maze) {
  const W = maze.width, H = maze.height, S = maze.scale;
  const hb = Array.from({ length: Math.max(0, H - 1) }, () => new Uint8Array(W));
  const vb = Array.from({ length: H }, () => new Uint8Array(Math.max(0, W - 1)));
  for (const w of (maze.walls || [])) {
    const x1 = w[0], y1 = w[1], x2 = w[2], y2 = w[3];
    if (Math.abs(y1 - y2) < 1e-4) {
      const j = Math.round(y1 / S);
      const i1 = Math.round(Math.min(x1, x2) / S);
      const i2 = Math.round(Math.max(x1, x2) / S);
      for (let i = i1; i < i2; i++) {
        if (i >= 0 && i < W && j >= 1 && j <= H - 1) hb[j - 1][i] = 1;
      }
    } else if (Math.abs(x1 - x2) < 1e-4) {
      const i = Math.round(x1 / S);
      const j1 = Math.round(Math.min(y1, y2) / S);
      const j2 = Math.round(Math.max(y1, y2) / S);
      for (let j = j1; j < j2; j++) {
        if (j >= 0 && j < H && i >= 1 && i <= W - 1) vb[j][i - 1] = 1;
      }
    }
  }
  return { W, H, S, hb, vb };
}

function bfs(g, sc, sr, blocked) {
  const { W, H, hb, vb } = g;
  const n = W * H;
  const d = new Int16Array(n); d.fill(-1);
  const par = new Int16Array(n); par.fill(-1);
  const q = new Int16Array(n);
  let head = 0, tail = 0;
  const s = sr * W + sc;
  d[s] = 0; q[tail++] = s;
  const ok = idx => !blocked || idx === s || !blocked[idx];
  while (head < tail) {
    const u = q[head++];
    const r = Math.floor(u / W), c = u - r * W;
    const du = d[u] + 1;
    if (r > 0 && !hb[r - 1][c] && d[u - W] < 0 && ok(u - W)) { d[u - W] = du; par[u - W] = u; q[tail++] = u - W; }
    if (r < H - 1 && !hb[r][c] && d[u + W] < 0 && ok(u + W)) { d[u + W] = du; par[u + W] = u; q[tail++] = u + W; }
    if (c > 0 && !vb[r][c - 1] && d[u - 1] < 0 && ok(u - 1)) { d[u - 1] = du; par[u - 1] = u; q[tail++] = u - 1; }
    if (c < W - 1 && !vb[r][c] && d[u + 1] < 0 && ok(u + 1)) { d[u + 1] = du; par[u + 1] = u; q[tail++] = u + 1; }
  }
  return { d, par };
}

function retreatCell(g, res, px, py, S) {
  const { W, H } = g;
  let best = null, bestScore = -1e18;
  for (let idx = 0; idx < W * H; idx++) {
    if (res.d[idx] < 0) continue;
    const r = Math.floor(idx / W), c = idx - r * W;
    const x = (c + 0.5) * S, y = (r + 0.5) * S;
    const sc = Math.hypot(x - px, y - py) - res.d[idx] * 0.16 * S;
    if (sc > bestScore) { bestScore = sc; best = { x, y }; }
  }
  return best || { x: px, y: py };
}

function pathTo(g, res, targetIdx) {
  const p = [];
  let u = targetIdx;
  if (res.d[u] < 0) return p;
  while (u >= 0 && res.par[u] >= 0) { p.push(u); u = res.par[u]; }
  p.reverse();
  return p;
}

function cellOf(p, S, W, H) {
  return {
    c: clamp(Math.floor(p.x / S), 0, W - 1),
    r: clamp(Math.floor(p.y / S), 0, H - 1),
  };
}

function updateHistory(obs) {
  const tick = obs.tick;
  const S = obs.maze.scale;
  const aliveIds = new Set();
  for (const t of obs.tanks || []) {
    if (!t.alive) continue;
    aliveIds.add(t.id);
    const old = hist.get(t.id);
    if (old && obs.round === lastRound && tick === old.tick + 1) {
      const rvx = (t.x - old.x), rvy = (t.y - old.y);
      // A small leaky estimate is robust to bumps and turns.
      const vx = old.vx === undefined ? rvx : old.vx * 0.55 + rvx * 0.45;
      const vy = old.vy === undefined ? rvy : old.vy * 0.55 + rvy * 0.45;
      hist.set(t.id, { x: t.x, y: t.y, tick, vx, vy, angle: t.angle });
    } else {
      const a = t.angle * Math.PI / 180;
      const sp = S * 0.065;
      hist.set(t.id, { x: t.x, y: t.y, tick, vx: Math.sin(a) * sp, vy: -Math.cos(a) * sp, angle: t.angle });
    }
  }
  for (const id of Array.from(hist.keys())) if (!aliveIds.has(id)) hist.delete(id);
}

function enemyList(obs, me) {
  return (obs.tanks || []).filter(t => isEnemy(me, t));
}
function allyList(obs, me) {
  return (obs.tanks || []).filter(t => isTeammate(me, t));
}

function leadAngle(me, t, obs, speedFactor) {
  const S = obs.maze.scale;
  const h = hist.get(t.id) || { vx: 0, vy: 0 };
  const bulletSpeed = Math.max(0.02, speedFactor * S); // world units/tick
  let px = t.x, py = t.y;
  let ang = Math.atan2(px - me.x, -(py - me.y)) * 180 / Math.PI;
  for (let i = 0; i < 2; i++) {
    const ds = Math.hypot(px - me.x, py - me.y);
    const tt = clamp(ds / bulletSpeed, 0, 45);
    px = t.x + h.vx * tt * 0.9;
    py = t.y + h.vy * tt * 0.9;
    ang = Math.atan2(px - me.x, -(py - me.y)) * 180 / Math.PI;
  }
  return norm(ang);
}

function muzzle(me, S, ang) {
  const a = (ang === undefined ? me.angle : ang) * Math.PI / 180;
  const off = 0.28125 * S;
  return { x: me.x + Math.sin(a) * off, y: me.y - Math.cos(a) * off };
}

function traceAt(me, S, angle, owner) {
  const m = muzzle(me, S, angle);
  const v = 4.5 * S / 50.0;
  const a = angle * Math.PI / 180;
  return sim.trace_bullet(m.x, m.y, Math.sin(a) * v, -Math.cos(a) * v, owner, 190, 250);
}

function chooseAim(obs, me, enemies, S, weapon) {
  const target = enemies[0];
  if (!target) return { angle: me.angle, valid: false, direct: false, target: null };
  const w = weapon || me.weapon || 'bullet';
  let spFactor = 0.09;
  if (w === 'laser') spFactor = 1.2;
  if (w === 'death_ray' || w === 'mine') spFactor = 1e6;
  if (w === 'gatling') spFactor = 0.11;
  const directToT = Math.atan2(target.x - me.x, -(target.y - me.y)) * 180 / Math.PI;
  const hitEnemy = id => (id !== null && id !== undefined && enemies.some(e => e.id === id));
  if (w === 'death_ray') {
    const h = hist.get(target.id) || { vx: 0, vy: 0 };
    const px = target.x + h.vx * 16, py = target.y + h.vy * 16;
    const a = Math.atan2(px - me.x, -(py - me.y)) * 180 / Math.PI;
    return { angle: quant(a), valid: true, direct: true, target };
  }
  if (w === 'remote') {
    return { angle: quant(directToT), valid: true, direct: true, target };
  }
  if (w === 'gatling') {
    const lead = leadAngle(me, target, obs, spFactor);
    return { angle: quant(lead), valid: true, direct: true, target };
  }
  let aim = leadAngle(me, target, obs, spFactor);
  if (w === 'laser' || w === 'homing') aim = directToT;
  const h = hist.get(target.id) || { vx: 0, vy: 0 };
  const moving = Math.hypot(h.vx, h.vy) > S * 0.018;
  // Headings are quantized to 10 degrees in the engine; only test realizable shots.
  let best = null, bestScore = 1e9;
  let directVisible = false;
  const many = (obs.tanks || []).length >= 3;
  const seen = new Set();
  const scoreHit = (q, tr) => Math.abs(norm(q - aim)) * 1.0
    + Math.abs(norm(q - me.angle)) * 0.18
    + (tr.ticks || 0) * 0.035
    + (tr.bounces || 0) * 0.6;
  if (many) {
    const q0 = quant(directToT);
    for (const q of [q0, (q0 + 10) % 360, (q0 + 350) % 360]) {
      if (seen.has(q)) continue;
      seen.add(q);
      const tr = traceAt(me, S, q, me.id);
      if (!hitEnemy(tr.hit_tank)) continue;
      if ((tr.bounces || 0) === 0) directVisible = true;
      const score = scoreHit(q, tr);
      if (score < bestScore) { bestScore = score; best = q; }
    }
  }
  if (!many || best === null) {
  for (let q = 0; q < 360; q += 10) {
    if (seen.has(q)) continue;
    const tr = traceAt(me, S, q, me.id);
    if (!hitEnemy(tr.hit_tank)) continue;
    if ((tr.bounces || 0) === 0) directVisible = true;
    const score = scoreHit(q, tr);
    if (score < bestScore) { bestScore = score; best = q; }
  }
  }
  if (moving && directVisible) {
    const ql = quant(aim);
    const tr = traceAt(me, S, ql, me.id);
    const safe = !(tr.hit_tank === me.id || (tr.hit_tank !== null && tr.hit_tank !== undefined && !hitEnemy(tr.hit_tank)));
    if (safe && (best === null || Math.abs(norm(ql - aim)) + 2 < Math.abs(norm(best - aim)))) {
      return { angle: ql, valid: true, direct: true, target };
    }
  }
  if (best !== null) {
    const tr = traceAt(me, S, best, me.id);
    return { angle: best, valid: true, direct: (tr.bounces || 0) === 0, target };
  }
  return { angle: quant(aim), valid: false, direct: false, target };
}

function moveKeyToward(me, tx, ty, S, allowForward) {
  const desired = Math.atan2(tx - me.x, -(ty - me.y)) * 180 / Math.PI;
  const diff = norm(desired - me.angle);
  let forward = false, backward = false, left = false, right = false;
  if (Math.abs(diff) <= 12) {
    forward = allowForward;
    if (!allowForward) backward = false;
  } else if (diff > 0) {
    right = true;
    if (Math.abs(diff) < 55 && allowForward) forward = true;
  } else {
    left = true;
    if (Math.abs(diff) < 55 && allowForward) forward = true;
  }
  if (!allowForward && Math.abs(diff) <= 12) {
    // wait without moving
  }
  return { forward, backward, left, right, desired, diff };
}

function keyOf(k) {
  return (k.forward ? 1 : 0) | (k.backward ? 2 : 0) | (k.left ? 4 : 0) | (k.right ? 8 : 0) | (k.fire ? 16 : 0);
}
function decodeKey(b) {
  return { forward: !!(b & 1), backward: !!(b & 2), left: !!(b & 4), right: !!(b & 8), fire: !!(b & 16) };
}

function makePlanRow(key, tick, n, weapon, firedFirst) {
  let b = key;
  if (tick > 0) {
    let k = decodeKey(key);
    // Holding fire is only useful for gatling; other fire keys are edge-triggered.
    if (weapon !== 'gatling') k.fire = false;
    if (firedFirst && tick <= 2 && (weapon === 'bullet' || weapon === 'frag')) k.forward = false;
    b = keyOf(k);
  }
  return b;
}

function main() {
  const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  rl.on('line', line => {
    if (!line || !line.trim()) return;
    let obs;
    try { obs = JSON.parse(line); } catch (e) { return; }
    if (obs.type === 'end') { process.exit(0); }
    try {
      const out = decide(obs);
      process.stdout.write(JSON.stringify(out) + '\n');
    } catch (e) {
      const out = {
        round: obs.round, tick: obs.tick, forward: false, backward: false,
        left: false, right: false, fire: false, thought: '思考中', say: null
      };
      process.stdout.write(JSON.stringify(out) + '\n');
    }
  });
}

function decide(obs) {
  const me = obs.me || {};
  const round = obs.round, tick = obs.tick;
  if (round !== lastRound) {
    lastRound = round; prevFire = false; lastShotTick = -999; lastSayTick = -999;
    hist = new Map(); lastThought = ''; mineMemory = []; grid = null;
  }
  updateHistory(obs);
  for (const m of (obs.mines || [])) {
    if (!mineMemory.some(mm => Math.hypot(mm.x - m.x, mm.y - m.y) < 8)) mineMemory.push({ x: m.x, y: m.y, owner: m.owner });
  }
  const S = obs.maze.scale;
  if (!grid) { grid = buildGrid(obs.maze); }
  const baseOut = {
    round, tick, forward: false, backward: false, left: false, right: false,
    fire: false, thought: lastThought || '观察中', say: null
  };
  if (!me.alive) {
    prevFire = false;
    return baseOut;
  }
  let simLoaded = false;
  try { sim.load_obs(obs); simLoaded = true; } catch (e) {}
  // Decrement shot cooldown; events in this observation describe the previous step.
  for (const ev of obs.events || []) {
    if (ev.kind === 'weapon_fired' && ev.owner === me.id && ev.weapon === 'bullet' && round === lastRound) {
      lastShotTick = tick - 1;
    }
  }
  const cooldown = tick - lastShotTick;
  const allowForward = !(cooldown >= 0 && cooldown <= 2 && (me.weapon === 'bullet'));

  const enemies = enemyList(obs, me);
  const allies = allyList(obs, me);
  const enemiesAll = enemies.slice();
  // Choose target by grid distance where possible.
  const mc = cellOf(me, S, grid.W, grid.H);
  const myIdx = mc.r * grid.W + mc.c;
  let blockMask = null;
  if (mineMemory.length) {
    blockMask = new Uint8Array(grid.W * grid.H);
    for (const m of mineMemory) {
      const c = cellOf(m, S, grid.W, grid.H);
      const idx = c.r * grid.W + c.c;
      if (idx !== myIdx) blockMask[idx] = 1;
    }
  }
  let res = bfs(grid, mc.c, mc.r, blockMask);
  enemies.sort((a, b) => {
    const ac = cellOf(a, S, grid.W, grid.H), bc = cellOf(b, S, grid.W, grid.H);
    const ad = res.d[ac.r * grid.W + ac.c] < 0 ? 999 : res.d[ac.r * grid.W + ac.c];
    const bd = res.d[bc.r * grid.W + bc.c] < 0 ? 999 : res.d[bc.r * grid.W + bc.c];
    return (ad - bd) || (dist(me, a) - dist(me, b));
  });
  if (!enemies.length) {
    // Aftermath: no more points to score, only survive until freeze.
    let keys = { forward: false, backward: false, left: false, right: false, fire: false };
    const threatCount = (obs.bullets || []).length + (obs.projectiles || []).length
      + (obs.lasers || []).length + (obs.death_rays || []).length + (obs.mines || []).length;
    if (threatCount === 0) {
      lastThought = '安全等待'; prevFire = false;
      return { ...baseOut, thought: lastThought };
    }
    try {
      if (!simLoaded) sim.load_obs(obs);
      const nTanks = Math.max(...(obs.tanks || [{ id: 0 }]).map(t => t.id)) + 1;
      const horizon = nTanks <= 2
        ? clamp(Math.round(obs.phase_ticks_left ?? 80), 4, 90)
        : clamp(Math.round(obs.phase_ticks_left ?? 24), 4, 24);
      const moves = [
        { forward: true, backward: false, left: false, right: false },
        { forward: true, backward: false, left: true, right: false },
        { forward: true, backward: false, left: false, right: true },
        { forward: false, backward: true, left: false, right: false },
        { forward: false, backward: true, left: true, right: false },
        { forward: false, backward: true, left: false, right: true },
        { forward: false, backward: false, left: true, right: false },
        { forward: false, backward: false, left: false, right: true },
        { forward: false, backward: false, left: false, right: false },
      ];
      const plans = moves.map(mv => {
        const row = new Array(nTanks).fill(0);
        row[me.id] = keyOf(mv);
        return Array.from({ length: horizon }, () => row.slice());
      });
      const results = sim.probe(plans, me.id);
      let best = 0, bestScore = -1e9;
      for (let i = 0; i < results.length; i++) {
        const ht = results[i].hit_tick;
        let sc = ht === null || ht === undefined ? 10000 : ht * 10;
        // Mildly prefer active movement over standing still.
        if (moves[i].forward || moves[i].backward) sc += 2;
        if (sc > bestScore) { bestScore = sc; best = i; }
      }
      keys = { ...moves[best], fire: false };
    } catch (e) {}
    lastThought = '残局求生';
    prevFire = false;
    return {
      round, tick,
      forward: !!keys.forward, backward: !!keys.backward,
      left: !!keys.left, right: !!keys.right, fire: false,
      thought: lastThought, say: null
    };
  }
  const target = enemies[0];
  const weapon = me.weapon || 'bullet';
  const targetDist = dist(me, target);
  const projectiles = obs.projectiles || [];
  const ammoReady = weapon === 'bullet'
    ? ((me.live_bullets || 0) < (me.max_bullets || 5))
    : true;
  const remoteFlying = weapon === 'remote' && (me.my_rc_missile || projectiles.some(p => p.kind === 'remote' && p.owner === me.id));
  const homingFlyingNow = weapon === 'homing' && projectiles.some(p => p.kind === 'homing' && p.owner === me.id);
  const skipAim = (weapon === 'bullet' && !ammoReady) || weapon === 'mine'
    || (weapon === 'frag' && me.my_frag) || homingFlyingNow || remoteFlying;
  const aim = skipAim
    ? { angle: me.angle, valid: false, direct: false, target }
    : chooseAim(obs, me, enemies, S, weapon);
  const aimDiff = norm(aim.angle - me.angle);
  let moveTarget = target;
  let collectCrate = null;
  const crates = obs.crates || [];
  if (crates.length && weapon === 'bullet') {
    let bestC = null, bestD = 1e9;
    for (const c of crates) {
      const d = dist(me, c);
      if (d < bestD) { bestD = d; bestC = c; }
    }
    if (bestC && (bestD < S * 2.6 || targetDist > S * 5.5) && bestD < targetDist * 0.9) {
      collectCrate = bestC;
      moveTarget = bestC;
    }
  }
  if (weapon === 'frag' && me.my_frag) {
    moveTarget = retreatCell(grid, res, me.my_frag.x, me.my_frag.y, S);
    collectCrate = null;
  } else if (weapon === 'homing') {
    const hp = projectiles.find(p => p.kind === 'homing' && p.owner === me.id);
    if (hp) { moveTarget = retreatCell(grid, res, hp.x, hp.y, S); collectCrate = null; }
  }
  const tc = cellOf(moveTarget, S, grid.W, grid.H);
  const tIdx = tc.r * grid.W + tc.c;
  if (blockMask && res.d[tIdx] < 0) {
    res = bfs(grid, mc.c, mc.r, null);
  }
  let path = pathTo(grid, res, tIdx);
  let waypoint = null;
  if (path.length) {
    const u = path[0];
    const r = Math.floor(u / grid.W), c = u - r * grid.W;
    waypoint = { x: (c + 0.5) * S, y: (r + 0.5) * S };
  } else {
    waypoint = { x: moveTarget.x, y: moveTarget.y };
  }
  // If close to the enemy, steer directly.
  if (!collectCrate && dist(me, waypoint) < S * 0.22 && path.length > 1) {
    const u = path[1];
    const r = Math.floor(u / grid.W), c = u - r * grid.W;
    waypoint = { x: (c + 0.5) * S, y: (r + 0.5) * S };
  }

  let wantFire = false;
  let keys = { forward: false, backward: false, left: false, right: false, fire: false };
  const locked = me.control_locked === true;
  const ray = me.my_death_ray;

  // Special remote steering.
  if (remoteFlying) {
    const msl = me.my_rc_missile || projectiles.find(p => p.kind === 'remote' && p.owner === me.id);
    const desired = Math.atan2(target.x - msl.x, -(target.y - msl.y)) * 180 / Math.PI;
    const md = norm(desired - (msl.angle || 0));
    if (md > 6) keys.right = true; else if (md < -6) keys.left = true;
    keys.forward = keys.backward = false;
    lastThought = '遥控导弹';
    const out = { ...baseOut, ...keys, fire: false, thought: lastThought };
    prevFire = false;
    return out;
  }

  // Firing decision by weapon. Turning and firing in one tick uses the new heading.
  const canFireHeading = Math.abs(aimDiff) <= 0.6 || Math.abs(aimDiff - 10) <= 0.6 || Math.abs(aimDiff + 10) <= 0.6;
  const aligned = canFireHeading;
  const teamMode = me.team !== undefined && me.team !== null;
  const safeShot = () => {
    if (!aim.valid) return false;
    if (!teamMode) return true;
    const tr = traceAt(me, S, aim.angle, me.id);
    if (tr.hit_tank === me.id) return false;
    if (tr.hit_tank !== null && tr.hit_tank !== undefined && !enemies.some(e => e.id === tr.hit_tank)) return false;
    return true;
  };

  if (locked) {
    keys.forward = keys.backward = keys.left = keys.right = false;
    lastThought = ray ? '死光发射' : '冲锋中';
  } else if (weapon === 'gatling') {
    keys = { forward: false, backward: false, left: false, right: false, fire: false };
    const g = me.gatling || {};
    const active = !!g.active || (!!g.spinning && (g.shots_left || 0) > 0);
    const mv = moveKeyToward(me, waypoint.x, waypoint.y, S, allowForward);
    if (Math.abs(aimDiff) > 6) {
      keys.left = aimDiff < -6; keys.right = aimDiff > 6;
    } else {
      keys.left = keys.right = false;
      if (Math.abs(norm(mv.desired - me.angle)) <= 45 && allowForward) keys.forward = true;
    }
    if (active) keys.fire = true;
    else if (g.spinning && (g.shots_left || 0) <= 0) keys.fire = false;
    else keys.fire = Math.abs(aimDiff) <= 14 && safeShot();
    lastThought = (active || Math.abs(aimDiff) <= 14) ? '加特林扫射' : '追击敌人';
  } else if (weapon === 'mine') {
    keys = { ...moveKeyToward(me, waypoint.x, waypoint.y, S, allowForward), fire: false };
    const allyNear = allies.some(a => dist(a, me) < S * 3.5);
    if ((me.mines_left || 0) > 0 && targetDist < S * 6 && targetDist > S * 1.1 && !allyNear) {
      // Pulse fire slowly to place mines without standing on them.
      if (!prevFire && tick % 9 === 0) wantFire = true;
    }
    keys.fire = wantFire;
    lastThought = '布雷中';
  } else if (weapon === 'frag' && me.my_frag) {
    // Retreat from our own frag, and only detonate when safely far from it.
    const f = me.my_frag;
    keys = { ...moveKeyToward(me, waypoint.x, waypoint.y, S, allowForward), fire: false };
    let df = 1e9;
    for (const e of enemies) df = Math.min(df, dist(f, e));
    const ds = dist(f, me);
    const allyClose = allies.some(a => dist(f, a) < S * 2.0);
    if (f.can_detonate && df < S * 1.15 && ds > S * 1.9 && !allyClose && !prevFire) {
      keys.fire = true;
    }
    lastThought = '引爆破片';
  } else if (weapon === 'death_ray') {
    keys = { forward: false, backward: false, left: false, right: false, fire: false };
    if (!ray && canFireHeading && Math.abs(aimDiff) <= 10.6) keys.fire = !prevFire;
    else {
      if (aimDiff > 0) keys.right = true; else if (aimDiff < -6) keys.left = true;
    }
    lastThought = '死光充能';
  } else {
    // Bullet / laser / frag (not flying) / homing / remote launch / toro.
    const torch = me.equipment && me.equipment.kind === 'el_toro' && me.equipment.phase === 'ready';
    const toroFire = torch && weapon === 'bullet' && canFireHeading && aim.direct && targetDist < S * 3.2 && safeShot() && ammoReady;
    const homingFlying = projectiles.some(p => p.kind === 'homing' && p.owner === me.id);
    const homingRangeOk = weapon !== 'homing' || (aim.direct && targetDist > S * 0.4 && targetDist < S * 2.4);
    const fragRangeOk = weapon !== 'frag' || (aim.direct && targetDist > S * 1.7 && targetDist < S * 7.0);
    const normalFire = canFireHeading && safeShot() && !prevFire && ammoReady && homingRangeOk && fragRangeOk;
    const canShoot = !(weapon === 'homing' && homingFlying);
    if ((normalFire || toroFire) && canShoot) wantFire = true;

    const diffToAim = aimDiff;
    if (aim.valid && ammoReady && canShoot && Math.abs(diffToAim) <= 20.6) {
      // Stop briefly and snap onto an exact legal heading for a verified shot.
      keys = { forward: false, backward: false, left: diffToAim < -0.6, right: diffToAim > 0.6, fire: false };
    } else {
      keys = { ...moveKeyToward(me, waypoint.x, waypoint.y, S, allowForward), fire: false };
    }
    if (wantFire) keys.fire = true;
    if (weapon === 'death_ray') lastThought = '死光瞄准';
    else if (weapon === 'laser') lastThought = '激光瞄准';
    else if (weapon === 'frag') lastThought = '破片瞄准';
    else if (weapon === 'homing') lastThought = '追踪发射';
    else if (toroFire) lastThought = '蛮牛冲锋';
    else if (aim.valid && ammoReady && aligned) lastThought = '开火';
    else if (collectCrate) lastThought = '拾取道具';
    else lastThought = '追击敌人';
  }

  // Safety and tactics roll-out with the exact simulator.
  let finalKeys = keys;
  const threatCount = (obs.bullets || []).length + projectiles.length
    + (obs.lasers || []).length + (obs.death_rays || []).length
    + (obs.mines || []).length + (obs.equipment || []).length;
  const needProbe = keys.fire || threatCount > 0;
  try {
    if (!needProbe) { finalKeys = keys; throw { skip: true }; }
    if (!simLoaded) sim.load_obs(obs);
    const nTanks = Math.max(...(obs.tanks || [{ id: 0 }]).map(t => t.id)) + 1;
    const prefKey = keyOf(keys);
    const weaponNow = weapon;
    const firedFirst = keys.fire === true;
    const prefMove = { forward: keys.forward, backward: keys.backward, left: keys.left, right: keys.right };
    const variants = [
      prefKey,
      keyOf({ ...keys, fire: false }),
    ];
    const moves = [
      { forward: true, backward: false, left: false, right: false },
      { forward: true, backward: false, left: true, right: false },
      { forward: true, backward: false, left: false, right: true },
      { forward: false, backward: false, left: true, right: false },
      { forward: false, backward: false, left: false, right: true },
      { forward: false, backward: true, left: false, right: false },
      { forward: false, backward: false, left: false, right: false },
    ];
    for (const mv of moves) {
      variants.push(keyOf({ ...mv, fire: keys.fire && (weaponNow === 'gatling' || weaponNow === 'bullet') }));
    }
    const uniq = Array.from(new Set(variants));
    const plans = uniq.map(b => {
      const k = decodeKey(b);
      const fired = k.fire && (weaponNow === 'bullet' || weaponNow === 'frag');
      const rows = [];
      const probeHorizon = nTanks >= 5 ? 8 : 10;
      for (let t = 0; t < probeHorizon; t++) {
        const rb = makePlanRow(b, t, nTanks, weaponNow, fired);
        const row = new Array(nTanks).fill(0);
        row[me.id] = rb;
        rows.push(row);
      }
      return rows;
    });
    const results = sim.probe(plans, -1);
    let bestIdx = 0, bestScore = -1e9;
    const allyIds = new Set(allies.map(a => a.id));
    const enemyIds = new Set(enemies.map(e => e.id));
    for (let i = 0; i < results.length; i++) {
      let sc = (uniq[i] === prefKey ? 90 : 0) + (uniq[i] === keyOf({ ...keys, fire: false }) ? 55 : 0);
      for (const h of (results[i].hits || [])) {
        if (h.victim === me.id) sc -= 1200 - h.tick * 8;
        else if (allyIds.has(h.victim)) sc -= 900 - h.tick * 6;
        else if (enemyIds.has(h.victim)) sc += (h.owner === me.id ? 520 : 180) - h.tick * 2;
      }
      if (sc > bestScore) { bestScore = sc; bestIdx = i; }
    }
    if (uniq[bestIdx] !== prefKey) {
      const chosen = decodeKey(uniq[bestIdx]);
      keys = chosen;
      if (keys.forward && !allowForward && weaponNow === 'bullet') keys.forward = false;
    }
    finalKeys = keys;
  } catch (e) {
    finalKeys = keys;
  }

  // Do not drive behind our own fresh normal bullet.
  if (!allowForward && weapon === 'bullet') finalKeys.forward = false;

  // Team messages and observer thought.
  let say = null;
  if (teamMode && tick - lastSayTick >= 12) {
    if (tick === 0) say = '准备出发，注意友伤';
    else if (weapon === 'laser') say = '我拿到激光了';
    else if (weapon === 'frag') say = '破片弹小心近身';
    else if (weapon === 'death_ray') say = '死光充能，别挡线';
    else if (weapon === 'gatling') say = '加特林压制';
    else if (weapon === 'mine') say = '我布雷了，绕开走';
    else if (weapon === 'remote') say = '遥控导弹发射';
    else if (weapon === 'homing') say = '追踪弹发射';
    else if (targetDist < S * 2.5) say = '敌人很近，一起打';
    else if (tick - lastSayTick > 70) say = '我继续追击敌人';
    if (say) lastSayTick = tick;
  }
  lastThought = (lastThought || '观察中').slice(0, 8);
  prevFire = finalKeys.fire === true;
  return {
    round, tick,
    forward: !!finalKeys.forward, backward: !!finalKeys.backward,
    left: !!finalKeys.left, right: !!finalKeys.right, fire: !!finalKeys.fire,
    thought: lastThought, say
  };
}

main();
