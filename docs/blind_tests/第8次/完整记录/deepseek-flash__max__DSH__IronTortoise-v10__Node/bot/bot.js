'use strict';
// Tank Trouble 4399 bot: dynamic maze navigation + bounce/lead aiming + simulator safety probes.
const readline = require('node:readline');
const { performance } = require('node:perf_hooks');
const { SimClient } = require('./sim_client.js');
const sim = new SimClient();
sim.rules();

const PI = Math.PI;
const DEG = 180 / PI;
const rad = d => d * PI / 180;
const wrapDeg = d => ((d + 540) % 360) - 180;
const normDeg = d => ((d % 360) + 360) % 360;
const clamp = (v, a, b) => v < a ? a : v > b ? b : v;
const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const keyCode = k => k & 31;

let lastRound = -1;
let prevFire = false;
let prevForward = false;
let lastShotTick = -9999;
let lastSpecialTick = -9999;
let lastMineDropTick = -9999;
let lastObsTick = -9999;
let prevTanks = new Map();
let maze = null;
let fieldCache = new Map();
let bounceCache = { tick: -9999, round: -1, plan: null };
let gatlingStart = -9999;
let thoughtTick = -9999;
let sayTick = -9999;
let lastSayCategory = '';
let currentRoundLog = [];
let hazards = new Map(); // remembered mine cells (including cloaked mines once seen)
let hazardVersion = 0;
let prevWeapon = 'bullet';
let tickStart = 0;
const elapsedMs = () => performance.now() - tickStart;

function buildMaze(m) {
  const w = Math.max(1, Number(m.width) || 0);
  const h = Math.max(1, Number(m.height) || 0);
  const S = Number(m.scale) || Math.min(692 / (w + 0.125), 400 / (h + 0.125));
  const unit = S / 50;
  const half = (Number(m.wall_thickness) || 2 * Math.floor(S / 16)) / 2;
  const H = Array.from({ length: h + 1 }, () => Array(w).fill(false));
  const V = Array.from({ length: w + 1 }, () => Array(h).fill(false));
  const rects = [];
  const walls = Array.isArray(m.walls) ? m.walls : [];
  for (const wall of walls) {
    if (!Array.isArray(wall) || wall.length < 4) continue;
    const x1 = Number(wall[0]), y1 = Number(wall[1]), x2 = Number(wall[2]), y2 = Number(wall[3]);
    if (![x1, y1, x2, y2].every(Number.isFinite)) continue;
    rects.push({
      x1: Math.min(x1, x2) - half, x2: Math.max(x1, x2) + half,
      y1: Math.min(y1, y2) - half, y2: Math.max(y1, y2) + half,
    });
    if (Math.abs(y1 - y2) < 1e-6) {
      const j = Math.round(y1 / S);
      const a = Math.round(Math.min(x1, x2) / S);
      const b = Math.round(Math.max(x1, x2) / S);
      if (j >= 0 && j <= h) for (let i = Math.max(0, a); i < Math.min(w, b); i++) H[j][i] = true;
    } else if (Math.abs(x1 - x2) < 1e-6) {
      const i = Math.round(x1 / S);
      const a = Math.round(Math.min(y1, y2) / S);
      const b = Math.round(Math.max(y1, y2) / S);
      if (i >= 0 && i <= w) for (let j = Math.max(0, a); j < Math.min(h, b); j++) V[i][j] = true;
    }
  }
  for (let i = 0; i < w; i++) { H[0][i] = true; H[h][i] = true; }
  for (let j = 0; j < h; j++) { V[0][j] = true; V[w][j] = true; }
  return { w, h, S, unit, half, H, V, rects, W: w * S, Ht: h * S };
}

function cellOf(mz, x, y) {
  return {
    c: clamp(Math.floor(x / mz.S), 0, mz.w - 1),
    r: clamp(Math.floor(y / mz.S), 0, mz.h - 1),
  };
}

function neighborsOf(mz, c, r) {
  const out = [];
  if (c > 0 && !mz.V[c][r]) out.push([c - 1, r]);
  if (c < mz.w - 1 && !mz.V[c + 1][r]) out.push([c + 1, r]);
  if (r > 0 && !mz.H[r][c]) out.push([c, r - 1]);
  if (r < mz.h - 1 && !mz.H[r + 1][c]) out.push([c, r + 1]);
  return out;
}

function fieldTo(goalC, goalR, allowC, allowR) {
  const key = `${goalR * maze.w + goalC}:${allowR * maze.w + allowC}:${hazardVersion}`;
  if (fieldCache.has(key)) return fieldCache.get(key);
  const n = maze.w * maze.h;
  const dd = new Int32Array(n).fill(-1);
  const q = new Int32Array(n);
  let qh = 0, qt = 0;
  const gi = goalR * maze.w + goalC;
  dd[gi] = 0; q[qt++] = gi;
  while (qh < qt) {
    const idx = q[qh++];
    const c = idx % maze.w, r = (idx / maze.w) | 0;
    for (const [nc, nr] of neighborsOf(maze, c, r)) {
      const ni = nr * maze.w + nc;
      const hkey = `${nc},${nr}`;
      if (hazards.has(hkey) && !(nc === allowC && nr === allowR)) continue;
      if (dd[ni] === -1) { dd[ni] = dd[idx] + 1; q[qt++] = ni; }
    }
  }
  fieldCache.set(key, dd);
  if (fieldCache.size > 60) {
    const first = fieldCache.keys().next().value;
    fieldCache.delete(first);
  }
  return dd;
}

function segRect(x1, y1, x2, y2, r) {
  let t0 = 0, t1 = 1;
  const dx = x2 - x1, dy = y2 - y1;
  const p = [-dx, dx, -dy, dy];
  const q = [x1 - r.x1, r.x2 - x1, y1 - r.y1, r.y2 - y1];
  for (let i = 0; i < 4; i++) {
    if (Math.abs(p[i]) < 1e-12) {
      if (q[i] < 0) return false;
    } else {
      const t = q[i] / p[i];
      if (p[i] < 0) { if (t > t1) return false; if (t > t0) t0 = t; }
      else { if (t < t0) return false; if (t < t1) t1 = t; }
    }
  }
  return t0 <= t1;
}

function wallBlocked(x1, y1, x2, y2, shorten) {
  const dx = x2 - x1, dy = y2 - y1;
  const len = Math.hypot(dx, dy);
  if (len < 1e-6) return false;
  const sh = Math.min(shorten || 0, len * 0.45);
  const ex = x2 - dx / len * sh, ey = y2 - dy / len * sh;
  for (const r of maze.rects) {
    if (segRect(x1, y1, ex, ey, r)) return true;
  }
  return false;
}

