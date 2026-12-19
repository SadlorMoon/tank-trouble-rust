'use strict';
// Tank Trouble Pure-4399 Bot v1: simulator-verified aim, rolling-horizon dodge, item & team play.
const path = require('path');
const fs = require('fs');
const { SimClient } = require('./sim_client.js');
const sim = new SimClient(path.join(__dirname, 'sim.wasm'));

const wrap180 = d => { d = (d + 180) % 360; if (d < 0) d += 360; return d - 180; };
const wrap360 = d => { d %= 360; if (d < 0) d += 360; return d; };
const headingOf = (dx, dy) => wrap360(Math.atan2(dx, -dy) * 180 / Math.PI);
const F = 1, B = 2, L = 4, R = 8, FIRE = 16;
const hb = () => process.hrtime.bigint();
function elapsedMs() {
  return state.tickStartNs ? Number(hb() - state.tickStartNs) / 1e6 : 0;
}

const state = {
  round: null,
  prevFire: false,
  mapKey: null,
  map: null,
  history: new Map(),
  knownMines: [],
  lastThought: '',
  lastThoughtTick: -99,
  lastSayTick: -99,
  lastSayText: '',
  lastSayKey: '',
  lastIdleSayTick: -99,
  teammateClaimFrom: null,
  teammateClaimTick: -999,
  teammateClaimCrate: null,
  orbitCell: null,
  orbitRefresh: -99,
  targetRefresh: -99,
  lastCrateKey: '',
  lastCrateSayTick: -99,
  lastSpecialSayTick: -99,
  lastNearSayTick: -99,
  lastMineDropTick: -99,
  lastFragFireTick: -99,
  lastHomingTestTick: -99,
  lastWeapon: '',
  weaponSince: 0,
  myLaserPts: null,
  myLaserUntil: -1,
  curTick: 0,
  rejectedAim: new Map(),
  lastStartSayRound: null,
  remoteAngle: null,
  remoteWasActive: false,
  stuckTicks: 0,
  lastPos: null,
  reverseUntil: 0,
  errorCount: 0,
  tickStartNs: 0,
  budgetScale: 1,
  lastProbeMs: 0,
  // persistent wasm scratch buffers
  rowPtr: 0, rowN: 0,
  probePtr: 0, probeCap: 0,
};

// ---------------- map / pathfinding ----------------
function buildMap(mz) {
  const W = mz.width, H = mz.height;
  const S = mz.scale || Math.min(692 / (W + 0.125), 400 / (H + 0.125));
  const T = mz.wall_thickness != null ? mz.wall_thickness : 2 * Math.floor(S / 16);
  const half = T / 2;
  const vSeg = new Uint8Array((W + 1) * H);
  const hSeg = new Uint8Array((H + 1) * W);
  for (let gy = 0; gy < H; gy++) { vSeg[gy * (W + 1)] = 1; vSeg[gy * (W + 1) + W] = 1; }
  for (let gx = 0; gx < W; gx++) { hSeg[gx] = 1; hSeg[H * W + gx] = 1; }
  const rects = [];
  for (const w of (mz.walls || [])) {
    const x1 = w[0], y1 = w[1], x2 = w[2], y2 = w[3];
    if (Math.abs(y1 - y2) < 1e-6) rects.push([Math.min(x1, x2) - half, y1 - half, Math.max(x1, x2) + half, y1 + half]);
    else if (Math.abs(x1 - x2) < 1e-6) rects.push([x1 - half, Math.min(y1, y2) - half, x1 + half, Math.max(y1, y2) + half]);
    const gx1 = Math.round(x1 / S), gy1 = Math.round(y1 / S);
    const gx2 = Math.round(x2 / S), gy2 = Math.round(y2 / S);
    if (Math.abs(y1 - y2) < 1e-6) {
      const gy = gy1;
      if (gy >= 0 && gy <= H) {
        for (let x = Math.max(0, Math.min(gx1, gx2)); x < Math.min(W, Math.max(gx1, gx2)); x++) hSeg[gy * W + x] = 1;
      }
    } else if (Math.abs(x1 - x2) < 1e-6) {
      const gx = gx1;
      if (gx >= 0 && gx <= W) {
        for (let y = Math.max(0, Math.min(gy1, gy2)); y < Math.min(H, Math.max(gy1, gy2)); y++) vSeg[y * (W + 1) + gx] = 1;
      }
    }
  }
  // outer boundaries (may already be present in walls list)
  rects.push([-half, -half, half, H * S + half]);
  rects.push([W * S - half, -half, W * S + half, H * S + half]);
  rects.push([-half, -half, W * S + half, half]);
  rects.push([-half, H * S - half, W * S + half, H * S + half]);
  return { W, H, S, T, half, vSeg, hSeg, rects };
}
function getMap(obs) {
  const mz = obs.maze;
  const key = `${mz.width}x${mz.height}:${mz.scale}:${(mz.walls || []).length}`;
  if (state.mapKey !== key || !state.map) {
    state.map = buildMap(mz);
    state.mapKey = key;
  }
  return state.map;
}
function cellOf(map, x, y) {
  const cx = Math.max(0, Math.min(map.W - 1, Math.floor(x / map.S)));
  const cy = Math.max(0, Math.min(map.H - 1, Math.floor(y / map.S)));
  return cy * map.W + cx;
}
function cellCenter(map, idx) {
  const cx = idx % map.W, cy = (idx / map.W) | 0;
  return [(cx + 0.5) * map.S, (cy + 0.5) * map.S];
}
function cellNeighbors(map, idx) {
  const x = idx % map.W, y = (idx / map.W) | 0;
  const out = [];
  if (y > 0 && !(map.hSeg[y * map.W + x])) out.push(idx - map.W);
  if (y < map.H - 1 && !(map.hSeg[(y + 1) * map.W + x])) out.push(idx + map.W);
  if (x > 0 && !(map.vSeg[y * (map.W + 1) + x])) out.push(idx - 1);
  if (x < map.W - 1 && !(map.vSeg[y * (map.W + 1) + x + 1])) out.push(idx + 1);
  return out;
}
function cellDist(map, a, b) {
  const ax = a % map.W, ay = (a / map.W) | 0, bx = b % map.W, by = (b / map.W) | 0;
  return Math.abs(ax - bx) + Math.abs(ay - by);
}
function bfsDistances(map, from) {
  const out = new Uint16Array(map.W * map.H).fill(9999);
  out[from] = 0;
  const q = new Int32Array(map.W * map.H);
  let qh = 0, qt = 0;
  q[qt++] = from;
  while (qh < qt) {
    const cur = q[qh++], d = out[cur] + 1;
    for (const nb of cellNeighbors(map, cur)) {
      if (out[nb] > d) { out[nb] = d; q[qt++] = nb; }
    }
  }
  return out;
}
function bfsPath(map, from, to) {
  if (from === to) return [from];
  const prev = new Int32Array(map.W * map.H).fill(-1);
  prev[from] = from;
  const q = [from];
  for (let qi = 0; qi < q.length; qi++) {
    const cur = q[qi];
    if (cur === to) break;
    for (const nb of cellNeighbors(map, cur)) {
      if (prev[nb] === -1) { prev[nb] = cur; q.push(nb); }
    }
  }
  if (prev[to] === -1) return [from];
  const p = [];
  for (let c = to; c !== from; c = prev[c]) p.push(c);
  p.reverse();
  return [from, ...p];
}

// ---------------- custom fast ray geometry ----------------
function vCovered(map, k, y) {
  const S = map.S, half = map.half, W = map.W, H = map.H, v = map.vSeg;
  const lo = Math.max(0, Math.floor((y - half) / S));
  const hi = Math.min(H - 1, Math.floor((y + half) / S));
  for (let gy = lo; gy <= hi; gy++) if (v[gy * (W + 1) + k]) return true;
  return false;
}
function hCovered(map, k, x) {
  const S = map.S, half = map.half, W = map.W, H = map.H, h = map.hSeg;
  const lo = Math.max(0, Math.floor((x - half) / S));
  const hi = Math.min(W - 1, Math.floor((x + half) / S));
  for (let gx = lo; gx <= hi; gx++) if (h[k * W + gx]) return true;
  return false;
}

// Scan a normal/frag bullet path from (x,y) at angleDeg. Returns {result,t,score?}
function scanBullet(map, x, y, angleDeg, maxTicks, targetPred, selfPos, allies, opts) {
  const S = map.S, sp = 4.5 * S / 50, dt = sp / 7;
  const rad = angleDeg * Math.PI / 180;
  let vx = Math.sin(rad) * sp, vy = -Math.cos(rad) * sp, px = x, py = y;
  const hitR = (opts && opts.hitRadius) || 0.22 * S;
  const safeR = (opts && opts.safeRadius) || 0.235 * S;
  const nearR = (opts && opts.nearRadius) || 0;
  const frag = !!(opts && opts.frag);
  let firstHit = null;
  const blastSafe = (cx, cy) => {
    return blastSafeAt(map, cx, cy, selfPos, allies, 0.34 * S);
  };
  for (let t = 1; t <= maxTicks; t++) {
    for (let s = 0; s < 7; s++) {
      let nx = px + vx * dt, ny = py + vy * dt;
      if (vx !== 0) {
        const k = Math.round(nx / S);
        if (k >= 0 && k <= map.W) {
          const line = k * S;
          if (vx > 0 && px <= line - map.half && nx > line - map.half && vCovered(map, k, ny)) { nx = line - map.half; vx = -vx; }
          else if (vx < 0 && px >= line + map.half && nx < line + map.half && vCovered(map, k, ny)) { nx = line + map.half; vx = -vx; }
        }
      }
      if (vy !== 0) {
        const k = Math.round(ny / S);
        if (k >= 0 && k <= map.H) {
          const line = k * S;
          if (vy > 0 && py <= line - map.half && ny > line - map.half && hCovered(map, k, nx)) { ny = line - map.half; vy = -vy; }
          else if (vy < 0 && py >= line + map.half && ny < line + map.half && hCovered(map, k, nx)) { ny = line + map.half; vy = -vy; }
        }
      }
      px = nx; py = ny;
    }
    if (selfPos && Math.hypot(px - selfPos.x, py - selfPos.y) < safeR) return { result: 'self', t };
    if (allies) for (const a of allies) if (Math.hypot(px - a.x, py - a.y) < safeR) return { result: 'ally', t };
    const tp = targetPred ? targetPred(t) : null;
    if (tp) {
      const d = Math.hypot(px - tp[0], py - tp[1]);
      if (d < hitR) {
        if (frag && !blastSafe(px, py)) return { result: 'self', t };
        return { result: 'hit', t, score: 26 - t * 0.035 };
      }
      if (frag && nearR > 0 && d <= nearR && blastSafe(px, py)) {
        return { result: 'near', t, score: 23 - t * 0.04 };
      }
    }
  }
  return { result: 'none', t: maxTicks };
}

// Scan a laser path (max 560 units = 11.2 S). Checks self/ally over the full path.
function scanLaser(map, x, y, angleDeg, targetPred, selfPos, allies) {
  const S = map.S, maxDist = 11.2 * S, step = 0.02 * S;
  const rad = angleDeg * Math.PI / 180;
  let ux = Math.sin(rad), uy = -Math.cos(rad);
  let px = x, py = y, traveled = 0, hitT = null;
  const safeStart = 7 * S / 50;
  while (traveled < maxDist) {
    let nx = px + ux * step, ny = py + uy * step;
    let hitX = false, hitY = false;
    if (ux !== 0) {
      const k = Math.round(nx / S);
      if (k >= 0 && k <= map.W) {
        const line = k * S;
        if (ux > 0 && px <= line - map.half && nx > line - map.half && vCovered(map, k, ny)) { nx = line - map.half; hitX = true; }
        else if (ux < 0 && px >= line + map.half && nx < line + map.half && vCovered(map, k, ny)) { nx = line + map.half; hitX = true; }
      }
    }
    if (uy !== 0) {
      const k = Math.round(ny / S);
      if (k >= 0 && k <= map.H) {
        const line = k * S;
        if (uy > 0 && py <= line - map.half && ny > line - map.half && hCovered(map, k, nx)) { ny = line - map.half; hitY = true; }
        else if (uy < 0 && py >= line + map.half && ny < line + map.half && hCovered(map, k, nx)) { ny = line + map.half; hitY = true; }
      }
    }
    if (hitX) ux = -ux;
    if (hitY) uy = -uy;
    traveled += Math.hypot(nx - px, ny - py);
    px = nx; py = ny;
    if (traveled > safeStart) {
      if (selfPos && Math.hypot(px - selfPos.x, py - selfPos.y) < 0.30 * S) return { result: 'self', t: traveled };
      if (allies) for (const a of allies) if (Math.hypot(px - a.x, py - a.y) < 0.30 * S) return { result: 'ally', t: traveled };
      if (hitT == null && targetPred) {
        const tp = targetPred(traveled / (1.4 * S) + 1);
        if (tp && Math.hypot(px - tp[0], py - tp[1]) < 0.22 * S) hitT = traveled;
      }
    }
  }
  if (hitT != null) return { result: 'hit', t: hitT, score: 25 - hitT / S * 0.8 };
  return { result: 'none', t: traveled };
}

function pointInWall(map, x, y) {
  const S = map.S;
  const kx = Math.round(x / S);
  if (kx >= 0 && kx <= map.W && Math.abs(x - kx * S) <= map.half && vCovered(map, kx, y)) return true;
  const ky = Math.round(y / S);
  if (ky >= 0 && ky <= map.H && Math.abs(y - ky * S) <= map.half && hCovered(map, ky, x)) return true;
  return false;
}
function wallBetween(map, x1, y1, x2, y2) {
  const dx = x2 - x1, dy = y2 - y1;
  if (Math.abs(dx) + Math.abs(dy) < 1e-9) return false;
  const rects = map.rects || [];
  for (let i = 0; i < rects.length; i++) {
    const r = rects[i];
    let t0 = 0, t1 = 1;
    if (Math.abs(dx) < 1e-12) {
      if (x1 < r[0] || x1 > r[2]) continue;
    } else {
      let ta = (r[0] - x1) / dx, tb = (r[2] - x1) / dx;
      if (ta > tb) { const tmp = ta; ta = tb; tb = tmp; }
      if (ta > t0) t0 = ta;
      if (tb < t1) t1 = tb;
      if (t0 > t1) continue;
    }
    if (Math.abs(dy) < 1e-12) {
      if (y1 < r[1] || y1 > r[3]) continue;
    } else {
      let ta = (r[1] - y1) / dy, tb = (r[3] - y1) / dy;
      if (ta > tb) { const tmp = ta; ta = tb; tb = tmp; }
      if (ta > t0) t0 = ta;
      if (tb < t1) t1 = tb;
      if (t0 > t1) continue;
    }
    if (t1 - t0 > 1e-5 && t1 > 1e-5 && t0 < 1 - 1e-5) return true;
  }
  return false;
}
function lineOfSightClear(map, x1, y1, x2, y2) {
  return !wallBetween(map, x1, y1, x2, y2);
}
// True only if every straight ray from (fx,fy) to a disk of radius around (tx,ty)
// is blocked by at least one wall (random fragments cannot reach the target).
function blastShieldedFrom(map, fx, fy, tx, ty, radius) {
  const d = Math.hypot(tx - fx, ty - fy);
  if (d < 0.95 * map.S) return false;
  if (!wallBetween(map, fx, fy, tx, ty)) return false;
  for (let i = 0; i < 8; i++) {
    const a = i * Math.PI / 4;
    const px = tx + Math.cos(a) * radius, py = ty + Math.sin(a) * radius;
    if (!wallBetween(map, fx, fy, px, py)) return false;
  }
  return true;
}
function blastSafeAt(map, fx, fy, selfPos, allies, radius) {
  if (selfPos) {
    if (Math.hypot(fx - selfPos.x, fy - selfPos.y) < 1.2 * map.S) return false;
    if (!blastShieldedFrom(map, fx, fy, selfPos.x, selfPos.y, radius)) return false;
  }
  if (allies) {
    for (const a of allies) {
      if (Math.hypot(fx - a.x, fy - a.y) < 1.2 * map.S) return false;
      if (!blastShieldedFrom(map, fx, fy, a.x, a.y, radius + 0.05 * map.S)) return false;
    }
  }
  return true;
}

// Sample a bullet ray path for enemy firing-line danger.
function sampleRayPoints(map, x, y, angleDeg, ticks) {
  const S = map.S, sp = 4.5 * S / 50, dt = sp / 7;
  const rad = angleDeg * Math.PI / 180;
  let vx = Math.sin(rad) * sp, vy = -Math.cos(rad) * sp, px = x, py = y;
  const pts = [];
  for (let t = 0; t < ticks; t++) {
    for (let s = 0; s < 7; s++) {
      let nx = px + vx * dt, ny = py + vy * dt;
      if (vx !== 0) {
        const k = Math.round(nx / S);
        if (k >= 0 && k <= map.W) {
          const line = k * S;
          if (vx > 0 && px <= line - map.half && nx > line - map.half && vCovered(map, k, ny)) { nx = line - map.half; vx = -vx; }
          else if (vx < 0 && px >= line + map.half && nx < line + map.half && vCovered(map, k, ny)) { nx = line + map.half; vx = -vx; }
        }
      }
      if (vy !== 0) {
        const k = Math.round(ny / S);
        if (k >= 0 && k <= map.H) {
          const line = k * S;
          if (vy > 0 && py <= line - map.half && ny > line - map.half && hCovered(map, k, nx)) { ny = line - map.half; vy = -vy; }
          else if (vy < 0 && py >= line + map.half && ny < line + map.half && hCovered(map, k, nx)) { ny = line + map.half; vy = -vy; }
        }
      }
      px = nx; py = ny;
    }
    pts.push(px, py);
  }
  return pts;
}

function sampleLaserPoints(map, x, y, angleDeg) {
  const S = map.S, maxDist = 11.2 * S, step = 0.04 * S;
  const rad = angleDeg * Math.PI / 180;
  let ux = Math.sin(rad), uy = -Math.cos(rad), px = x, py = y, traveled = 0;
  const pts = [];
  let mark = 0;
  while (traveled < maxDist) {
    let nx = px + ux * step, ny = py + uy * step;
    let hitX = false, hitY = false;
    if (ux !== 0) {
      const k = Math.round(nx / S);
      if (k >= 0 && k <= map.W) {
        const line = k * S;
        if (ux > 0 && px <= line - map.half && nx > line - map.half && vCovered(map, k, ny)) { nx = line - map.half; hitX = true; }
        else if (ux < 0 && px >= line + map.half && nx < line + map.half && vCovered(map, k, ny)) { nx = line + map.half; hitX = true; }
      }
    }
    if (uy !== 0) {
      const k = Math.round(ny / S);
      if (k >= 0 && k <= map.H) {
        const line = k * S;
        if (uy > 0 && py <= line - map.half && ny > line - map.half && hCovered(map, k, nx)) { ny = line - map.half; hitY = true; }
        else if (uy < 0 && py >= line + map.half && ny < line + map.half && hCovered(map, k, nx)) { ny = line + map.half; hitY = true; }
      }
    }
    if (hitX) ux = -ux;
    if (hitY) uy = -uy;
    traveled += Math.hypot(nx - px, ny - py);
    px = nx; py = ny;
    if (traveled >= mark) { pts.push(px, py); mark += 0.16 * S; }
    if (pts.length > 600) break;
  }
  return pts;
}

// Build danger rays and cell-safety distances for positioning/fleeing.
function computeSafetyPlan(obs, map, me, myId, tanks, enemies, allies, myCell) {
  const S = map.S;
  const dangerRays = [];
  let deathRayThreat = false;
  let beamLine = null;
  let imminent = false;
  for (const e of enemies) {
    if (!e.alive) continue;
    if (e.control_locked && e.weapon === 'death_ray') continue; // also in death_rays list
    const er = e.angle * Math.PI / 180;
    const ex = e.x + Math.sin(er) * 0.28125 * S;
    const ey = e.y - Math.cos(er) * 0.28125 * S;
    let ray = null;
    if (e.weapon === 'laser') {
      ray = sampleLaserPoints(map, ex, ey, e.angle);
      for (let i = 0; i < ray.length; i += 2) {
        if (Math.hypot(me.x - ray[i], me.y - ray[i + 1]) < 0.42 * S) { imminent = true; break; }
      }
    } else if (equipKind(e) === 'el_toro') {
      const pts = [];
      for (let d = 0.2 * S; d <= 2.8 * S; d += 0.2 * S) pts.push(ex + Math.sin(er) * d, ey - Math.cos(er) * d);
      ray = pts;
      const dE = Math.hypot(me.x - e.x, me.y - e.y);
      if (dE < 2.8 * S) {
        for (let i = 0; i < ray.length; i += 2) {
          if (Math.hypot(me.x - ray[i], me.y - ray[i + 1]) < 0.42 * S) { imminent = true; break; }
        }
      }
    } else if (e.weapon === 'bullet' || e.weapon === 'shield' || e.weapon === 'gatling' || !e.weapon) {
      ray = sampleRayPoints(map, ex, ey, e.angle, 50);
      const ad = Math.abs(wrap180(headingOf(me.x - e.x, me.y - e.y) - e.angle));
      if (ad < 24) {
        for (let i = 0; i < ray.length; i += 2) {
          if (Math.hypot(me.x - ray[i], me.y - ray[i + 1]) < 0.42 * S) { imminent = true; break; }
        }
      }
    }
    if (ray) dangerRays.push(ray);
  }
  // active laser beams (own ones are dangerous on ricochet too)
  for (const ls of (obs.lasers || [])) {
    const pts = [];
    if (Array.isArray(ls.points)) {
      for (const pt of ls.points) {
        if (Array.isArray(pt) && pt.length >= 2) pts.push(pt[0], pt[1]);
      }
    }
    if (pts.length >= 2) {
      dangerRays.push(pts);
      for (let i = 0; i < pts.length; i += 2) {
        if (Math.hypot(me.x - pts[i], me.y - pts[i + 1]) < 0.48 * S) imminent = true;
      }
    }
  }
  // our own recently fired laser's predicted full path (simulator laser is not exact)
  if (state.myLaserPts && state.myLaserPts.length && state.curTick <= state.myLaserUntil) {
    dangerRays.push(state.myLaserPts);
    for (let i = 0; i < state.myLaserPts.length; i += 2) {
      if (Math.hypot(me.x - state.myLaserPts[i], me.y - state.myLaserPts[i + 1]) < 0.48 * S) imminent = true;
    }
  }
  // all non-owned death rays (enemy, and teammate death rays are friendly fire too)
  for (const dr of (obs.death_rays || [])) {
    if (dr.owner === myId) continue;
    const ownerTank = tanks.find(t => t.id === dr.owner);
    if (ownerTank && me.team != null && ownerTank.team === me.team) {
      // still dangerous, add as beam threat below
    }
    const ox = dr.origin ? dr.origin[0] : (ownerTank ? ownerTank.x : 0);
    const oy = dr.origin ? dr.origin[1] : (ownerTank ? ownerTank.y : 0);
    const pts = [];
    if (dr.phase === 'firing' && dr.end) {
      const dx = dr.end[0] - ox, dy = dr.end[1] - oy;
      const len = Math.hypot(dx, dy) || 1;
      for (let d = 0; d <= len; d += 0.15 * S) pts.push(ox + dx / len * d, oy + dy / len * d);
    } else {
      const rad = (dr.angle || 0) * Math.PI / 180;
      const ux = Math.sin(rad), uy = -Math.cos(rad);
      for (let d = 0; d <= 18 * S; d += 0.15 * S) {
        const qx = ox + ux * d, qy = oy + uy * d;
        if (qx < 0 || qy < 0 || qx > map.W * S || qy > map.H * S) break;
        pts.push(qx, qy);
      }
    }
    dangerRays.push(pts);
    if (!ownerTank || ownerTank.id !== myId) {
      deathRayThreat = true;
      if (!beamLine) beamLine = pts;
    }
  }
  // frag / mine-like mobile bombs owned by other tanks
  const otherFrags = [];
  for (const p of (obs.projectiles || [])) {
    if (p.owner === myId) continue;
    if (p.kind === 'frag') otherFrags.push(p);
  }
  if (me.my_frag && me.my_frag.x != null) {
    otherFrags.push({ kind: 'frag', owner: myId, x: me.my_frag.x, y: me.my_frag.y });
  }
  // enemy steering missiles / homing projectiles near us
  for (const p of (obs.projectiles || [])) {
    if (p.owner === myId) continue;
    if (p.kind === 'remote' || p.kind === 'homing') {
      const d = Math.hypot(me.x - p.x, me.y - p.y);
      if (d < 1.15 * S) imminent = true;
    }
  }
  let minRayDist = 1e9;
  for (const ray of dangerRays) {
    for (let i = 0; i < ray.length; i += 2) {
      const d = Math.hypot(me.x - ray[i], me.y - ray[i + 1]);
      if (d < minRayDist) minRayDist = d;
      if (d < 0.40 * S) imminent = true;
    }
  }
  let fragExposedNow = false;
  for (const fp of otherFrags) {
    const d = Math.hypot(me.x - fp.x, me.y - fp.y);
    if (d < 4.5 * S && !blastShieldedFrom(map, fp.x, fp.y, me.x, me.y, 0.26 * S)) fragExposedNow = true;
  }
  // compute safe cells and multi-source distances
  const nCells = map.W * map.H;
  const safe = new Uint8Array(nCells);
  const enemyCells = new Set(enemies.map(e => cellOf(map, e.x, e.y)));
  for (let c = 0; c < nCells; c++) {
    const [cx, cy] = cellCenter(map, c);
    let ok = true;
    if (enemyCells.has(c)) ok = false;
    if (ok) {
      for (const ray of dangerRays) {
        for (let i = 0; i < ray.length; i += 2) {
          const dx = cx - ray[i], dy = cy - ray[i + 1];
          if (dx * dx + dy * dy < (0.52 * S) * (0.52 * S)) { ok = false; break; }
        }
        if (!ok) break;
      }
    }
    if (ok) {
      for (const e of enemies) {
        if (Math.hypot(cx - e.x, cy - e.y) < 1.0 * S) { ok = false; break; }
      }
    }
    if (ok) {
      for (const m of state.knownMines) {
        if (Math.hypot(cx - m.x, cy - m.y) < 0.95 * S) { ok = false; break; }
      }
    }
    if (ok) {
      for (const fp of otherFrags) {
        const d = Math.hypot(cx - fp.x, cy - fp.y);
        if (d < 4.5 * S && !blastShieldedFrom(map, fp.x, fp.y, cx, cy, 0.25 * S)) { ok = false; break; }
      }
    }
    if (ok) safe[c] = 1;
  }
  const safeDist = new Uint16Array(nCells).fill(9999);
  const q = new Int32Array(nCells);
  let qh = 0, qt = 0;
  for (let c = 0; c < nCells; c++) if (safe[c]) { safeDist[c] = 0; q[qt++] = c; }
  if (qt > 0) {
    while (qh < qt) {
      const cur = q[qh++], nd = safeDist[cur] + 1;
      for (const nb of cellNeighbors(map, cur)) {
        if (safeDist[nb] > nd) { safeDist[nb] = nd; q[qt++] = nb; }
      }
    }
  }
  // path from current cell to nearest safe cell by descending distance
  const safePath = [myCell];
  if (safeDist[myCell] > 0 && safeDist[myCell] < 9000) {
    let cur = myCell;
    let guard = 0;
    while (safeDist[cur] > 0 && guard++ < nCells) {
      let bestNb = -1, bd = safeDist[cur];
      for (const nb of cellNeighbors(map, cur)) {
        if (safeDist[nb] < bd) { bd = safeDist[nb]; bestNb = nb; }
      }
      if (bestNb < 0) break;
      safePath.push(bestNb);
      cur = bestNb;
    }
  }
  return { dangerRays, deathRayThreat, beamLine, safeDist, safePath, imminent, fragExposedNow, otherFrags };
}