function pointSegDist(px, py, ax, ay, bx, by) {
  const vx = bx - ax, vy = by - ay;
  const l2 = vx * vx + vy * vy;
  if (l2 < 1e-9) return { d: Math.hypot(px - ax, py - ay), t: 0 };
  let t = ((px - ax) * vx + (py - ay) * vy) / l2;
  t = clamp(t, 0, 1);
  return { d: Math.hypot(px - (ax + vx * t), py - (ay + vy * t)), t };
}

function friendsOf(obs, me) {
  return (obs.tanks || []).filter(t => t.alive && t.id !== me.id && me.team != null && t.team === me.team);
}

function enemiesOf(obs, me) {
  return (obs.tanks || []).filter(t => t.alive && t.id !== me.id && (me.team == null || t.team !== me.team));
}

function teamBlocked(teammates, x1, y1, x2, y2, S) {
  for (const t of teammates) {
    const q = pointSegDist(t.x, t.y, x1, y1, x2, y2);
    if (q.d < 0.20 * S) {
      const len = Math.hypot(x2 - x1, y2 - y1);
      if (q.t * len > 0.06 * S) return true;
    }
  }
  return false;
}

function getVel(id) {
  const p = prevTanks.get(id);
  return p && p.vx != null ? { vx: p.vx, vy: p.vy } : { vx: 0, vy: 0 };
}

function findDirectPlan(obs, me, enemies, teammates, ignoreShield) {
  let best = null;
  const S = maze.S, unit = maze.unit, muzzle = 0.28125 * S, bs = 4.5 * unit;
  for (const e of enemies) {
    if (!ignoreShield && e.equipment && e.equipment.kind === 'shield' &&
        (e.equipment.impacts_left == null || e.equipment.impacts_left > 0)) {
      continue; // normal bullets reflect off an active shield
    }
    const vel = getVel(e.id);
    let tt = dist(me, e) / bs;
    let tx = e.x, ty = e.y;
    for (let i = 0; i < 4; i++) {
      tx = e.x + vel.vx * tt;
      ty = e.y + vel.vy * tt;
      if (tx < 0.2 * S || tx > maze.W - 0.2 * S || ty < 0.2 * S || ty > maze.Ht - 0.2 * S) { tt = 999; break; }
      tt = Math.hypot(tx - me.x, ty - me.y) / bs;
    }
    if (tt > 85) continue;
    const ang = normDeg(Math.atan2(tx - me.x, -(ty - me.y)) * DEG);
    const cand = normDeg(Math.round(ang / 10) * 10);
    const err = wrapDeg(ang - cand);
    const dd = Math.hypot(tx - me.x, ty - me.y);
    const miss = dd * Math.abs(Math.sin(rad(err)));
    if (miss > 0.155 * S) continue;
    const dirx = Math.sin(rad(cand)), diry = -Math.cos(rad(cand));
    const sx = me.x + dirx * muzzle, sy = me.y + diry * muzzle;
    const ex = me.x + dirx * dd, ey = me.y + diry * dd;
    if (wallBlocked(sx, sy, ex, ey, 0.11 * S)) continue;
    if (teamBlocked(teammates, sx, sy, ex, ey, S)) continue;
    const score = tt * 1.05 + 2;
    if (!best || score < best.score) {
      best = { angle: cand, score, kind: 'direct', target: e.id, ticks: tt };
    }
  }
  return best;
}

function traceAt(me, S, angle, maxTicks) {
  const unit = S / 50;
  const dirx = Math.sin(rad(angle)), diry = -Math.cos(rad(angle));
  const muzzle = 0.28125 * S;
  const speed = 4.5 * unit;
  const sx = me.x + dirx * muzzle, sy = me.y + diry * muzzle;
  return sim.trace_bullet(sx, sy, dirx * speed, diry * speed, me.id, maxTicks, 250);
}

function findBouncePlan(obs, me, enemies, teammates) {
  const nTanks = (obs.tanks || []).length;
  const cacheEvery = nTanks > 4 ? 5 : 3;
  if (bounceCache.round === obs.round && obs.tick - bounceCache.tick < cacheEvery && obs.tick >= bounceCache.tick) {
    return bounceCache.plan;
  }
  if (elapsedMs() > 6) return bounceCache.plan;
  const S = maze.S;
  const enemyIds = new Set(enemies.map(e => e.id));
  const mateIds = new Set(teammates.map(t => t.id));
  const stepDeg = nTanks > 4 ? 30 : 10;
  const traceMax = nTanks > 4 ? 80 : 108;
  let best = null;
  for (let a = 0; a < 360; a += stepDeg) {
    let tr;
    try { tr = traceAt(me, S, a, traceMax); } catch { continue; }
    if (!tr) continue;
    const hitId = tr.hit_tank;
    if (hitId === me.id || mateIds.has(hitId)) continue;
    const ticks = Number(tr.ticks || 90);
    const bounces = Number(tr.bounces || 0);
    if (hitId != null && enemyIds.has(hitId)) {
      if (bounces > 4 || ticks > 105) continue;
      const score = ticks * 1.18 + bounces * 8 + (tr.hit_shield ? 12 : 0);
      if (!best || score < best.score) {
        best = { angle: a, score, kind: 'bounce', target: hitId, ticks, bounces };
      }
    } else if (hitId == null && tr.hit_shield) {
      // Safe deflection: burn one shield charge without sending the bullet back at us.
      const score = Math.min(ticks, traceMax) * 0.75 + bounces * 4 + 20;
      if (!best || score < best.score) {
        best = { angle: a, score, kind: 'shield', target: enemies.length ? enemies[0].id : -1, ticks, bounces };
      }
    }
  }
  bounceCache = { tick: obs.tick, round: obs.round, plan: best };
  return best;
}

function findLaserPlan(obs, me, enemies, teammates) {
  const S = maze.S;
  const enemyIds = new Set(enemies.map(e => e.id));
  const mateIds = new Set(teammates.map(t => t.id));
  const nTanks = (obs.tanks || []).length;
  const stepDeg = nTanks > 4 ? 20 : 10;
  let best = null;
  let nearest = enemies.length ? enemies[0] : null;
  let bearing = nearest ? normDeg(Math.atan2(nearest.x - me.x, -(nearest.y - me.y)) * DEG) : 0;
  for (let a = 0; a < 360; a += stepDeg) {
    if (best && elapsedMs() > 12) break;
    let tr;
    try { tr = traceAt(me, S, a, 124); } catch { continue; }
    if (!tr) continue;
    const hitId = tr.hit_tank;
    if (hitId === me.id && !tr.hit_shield) continue;
    if (hitId != null && mateIds.has(hitId)) continue;
    const ticks = Number(tr.ticks || 128);
    const bounces = Number(tr.bounces || 0);
    let score, kind;
    if (hitId != null && enemyIds.has(hitId)) {
      score = ticks * 1.15 + bounces * 9;
      kind = 'laser';
    } else {
      const da = Math.abs(wrapDeg(a - bearing));
      score = 180 + da * 3 + bounces * 12 + ticks * 0.2;
      kind = 'laser_safe';
    }
    if (!best || score < best.score) {
      best = { angle: a, score, kind, target: nearest ? nearest.id : -1, ticks, bounces };
    }
  }
  if (!best) {
    const q = normDeg(Math.round(bearing / 10) * 10);
    best = { angle: q, score: 999, kind: 'laser_safe', target: nearest ? nearest.id : -1, ticks: 60, bounces: 0 };
  }
  return best;
}