// ---------------- simulator wrappers ----------------
function ensureRow(n) {
  if (state.rowN !== n) {
    if (state.rowPtr) { try { sim.e.sim_dealloc(state.rowPtr, state.rowN); } catch (e) { } }
    state.rowPtr = sim.e.sim_alloc(n) >>> 0;
    state.rowN = n;
  }
  return state.rowPtr;
}
function rawStepKey(nTanks, myIndex, keyBits) {
  const ptr = ensureRow(nTanks);
  const view = new Uint8Array(sim.e.memory.buffer, ptr, nTanks);
  view.fill(0);
  if (keyBits) view[myIndex] = keyBits & 31;
  sim.e.sim_step(ptr, nTanks);
}
function rawWriteStep(rowKeys) {
  const n = rowKeys.length;
  const ptr = ensureRow(n);
  const mem = sim.e.memory.buffer;
  const view = new Uint8Array(mem, ptr, n);
  view.set(rowKeys);
  sim.e.sim_step(ptr, n);
}
function rawWriteStepFromSeq(seq, idx, nTanks, myIndex) {
  const rowPtr = ensureRow(nTanks);
  const view = new Uint8Array(sim.e.memory.buffer, rowPtr, nTanks);
  for (let t = 0; t < seq.length; t++) {
    view.fill(0);
    const k = seq[t];
    if (k) view[myIndex] = k;
    sim.e.sim_step(rowPtr, nTanks);
  }
}
function runProbeSeqs(seqs, H, nTanks, myIndex) {
  const nPlans = seqs.length;
  const total = nPlans * H * nTanks;
  if (state.probeCap < total) {
    if (state.probePtr) { try { sim.e.sim_dealloc(state.probePtr, state.probeCap); } catch (e) { } }
    state.probePtr = sim.e.sim_alloc(total) >>> 0;
    state.probeCap = total;
  }
  const ptr = state.probePtr;
  const view = new Uint8Array(sim.e.memory.buffer, ptr, total);
  view.fill(0);
  let off = 0;
  for (let p = 0; p < nPlans; p++) {
    const seq = seqs[p];
    for (let t = 0; t < H; t++) {
      view[off + myIndex] = seq[t] || 0;
      off += nTanks;
    }
  }
  sim.e.sim_probe(ptr, total, nTanks, H, myIndex);
  const out = sim._out();
  if (!out || !out.ok) throw new Error('probe failed');
  return out.results;
}

// ---------------- prediction ----------------
function makeTargetPredictor(target, map) {
  const h = state.history.get(target.id) || [];
  let vx = 0, vy = 0;
  if (h.length >= 2) {
    const last = h[h.length - 1];
    const old = h[Math.max(0, h.length - 3)];
    const dt = last.tick - old.tick;
    if (dt > 0) {
      vx = (last.x - old.x) / dt;
      vy = (last.y - old.y) / dt;
      const sp = Math.hypot(vx, vy);
      if (sp < 0.012 * map.S) { vx = 0; vy = 0; }
      else if (sp > 0.085 * map.S) { const f = 0.085 * map.S / sp; vx *= f; vy *= f; }
    }
  }
  const maxX = (map.W - 0.15) * map.S, maxY = (map.H - 0.15) * map.S;
  const pred = function (t) {
    const tt = Math.min(t, 30);
    let x = target.x + vx * tt, y = target.y + vy * tt;
    if (x < 0.15 * map.S) x = 0.15 * map.S; else if (x > maxX) x = maxX;
    if (y < 0.15 * map.S) y = 0.15 * map.S; else if (y > maxY) y = maxY;
    return [x, y];
  };
  pred.vx = vx; pred.vy = vy;
  pred.speed = Math.hypot(vx, vy);
  pred.wallTick = 999;
  if (pred.speed > 0) {
    const stepT = 0.25;
    for (let t = stepT; t <= 30; t += stepT) {
      const px = target.x + vx * t, py = target.y + vy * t;
      if (pointInWall(map, px, py)) { pred.wallTick = t; break; }
    }
  }
  return pred;
}

function analyzeTracePred(tr, maxTicks, speed, predFn, radius) {
  const pts = tr.points;
  if (!pts || pts.length < 2 || !predFn) return null;
  const segs = [];
  let total = 0;
  for (let i = 1; i < pts.length; i++) {
    const d = Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
    segs.push(d); total += d;
  }
  if (total < 1e-6) return null;
  let si = 0, acc = 0;
  const maxD = Math.min(total, maxTicks * speed);
  const limit = Math.min(maxTicks, Math.floor(maxD / speed) + 1);
  for (let t = 1; t <= limit; t++) {
    const d = t * speed;
    if (d > total + 1e-6) break;
    while (si < segs.length - 1 && acc + segs[si] < d) { acc += segs[si]; si++; }
    if (segs[si] < 1e-9) continue;
    const f = (d - acc) / segs[si];
    const x = pts[si][0] + (pts[si + 1][0] - pts[si][0]) * f;
    const y = pts[si][1] + (pts[si + 1][1] - pts[si][1]) * f;
    const p = predFn(t);
    if (p && Math.hypot(x - p[0], y - p[1]) < radius) return t;
  }
  return null;
}

function evalExactShot(pose, angleDeg, map, myId, target, targetPred, targetEquip, enemyIds, allyIds) {
  const S = map.S;
  const rad = angleDeg * Math.PI / 180;
  const mx = pose.x + Math.sin(rad) * 0.28125 * S;
  const my = pose.y - Math.cos(rad) * 0.28125 * S;
  const sp = 4.5 * S / 50;
  let tr;
  try { tr = sim.trace_bullet(mx, my, Math.sin(rad) * sp, -Math.cos(rad) * sp, myId, 140, 250); }
  catch (e) { return null; }
  if (!tr || !tr.ok) return null;
  const ht = tr.hit_tank;
  if (ht === myId || allyIds.has(ht)) return { score: -1, unsafe: true };
  let score = 0, hitTick = null, directEnemy = false, currentHit = false, predictedHit = false;
  let shieldHit = false, parallel = false;
  if (ht != null) {
    if (enemyIds.has(ht)) {
      if (ht === target.id) {
        const T = tr.ticks || 1;
        const pts = tr.points;
        const end = pts[pts.length - 1];
        const ep = targetPred(T);
        // final segment direction for corridor-parallel robustness
        let pdx = 0, pdy = 0;
        for (let i = pts.length - 1; i > 0; i--) {
          const ddx = pts[i][0] - pts[i - 1][0], ddy = pts[i][1] - pts[i - 1][1];
          if (Math.hypot(ddx, ddy) > 1e-4) { pdx = ddx; pdy = ddy; break; }
        }
        const pl = Math.hypot(pdx, pdy) || 1;
        if (targetPred.speed > 0.012 * S) {
          const vl = targetPred.speed;
          const dot = Math.abs((pdx / pl) * (targetPred.vx / vl) + (pdy / pl) * (targetPred.vy / vl));
          if (dot > 0.68) parallel = true;
        }
        if (ep && Math.hypot(end[0] - ep[0], end[1] - ep[1]) < 0.27 * S) {
          hitTick = T; directEnemy = true; currentHit = true;
        } else if (parallel) {
          hitTick = T; directEnemy = true; currentHit = true;
        } else {
          const hitPred = analyzeTracePred(tr, T, sp, targetPred, 0.25 * S);
          if (hitPred != null && hitPred <= T) { hitTick = hitPred; directEnemy = true; predictedHit = true; }
        }
      } else {
        hitTick = tr.ticks || 0;
        score = 18 - hitTick * 0.05;
      }
    } else {
      return { score: -1 };
    }
  }
  if (score <= 0) {
    const maxT = Math.max(tr.ticks || 0, 140);
    const ph = analyzeTracePred(tr, maxT, sp, targetPred, 0.225 * S);
    if (ph != null) { hitTick = ph; directEnemy = true; predictedHit = true; }
  }
  if (hitTick == null && tr.hit_shield && targetEquip === 'shield' && target) {
    const ph = analyzeTracePred(tr, Math.max(tr.ticks || 0, 60), sp, targetPred, 0.78 * S);
    if (ph != null && ph > 2) { hitTick = ph; shieldHit = true; }
  }
  if (directEnemy && hitTick != null) {
    score = (currentHit ? 31 : 25) - hitTick * 0.06;
  } else if (shieldHit && hitTick != null) {
    score = 15 - hitTick * 0.05;
  }
  return {
    score, hitTick, hitTank: ht, hit_shield: !!tr.hit_shield, bounces: tr.bounces,
    expired: tr.expired, directEnemy, currentHit, predictedHit, shieldHit, parallel,
  };
}

function evalFragShotExact(pose, angleDeg, map, myId, target, targetPred, allyList, allyIds) {
  const S = map.S;
  const rad = angleDeg * Math.PI / 180;
  const mx = pose.x + Math.sin(rad) * 0.28125 * S;
  const my = pose.y - Math.cos(rad) * 0.28125 * S;
  const sp = 4.5 * S / 50;
  let tr;
  try { tr = sim.trace_bullet(mx, my, Math.sin(rad) * sp, -Math.cos(rad) * sp, myId, 60, 250); }
  catch (e) { return null; }
  if (!tr || !tr.ok) return null;
  const ht = tr.hit_tank;
  if (ht === myId || allyIds.has(ht)) return { score: -1, unsafe: true };
  const pts = tr.points;
  const segs = [];
  let total = 0;
  for (let i = 1; i < pts.length; i++) {
    const d = Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
    segs.push(d); total += d;
  }
  if (total < 1e-6) return null;
  const maxCover = Math.min(60, Math.floor(total / sp) + 1);
  let si = 0, acc = 0;
  const maxT = Math.min(maxCover, 38);
  for (let t = 1; t <= maxT; t++) {
    const d = t * sp;
    if (d > total + 1e-6) break;
    while (si < segs.length - 1 && acc + segs[si] < d) { acc += segs[si]; si++; }
    if (segs[si] < 1e-9) continue;
    const f = (d - acc) / segs[si];
    const bx = pts[si][0] + (pts[si + 1][0] - pts[si][0]) * f;
    const by = pts[si][1] + (pts[si + 1][1] - pts[si][1]) * f;
    // path must not touch self or allies before detonation
    if (Math.hypot(bx - pose.x, by - pose.y) < 0.24 * S) return { score: -1, unsafe: true };
    for (const a of allyList) if (Math.hypot(bx - a.x, by - a.y) < 0.25 * S) return { score: -1, unsafe: true };
    const tp = targetPred(t);
    if (!tp) continue;
    const dist = Math.hypot(bx - tp[0], by - tp[1]);
    const direct = dist < 0.24 * S;
    const near = dist < 1.05 * S;
    if (!direct && !near) continue;
    if (!blastSafeAt(map, bx, by, pose, allyList, 0.42 * S)) return { score: -1, unsafe: true };
    const tt = targetPred.wallTick < t && targetPred.speed > 0.012 * S ? t + 12 : t;
    return { score: (direct ? 27 : 23) - tt * 0.08, hitTick: t, direct, detX: bx, detY: by };
  }
  return { score: -1 };
}

// Pick a direction whose frag projectile reaches a wall-shielded spot where we can safely detonate it
// (unlocking normal bullets), without passing through self/allies/enemy first.
function findFragConsumeAngle(map, me, targetPred, allyList) {
  const S = map.S, sp = 4.5 * S / 50, dt = sp / 7;
  const mx0 = me.x + Math.sin(me.angle * Math.PI / 180) * 0.28125 * S;
  const my0 = me.y - Math.cos(me.angle * Math.PI / 180) * 0.28125 * S;
  const nCells = map.W * map.H;
  const shieldCell = new Uint8Array(nCells);
  for (let c = 0; c < nCells; c++) {
    const [cx, cy] = cellCenter(map, c);
    let ok = true;
    if (Math.hypot(cx - me.x, cy - me.y) < 1.2 * S) ok = false;
    if (ok && !blastShieldedFrom(map, cx, cy, me.x, me.y, 0.30 * S)) ok = false;
    if (ok) {
      for (const a of allyList) {
        if (Math.hypot(cx - a.x, cy - a.y) < 1.2 * S || !blastShieldedFrom(map, cx, cy, a.x, a.y, 0.32 * S)) { ok = false; break; }
      }
    }
    if (ok) shieldCell[c] = 1;
  }
  let best = null;
  const maxT = 70;
  for (let angle = 0; angle < 360; angle += 10) {
    if (elapsedMs() > 9.5) break;
    const rad = angle * Math.PI / 180;
    const cx = me.x + Math.sin(rad) * 0.28125 * S;
    const cy = me.y - Math.cos(rad) * 0.28125 * S;
    let px = cx, py = cy;
    let vx = Math.sin(rad) * sp, vy = -Math.cos(rad) * sp;
    let valid = true, safeTick = null, minTD = 1e9;
    for (let t = 1; t <= maxT; t++) {
      for (let s = 0; s < 7; s++) {
        let nx = px + vx * dt, ny = py + vy * dt;
        if (vx !== 0) {
          const k = Math.round(nx / S);
          if (k >= 0 && k <= map.W) {
            const line = k * S;
            if (vx > 0 && px <= line - map.half && nx > line - map.half && vCovered(map, k, ny)) { nx = line - map.half; vx = -vx; }
            else if (vx < 0 && px >= line + map.half && nx < line + map.half && vCovered(map, k, ny)) { nx = line + map.half; vx = -vx; }
          }
        }
        if (vy !== 0) {
          const k = Math.round(ny / S);
          if (k >= 0 && k <= map.H) {
            const line = k * S;
            if (vy > 0 && py <= line - map.half && ny > line - map.half && hCovered(map, k, nx)) { ny = line - map.half; vy = -vy; }
            else if (vy < 0 && py >= line + map.half && ny < line + map.half && hCovered(map, k, nx)) { ny = line + map.half; vy = -vy; }
          }
        }
        px = nx; py = ny;
      }
      if (Math.hypot(px - me.x, py - me.y) < 0.25 * S) { valid = false; break; }
      for (const a of allyList) if (Math.hypot(px - a.x, py - a.y) < 0.26 * S) { valid = false; break; }
      if (!valid) break;
      const tp = targetPred(t);
      if (tp) {
        const d = Math.hypot(px - tp[0], py - tp[1]);
        if (d < minTD) minTD = d;
        if (d < 0.26 * S) { valid = false; break; }
      }
      const cc = cellOf(map, px, py);
      if (shieldCell[cc] && blastSafeAt(map, px, py, me, allyList, 0.34 * S)) { safeTick = t; break; }
    }
    if (valid && safeTick != null) {
      const score = 120 - safeTick * 2.0 - Math.min(minTD, 8 * S) / S * 2.5;
      if (!best || score > best.score) best = { angle, score, safeTick, consume: true };
    }
  }
  return best;
}

function findBestAim(obs, map, me, tanks, myId, target, weapon, mode, targetEquip, enemies, allies) {
  const S = map.S;
  const pred = makeTargetPredictor(target, map);
  const selfPos = { x: me.x, y: me.y };
  const allyList = allies.filter(t => t.alive);
  const enemyIds = new Set(enemies.map(t => t.id));
  const allyIds = new Set(allyList.map(t => t.id));
  const [mx0, my0] = [me.x + Math.sin(me.angle * Math.PI / 180) * 0.28125 * S,
    me.y - Math.cos(me.angle * Math.PI / 180) * 0.28125 * S];
  const cands = [];
  if (mode === 'laser') {
    for (let a = 0; a < 360; a += 10) {
      if (a % 60 === 0 && elapsedMs() > 5.5) break;
      const r = scanLaser(map, mx0, my0, a, pred, selfPos, allyList);
      if (r.result === 'hit' && r.score > 0) cands.push({ angle: a, score: r.score });
    }
  } else if (mode === 'frag') {
    for (let a = 0; a < 360; a += 10) {
      if (a % 60 === 0 && elapsedMs() > 5.0) break;
      const r = scanBullet(map, mx0, my0, a, 70, pred, selfPos, allyList, { frag: true, nearRadius: 1.05 * S, hitRadius: 0.22 * S });
      if ((r.result === 'hit' || r.result === 'near') && r.score > 0) cands.push({ angle: a, score: r.score });
    }
  } else {
    for (let a = 0; a < 360; a += 10) {
      if (a % 60 === 0 && elapsedMs() > 5.0) break;
      const r = scanBullet(map, mx0, my0, a, 64, pred, selfPos, allyList, { hitRadius: 0.22 * S });
      if (r.result === 'hit' && r.score > 0) cands.push({ angle: a, score: r.score });
    }
  }
  cands.sort((p, q) => q.score - p.score);
  const reject = state.rejectedAim;
  const filtered = reject ? cands.filter(c => !(reject.get(c.angle) > (state.curTick || 0))) : cands;
  if (filtered.length) cands.length = 0, cands.push(...filtered);
  let best = null;
  if (mode === 'bullet') {
    // exact-validate top candidates (and current non-quantized angle)
    const checkAngles = [];
    for (const c of cands.slice(0, 4)) checkAngles.push(c.angle);
    if (!checkAngles.some(a => Math.abs(wrap180(a - me.angle)) < 0.5)) checkAngles.push(me.angle);
    for (const a of checkAngles) {
      if (elapsedMs() > 10) break;
      if (reject && reject.get(a) > (state.curTick || 0) && a !== me.angle) continue;
      const ev = evalExactShot(me, a, map, myId, target, pred, targetEquip, enemyIds, allyIds);
      if (ev && ev.score > 0 && (!best || ev.score > best.score)) {
        best = { angle: a, score: ev.score, exact: ev };
      }
    }
  } else if (mode === 'frag') {
    const checkAngles = [];
    const allyList2 = allyList;
    for (const c of cands.slice(0, 4)) checkAngles.push(c.angle);
    if (!checkAngles.some(a => Math.abs(wrap180(a - me.angle)) < 0.5)) checkAngles.push(me.angle);
    for (const a of checkAngles) {
      if (elapsedMs() > 10) break;
      if (reject && reject.get(a) > (state.curTick || 0) && a !== me.angle) continue;
      const ev = evalFragShotExact(me, a, map, myId, target, pred, allyList2, allyIds);
      if (ev && ev.score > 0 && (!best || ev.score > best.score)) best = { angle: a, score: ev.score, exact: ev };
    }
    if (!best) {
      const con = findFragConsumeAngle(map, me, pred, allyList2);
      if (con) best = { angle: con.angle, score: 1, consume: true };
    }
  } else {
    if (cands.length) best = { angle: cands[0].angle, score: cands[0].score };
  }
  return best;
}

// ---------------- movement planning ----------------
function generatePlans(ctx) {
  const { map, me, myCell, goalCell, goalPt, desiredAim, H } = ctx;
  const seqs = [];
  const metas = [];
  const add = (seq, kind) => { seqs.push(seq); metas.push({ kind }); };
  const fill = (val) => { const s = new Uint8Array(H); s.fill(val); return s; };
  const constKeys = [0, F, B, L, R, F | L, F | R, B | L, B | R];
  for (const k of constKeys) add(fill(k), 'const');
  for (const k of constKeys) {
    if (!k) continue;
    const s = new Uint8Array(H); s[0] = k; add(s, 'single');
  }
  const maxTurn = H >= 22 ? 4 : 3;
  for (let t = 1; t <= maxTurn; t++) {
    for (const tk of [L, R]) {
      const s = new Uint8Array(H);
      for (let i = 0; i < t && i < H; i++) s[i] = tk;
      for (let i = t; i < H; i++) s[i] = F;
      add(s, 'turnFwd');
    }
  }
  // path steering plans toward goalCell
  let path = bfsPath(map, myCell, goalCell);
  if (path.length < 2) path = [myCell];
  const goalFinal = cellCenter(map, goalCell);
  const steerPath = (pathArr, finalPt, reverse, aggressive, kindName) => {
    const s = new Uint8Array(H);
    let x = me.x, y = me.y, angle = me.angle;
    const S = map.S;
    const targets = [];
    for (let i = 1; i < pathArr.length; i++) targets.push(cellCenter(map, pathArr[i]));
    if (finalPt) targets.push(finalPt);
    let wi = 0;
    for (let t = 0; t < H; t++) {
      if (wi >= targets.length) { s[t] = 0; continue; }
      let wp = targets[wi];
      if (Math.hypot(wp[0] - x, wp[1] - y) < 0.35 * S && wi < targets.length - 1) { wi++; wp = targets[wi]; }
      let desired = headingOf(wp[0] - x, wp[1] - y);
      let key = 0;
      if (reverse) desired = wrap360(desired + 180);
      let diff = wrap180(desired - angle);
      if (diff > 5) key |= R; else if (diff < -5) key |= L;
      const absd = Math.abs(diff);
      if (reverse) { if (absd <= (aggressive ? 80 : 50)) key |= B; }
      else { if (absd <= (aggressive ? 85 : 45)) key |= F; }
      s[t] = key;
      // virtual update
      const turn = (key & R ? 10 : 0) - (key & L ? 10 : 0);
      angle = wrap360(Math.round((angle + turn) / 10) * 10);
      if (key & F) { x += Math.sin(angle * Math.PI / 180) * 0.08 * S; y -= Math.cos(angle * Math.PI / 180) * 0.08 * S; }
      if (key & B) { x -= Math.sin(angle * Math.PI / 180) * 0.05 * S; y += Math.cos(angle * Math.PI / 180) * 0.05 * S; }
    }
    add(s, kindName || 'path');
  };
  steerPath(path, goalPt, false, false, 'path');
  steerPath(path, goalPt, false, true, 'pathAgg');
  steerPath(path, goalPt, true, false, 'pathRev');
  if (ctx.safePath && ctx.safePath.length > 1) {
    const sp = ctx.safePath;
    const finalSafe = cellCenter(map, sp[sp.length - 1]);
    steerPath(sp, finalSafe, false, false, 'flee');
    steerPath(sp, finalSafe, false, true, 'flee');
  } else if (ctx.safePath) {
    // already in a safe cell: add a steering plan toward the safe cell centre if off-centre
    steerPath([myCell], cellCenter(map, myCell), false, false, 'flee');
  }
  // rotate toward desired aim (in place)
  {
    const s = new Uint8Array(H);
    let angle = me.angle;
    for (let t = 0; t < H; t++) {
      const diff = wrap180(desiredAim - angle);
      let key = 0;
      if (diff > 5) key = R; else if (diff < -5) key = L;
      s[t] = key;
      const turn = (key === R ? 10 : 0) - (key === L ? 10 : 0);
      angle = wrap360(Math.round((angle + turn) / 10) * 10);
    }
    add(s, 'rotate');
  }
  // move forward while turning toward aim (curved)
  {
    const s = new Uint8Array(H);
    let angle = me.angle;
    const fwd = ctx.shot ? 0 : 1;
    for (let t = 0; t < H; t++) {
      const diff = wrap180(desiredAim - angle);
      let key = 0;
      if (diff > 5) key |= R; else if (diff < -5) key |= L;
      if (Math.abs(diff) < 70 || t < 3) key |= F;
      s[t] = key;
      const turn = (key & R ? 10 : 0) - (key & L ? 10 : 0);
      angle = wrap360(Math.round((angle + turn) / 10) * 10);
    }
    add(s, 'aimMove');
  }
  // back away from enemy while facing it (reverse-ish)
  {
    const s = new Uint8Array(H);
    let angle = me.angle;
    const tgt = ctx.target;
    for (let t = 0; t < H; t++) {
      const away = wrap360(headingOf(me.x - tgt.x, me.y - tgt.y) + 180); // rear faces away? move backward away from enemy
      const desiredRear = wrap360(headingOf(tgt.x - me.x, tgt.y - me.y));
      // to back away from enemy, tank faces enemy and presses backward? Backward moves opposite heading (away if facing enemy)
      const diff = wrap180(desiredRear - angle);
      let key = 0;
      if (diff > 5) key |= R; else if (diff < -5) key |= L;
      if (Math.abs(diff) < 55) key |= B;
      s[t] = key;
      const turn = (key & R ? 10 : 0) - (key & L ? 10 : 0);
      angle = wrap360(Math.round((angle + turn) / 10) * 10);
    }
    add(s, 'backoff');
  }
  return { seqs, metas };
}

function choosePlanUtility(ft, planCtx, goalDistArr, safeDistArr, safeWeight) {
  const { map, me, navMode, goalCell, goalPt, desiredAim, alignWeight, targetCell, target, enemies, dangerRays, weapon, otherFrags, hostileProjs } = planCtx;
  if (!ft || !ft.alive) return -1e9;
  const S = map.S;
  const fx = ft.x, fy = ft.y;
  const fc = cellOf(map, fx, fy);
  let u = 0;
  if (navMode) {
    const dc = goalDistArr[fc];
    if (dc >= 999) u -= 25; else u -= dc * 2.0;
    u -= Math.hypot(fx - goalPt[0], fy - goalPt[1]) / S * 1.25;
  } else {
    u -= Math.hypot(fx - me.x, fy - me.y) / S * 0.85;
    const td = cellDist(map, fc, targetCell);
    u -= Math.abs(td - 3) * 0.22;
  }
  u -= Math.abs(wrap180(desiredAim - ft.angle)) * alignWeight;
  if (safeWeight > 0 && safeDistArr) {
    const sd = safeDistArr[fc];
    u -= safeWeight * (sd >= 9000 ? 8 : sd);
  }
  if (otherFrags && otherFrags.length) {
    for (const fp of otherFrags) {
      const d = Math.hypot(fx - fp.x, fy - fp.y);
      if (d < 4.2 * S && !blastShieldedFrom(map, fp.x, fp.y, fx, fy, 0.25 * S)) u -= 9;
    }
  }
  if (hostileProjs && hostileProjs.length) {
    for (const hp of hostileProjs) {
      const d = Math.hypot(fx - hp.x, fy - hp.y);
      if (d < 3.0 * S) u -= (3.0 * S - d) / S * 0.8;
    }
  }
  // known mines (including hidden)
  if (state.knownMines.length) {
    for (const m of state.knownMines) {
      const d = Math.hypot(fx - m.x, fy - m.y);
      if (d < 1.25 * S) u -= (1.25 * S - d) / S * 28;
    }
  }
  if (weapon !== 'el_toro') {
    for (const e of enemies) {
      const d = Math.hypot(fx - e.x, fy - e.y);
      if (d < 0.72 * S) u -= 2.5;
    }
  }
  // slight mobility bonus
  const moved = Math.hypot(fx - me.x, fy - me.y) / S;
  if (moved > 0.05) u += 0.02;
  return u;
}

// ---------------- helpers on observation ----------------
function equipKind(tank) {
  const eq = tank && tank.equipment;
  if (!eq) return null;
  if (typeof eq === 'string') return eq;
  if (eq.kind) return eq.kind;
  return null;
}
function isEnemyOf(me, t) {
  if (!t || t.id === me.id) return false;
  if (me.team != null && t.team === me.team) return false;
  return true;
}
function findInState(st, id) {
  if (!st || !st.tanks) return null;
  for (const t of st.tanks) if (t.id === id) return t;
  return null;
}

function updateKnownMines(obs, me, now) {
  const map = state.map;
  if (!map) return;
  const S = map.S;
  const addMine = (rec) => {
    if (!state.knownMines.some(mm => Math.hypot(mm.x - rec.x, mm.y - rec.y) < 0.22 * S)) {
      state.knownMines.push(rec);
    }
  };
  for (const ev of (obs.events || [])) {
    if (ev.kind === 'mine_settled') {
      addMine({
        owner: ev.owner, x: ev.x, y: ev.y, angle: 0, settled: true, opacity: 1.0,
        deadly_delay: 0, armed: false, countdown: false, trigger_radius: 0.125 * S, seen: now,
      });
    } else if (ev.kind === 'detonated' && ev.weapon === 'mine') {
      state.knownMines = state.knownMines.filter(m => Math.hypot(m.x - ev.x, m.y - ev.y) > 0.65 * S);
    }
  }
  for (const m of (obs.mines || [])) {
    const x = m.x, y = m.y;
    if (x == null || y == null) continue;
    // only remember mines at rest; sliding mines are visible in obs already
    if (m.settled !== true) continue;
    if (!state.knownMines.some(mm => Math.hypot(mm.x - x, mm.y - y) < 0.22 * S)) {
      state.knownMines.push({
        owner: m.owner, x, y, angle: m.angle || 0, settled: true, opacity: 1.0,
        deadly_delay: 0, armed: false, countdown: false,
        trigger_radius: m.trigger_radius != null ? m.trigger_radius : 0.125 * S,
        seen: now,
      });
    }
  }
  if (state.knownMines.length > 80) state.knownMines.splice(0, state.knownMines.length - 80);
}