function shotSelfUnsafe(me, angle, S, maxTicks, plan, teammates) {
  if (elapsedMs() > 13) return true;
  let tr;
  try { tr = traceAt(me, S, angle, maxTicks); } catch { return false; }
  if (!tr) return false;
  if (tr.hit_tank === me.id && !tr.hit_shield) {
    const lim = (plan && plan.kind === 'direct') ? plan.ticks + 12 : maxTicks;
    if (Number(tr.ticks || 0) <= lim) return true;
  }
  if (tr.hit_tank != null && tr.hit_tank !== me.id && teammates.some(t => t.id === tr.hit_tank)) return true;
  return false;
}

function nearestBearingPlan(me, target) {
  const ang = normDeg(Math.atan2(target.x - me.x, -(target.y - me.y)) * DEG);
  return { angle: normDeg(Math.round(ang / 10) * 10), score: 90, kind: 'bearing', target: target.id, ticks: 60 };
}

function safeMove(desiredKey, obs, me, aimPoint, horizonOverride) {
  const hasThreat = (obs.bullets && obs.bullets.length) ||
    (obs.projectiles && obs.projectiles.length) ||
    (obs.lasers && obs.lasers.length) ||
    (obs.death_rays && obs.death_rays.length);
  if (!hasThreat) return desiredKey;
  const myIndex = (obs.tanks || []).findIndex(t => t.id === me.id);
  if (myIndex < 0) return desiredKey;
  const keys = [0, 1, 2, 4, 8, 5, 9, 6, 10];
  const mkRow = k => {
    const row = new Array(obs.tanks.length).fill(0);
    row[myIndex] = k;
    return row;
  };
  const big = (obs.tanks || []).length > 4;
  const useKeys = big ? [0, 1, 2, 4, 8, 5, 9] : keys;
  let ticks = big ? 8 : 10;
  if (horizonOverride) ticks = horizonOverride;
  if (elapsedMs() > (big ? 7 : 12)) return desiredKey;
  let plans = useKeys.map(k => Array.from({ length: ticks }, () => mkRow(k)));
  let results;
  try { results = sim.probe(plans, me.id); } catch { return desiredKey; }
  if (!Array.isArray(results) || results.length !== useKeys.length) return desiredKey;
  let bestKey = desiredKey, bestScore = -1e18;
  const S = maze.S, unit = maze.unit;
  const dOld = Math.hypot(me.x - aimPoint.x, me.y - aimPoint.y);
  for (let i = 0; i < useKeys.length; i++) {
    const k = useKeys[i], r = results[i] || {};
    let score = r.hit_tick == null ? 1000 : Number(r.hit_tick) * 12;
    if (k === desiredKey) score += 60;
    if ((k & 1) && (desiredKey & 1)) score += 18;
    if ((k & 2) && (desiredKey & 2)) score += 12;
    if ((k & 4) && (desiredKey & 4)) score += 16;
    if ((k & 8) && (desiredKey & 8)) score += 16;
    if ((k & 12) === (desiredKey & 12)) score += 4;
    if (((k & 1) && (desiredKey & 2)) || ((k & 2) && (desiredKey & 1))) score -= 12;
    if (((k & 4) && (desiredKey & 8)) || ((k & 8) && (desiredKey & 4))) score -= 12;
    // approximate one-step progress toward aimPoint
    let ang = me.angle;
    if ((k & 8) && !(k & 4)) ang += 10;
    else if ((k & 4) && !(k & 8)) ang -= 10;
    let nx = me.x, ny = me.y;
    if ((k & 1) && !(k & 2)) { nx += Math.sin(rad(ang)) * 4 * unit; ny -= Math.cos(rad(ang)) * 4 * unit; }
    else if ((k & 2) && !(k & 1)) { nx -= Math.sin(rad(ang)) * 2.5 * unit; ny += Math.cos(rad(ang)) * 2.5 * unit; }
    const dNew = Math.hypot(nx - aimPoint.x, ny - aimPoint.y);
    score += clamp((dOld - dNew) / Math.max(1, unit), -4, 4);
    if (score > bestScore) { bestScore = score; bestKey = k; }
  }
  return bestKey;
}

function safeMoveSurvival(obs, me) {
  const hasThreat = (obs.bullets && obs.bullets.length) ||
    (obs.projectiles && obs.projectiles.length) ||
    (obs.lasers && obs.lasers.length) ||
    (obs.death_rays && obs.death_rays.length);
  if (!hasThreat) return 0;
  const myIndex = (obs.tanks || []).findIndex(t => t.id === me.id);
  if (myIndex < 0) return 0;
  if (elapsedMs() > 16) return 0;
  const keys = [0, 1, 2, 4, 8, 5, 9, 6, 10];
  const mkRow = k => {
    const row = new Array(obs.tanks.length).fill(0);
    row[myIndex] = k;
    return row;
  };
  const nT = (obs.tanks || []).length;
  const useKeys = nT > 4 ? [0, 1, 2, 4, 8, 5, 9] : keys;
  const ticks = nT <= 2 ? 30 : nT <= 4 ? 22 : 14;
  let plans = useKeys.map(k => Array.from({ length: ticks }, () => mkRow(k)));
  let results;
  try { results = sim.probe(plans, me.id); } catch { return 0; }
  if (!Array.isArray(results) || results.length !== useKeys.length) return 0;
  let bestKey = 0, bestScore = -1e18;
  for (let i = 0; i < useKeys.length; i++) {
    const k = useKeys[i], r = results[i] || {};
    let score = r.hit_tick == null ? 5000 : Number(r.hit_tick) * 20;
    if (k === 0) score += 8;
    if ((k & (1 | 4 | 8)) && (k & (1 | 4 | 8)) !== 0 && k !== 0 && k !== 2) score += 2;
    if (score > bestScore) { bestScore = score; bestKey = k; }
  }
  return bestKey;
}