function buildSimObs(obs, map) {
  const visible = obs.mines || [];
  const hidden = [];
  for (const m of state.knownMines) {
    let seen = false;
    for (const v of visible) {
      if (Math.hypot(v.x - m.x, v.y - m.y) < 0.22 * map.S) { seen = true; break; }
    }
    if (!seen) {
      hidden.push({
        owner: m.owner != null ? m.owner : 0, x: m.x, y: m.y, angle: m.angle || 0,
        settled: true, opacity: 1.0, deadly_delay: 0, armed: false, countdown: false,
        trigger_radius: m.trigger_radius != null ? m.trigger_radius : 0.125 * map.S,
      });
    }
  }
  if (!hidden.length) return obs;
  return Object.assign({}, obs, { mines: visible.concat(hidden) });
}

function ownProjectileCount(obs, myId, kindPart) {
  let n = 0;
  for (const p of (obs.projectiles || [])) {
    if (p.owner !== myId) continue;
    const k = String(p.kind || p.weapon || p.type || '').toLowerCase();
    if (!kindPart || k.includes(kindPart)) n++;
  }
  return n;
}
function getMyMissile(me) {
  return me.my_rc_missile || null;
}
function getMyFrag(me) {
  return me.my_frag || null;
}

// ---------------- team chat ----------------
function pickSay(obs, me, ctx, now) {
  if (me.team == null) return null;
  if (now - state.lastSayTick < 5) return null;
  const tanks = obs.tanks || [];
  const teamTanks = tanks.filter(t => t.alive && t.team === me.team);
  const myTeamSlots = teamTanks.map(t => t.id).sort((a, b) => a - b);
  const slotPos = myTeamSlots.indexOf(me.id);
  const enemyLockedDR = !!ctx.deathRayThreat ||
    (ctx.enemies || []).some(e => e.alive && e.control_locked && (e.weapon === 'death_ray' || equipKind(e) === 'death_ray'));
  const nearEnemy = ctx.enemies.some(e => Math.hypot(e.x - me.x, e.y - me.y) < 1.6 * ctx.map.S);
  let msg = null, key = null;
  if (state.lastStartSayRound !== state.round && now <= 1) {
    key = 'start';
    if (myTeamSlots.length > 2) msg = '分散包抄，注意友军弹道';
    else if (slotPos <= 0) msg = '我走左路，你走右路，注意友伤';
    else msg = '我走右路，你走左路，注意友伤';
  } else if (enemyLockedDR && state.lastSayKey !== 'dr') {
    key = 'dr'; msg = '对方死光蓄力，快闪开！';
  } else if (ctx.fragExposed && now - (state.lastFragSayTick || -999) > 100) {
    key = 'frag'; msg = '小心对方破片，快找掩体！';
  } else if (ctx.firedSpecial && now - state.lastSpecialSayTick > 25) {
    key = 'fire'; msg = '我开火了，注意弹道！';
  } else if (ctx.crateTarget && ctx.crateKey !== state.lastCrateKey && now - state.lastCrateSayTick > 30) {
    key = 'crate'; msg = '我去抢箱子，帮我掩护';
  } else if (nearEnemy && now - state.lastNearSayTick > 90) {
    key = 'near'; msg = '敌人贴近，小心侧翼';
  } else if (teamTanks.length === 1 && myTeamSlots.length >= 1 && tanks.filter(t => !t.alive && t.team === me.team).length > 0 && now - state.lastIdleSayTick > 60) {
    key = 'alone'; msg = '队友倒了，我单独作战';
  } else if (now - state.lastIdleSayTick > 140) {
    key = 'idle'; msg = '正在找机会，别挡我炮线';
  }
  if (!msg) return null;
  if (key === 'start') state.lastStartSayRound = state.round;
  if (key === 'dr') state.lastSayKey = 'dr'; else if (state.lastSayKey === 'dr' && key !== 'dr') state.lastSayKey = key;
  if (key === 'frag') state.lastFragSayTick = now;
  if (key === 'fire') state.lastSpecialSayTick = now;
  if (key === 'crate') { state.lastCrateKey = ctx.crateKey; state.lastCrateSayTick = now; }
  if (key === 'near') state.lastNearSayTick = now;
  if (key === 'idle' || key === 'alone') state.lastIdleSayTick = now;
  state.lastSayTick = now;
  state.lastSayText = msg;
  return msg.slice(0, 64);
}

function processTeamMsgs(obs, now) {
  for (const m of (obs.team_msgs || [])) {
    const txt = String(m.text || '');
    if (txt.includes('抢箱') || txt.includes('拿箱')) {
      state.teammateClaimFrom = m.from;
      state.teammateClaimTick = now;
    }
  }
}

function updateThought(action, thought, now) {
  if (!thought) return;
  if (now - state.lastThoughtTick < 5) return;
  if (thought === state.lastThought && now - state.lastThoughtTick < 42) return;
  action.thought = thought.slice(0, 8);
  state.lastThought = thought;
  state.lastThoughtTick = now;
}

function planPriority(kind, seq) {
  if (kind === 'rotate') return 0;
  if (kind === 'path') return 1;
  if (kind === 'flee') return 2;
  if (kind === 'const') {
    const k = seq[0] || 0;
    if (k === 0) return 3;
    if (k === F) return 4;
    if (k === L) return 5;
    if (k === R) return 6;
    if (k === (F | L)) return 7;
    if (k === (F | R)) return 8;
    if (k === B) return 9;
    if (k === (B | L)) return 10;
    if (k === (B | R)) return 11;
    return 12;
  }
  if (kind === 'backoff') return 13;
  if (kind === 'aimMove') return 14;
  if (kind === 'pathAgg') return 15;
  if (kind === 'pathRev') return 16;
  if (kind === 'turnFwd') return 17;
  return 18;
}
function orderPlanSet(seqs, metas) {
  const items = [];
  for (let i = 0; i < seqs.length; i++) {
    items.push({ seq: seqs[i], meta: metas[i], pr: planPriority(metas[i].kind, seqs[i]), i });
  }
  items.sort((a, b) => a.pr - b.pr || a.i - b.i);
  return items;
}
function sceneComplexity(obs, nTanks) {
  const nb = (obs.bullets || []).length;
  let pf = 0, po = 0;
  for (const p of (obs.projectiles || [])) {
    if (p.kind === 'fragment') pf++; else po++;
  }
  const nl = (obs.lasers || []).length;
  const nd = (obs.death_rays || []).length;
  const nm = (obs.mines || []).length;
  return nTanks * 1.5 + nb * 0.5 + pf * 0.2 + po * 1.3 + nl * 2.0 + nd * 2.0 + nm * 0.5;
}
function pickPlanBudget(obs, nTanks, after) {
  const cx = sceneComplexity(obs, nTanks);
  let H = nTanks <= 2 ? (after ? 48 : 28) : nTanks <= 4 ? (after ? 36 : 22) : nTanks <= 6 ? (after ? 28 : 16) : (after ? 24 : 14);
  if (cx > 18) H = Math.min(H, nTanks <= 2 ? (after ? 40 : 24) : 16);
  if (cx > 34) H = Math.min(H, nTanks <= 2 ? 24 : 14);
  if (cx > 60) H = Math.min(H, 16);
  const units = 3400 * (state.budgetScale || 1);
  const eff = H * Math.max(1, cx);
  let P = Math.floor(units / eff);
  const minP = cx > 60 ? 6 : 8;
  P = Math.max(minP, Math.min(46, P));
  if (elapsedMs() > 12) P = Math.min(P, 6);
  else if (elapsedMs() > 8) P = Math.min(P, 8);
  return { cx, H, P };
}
function probeTimed(seqs, H, nTanks, myIndex) {
  const t0 = hb();
  const res = runProbeSeqs(seqs, H, nTanks, myIndex);
  const ms = Number(hb() - t0) / 1e6;
  state.lastProbeMs = ms;
  if (ms > 5) state.budgetScale = Math.max(0.2, (state.budgetScale || 1) * 0.65);
  else if (ms < 1.8) state.budgetScale = Math.min(1.2, (state.budgetScale || 1) * 1.08);
  return res;
}

function ownBulletsThreatening(map, obs, myId, targetPred) {
  for (const b of (obs.bullets || [])) {
    if (b.owner !== myId) continue;
    const tl = b.ticks_left != null ? b.ticks_left : 250;
    if (tl < 3) continue;
    const ang = headingOf(b.vx, b.vy);
    const r = scanBullet(map, b.x, b.y, ang, Math.min(28, tl), targetPred, null, null, { hitRadius: 0.24 * map.S });
    if (r.result === 'hit') return true;
  }
  return false;
}

function shouldFireBulletShot(ev, targetPred, S) {
  if (!ev || ev.score <= 0 || ev.unsafe) return false;
  const moving = targetPred.speed > 0.015 * S;
  if (ev.directEnemy && ev.hitTick != null) {
    if (!moving) return ev.hitTick <= 48;
    if (ev.parallel) return ev.hitTick <= 44;
    if (targetPred.wallTick < ev.hitTick - 2) return false;
    return ev.hitTick <= 24;
  }
  if (ev.shieldHit && ev.hitTick != null) {
    if (!moving) return ev.hitTick <= 36;
    return ev.hitTick <= 16 && ev.hitTick <= targetPred.wallTick + 3;
  }
  if (ev.score > 0 && ev.hitTick != null) {
    // other enemy hit at current position
    return ev.hitTick <= 30;
  }
  return false;
}