function chooseGoal(obs, me, enemies, S) {
  let target = null, bestD = Infinity;
  for (const e of enemies) {
    const d = Math.hypot(e.x - me.x, e.y - me.y);
    if (d < bestD) { bestD = d; target = e; }
  }
  let crate = null, crateD = Infinity;
  for (const c of (obs.crates || [])) {
    if (c.weapon === 'frag' && (me.weapon === 'bullet' || !me.weapon)) continue;
    if (c.weapon === 'remote' && (me.weapon === 'bullet' || !me.weapon)) continue;
    const eligible = (c.weapon && (me.weapon === 'bullet' || !me.weapon)) ||
      (c.equip && !me.equipment);
    if (!eligible) continue;
    const d = Math.hypot(c.x - me.x, c.y - me.y);
    if (d < crateD) { crateD = d; crate = c; }
  }
  if (!target) return crate ? { x: crate.x, y: crate.y, type: 'crate' } : null;
  if (crate && (crateD < bestD + 1.4 * S || bestD > 2.7 * S)) {
    return { x: crate.x, y: crate.y, type: 'crate' };
  }
  return { x: target.x, y: target.y, type: 'enemy', target };
}

function nextWaypoint(me, goal) {
  const S = maze.S;
  const myCell = cellOf(maze, me.x, me.y);
  const gCell = cellOf(maze, goal.x, goal.y);
  let wx = goal.x, wy = goal.y;
  if (myCell.c !== gCell.c || myCell.r !== gCell.r) {
    const field = fieldTo(gCell.c, gCell.r, myCell.c, myCell.r);
    const curD = field[myCell.r * maze.w + myCell.c];
    if (curD > 0) {
      let best = null, bestD = curD;
      for (const [nc, nr] of neighborsOf(maze, myCell.c, myCell.r)) {
        const nd = field[nr * maze.w + nc];
        if (nd >= 0 && nd < bestD) { bestD = nd; best = [nc, nr]; }
      }
      if (best) {
        wx = (best[0] + 0.5) * S;
        wy = (best[1] + 0.5) * S;
      }
    }
  }
  return { x: wx, y: wy };
}

function pathToward(obs, me, goal) {
  const S = maze.S;
  const wp = nextWaypoint(me, goal);
  const wx = wp.x, wy = wp.y;
  const ang = normDeg(Math.atan2(wx - me.x, -(wy - me.y)) * DEG);
  const diff = wrapDeg(ang - me.angle);
  let key = 0;
  if (diff > 5) key |= 8;
  else if (diff < -5) key |= 4;
  if (Math.abs(diff) <= 24) key |= 1;
  else if (Math.abs(diff) >= 155) key |= 2;
  return { key, waypoint: { x: wx, y: wy }, diff };
}

function nearestThreat(obs, me, S) {
  let best = Infinity;
  const consider = (o, extra) => {
    const d = Math.hypot((o.x || 0) - me.x, (o.y || 0) - me.y);
    if (d < best) best = d;
  };
  for (const b of (obs.bullets || [])) {
    if (b.owner !== me.id) consider(b);
  }
  for (const p of (obs.projectiles || [])) {
    if (p.owner !== me.id) consider(p);
  }
  for (const d of (obs.death_rays || [])) {
    if (d.owner !== me.id) consider({ x: (d.end && d.end[0]) || me.x, y: (d.end && d.end[1]) || me.y });
  }
  return best;
}

function weaponCn(w) {
  return ({
    laser: '激光', frag: '破片弹', gatling: '加特林', homing: '追踪弹',
    remote: '遥控弹', death_ray: '死光', mine: '地雷',
  })[w] || '特殊武器';
}

function decide(obs) {
  const meTank = (obs.tanks || []).find(t => t.id === obs.my_id);
  const me = Object.assign({}, meTank || {}, obs.me || {});
  if (me.id == null) me.id = obs.my_id;
  if (obs.round !== lastRound) {
    lastRound = obs.round;
    prevFire = false; prevForward = false;
    lastShotTick = -9999; lastSpecialTick = -9999; lastMineDropTick = -9999;
    lastObsTick = -9999; prevTanks = new Map();
    fieldCache = new Map();
    bounceCache = { tick: -9999, round: obs.round, plan: null };
    gatlingStart = -9999;
    sayTick = -9999; lastSayCategory = '';
    currentRoundLog = [];
    hazards = new Map();
    hazardVersion++;
    prevWeapon = 'bullet';
  }
  if (obs.maze && (!maze || maze.w !== Number(obs.maze.width) || maze.h !== Number(obs.maze.height))) {
    maze = buildMaze(obs.maze);
    fieldCache = new Map();
  } else if (obs.maze && maze) {
    // wall layout only changes between rounds/rooms; refresh on wall-count change defensively
    if (maze.rects.length !== (obs.maze.walls || []).length) {
      maze = buildMaze(obs.maze);
      fieldCache = new Map();
    }
  }
  if (!maze) maze = buildMaze({ width: 3, height: 3, scale: 128, walls: [] });

  // Remember visible mines (they later cloak and vanish from observations).
  let hazardChanged = false;
  for (const mn of (obs.mines || [])) {
    if (!Number.isFinite(mn.x) || !Number.isFinite(mn.y)) continue;
    const mc = cellOf(maze, mn.x, mn.y);
    const hkey = `${mc.c},${mc.r}`;
    if (!hazards.has(hkey)) {
      hazards.set(hkey, { x: mn.x, y: mn.y, owner: mn.owner, tick: obs.tick });
      hazardChanged = true;
    }
  }
  for (const ev of (obs.events || [])) {
    if (ev.kind === 'detonated' && ev.weapon === 'mine' && Number.isFinite(ev.x) && Number.isFinite(ev.y)) {
      for (const [hkey, h] of hazards) {
        if (Math.hypot(h.x - ev.x, h.y - ev.y) < 0.75 * maze.S) {
          hazards.delete(hkey); hazardChanged = true;
        }
      }
    }
  }
  if (hazardChanged) { hazardVersion++; fieldCache = new Map(); }

  // Update velocities
  const newPrev = new Map();
  for (const t of (obs.tanks || [])) {
    const p = prevTanks.get(t.id);
    let vx = 0, vy = 0;
    if (p && lastObsTick === obs.tick - 1 && t.alive && p.alive) {
      vx = t.x - p.x; vy = t.y - p.y;
      const sp = Math.hypot(vx, vy);
      if (sp > 0.24 * maze.S) { vx = vx / sp * 0.16 * maze.S; vy = vy / sp * 0.16 * maze.S; }
    }
    newPrev.set(t.id, { x: t.x, y: t.y, alive: !!t.alive, vx, vy });
  }
  prevTanks = newPrev;
  lastObsTick = obs.tick;

  let out = {
    round: obs.round, tick: obs.tick,
    forward: false, backward: false, left: false, right: false, fire: false,
  };
  let thought = '搜索敌人';
  let sayText = undefined;
  let sayCategory = '';

  if (!me || !me.alive) {
    prevFire = false; prevForward = false;
    thought = '已阵亡';
    return finalize(obs, out, thought, sayText, sayCategory);
  }

  const S = maze.S, unit = maze.unit;
  const enemies = enemiesOf(obs, me);
  const teammates = friendsOf(obs, me);
  const weapon = me.weapon || 'bullet';
  const equipKind = me.equipment && me.equipment.kind;
  if (weapon !== 'gatling') gatlingStart = -9999;
  prevWeapon = weapon;

  // Survival mode once no enemy is alive (aftermath still allows bullets/mines to kill).
  if (!enemies.length || obs.phase === 'aftermath') {
    const myRemoteSurv = (obs.projectiles || []).find(p => p.kind === 'remote' && p.owner === me.id);
    if (me.my_rc_missile || myRemoteSurv) {
      const m = me.my_rc_missile || myRemoteSurv;
      const desired = normDeg(Math.atan2(m.x - me.x, -(m.y - me.y)) * DEG);
      const cur = Number.isFinite(m.angle) ? m.angle : (Math.atan2(m.vx || 0, -(m.vy || 0)) * DEG);
      const diff = wrapDeg(desired - normDeg(cur));
      if (diff > 7) out.right = true;
      else if (diff < -7) out.left = true;
      prevFire = false; prevForward = false;
      return finalize(obs, out, '躲避导弹', '保持安全，等待胜利', 'survive');
    }
    const activeRaySurv = me.my_death_ray || (obs.death_rays || []).find(d => d.owner === me.id);
    if (activeRaySurv) {
      prevFire = false; prevForward = false;
      return finalize(obs, out, '死光发射', '死光正在发射', 'survive');
    }
    if (equipKind === 'el_toro' && me.equipment &&
        (me.equipment.phase === 'charge' || me.equipment.phase === 'running')) {
      out.forward = true; prevFire = false; prevForward = true;
      return finalize(obs, out, '蛮牛冲锋', '蛮牛冲锋', 'survive');
    }
    let desiredSurv = 0;
    const myCellSurv = cellOf(maze, me.x, me.y);
    let nearHaz = null, nearHazD = Infinity;
    for (const h of hazards.values()) {
      const hd = Math.hypot(h.x - me.x, h.y - me.y);
      if (hd < nearHazD) { nearHazD = hd; nearHaz = h; }
    }
    if (nearHaz && nearHazD < 0.9 * S) {
      let bestGoal = null, bestScore = -Infinity;
      for (const [nc, nr] of neighborsOf(maze, myCellSurv.c, myCellSurv.r)) {
        const hkey = `${nc},${nr}`;
        if (hazards.has(hkey)) continue;
        const cx = (nc + 0.5) * S, cy = (nr + 0.5) * S;
        const sc = Math.hypot(cx - nearHaz.x, cy - nearHaz.y);
        if (sc > bestScore) { bestScore = sc; bestGoal = { x: cx, y: cy }; }
      }
      if (bestGoal) desiredSurv = pathToward(obs, me, bestGoal).key;
    }
    const survAim = { x: me.x + Math.sin(rad(me.angle)) * S, y: me.y - Math.cos(rad(me.angle)) * S };
    const survThreats = (obs.bullets && obs.bullets.length) ||
      (obs.projectiles && obs.projectiles.length) ||
      (obs.lasers && obs.lasers.length) ||
      (obs.death_rays && obs.death_rays.length);
    let survKey;
    if (survThreats) {
      survKey = safeMoveSurvival(obs, me);
      if (nearHaz && nearHazD < 0.55 * S) survKey = desiredSurv;
    } else {
      survKey = safeMove(desiredSurv, obs, me, survAim);
    }
    out.forward = !!(survKey & 1); out.backward = !!(survKey & 2);
    out.left = !!(survKey & 4); out.right = !!(survKey & 8);
    out.fire = false;
    prevFire = false; prevForward = out.forward;
    const survThought = (obs.bullets && obs.bullets.length) || (obs.projectiles && obs.projectiles.length) ? '躲避残弹' : '等待胜利';
    return finalize(obs, out, survThought, '敌人已清除，注意残弹', 'survive');
  }

  // Remote missile steering takes over all controls.
  const myRemoteProj = (obs.projectiles || []).find(p => p.kind === 'remote' && p.owner === me.id);
  if (me.my_rc_missile || myRemoteProj) {
    const m = me.my_rc_missile || myRemoteProj;
    let target = null, bd = Infinity;
    for (const e of enemies) {
      const d = Math.hypot(e.x - m.x, e.y - m.y);
      if (d < bd) { bd = d; target = e; }
    }
    if (target) {
      const vel = getVel(target.id);
      const tt = clamp(bd / (4.5 * unit), 0, 22);
      const px = target.x + vel.vx * tt, py = target.y + vel.vy * tt;
      const desired = normDeg(Math.atan2(px - m.x, -(py - m.y)) * DEG);
      const cur = Number.isFinite(m.angle) ? m.angle : (Math.atan2(m.vx || 0, -(m.vy || 0)) * DEG);
      const diff = wrapDeg(desired - normDeg(cur));
      if (diff > 7) { out.right = true; out.left = false; }
      else if (diff < -7) { out.left = true; out.right = false; }
    }
    prevFire = false; prevForward = false;
    thought = '操控导弹';
    sayCategory = 'remote'; sayText = '遥控弹已发射，正在引导';
    return finalize(obs, out, thought, sayText, sayCategory);
  }

  // Death ray active: tank locked, no controls needed.
  const activeRay = me.my_death_ray || (obs.death_rays || []).find(d => d.owner === me.id);
  if (activeRay) {
    prevFire = false; prevForward = false;
    thought = activeRay.phase === 'charging' ? '死光蓄力' : '死光发射';
    sayCategory = 'death_ray'; sayText = '死光正在发射，注意避让';
    return finalize(obs, out, thought, sayText, sayCategory);
  }

  // El Toro active: push forward through the charge.
  if (equipKind === 'el_toro' && me.equipment &&
      (me.equipment.phase === 'charge' || me.equipment.phase === 'running')) {
    out.forward = true;
    prevForward = true; prevFire = false;
    thought = '蛮牛冲锋';
    sayCategory = 'el_toro'; sayText = '蛮牛冲锋，请让开路线';
    return finalize(obs, out, thought, sayText, sayCategory);
  }

  // Sort enemies nearest first.
  enemies.sort((a, b) => dist(me, a) - dist(me, b));
  const target = enemies.length ? enemies[0] : null;
  const manyFfa = enemies.length >= 3 && teammates.length === 0;
  let fleeActive = false;
  let plan = null;
  let needAim = false;
  let detonateFrag = false;
  let activeFrag = weapon === 'frag' && me.my_frag;
  let fragInFlight = !!activeFrag;
  let mineDrop = false;
  let elToroTrigger = false;
  let gatlingHold = false;
  let gatlingCanStart = false;
  let gatlingWallClear = false;
  let directBearing = target ? nearestBearingPlan(me, target) : null;
  let specialAim = false;
  let homingFlee = false;

  if (target) {
    if (weapon === 'bullet') {
      const elToroReady = equipKind === 'el_toro' && me.equipment &&
        (me.equipment.phase === 'ready' || me.equipment.phase == null);
      if (elToroReady) {
        // With El Toro ready, pressing fire charges El Toro instead of shooting.
        const dd = dist(me, target);
        const vel = getVel(target.id);
        let leadT = 10 + dd / (8 * unit);
        let px = target.x, py = target.y;
        for (let i = 0; i < 3; i++) {
          leadT = clamp(leadT, 10, 24);
          px = target.x + vel.vx * leadT;
          py = target.y + vel.vy * leadT;
          leadT = 10 + Math.hypot(px - me.x, py - me.y) / (8 * unit);
        }
        const inside = px > 0.2 * S && px < maze.W - 0.2 * S && py > 0.2 * S && py < maze.Ht - 0.2 * S;
        const predOff = Math.hypot(px - target.x, py - target.y);
        const angT = normDeg(Math.atan2(px - me.x, -(py - me.y)) * DEG);
        const curAngT = normDeg(Math.atan2(target.x - me.x, -(target.y - me.y)) * DEG);
        const offAng = Math.abs(wrapDeg(angT - curAngT));
        const candT = normDeg(Math.round(angT / 10) * 10);
        const tp = { angle: candT, score: 1, kind: 'toro', target: target.id, ticks: 10 };
        const dirx = Math.sin(rad(candT)), diry = -Math.cos(rad(candT));
        const muzzle = 0.28125 * S;
        const pd = Math.hypot(px - me.x, py - me.y);
        const straight = !wallBlocked(me.x + dirx * muzzle, me.y + diry * muzzle,
          me.x + dirx * Math.max(muzzle + 4, pd), me.y + diry * Math.max(muzzle + 4, pd), 0.07 * S);
        const friendAhead = teamBlocked(teammates, me.x, me.y, px, py, S);
        if (inside && predOff < 1.35 * S && offAng < 30 && dd < 2.15 * S && pd < 2.25 * S && straight && !friendAhead) {
          elToroTrigger = true;
          plan = tp;
          needAim = true;
        } else {
          plan = null;
          needAim = false;
        }
      } else {
        const dp = findDirectPlan(obs, me, enemies, teammates, false);
        const bp = findBouncePlan(obs, me, enemies, teammates);
        if (dp && (!bp || dp.score <= bp.score + 4)) plan = dp;
        else if (bp) plan = bp;
        else if (dp) plan = dp;
        needAim = !!plan;
      }
    } else if (weapon === 'laser') {
      plan = findLaserPlan(obs, me, enemies, teammates);
      needAim = true;
      specialAim = true;
    } else if (weapon === 'frag' && !fragInFlight) {
      const bp = findBouncePlan(obs, me, enemies, teammates);
      let losBlocked = true;
      if (bp && bp.target != null) {
        const te = enemies.find(e => e.id === bp.target);
        if (te && !wallBlocked(me.x, me.y, te.x, te.y, 0.05 * S)) losBlocked = false;
      }
      plan = (bp && bp.kind === 'bounce' && bp.bounces >= 1 && losBlocked) ? bp : null;
      needAim = !!plan;
      specialAim = true;
    } else if (weapon === 'frag' && fragInFlight) {
      const f = me.my_frag;
      let enemyNear = false;
      for (const e of enemies) {
        if (Math.hypot(e.x - f.x, e.y - f.y) < 0.52 * S &&
            !wallBlocked(f.x, f.y, e.x, e.y, 0.02 * S)) { enemyNear = true; break; }
      }
      const selfSafe = wallBlocked(f.x, f.y, me.x, me.y, 0);
      let matesSafe = true;
      for (const tm of teammates) {
        if (!wallBlocked(f.x, f.y, tm.x, tm.y, 0)) { matesSafe = false; break; }
      }
      detonateFrag = enemyNear && selfSafe && matesSafe;
      needAim = false;
    } else if (weapon === 'gatling') {
      const dp = findDirectPlan(obs, me, enemies, teammates, true);
      plan = dp || null;
      needAim = !!plan;
      specialAim = true;
      if (plan) {
        const dirx = Math.sin(rad(plan.angle)), diry = -Math.cos(rad(plan.angle));
        const muzzle = 0.28125 * S;
        const mx = me.x + dirx * muzzle, my = me.y + diry * muzzle;
        const clearD = clamp(dist(me, target) - 0.22 * S, 0.38 * S, 1.1 * S);
        gatlingWallClear = !wallBlocked(mx, my, mx + dirx * clearD, my + diry * clearD, 0);
      }
      const g = me.gatling || {};
      const diffAim = plan ? Math.abs(wrapDeg(plan.angle - me.angle)) : 0;
      if (obs.tick - gatlingStart < 78 && gatlingStart >= 0 && plan && gatlingWallClear) {
        gatlingHold = true;
        if (g.shots_left === 0 && obs.tick - gatlingStart > 14 && !g.warmup_left && !g.active) gatlingHold = false;
      } else if (gatlingStart < 0 && diffAim <= 18 && plan && gatlingWallClear) {
        gatlingCanStart = true;
      }
      if (obs.tick - gatlingStart >= 78) gatlingHold = false;
    } else if (weapon === 'homing') {
      const dp = findDirectPlan(obs, me, enemies, teammates, true);
      const bp = findBouncePlan(obs, me, enemies, teammates);
      plan = (dp && (!bp || dp.score <= bp.score + 4)) ? dp : (bp || dp);
      if (!plan) {
        // pick a heading that does not obviously self-hit during straight flight
        const wp = nextWaypoint(me, target);
        const corrAng = normDeg(Math.atan2(wp.x - me.x, -(wp.y - me.y)) * DEG);
        const corrQ = normDeg(Math.round(corrAng / 10) * 10);
        const tryOrder = [corrQ, directBearing.angle];
        for (let a = 0; a < 360; a += 10) if (!tryOrder.includes(a)) tryOrder.push(a);
        for (const a of tryOrder) {
          try {
            const tr = traceAt(me, S, a, 58);
            if (tr.hit_tank === me.id) continue;
            let friendly = false;
            if (tr.hit_tank != null && teammates.some(t => t.id === tr.hit_tank)) friendly = true;
            if (friendly) continue;
            plan = { angle: a, score: 95, kind: 'bearing', target: target.id, ticks: 55 };
            break;
          } catch {}
        }
      }
      needAim = !!plan;
      specialAim = true;
    } else if (weapon === 'remote') {
      const dp = findDirectPlan(obs, me, enemies, teammates, true);
      const bp = findBouncePlan(obs, me, enemies, teammates);
      plan = (dp && (!bp || dp.score <= bp.score + 4)) ? dp : (bp || null);
      if (!plan) plan = directBearing;
      needAim = true;
      specialAim = true;
    } else if (weapon === 'death_ray') {
      plan = directBearing;
      // avoid teammates in the beam cone
      if (plan) {
        let unsafe = false;
        const td = dist(me, target);
        for (const tm of teammates) {
          const a = normDeg(Math.atan2(tm.x - me.x, -(tm.y - me.y)) * DEG);
          const da = Math.abs(wrapDeg(a - plan.angle));
          if (da < 14 && dist(me, tm) < td + 0.35 * S) { unsafe = true; break; }
        }
        if (unsafe) plan = null;
      }
      needAim = !!plan;
      specialAim = true;
    } else if (weapon === 'mine') {
      if (!prevFire && obs.tick - lastMineDropTick >= 11) mineDrop = true;
      needAim = false;
    } else {
      plan = directBearing;
      needAim = !!plan;
    }
  }

  // Goal and movement
  let goal = chooseGoal(obs, me, enemies, S);
  if (manyFfa && target && weapon === 'bullet' && plan) {
    const elToroReadyNow = equipKind === 'el_toro' && me.equipment &&
      (me.equipment.phase === 'ready' || me.equipment.phase == null);
    if (!elToroReadyNow) {
      if (plan.kind !== 'direct' || Math.abs(wrapDeg(plan.angle - me.angle)) > 25) {
        plan = null; needAim = false;
      }
    }
  }
  if (manyFfa && target && dist(me, target) < 2.9 * S) {
    const myC = cellOf(maze, me.x, me.y);
    const eC = cellOf(maze, target.x, target.y);
    const fld = fieldTo(eC.c, eC.r, myC.c, myC.r);
    const curD = fld[myC.r * maze.w + myC.c];
    let bestGoal = null, bestD = -1;
    for (const [nc, nr] of neighborsOf(maze, myC.c, myC.r)) {
      if (hazards.has(`${nc},${nr}`)) continue;
      const nd = fld[nr * maze.w + nc];
      if (nd > bestD) { bestD = nd; bestGoal = { x: (nc + 0.5) * S, y: (nr + 0.5) * S }; }
    }
    if (bestGoal && bestD > curD) { goal = bestGoal; fleeActive = true; }
  }
  if (weapon === 'homing') {
    const ownHoming = (obs.projectiles || []).find(p => p.kind === 'homing' && p.owner === me.id);
    if (ownHoming) {
      const myC = cellOf(maze, me.x, me.y);
      const mC = cellOf(maze, ownHoming.x, ownHoming.y);
      const fld = fieldTo(mC.c, mC.r, myC.c, myC.r);
      const dSelf = fld[myC.r * maze.w + myC.c];
      let minEnemyD = Infinity;
      for (const e of enemies) {
        const ec = cellOf(maze, e.x, e.y);
        const de = fld[ec.r * maze.w + ec.c];
        if (de >= 0 && de < minEnemyD) minEnemyD = de;
      }
      if (dSelf >= 0 && minEnemyD < Infinity && dSelf < minEnemyD) {
        homingFlee = true;
        let bestGoal = null, bestD = -1;
        for (const [nc, nr] of neighborsOf(maze, myC.c, myC.r)) {
          if (hazards.has(`${nc},${nr}`)) continue;
          const nd = fld[nr * maze.w + nc];
          if (nd > bestD) { bestD = nd; bestGoal = { x: (nc + 0.5) * S, y: (nr + 0.5) * S }; }
        }
        if (bestGoal) goal = bestGoal;
      }
    }
  }
  let moveInfo = { key: 0, waypoint: goal ? { x: goal.x, y: goal.y } : { x: me.x + Math.sin(rad(me.angle)) * S, y: me.y - Math.cos(rad(me.angle)) * S }, diff: 0 };
  if (goal) moveInfo = pathToward(obs, me, goal);

  let desiredKey = 0;
  if (needAim && plan) {
    const diffAim = wrapDeg(plan.angle - me.angle);
    if (manyFfa && fleeActive && Math.abs(diffAim) > 35) {
      desiredKey = moveInfo.key;
    } else {
      if (diffAim > 5) desiredKey |= 8;
      else if (diffAim < -5) desiredKey |= 4;
      if (manyFfa && fleeActive) {
        if (Math.abs(diffAim) <= 20) desiredKey |= 2;
      } else if (!(weapon === 'gatling' && gatlingHold) &&
          Math.abs(diffAim) <= 12 && Math.abs(wrapDeg(moveInfo.diff)) <= 20) desiredKey |= 1;
    }
  } else {
    desiredKey = moveInfo.key;
  }
  if (homingFlee) desiredKey = moveInfo.key;
  if (fragInFlight && !needAim && me.my_frag) {
    const f = me.my_frag;
    const awayAng = normDeg(Math.atan2(me.x - f.x, -(me.y - f.y)) * DEG);
    const dAway = wrapDeg(awayAng - me.angle);
    desiredKey = 0;
    if (dAway > 5) desiredKey |= 8;
    else if (dAway < -5) desiredKey |= 4;
    if (Math.abs(dAway) <= 25) desiredKey |= 1;
  }
  if (elToroTrigger) desiredKey = 1;

  const aimPoint = (needAim && plan) ? { x: me.x + Math.sin(rad(plan.angle)) * S, y: me.y - Math.cos(rad(plan.angle)) * S } :
    (plan ? { x: me.x + Math.sin(rad(plan.angle)) * S, y: me.y - Math.cos(rad(plan.angle)) * S } : moveInfo.waypoint);
  let key = safeMove(desiredKey, obs, me, aimPoint, manyFfa ? 12 : 0);
  if (elToroTrigger && !(key & 1)) key = desiredKey; // commit the charge
  if (fragInFlight && detonateFrag) {
    // keep aiming turret toward nearest enemy while waiting to detonate
    if (target) {
      const dAim = wrapDeg(normDeg(Math.atan2(target.x - me.x, -(target.y - me.y)) * DEG) - me.angle);
      if (dAim > 5) key = (key & ~4) | 8;
      else if (dAim < -5) key = (key & ~8) | 4;
    }
  }

  // Firing decisions
  let fire = false;
  const aligned = plan && Math.abs(wrapDeg(plan.angle - me.angle)) <= 0.6;
  const threatNear = nearestThreat(obs, me, S) < 3.2 * S;

  if (elToroTrigger && aligned && !prevFire && obs.tick - lastSpecialTick >= 3) {
    fire = true;
    lastSpecialTick = obs.tick;
    thought = '蛮牛冲锋';
    sayCategory = 'el_toro'; sayText = '准备蛮牛冲锋，跟我上';
  } else if (weapon === 'bullet') {
    const elToroReadyFire = equipKind === 'el_toro' && me.equipment &&
      (me.equipment.phase === 'ready' || me.equipment.phase == null);
    const liveB = me.live_bullets || 0;
    const riskyBounce = plan && ((plan.kind === 'bounce' && liveB >= 4) ||
      (plan.kind === 'shield' && liveB >= 2));
    const selfUnsafe = plan && plan.kind === 'direct' && shotSelfUnsafe(me, plan.angle, S, 250, plan, teammates);
    if (!elToroReadyFire && plan && aligned && !prevFire && !riskyBounce && !selfUnsafe && obs.tick - lastShotTick >= 2 &&
        (me.live_bullets || 0) < (me.max_bullets || 5)) {
      // guard against self-hit from moving forward twice after the shot
      if (lastShotTick === obs.tick - 2 && prevForward && (key & 1)) key &= ~1;
      fire = true;
      lastShotTick = obs.tick;
      thought = '开火压制';
      sayCategory = 'fire'; sayText = '正在压制敌方火力';
    }
  } else if (weapon === 'laser') {
    if (plan && aligned && !prevFire && obs.tick - lastSpecialTick >= 10) {
      fire = true; lastSpecialTick = obs.tick;
      thought = '使用激光'; sayCategory = 'special'; sayText = '激光准备就绪，正在瞄准';
    }
  } else if (weapon === 'frag') {
    if (fragInFlight) {
      if (detonateFrag && !prevFire && obs.tick - lastSpecialTick >= 2) {
        fire = true; lastSpecialTick = obs.tick;
        thought = '引爆破片'; sayCategory = 'special'; sayText = '破片弹引爆，注意范围';
      }
    } else if (plan && aligned && !prevFire && obs.tick - lastSpecialTick >= 3) {
      fire = true; lastSpecialTick = obs.tick;
      thought = '使用破片弹'; sayCategory = 'special'; sayText = '破片弹已发射，准备引爆';
    }
  } else if (weapon === 'gatling') {
    if (gatlingHold && plan && gatlingWallClear) {
      fire = true;
      thought = '加特林扫射'; sayCategory = 'fire'; sayText = '加特林开火，注意弹道';
    } else if (gatlingCanStart && plan && gatlingWallClear && (!prevFire)) {
      gatlingStart = obs.tick;
      fire = true;
      thought = '加特林预热'; sayCategory = 'fire'; sayText = '加特林预热中';
    }
  } else if (weapon === 'homing') {
    const myHoming = (obs.projectiles || []).find(p => p.kind === 'homing' && p.owner === me.id);
    if (!myHoming && plan && aligned && !prevFire && obs.tick - lastSpecialTick >= 4) {
      fire = true; lastSpecialTick = obs.tick;
      thought = '发射追踪弹'; sayCategory = 'special'; sayText = '追踪弹发射，注意躲避';
    }
  } else if (weapon === 'remote') {
    if (plan && aligned && !prevFire && obs.tick - lastSpecialTick >= 4) {
      fire = true; lastSpecialTick = obs.tick;
      thought = '发射遥控弹'; sayCategory = 'special'; sayText = '遥控弹发射，正在制导';
    }
  } else if (weapon === 'death_ray') {
    const enemyRay = enemies.some(e => e.weapon === 'death_ray');
    const enemyLockedOrRay = enemies.some(e => e.control_locked) ||
      (obs.death_rays || []).some(d => d.owner !== me.id);
    const duelWait = enemyRay && obs.tick < 22 && !enemyLockedOrRay;
    if (!duelWait && plan && aligned && !prevFire && obs.tick - lastSpecialTick >= 4) {
      fire = true; lastSpecialTick = obs.tick;
      thought = '死光蓄力'; sayCategory = 'death_ray'; sayText = '死光准备发射，请避开射线';
    }
  } else if (weapon === 'mine') {
    if (mineDrop) {
      fire = true; lastMineDropTick = obs.tick;
      thought = '布设地雷'; sayCategory = 'special'; sayText = '正在布设地雷，注意绕行';
    }
  }

  // Thought / say derived states
  if (!thought || thought === '搜索敌人') {
    if (goal && goal.type === 'crate') thought = '去捡道具';
    else if (plan && !aligned) thought = specialAim ? '使用道具' : '瞄准敌车';
    else if (threatNear && obs.bullets && obs.bullets.length) thought = '躲避弹幕';
    else if (needAim) thought = '瞄准敌车';
    else thought = '搜索敌人';
  }
  if (!sayCategory) {
    if (goal && goal.type === 'crate') { sayCategory = 'crate'; sayText = '我去捡道具，帮我掩护'; }
    else if (threatNear && obs.bullets && obs.bullets.length) { sayCategory = 'dodge'; sayText = '小心炮弹，我在躲避'; }
    else if (plan && aligned) { sayCategory = 'aim'; sayText = '已瞄准敌人，准备开火'; }
    else if (weapon !== 'bullet') { sayCategory = 'special'; sayText = `拿着${weaponCn(weapon)}，准备使用`; }
    else { sayCategory = 'search'; sayText = '搜索敌人，保持分散'; }
  }

  out.forward = !!(key & 1);
  out.backward = !!(key & 2);
  out.left = !!(key & 4);
  out.right = !!(key & 8);
  out.fire = !!fire;
  prevFire = out.fire;
  prevForward = out.forward;
  return finalize(obs, out, thought, sayText, sayCategory);
}