// ---------------- main decision ----------------
function chooseAction(obs) {
  state.tickStartNs = hb();
  const now = obs.tick;
  state.curTick = now;
  const me = obs.me;
  const action = { forward: false, backward: false, left: false, right: false, fire: false };
  const map = getMap(obs);
  const myId = obs.my_id != null ? obs.my_id : (me ? me.id : 0);
  if (!me || !me.alive || (obs.phase !== 'playing' && obs.phase !== 'aftermath')) {
    state.prevFire = false;
    return { action, thought: '' };
  }
  const tanks = obs.tanks || [];
  state.tanksById = new Map(tanks.map(t => [t.id, t]));
  // update history
  for (const t of tanks) {
    if (!t.alive) { state.history.delete(t.id); continue; }
    let h = state.history.get(t.id);
    if (!h) { h = []; state.history.set(t.id, h); }
    h.push({ tick: now, x: t.x, y: t.y, angle: t.angle });
    if (h.length > 10) h.shift();
  }
  const enemies = tanks.filter(t => t.alive && isEnemyOf(me, t));
  const allies = tanks.filter(t => t.alive && t.id !== myId && me.team != null && t.team === me.team);
  updateKnownMines(obs, me, now);
  processTeamMsgs(obs, now);
  const weapon = me.weapon || 'bullet';
  const eq = equipKind(me);
  const myIndex = tanks.findIndex(t => t.id === myId);
  const myCell = cellOf(map, me.x, me.y);
  if (weapon !== state.lastWeapon) {
    state.lastWeapon = weapon;
    state.weaponSince = now;
  }

  // remote missile control mode
  const missile = getMyMissile(me);
  if (missile || me.control_locked) {
    if (missile) {
      let target = null, bestD = 1e18;
      const mx = missile.x != null ? missile.x : me.x;
      const my = missile.y != null ? missile.y : me.y;
      for (const e of enemies) {
        const d = Math.hypot(e.x - mx, e.y - my);
        if (d < bestD) { bestD = d; target = e; }
      }
      let keyBits = 0;
      let simRemoteOk = false;
      let dTargetCells = null, targetCellRemote = -1;
      if (target) {
        targetCellRemote = cellOf(map, target.x, target.y);
        dTargetCells = bfsDistances(map, targetCellRemote);
      }
      try {
        sim.load_obs(buildSimObs(obs, map));
        sim.save_slot(0);
        simRemoteOk = true;
      } catch (e) { simRemoteOk = false; }
      if (simRemoteOk) {
        const candKeys = [0, L, R];
        let bestScore = -1e18;
        for (const ck of candKeys) {
          sim.restore_slot(0);
          rawStepKey(tanks.length, myIndex, ck);
          const st = sim.state();
          const stSelf = findInState(st, myId);
          let score = 0;
          if (!stSelf || !stSelf.alive) score -= 1e6;
          if (target) {
            const stT = findInState(st, target.id);
            if (stT && !stT.alive) score += 1e6;
          }
          const m = (st.projectiles || []).find(p => p.kind === 'remote' && p.owner === myId);
          if (m) {
            const vdir = headingOf(m.vx || 0, m.vy || 0);
            const selfDist = Math.hypot(me.x - m.x, me.y - m.y);
            const selfB = headingOf(me.x - m.x, me.y - m.y);
            if (target) {
              const mCell = cellOf(map, m.x, m.y);
              const dHere = dTargetCells[mCell];
              let wp = [target.x, target.y];
              if (mCell !== targetCellRemote && dHere < 9000) {
                if (!lineOfSightClear(map, m.x, m.y, target.x, target.y)) {
                  let bestNb = -1, bd = dHere;
                  for (const nb of cellNeighbors(map, mCell)) {
                    if (dTargetCells[nb] < bd) { bd = dTargetCells[nb]; bestNb = nb; }
                  }
                  if (bestNb >= 0) wp = cellCenter(map, bestNb);
                }
              }
              const bearing = headingOf(wp[0] - m.x, wp[1] - m.y);
              const distT = Math.hypot(target.x - m.x, target.y - m.y);
              const dPen = dHere >= 9000 ? 20 : dHere;
              score += -dPen * 2.6 - Math.abs(wrap180(bearing - vdir)) * 0.85
                - Math.abs(wrap180(bearing - (m.angle != null ? m.angle : 0))) * 0.25
                - distT / map.S * 0.10;
              if (mCell === targetCellRemote) score += 4;
              const sd = Math.abs(wrap180(selfB - vdir));
              const radV = vdir * Math.PI / 180, uxV = Math.sin(radV), uyV = -Math.cos(radV);
              const dxS = me.x - m.x, dyS = me.y - m.y;
              const projS = dxS * uxV + dyS * uyV, perpS = Math.abs(dxS * uyV - dyS * uxV);
              if (projS > 0 && projS < 3 * map.S && perpS < 0.32 * map.S) score -= (3 * map.S - projS) / map.S * 2000;
              if (selfDist < 1.3 * map.S && sd < 95) score -= (1.3 * map.S - selfDist) / map.S * 800;
            } else {
              const outB = headingOf(m.x - me.x, m.y - me.y);
              score += Math.min(3 * map.S, selfDist) / map.S * 10 + Math.abs(wrap180(outB - vdir)) * 0.5;
              const sd = Math.abs(wrap180(selfB - vdir));
              if (selfDist < 1.3 * map.S && sd < 95) score -= (1.3 * map.S - selfDist) / map.S * 800;
              const radV = vdir * Math.PI / 180, uxV = Math.sin(radV), uyV = -Math.cos(radV);
              const dxS = me.x - m.x, dyS = me.y - m.y;
              const projS = dxS * uxV + dyS * uyV, perpS = Math.abs(dxS * uyV - dyS * uxV);
              if (projS > 0 && projS < 3 * map.S && perpS < 0.32 * map.S) score -= (3 * map.S - projS) / map.S * 2000;
            }
          } else if (target) {
            score -= 500;
          }
          if (score > bestScore) { bestScore = score; keyBits = ck; }
        }
      } else {
        // fallback: steer using observed command angle
        const cmd = missile.angle != null ? missile.angle : headingOf(missile.vx || 0, missile.vy || 0);
        const bearing = target ? headingOf(target.x - mx, target.y - my)
          : headingOf((mx - me.x) * 3, (my - me.y) * 3);
        let diff = wrap180(bearing - cmd);
        const selfDist = Math.hypot(me.x - mx, me.y - my);
        const velDir = headingOf(missile.vx || 0, missile.vy || 0);
        const selfB = headingOf(me.x - mx, me.y - my);
        if (selfDist < 1.0 * map.S && Math.abs(wrap180(selfB - velDir)) < 55) {
          diff = wrap180(selfB - cmd) > 0 ? -45 : 45;
        }
        if (diff > 7) keyBits = R; else if (diff < -7) keyBits = L;
      }
      action.left = !!(keyBits & L);
      action.right = !!(keyBits & R);
      state.prevFire = false;
      const thought = '遥控导弹';
      updateThought(action, thought, now);
      return { action, thought };
    }
    state.prevFire = false;
    const thought = me.my_death_ray ? '死光发射' : (eq === 'el_toro' ? '蛮牛冲锋' : '蓄力中');
    updateThought(action, thought, now);
    return { action, thought };
  } else {
    state.remoteWasActive = false;
    state.remoteAngle = null;
  }

  // load simulator state
  let simOk = false;
  try {
    sim.load_obs(buildSimObs(obs, map));
    sim.save_slot(0);
    simOk = true;
  } catch (e) { simOk = false; }

  // Aftermath / no enemies: keep surviving to preserve the win; never fire new shots.
  if (!enemies.length) {
    let chosenKey = 0;
    let threat = false;
    if (simOk) {
      try {
        const safety = computeSafetyPlan(obs, map, me, myId, tanks, [], allies, myCell);
        const { safeDist, safePath, deathRayThreat, otherFrags } = safety;
        const hostileProjs = [];
        const allProjs = [];
        for (const b of (obs.bullets || [])) allProjs.push({ x: b.x, y: b.y });
        for (const p of (obs.projectiles || [])) {
          allProjs.push({ x: p.x, y: p.y });
          if (p.owner !== myId && (p.kind === 'remote' || p.kind === 'homing')) hostileProjs.push({ x: p.x, y: p.y });
        }
        const budget = pickPlanBudget(obs, tanks.length, true);
        if (deathRayThreat) budget.H = Math.max(budget.H, 24);
        const H = budget.H;
        const { seqs, metas } = generatePlans({
          map, me, myCell, goalCell: myCell, goalPt: [me.x, me.y],
          desiredAim: me.angle, H, shot: null, target: { x: me.x, y: me.y - 1 }, safePath,
        });
        const ordered = orderPlanSet(seqs, metas);
        const use = ordered.slice(0, Math.min(ordered.length, budget.P));
        const useSeqs = use.map(o => o.seq);
        const useMetas = use.map(o => o.meta);
        const results = probeTimed(useSeqs, H, tanks.length, myIndex);
        let survivors = [], dead = [];
        for (let i = 0; i < results.length; i++) {
          if (results[i].hit_tick == null) survivors.push(i); else dead.push({ i, ht: results[i].hit_tick });
        }
        if (results[0] && results[0].hit_tick != null) threat = true;
        if (!survivors.length && dead.length) {
          dead.sort((a, b) => b.ht - a.ht);
          chosenKey = useSeqs[dead[0].i][0] || 0;
          threat = true;
        } else if (survivors.length) {
          let maxRaw = tanks.length <= 2 ? 5 : 3;
          if (budget.cx > 30) maxRaw = Math.min(maxRaw, 2);
          let chosen = survivors.slice();
          if (chosen.length > maxRaw) chosen = chosen.slice(0, maxRaw);
          const stopIdx0 = use.findIndex(o => o.meta.kind === 'const' && o.seq[0] === 0);
          if (stopIdx0 >= 0 && survivors.includes(stopIdx0) && !chosen.includes(stopIdx0)) chosen[chosen.length - 1] = stopIdx0;
          let bestU = -1e18;
          const sw = (deathRayThreat || otherFrags.length) ? 3.0 : 0.4;
          for (const idx of chosen) {
            sim.restore_slot(0);
            const rowPtr = ensureRow(tanks.length);
            const view = new Uint8Array(sim.e.memory.buffer, rowPtr, tanks.length);
            for (let t = 0; t < H; t++) {
              view.fill(0);
              const k = useSeqs[idx][t];
              if (k) view[myIndex] = k;
              sim.e.sim_step(rowPtr, tanks.length);
            }
            const st = sim.state();
            const ft = findInState(st, myId);
            if (!ft || !ft.alive) continue;
            const fc = cellOf(map, ft.x, ft.y);
            const sd = safeDist[fc] >= 9000 ? 8 : safeDist[fc];
            let u = -Math.hypot(ft.x - me.x, ft.y - me.y) / map.S * 0.5 - sd * sw;
            for (const m of state.knownMines) {
              const d = Math.hypot(ft.x - m.x, ft.y - m.y);
              if (d < 1.3 * map.S) u -= (1.3 * map.S - d) / map.S * 30;
            }
            for (const fp of otherFrags) {
              const d = Math.hypot(ft.x - fp.x, ft.y - fp.y);
              if (d < 4.2 * map.S && !blastShieldedFrom(map, fp.x, fp.y, ft.x, ft.y, 0.25 * map.S)) u -= 9;
            }
            for (const hp of hostileProjs) {
              const d = Math.hypot(ft.x - hp.x, ft.y - hp.y);
              if (d < 3.0 * map.S) u -= (3.0 * map.S - d) / map.S * 1.2;
            }
            for (const ap of allProjs) {
              const d = Math.hypot(ft.x - ap.x, ft.y - ap.y);
              if (d < 2.4 * map.S) u -= (2.4 * map.S - d) / map.S * 0.8;
            }
            if (u > bestU) { bestU = u; chosenKey = useSeqs[idx][0] || 0; }
            if (elapsedMs() > 11) break;
          }
        }
      } catch (e) {
        chosenKey = 0;
        if (state.errorCount < 5) { state.errorCount++; try { process.stderr.write('aftermath error: ' + (e && e.stack ? e.stack : String(e)) + '\n'); } catch (e2) { } }
      }
    }
    action.forward = !!(chosenKey & F);
    action.backward = !!(chosenKey & B);
    action.left = !!(chosenKey & L);
    action.right = !!(chosenKey & R);
    action.fire = false;
    state.prevFire = false;
    const hasThreat = threat || (obs.bullets && obs.bullets.length) || (obs.projectiles && obs.projectiles.length) ||
      (obs.lasers && obs.lasers.length) || (obs.death_rays && obs.death_rays.length);
    const thought = hasThreat ? '残局躲避' : '稳住别自爆';
    updateThought(action, thought, now);
    return { action, thought };
  }

  const targetEnemy = (() => {
    let t = enemies[0], bd = 1e18;
    for (const e of enemies) { const d = Math.hypot(e.x - me.x, e.y - me.y); if (d < bd) { bd = d; t = e; } }
    return t;
  })();
  const targetCell = cellOf(map, targetEnemy.x, targetEnemy.y);
  const targetEquip = equipKind(targetEnemy);
  const isElToro = eq === 'el_toro' && (weapon === 'bullet' || weapon === 'shield');

  // crate selection
  let crateTarget = null, crateKey = '';
  const crates = obs.crates || [];
  if (crates.length) {
    const dSelf = bfsDistances(map, myCell);
    const list = crates.map(c => ({ c, cell: cellOf(map, c.x, c.y), d: dSelf[cellOf(map, c.x, c.y)] }));
    list.forEach(o => {
      // penalize boxes near known mines
      for (const m of state.knownMines) if (Math.hypot(o.c.x - m.x, o.c.y - m.y) < 0.9 * map.S) o.d += 4;
    });
    list.sort((a, b) => a.d - b.d);
    let pick = list[0];
    if (list.length > 1 && state.teammateClaimFrom != null && now - state.teammateClaimTick < 120) {
      const tm = state.tanksById.get(state.teammateClaimFrom);
      if (tm && tm.alive) {
        let claimMin = null, claimD = 1e9;
        for (const o of list) { const dd = Math.hypot(o.c.x - tm.x, o.c.y - tm.y); if (dd < claimD) { claimD = dd; claimMin = o; } }
        if (claimMin === pick && !(Math.abs(claimMin.c.x - pick.c.x) < 0.1 && Math.abs(claimMin.c.y - pick.c.y) < 0.1)) pick = list[1];
        else if (claimMin === pick) {
          // same nearest crate from both: pick another if reasonably close
          if (list[1].d <= pick.d + 4) pick = list[1];
        }
      }
    }
    crateTarget = pick.c;
    crateKey = `${Math.round(pick.c.x / map.S * 4)},${Math.round(pick.c.y / map.S * 4)}`;
  }

  // aim solution
  let shot = null, desiredAim = headingOf(targetEnemy.x - me.x, targetEnemy.y - me.y);
  const isRanged = weapon === 'bullet' || weapon === 'shield' || weapon === 'laser' || weapon === 'frag';
  if (simOk && isRanged && !isElToro) {
    const mode = weapon === 'laser' ? 'laser' : weapon === 'frag' ? 'frag' : 'bullet';
    try {
      shot = findBestAim(obs, map, me, tanks, myId, targetEnemy, weapon, mode, targetEquip, enemies, allies);
    } catch (e) { shot = null; }
  }
  if (shot) desiredAim = shot.angle;
  else if (weapon === 'homing' && !obs.me.control_locked) {
    desiredAim = wrap360(Math.round(headingOf(targetEnemy.x - me.x, targetEnemy.y - me.y) / 10) * 10);
  }
  else if (weapon === 'remote' && !obs.me.control_locked) {
    const los = lineOfSightClear(map, me.x, me.y, targetEnemy.x, targetEnemy.y);
    if (los) {
      const predR = makeTargetPredictor(targetEnemy, map);
      const pp = predR(4);
      desiredAim = wrap360(Math.round(headingOf(pp[0] - me.x, pp[1] - me.y) / 10) * 10);
    } else {
      const pathR = bfsPath(map, myCell, targetCell);
      if (pathR.length > 1) {
        const wp = cellCenter(map, pathR[1]);
        desiredAim = wrap360(Math.round(headingOf(wp[0] - me.x, wp[1] - me.y) / 10) * 10);
      } else {
        const predR = makeTargetPredictor(targetEnemy, map);
        const pp = predR(4);
        desiredAim = wrap360(Math.round(headingOf(pp[0] - me.x, pp[1] - me.y) / 10) * 10);
      }
    }
  }
  else if (weapon === 'gatling' || weapon === 'homing' || weapon === 'remote' || weapon === 'death_ray' || isElToro || weapon === 'mine') {
    const pred = makeTargetPredictor(targetEnemy, map);
    const pp = pred(5);
    desiredAim = wrap360(Math.round(headingOf(pp[0] - me.x, pp[1] - me.y) / 10) * 10);
  } else {
    desiredAim = wrap360(Math.round(desiredAim / 10) * 10);
  }

  // safety / firing-line / blast analysis
  const safety = computeSafetyPlan(obs, map, me, myId, tanks, enemies, allies, myCell);
  const { dangerRays, deathRayThreat, safeDist, safePath, imminent, fragExposedNow, otherFrags } = safety;
  const hostileProjs = [];
  for (const p of (obs.projectiles || [])) {
    if (p.owner !== myId && (p.kind === 'remote' || p.kind === 'homing')) hostileProjs.push({ x: p.x, y: p.y });
  }

  // strategic mode / goal
  let navMode = true, goalCell = myCell, goalPt = [me.x, me.y], alignWeight = 0.02, safeWeight = 0.9;
  let rushTarget = false;
  const distCells = cellDist(map, myCell, targetCell);
  const enemyLocked = enemies.some(e => e.control_locked);
  const evadeNow = deathRayThreat || imminent || fragExposedNow;
  const useSafeGoal = () => {
    navMode = true; alignWeight = 0.01; safeWeight = 2.0;
    const dMe = bfsDistances(map, myCell);
    let bestC = myCell, bestSc = -1e18;
    for (let c = 0; c < map.W * map.H; c++) {
      const dd = dMe[c];
      if (dd >= 999 || dd > 6) continue;
      const [cx, cy] = cellCenter(map, c);
      let md = 6 * map.S;
      for (const ray of dangerRays) {
        for (let i = 0; i < ray.length; i += 2) {
          const d = Math.hypot(cx - ray[i], cy - ray[i + 1]);
          if (d < md) md = d;
        }
      }
      for (const e of enemies) {
        const d = Math.hypot(cx - e.x, cy - e.y);
        if (d < 1.2 * map.S) md = Math.min(md, 0.25 * map.S * d / (1.2 * map.S));
      }
      for (const m of state.knownMines) {
        const d = Math.hypot(cx - m.x, cy - m.y);
        if (d < 1.1 * map.S) md = Math.min(md, 0.2 * map.S);
      }
      for (const fp of otherFrags) {
        const d = Math.hypot(cx - fp.x, cy - fp.y);
        if (d < 4.2 * map.S && !blastShieldedFrom(map, fp.x, fp.y, cx, cy, 0.25 * map.S)) {
          md = Math.min(md, 0.2 * map.S);
        }
      }
      let sc = md / map.S * 3.0 - dd * 0.45;
      if (c === myCell) sc += 0.03;
      if (sc > bestSc) { bestSc = sc; bestC = c; }
    }
    goalCell = bestC; goalPt = cellCenter(map, bestC);
  };
  if (evadeNow) {
    useSafeGoal();
  } else if (crateTarget) {
    navMode = true;
    goalCell = cellOf(map, crateTarget.x, crateTarget.y);
    goalPt = [crateTarget.x, crateTarget.y];
    alignWeight = 0.015; safeWeight = 0.75;
  } else if (isElToro) {
    const dE = Math.hypot(targetEnemy.x - me.x, targetEnemy.y - me.y);
    const los = lineOfSightClear(map, me.x, me.y, targetEnemy.x, targetEnemy.y);
    if (dE <= 2.25 * map.S && los) {
      navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.24; safeWeight = 1.2;
    } else {
      navMode = true; goalCell = targetCell; goalPt = [targetEnemy.x, targetEnemy.y]; alignWeight = 0.03; safeWeight = 1.0;
      rushTarget = true;
    }
  } else if (weapon === 'gatling') {
    const los = lineOfSightClear(map, me.x, me.y, targetEnemy.x, targetEnemy.y);
    const dE = Math.hypot(targetEnemy.x - me.x, targetEnemy.y - me.y);
    if (los && dE <= 7.5 * map.S) { navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.15; safeWeight = 1.1; }
    else {
      navMode = true; goalCell = targetCell; goalPt = [targetEnemy.x, targetEnemy.y];
      alignWeight = 0.04; safeWeight = 0.9; rushTarget = true;
    }
  } else if (weapon === 'death_ray') {
    navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.20; safeWeight = 1.1;
  } else if (weapon === 'remote') {
    const dE = Math.hypot(targetEnemy.x - me.x, targetEnemy.y - me.y);
    const los = lineOfSightClear(map, me.x, me.y, targetEnemy.x, targetEnemy.y);
    if (los && (dE <= 4.8 * map.S || enemyLocked)) { navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.18; safeWeight = 1.1; }
    else {
      navMode = true; goalCell = targetCell; goalPt = [targetEnemy.x, targetEnemy.y];
      alignWeight = 0.10; safeWeight = 0.95; rushTarget = true;
    }
  } else if (weapon === 'homing') {
    const ownHoming = ownProjectileCount(obs, myId, 'homing');
    const dE = Math.hypot(targetEnemy.x - me.x, targetEnemy.y - me.y);
    const los = lineOfSightClear(map, me.x, me.y, targetEnemy.x, targetEnemy.y);
    if (ownHoming > 0) { navMode = true; safeWeight = 1.0; }
    else if (!los || dE > 4.7 * map.S) {
      navMode = true; goalCell = targetCell; goalPt = [targetEnemy.x, targetEnemy.y];
      alignWeight = 0.08; safeWeight = 0.95; rushTarget = true;
    } else { navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.18; safeWeight = 1.1; }
  } else if (weapon === 'mine') {
    navMode = true; alignWeight = 0.02; safeWeight = 1.0;
  } else { // bullet/shield/laser/frag
    if (shot && distCells <= 6) {
      navMode = false; goalCell = myCell; goalPt = [me.x, me.y]; alignWeight = 0.18; safeWeight = 1.25;
    } else {
      navMode = true; alignWeight = 0.025; safeWeight = 1.0;
    }
  }

  if (navMode && !evadeNow && !crateTarget && !isElToro && !rushTarget) {
    // approach or orbit chosen cell
    if (cellDist(map, myCell, targetCell) > 3) {
      goalCell = targetCell;
      goalPt = [targetEnemy.x, targetEnemy.y];
    } else {
      if (state.orbitCell == null || now - state.orbitRefresh > 14 ||
        cellDist(map, state.orbitCell, targetCell) < 2 || cellDist(map, state.orbitCell, targetCell) > 4) {
        state.orbitRefresh = now;
        const dMe = bfsDistances(map, myCell);
        let bestC = null, bestScore = 1e9;
        for (let c = 0; c < map.W * map.H; c++) {
          const td = cellDist(map, c, targetCell);
          if (td < 2 || td > 4) continue;
          const pl = dMe[c];
          if (pl >= 999 || pl > 6) continue;
          const nb = cellNeighbors(map, c).length;
          const [cx, cy] = cellCenter(map, c);
          let minePen = 0;
          for (const m of state.knownMines) if (Math.hypot(cx - m.x, cy - m.y) < 1.1 * map.S) minePen += 6;
          let fragPen = 0;
          for (const fp of otherFrags) {
            const d = Math.hypot(cx - fp.x, cy - fp.y);
            if (d < 4.2 * map.S && !blastShieldedFrom(map, fp.x, fp.y, cx, cy, 0.25 * map.S)) fragPen += 8;
          }
          const sd = safeDist[c] >= 9000 ? 8 : safeDist[c];
          const jitter = ((c * 13 + Math.floor(now / 25) * 7 + myId * 5) % 7) * 0.04;
          const sc = pl * 0.35 + Math.abs(td - 2.5) * 0.45 - nb * 0.55 + minePen + fragPen + sd * 0.9 + jitter;
          if (sc < bestScore) { bestScore = sc; bestC = c; }
        }
        state.orbitCell = bestC != null ? bestC : myCell;
      }
      goalCell = state.orbitCell;
      goalPt = cellCenter(map, goalCell);
    }
  }
  // convenience target cell must be in range for utility
  if (goalCell == null || goalCell < 0) goalCell = myCell;

  // movement planning
  let chosenKey = 0;
  let threatFlag = false;
  if (simOk) {
    try {
      const budget = pickPlanBudget(obs, tanks.length, false);
      if (deathRayThreat) {
        budget.H = Math.max(budget.H, 20);
        budget.P = Math.max(budget.P, 8);
      }
      const H = budget.H;
      const { seqs, metas } = generatePlans({
        map, me, myCell, goalCell, goalPt, desiredAim, H, shot, target: targetEnemy, safePath,
      });
      const ordered = orderPlanSet(seqs, metas);
      const use = ordered.slice(0, Math.min(ordered.length, budget.P));
      const useSeqs = use.map(o => o.seq);
      const useMetas = use.map(o => o.meta);
      const stopIdx0 = use.findIndex(o => o.meta.kind === 'const' && o.seq[0] === 0);
      const results = probeTimed(useSeqs, H, tanks.length, myIndex);
      let survivors = [], dead = [];
      for (let i = 0; i < results.length; i++) {
        const r = results[i];
        if (r.hit_tick == null) survivors.push(i);
        else dead.push({ i, ht: r.hit_tick });
      }
      // stop plan death -> threat flag for thought
        if (stopIdx0 >= 0 && results[stopIdx0] && results[stopIdx0].hit_tick != null) threatFlag = true;
      if (!survivors.length && dead.length) {
        dead.sort((a, b) => b.ht - a.ht);
        chosenKey = useSeqs[dead[0].i][0] || 0;
        threatFlag = true;
      } else if (survivors.length) {
        let maxRaw = tanks.length <= 2 ? (budget.cx > 8 ? 3 : 6) : tanks.length <= 4 ? 3 : 2;
        if (budget.cx > 20) maxRaw = Math.min(maxRaw, 2);
        let chosen = survivors.slice();
        if (chosen.length > maxRaw) chosen = chosen.slice(0, maxRaw);
        // core plans are first in priority order; make sure stop/rotate/path considered when safe
        if (stopIdx0 >= 0 && survivors.includes(stopIdx0) && !chosen.includes(stopIdx0)) chosen[chosen.length - 1] = stopIdx0;
        const dGoal = bfsDistances(map, goalCell);
        let bestIdx = chosen[0], bestU = -1e18;
        const planCtx = {
          map, me, navMode, goalCell, goalPt, desiredAim, alignWeight, targetCell,
          target: targetEnemy, enemies, dangerRays, weapon, otherFrags, hostileProjs,
        };
        for (const idx of chosen) {
          sim.restore_slot(0);
          const rowPtr = ensureRow(tanks.length);
          const view = new Uint8Array(sim.e.memory.buffer, rowPtr, tanks.length);
          for (let t = 0; t < H; t++) {
            view.fill(0);
            const k = useSeqs[idx][t];
            if (k) view[myIndex] = k;
            sim.e.sim_step(rowPtr, tanks.length);
          }
          const st = sim.state();
          const ft = findInState(st, myId);
          const u = choosePlanUtility(ft, planCtx, dGoal, safeDist, safeWeight);
          if (u > bestU) { bestU = u; bestIdx = idx; }
          if (elapsedMs() > 11) break;
        }
        chosenKey = useSeqs[bestIdx][0] || 0;
      }
    } catch (e) {
      simOk = false;
      if (state.errorCount < 5) { state.errorCount++; try { process.stderr.write('plan error: ' + (e && e.stack ? e.stack : String(e)) + '\n'); } catch (e2) { } }
    }
  }
  if (!simOk) {
    // simple fallback steering toward goal/crate or target
    const wp = cellCenter(map, goalCell);
    let diff = wrap180(headingOf(wp[0] - me.x, wp[1] - me.y) - me.angle);
    if (diff > 5) chosenKey |= R; else if (diff < -5) chosenKey |= L;
    if (Math.abs(diff) <= 50) chosenKey |= F;
    if (threatFlag) chosenKey = B;
    threatFlag = false;
  }
  action.forward = !!(chosenKey & F);
  action.backward = !!(chosenKey & B);
  action.left = !!(chosenKey & L);
  action.right = !!(chosenKey & R);

  // compute post-movement pose with one simulator step (without fire) for exact firing checks
  let stMe = null;
  let fire = false;
  let firedSpecialKind = null;
  if (simOk) {
    try {
      sim.restore_slot(0);
      const rowPtr = ensureRow(tanks.length);
      const view = new Uint8Array(sim.e.memory.buffer, rowPtr, tanks.length);
      view.fill(0);
      if (chosenKey) view[myIndex] = chosenKey;
      sim.e.sim_step(rowPtr, tanks.length);
      const st = sim.state();
      stMe = findInState(st, myId);
    } catch (e) { stMe = null; simOk = false; }
  }
  if (stMe && stMe.alive) {
    const S = map.S;
    const pose = { x: stMe.x, y: stMe.y, angle: stMe.angle };
    const pred = makeTargetPredictor(targetEnemy, map);
    const allyIds = new Set(allies.map(t => t.id));
    const enemyIds = new Set(enemies.map(t => t.id));
    const ownFrag = getMyFrag(me);
    if (weapon === 'bullet' || weapon === 'shield') {
      if (isElToro) {
        // ram charge: aligned with target in same corridor within 2.4S, no teammate in front
        const dE = Math.hypot(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        const bear = headingOf(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        if (!state.prevFire && dE <= 2.15 * S && dE > 0.15 * S && Math.abs(wrap180(bear - pose.angle)) <= 10 && !obs.me.control_locked) {
          // straight line wall-free check and teammate safety
          let blocked = false, mateBlocked = false;
          const rad = pose.angle * Math.PI / 180, ux = Math.sin(rad), uy = -Math.cos(rad);
          for (let d = 0.3 * S; d < dE - 0.1 * S; d += 0.05 * S) {
            const qx = pose.x + ux * d, qy = pose.y + uy * d;
            if (pointInWall(map, qx, qy)) { blocked = true; break; }
            for (const al of allies) if (Math.hypot(qx - al.x, qy - al.y) < 0.35 * S) mateBlocked = true;
          }
          if (!mateBlocked && !blocked) { fire = true; firedSpecialKind = 'el_toro'; }
        }
      } else if (!obs.me.trigger_latched) {
        const liveB = me.live_bullets || 0;
        const enemyLockedNow = enemies.some(e => e.control_locked);
        const reserveOk = liveB < 4 || (liveB < 5 && (pred.speed < 0.015 * S || enemyLockedNow));
        if (reserveOk && !ownBulletsThreatening(map, obs, myId, pred)) {
          const ev = evalExactShot(pose, pose.angle, map, myId, targetEnemy, pred, targetEquip, enemyIds, allyIds);
          if (shouldFireBulletShot(ev, pred, S)) fire = true;
          else if (shot && Math.abs(wrap180(shot.angle - pose.angle)) < 12 && (!ev || ev.score <= 0)) {
            state.rejectedAim.set(pose.angle, now + 6);
          }
        }
      }
    } else if (weapon === 'laser') {
      if (!state.prevFire && !obs.me.control_locked) {
        const radL = pose.angle * Math.PI / 180;
        const lx = pose.x + Math.sin(radL) * 0.28125 * S;
        const ly = pose.y - Math.cos(radL) * 0.28125 * S;
        const r = scanLaser(map, lx, ly, pose.angle, pred, pose, allies);
        if (r.result === 'hit' || (r.result === 'none' && now - state.weaponSince > 18)) {
          fire = true; firedSpecialKind = 'laser';
          state.myLaserPts = sampleLaserPoints(map, lx, ly, pose.angle);
          state.myLaserUntil = now + 10;
        } else if (shot && Math.abs(wrap180(shot.angle - pose.angle)) < 12) {
          state.rejectedAim.set(pose.angle, now + 10);
        }
      }
    } else if (weapon === 'frag') {
      if (ownFrag) {
        const fx = ownFrag.x != null ? ownFrag.x : me.x, fy = ownFrag.y != null ? ownFrag.y : me.y;
        if (!state.prevFire && ownFrag.can_detonate !== false) {
          const safeDet = blastSafeAt(map, fx, fy, pose, allies, 0.34 * S);
          if (safeDet) { fire = true; firedSpecialKind = 'frag'; }
        }
      } else if (!state.prevFire && !obs.me.control_locked) {
        const ev = evalFragShotExact(pose, pose.angle, map, myId, targetEnemy, pred, allies, allyIds);
        let ok = false;
        if (ev && ev.score > 0 && ev.hitTick != null) {
          const moving = pred.speed > 0.015 * S;
          if (moving) ok = ev.hitTick <= 12 && ev.hitTick <= pred.wallTick + 4;
          else ok = ev.hitTick <= 24;
        }
        if (ok) { fire = true; firedSpecialKind = 'frag'; state.lastFragFireTick = now; }
        else if (shot && shot.consume && Math.abs(wrap180(shot.angle - pose.angle)) <= 11) {
          fire = true; firedSpecialKind = 'frag'; state.lastFragFireTick = now;
        } else if (shot && !shot.consume && Math.abs(wrap180(shot.angle - pose.angle)) < 12) {
          state.rejectedAim.set(pose.angle, now + 10);
        }
      }
    } else if (weapon === 'gatling') {
      const los = lineOfSightClear(map, pose.x, pose.y, targetEnemy.x, targetEnemy.y);
      const dE = Math.hypot(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
      if (los && dE <= 7.5 * S && !obs.me.control_locked) {
        const pp = pred(3);
        const bearing = headingOf(pp[0] - pose.x, pp[1] - pose.y);
        const ad = Math.abs(wrap180(bearing - pose.angle));
        const g = me.gatling || {};
        const warm = g.spinning || g.active || g.warmup_left > 0;
        if (ad <= 10 || (warm && ad <= 22)) fire = true;
      }
    } else if (weapon === 'homing') {
      if (!state.prevFire && !obs.me.control_locked && ownProjectileCount(obs, myId, 'homing') === 0 && now - (state.lastHomingTestTick || -99) >= 5) {
        const bearing = headingOf(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        const dE = Math.hypot(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        const los = lineOfSightClear(map, pose.x, pose.y, targetEnemy.x, targetEnemy.y);
        if (los && dE <= 4.7 * S && Math.abs(wrap180(bearing - pose.angle)) <= 22) {
          state.lastHomingTestTick = now;
          let good = false;
          try {
            const testObs = Object.assign({}, obs, {
              bullets: [], projectiles: [], lasers: [], death_rays: [], mines: [],
              me: Object.assign({}, obs.me, { trigger_latched: false }),
            });
            sim.load_obs(testObs);
            rawStepKey(tanks.length, myIndex, chosenKey | FIRE);
            for (let t = 0; t < 58; t++) rawStepKey(tanks.length, myIndex, 0);
            const st2 = sim.state();
            const tgt2 = findInState(st2, targetEnemy.id);
            const me2 = findInState(st2, myId);
            if (!me2 || !me2.alive) good = false;
            else if (!tgt2 || !tgt2.alive) good = true;
            else {
              const hp = (st2.projectiles || []).find(p => p.kind === 'homing' && p.owner === myId);
              if (hp && hp.target === targetEnemy.id) good = true;
            }
            for (const al of allies) {
              const a2 = findInState(st2, al.id);
              if (!a2 || !a2.alive) good = false;
            }
          } catch (e) { good = false; }
          if (good) { fire = true; firedSpecialKind = 'homing'; }
        }
      }
    } else if (weapon === 'remote') {
      if (!state.prevFire && !getMyMissile(me) && !obs.me.control_locked) {
        const dE = Math.hypot(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        const los = lineOfSightClear(map, pose.x, pose.y, targetEnemy.x, targetEnemy.y);
        let aimBearing = null, canAim = false;
        if (los) {
          const pp = pred(4);
          aimBearing = headingOf(pp[0] - pose.x, pp[1] - pose.y);
          canAim = dE <= 4.8 * S;
        } else {
          const pathR = bfsPath(map, myCell, targetCell);
          if (pathR.length > 1) {
            const wp = cellCenter(map, pathR[1]);
            aimBearing = headingOf(wp[0] - pose.x, wp[1] - pose.y);
            canAim = true;
          }
        }
        const nearEnemySpecial = enemies.some(e => e.weapon === 'remote' || e.weapon === 'death_ray');
        const safeToLock = !imminent || enemies.some(e => e.control_locked) || nearEnemySpecial;
        if (canAim && aimBearing != null && Math.abs(wrap180(aimBearing - pose.angle)) <= 14 && safeToLock) {
          fire = true; firedSpecialKind = 'remote';
        }
      }
    } else if (weapon === 'death_ray') {
      if (!state.prevFire && !me.my_death_ray && !obs.me.control_locked && elapsedMs() < 10) {
        const pp = pred(4);
        const bearing = headingOf(pp[0] - pose.x, pp[1] - pose.y);
        const dE = Math.hypot(targetEnemy.x - pose.x, targetEnemy.y - pose.y);
        if (Math.abs(wrap180(bearing - pose.angle)) <= 16) {
          // teammate in front cone / line check
          let mateBlock = false;
          for (const al of allies) {
            const da = headingOf(al.x - pose.x, al.y - pose.y);
            if (Math.abs(wrap180(da - pose.angle)) < 32 && Math.hypot(al.x - pose.x, al.y - pose.y) < 15 * S) mateBlock = true;
          }
          let enemyThreat = false;
          for (const e of enemies) {
            if (e.control_locked) continue;
            if (e.weapon === 'death_ray') continue;
            const da = headingOf(pose.x - e.x, pose.y - e.y);
            const aim = Math.abs(wrap180(da - e.angle));
            const eDist = Math.hypot(e.x - pose.x, e.y - pose.y);
            if (e.weapon === 'laser') { enemyThreat = true; continue; }
            if (e.weapon === 'bullet' || e.weapon === 'shield' || e.weapon === 'gatling' || !e.weapon) {
              // a straight bullet slower than the 15-tick charge cannot reach us first if far enough
              if (eDist < 2.05 * S && aim < 50) enemyThreat = true;
            } else if (e.weapon === 'homing' || e.weapon === 'remote' || e.weapon === 'frag' || e.weapon === 'mine') {
              if (eDist < 1.45 * S && aim < 50) enemyThreat = true;
            }
            if (equipKind(e) === 'el_toro' && eDist < 2.6 * S && aim < 50) enemyThreat = true;
          }
          if (!mateBlock && !enemyThreat) {
            // must survive movement + charge ticks even while locked
            let safe = true;
            try {
              sim.restore_slot(0);
              rawStepKey(tanks.length, myIndex, chosenKey | FIRE);
              for (let t = 0; t < 28; t++) rawStepKey(tanks.length, myIndex, 0);
              const st2 = sim.state();
              const ft2 = findInState(st2, myId);
              if (!ft2 || !ft2.alive) safe = false;
              for (const al of allies) {
                const a2 = findInState(st2, al.id);
                if (!a2 || !a2.alive) safe = false;
              }
            } catch (e) { safe = false; }
            if (safe) { fire = true; firedSpecialKind = 'death_ray'; }
          }
        }
      }
    } else if (weapon === 'mine') {
      if (!state.prevFire && (me.mines_left || 0) > 0 && !obs.me.control_locked) {
        let mateClose = false;
        for (const al of allies) if (Math.hypot(al.x - pose.x, al.y - pose.y) < 3.0 * S) mateClose = true;
        if (!mateClose) { fire = true; firedSpecialKind = 'mine'; state.lastMineDropTick = now; }
      }
    }
  }
  // For normal bullets, trigger latch release is handled by not firing when latched; specials release via state.prevFire.
  if ((weapon === 'bullet' || weapon === 'shield') && !isElToro) {
    // normal bullet uses latch: release if latched
    if (obs.me && obs.me.trigger_latched) fire = false;
  }
  action.fire = !!fire;
  if (fire) {
    if (weapon === 'bullet' || weapon === 'shield') state.prevFire = true;
    else state.prevFire = true;
  } else {
    state.prevFire = false;
  }

  // thought
  let thought = '';
  if (deathRayThreat) thought = '快躲死光';
  else if (fragExposedNow) thought = '躲开破片';
  else if (imminent) thought = '躲开炮线';
  else if (threatFlag) thought = '躲弹!';
  else if (fire) {
    if (firedSpecialKind === 'mine') thought = '布雷';
    else if (firedSpecialKind === 'death_ray') thought = '死光';
    else if (firedSpecialKind === 'remote') thought = '发射导弹';
    else if (firedSpecialKind === 'el_toro') thought = '蛮牛冲锋';
    else if (firedSpecialKind === 'laser') thought = '激光';
    else if (firedSpecialKind === 'frag') thought = '破片弹';
    else thought = '开火';
  }
  else if (crateTarget) thought = '抢道具';
  else if (!navMode) thought = '瞄准中';
  else if (weapon === 'remote') thought = '寻找机会';
  else thought = '走位';
  if (obs.me && obs.me.control_locked) thought = '蓄力中';
  updateThought(action, thought, now);

  // say (team mode)
  const ctxForSay = {
    enemies, map, firedSpecial: !!firedSpecialKind, crateTarget,
    crateKey: crateKey || '',
    deathRayThreat, fragExposed: fragExposedNow,
  };
  const say = pickSay(obs, me, ctxForSay, now);
  if (say) action.say = say;
  return { action, thought };
}

// ---------------- warmup / reset ----------------
function resetRuntimeState() {
  state.round = null;
  state.prevFire = false;
  state.history.clear();
  state.knownMines = [];
  state.orbitCell = null;
  state.orbitRefresh = -99;
  state.lastCrateKey = '';
  state.lastCrateSayTick = -99;
  state.lastSpecialSayTick = -99;
  state.lastNearSayTick = -99;
  state.lastIdleSayTick = -99;
  state.lastSayKey = '';
  state.lastSayText = '';
  state.lastSayTick = -99;
  state.lastThought = '';
  state.lastThoughtTick = -99;
  state.teammateClaimFrom = null;
  state.teammateClaimTick = -999;
  state.remoteAngle = null;
  state.remoteWasActive = false;
  state.stuckTicks = 0;
  state.lastPos = null;
  state.reverseUntil = 0;
  state.lastStartSayRound = null;
  state.mapKey = null;
  state.map = null;
  state.targetRefresh = -99;
  state.lastMineDropTick = -99;
  state.lastFragFireTick = -99;
  state.lastHomingTestTick = -99;
  state.lastWeapon = '';
  state.weaponSince = 0;
  state.myLaserPts = null;
  state.myLaserUntil = -1;
  state.curTick = 0;
  state.rejectedAim = new Map();
  state.budgetScale = 1;
  state.lastProbeMs = 0;
  state.tickStartNs = 0;
}

function makeFakeObs(nTanks, weapon, equip, teamMode) {
  const W = 7, H = 5;
  const S = Math.min(692 / (W + 0.125), 400 / (H + 0.125));
  const positions = [
    [1.5, 1.5], [5.5, 3.5], [2.5, 2.5], [3.5, 1.5],
    [4.5, 3.5], [5.5, 1.5], [1.5, 3.5], [4.5, 1.5],
  ];
  const tanks = [];
  for (let i = 0; i < nTanks; i++) {
    const p = positions[i];
    tanks.push({
      id: i, x: p[0] * S, y: p[1] * S, angle: (i * 90) % 360, alive: true, score: 0,
      weapon: weapon, mines_left: weapon === 'mine' ? 3 : 0, live_bullets: 0,
      control_locked: false, equipment: i === 0 ? equip : (equip && i === 1 ? equip : null),
    });
    if (teamMode) tanks[i].team = i < Math.ceil(nTanks / 2) ? 0 : 1;
  }
  const me = {
    id: 0, x: tanks[0].x, y: tanks[0].y, angle: tanks[0].angle, alive: true, score: 0,
    weapon: weapon, mines_left: weapon === 'mine' ? 3 : 0, live_bullets: 0, max_bullets: 5,
    control_locked: false, trigger_latched: false, tank_scale: 0.34,
    gatling: { active: false, spinning: false, warmup_left: 0, shots_left: 0 },
    equipment: equip, my_frag: null, my_rc_missile: null, my_aimer: null, my_death_ray: null,
  };
  if (teamMode) me.team = 0;
  return {
    protocol: 1, type: 'tick', tick: 0, round: 0, phase: 'playing', my_id: 0,
    mode: 'classic', team_2v2: false,
    maze: { width: W, height: H, scale: S, wall_thickness: 2 * Math.floor(S / 16), walls: [] },
    me, tanks, bullets: [], projectiles: [], crates: [], aimers: [], lasers: [], death_rays: [],
    mines: [], equipment: [], events: [], team_msgs: [],
  };
}

function warmupSimulator() {
  const cases = [
    [2, 'bullet', null, false],
    [2, 'laser', null, false],
    [2, 'frag', null, false],
    [2, 'gatling', null, false],
    [2, 'homing', null, false],
    [2, 'remote', null, false],
    [2, 'death_ray', null, false],
    [2, 'mine', null, false],
    [2, 'bullet', { kind: 'shield', impacts_left: 2 }, false],
    [2, 'bullet', { kind: 'el_toro' }, false],
    [4, 'bullet', null, true],
    [8, 'bullet', null, false],
  ];
  for (const [n, w, eq, tm] of cases) {
    for (let t = 0; t < 2; t++) {
      const o = makeFakeObs(n, w, eq, tm);
      o.tick = t;
      o.round = 0;
      try { chooseAction(o); } catch (e) { }
    }
  }
  resetRuntimeState();
}

// ---------------- stdin loop ----------------
function send(action) {
  const text = JSON.stringify(action) + '\n';
  try { fs.writeSync(1, text); }
  catch (e) { process.stdout.write(text); }
}

try { warmupSimulator(); } catch (e) { resetRuntimeState(); }

const { StringDecoder } = require('string_decoder');
const decoder = new StringDecoder('utf8');
const readBuf = Buffer.alloc(65536);
let pending = '';
function handleLine(rawLine) {
  const line = rawLine.trim();
  if (!line) return false;
  let obs;
  try { obs = JSON.parse(line); } catch (e) { return false; }
  if (obs.type === 'end') return true;
  if (obs.round !== state.round) {
    resetRuntimeState();
    state.round = obs.round;
  }
  let action;
  try {
    const res = chooseAction(obs);
    action = res.action;
  } catch (e) {
    if (state.errorCount < 5) {
      state.errorCount++;
      try { process.stderr.write('bot error: ' + (e && e.stack ? e.stack : String(e)) + '\n'); } catch (e2) { }
    }
    action = { forward: false, backward: false, left: false, right: false, fire: false };
  }
  action.round = obs.round;
  action.tick = obs.tick;
  send(action);
  return false;
}
let done = false;
while (!done) {
  let n = 0;
  try { n = fs.readSync(0, readBuf, 0, readBuf.length, null); }
  catch (e) {
    if (e && e.code === 'EAGAIN') { continue; }
    break;
  }
  if (n <= 0) break;
  pending += decoder.write(readBuf.subarray(0, n));
  let idx;
  while ((idx = pending.indexOf('\n')) >= 0) {
    const line = pending.slice(0, idx);
    pending = pending.slice(idx + 1);
    if (handleLine(line)) { done = true; break; }
  }
}
process.exit(0);