function finalize(obs, out, thought, sayText, sayCategory) {
  const teamMode = (obs.me && obs.me.team != null) ||
    ((obs.tanks || []).some(t => t.team != null)) ||
    ((obs.tanks || []).some(t => t.id === obs.my_id && t.team != null));
  if (teamMode && sayText && obs.tick - sayTick >= 32) {
    out.say = String(sayText).slice(0, 64);
    sayTick = obs.tick;
    lastSayCategory = sayCategory;
  }
  if (obs.tick === 0 || obs.tick - thoughtTick >= 5) {
    const chars = Array.from(thought || '');
    out.thought = chars.slice(0, 8).join('');
    thoughtTick = obs.tick;
  }
  return out;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', line => {
  if (!line) return;
  let obs;
  try { obs = JSON.parse(line); } catch { return; }
  if (obs.type === 'end') { try { rl.close(); } catch {} process.exit(0); }
  if (obs.type !== 'tick') return;
  tickStart = performance.now();
  let action;
  try {
    // Load current observation into the zero-cheat simulator before probes/traces.
    if (obs.maze) {
      try { sim.load_obs(obs); } catch {}
    }
    action = decide(obs);
  } catch (err) {
    action = {
      round: obs.round, tick: obs.tick,
      forward: false, backward: false, left: false, right: false, fire: false,
      thought: '待命中',
    };
  }
  process.stdout.write(JSON.stringify(action) + '\n');
});
