'use strict';
const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');

let SimClient = null;
try {
  const p = path.join(__dirname, 'sim_client.js');
  if (fs.existsSync(p)) SimClient = require(p).SimClient;
} catch (e) { SimClient = null; }
let sim = null;
try { if (SimClient) { sim = new SimClient(); sim.rules(); } } catch (e) { sim = null; }

const F = 1, B = 2, L = 4, R = 8, FIRE = 16;
const D2R = Math.PI / 180;
const norm360 = a => ((a % 360) + 360) % 360;
const diff180 = (a, b) => { let d = norm360(a - b); if (d > 180) d -= 360; return d; };
const bearing = (x1, y1, x2, y2) => norm360(Math.atan2(x2 - x1, -(y2 - y1)) / D2R);
const dirVec = deg => { const r = deg * D2R; return [Math.sin(r), -Math.cos(r)]; };
const dist = (x1, y1, x2, y2) => Math.hypot(x2 - x1, y2 - y1);
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

let prevFire = false;
let state = null;
function newState(round) {
  return {
    round, prevPos: new Map(), vel: new Map(), mazeKey: '', hedges: new Set(), vedges: new Set(),
    W: 0, H: 0, S: 128, lastFireTick: -99, noFwdUntil: -99, targetId: -1,
    fragLaunchTick: -99, fragAge: 0, gatlingHold: 0, lastSayTick: -99, teamTarget: -1, teamTargetExpire: -1,
    mineMemory: [], lastMineDrop: -99, stuckRef: null, stuckTick: 0, unstickUntil: -99, unstickSide: 1,
    homingFiredFor: '', remoteFired: false, deathFiredTick: -99, lastMinePulse: -99,
    cycleSide: 1, cellKey: '',
  };
}

function buildMaze(obs, st) {
  const m = obs.maze || {}; const S = m.scale || 128;
  const key = `${obs.round}|${m.width}x${m.height}|${S}|${(m.walls || []).length}`;
  if (st.mazeKey === key) return;
  st.mazeKey = key; st.W = m.width || 0; st.H = m.height || 0; st.S = S;
  st.hedges = new Set(); st.vedges = new Set(); st.walls = m.walls || [];
  for (const w of st.walls) {
    if (!w || w.length < 4) continue;
    const x1 = Math.round(w[0] / S), y1 = Math.round(w[1] / S), x2 = Math.round(w[2] / S), y2 = Math.round(w[3] / S);
    if (y1 === y2) { const gy = y1; for (let gx = Math.min(x1, x2); gx < Math.max(x1, x2); gx++) st.hedges.add(gx + ',' + gy); }
    else if (x1 === x2) { const gx = x1; for (let gy = Math.min(y1, y2); gy < Math.max(y1, y2); gy++) st.vedges.add(gx + ',' + gy); }
  }
}
function cellOf(st, x, y) {
  return [clamp(Math.floor(x / st.S), 0, Math.max(0, st.W - 1)), clamp(Math.floor(y / st.S), 0, Math.max(0, st.H - 1))];
}
function bfs(st, sx, sy, extraBlocked) {
  const W = st.W, H = st.H; const distA = new Map(); const prev = new Map();
  if (!W || !H) return { distA, prev };
  const s = sy * W + sx; distA.set(s, 0); const q = [s];
  for (let qi = 0; qi < q.length; qi++) {
    const cur = q[qi]; const cx = cur % W, cy = Math.floor(cur / W); const d = distA.get(cur);
    const nb = [];
    if (cx > 0 && !st.vedges.has(cx + ',' + cy)) nb.push([cx - 1, cy]);
    if (cx < W - 1 && !st.vedges.has((cx + 1) + ',' + cy)) nb.push([cx + 1, cy]);
    if (cy > 0 && !st.hedges.has(cx + ',' + cy)) nb.push([cx, cy - 1]);
    if (cy < H - 1 && !st.hedges.has(cx + ',' + (cy + 1))) nb.push([cx, cy + 1]);
    for (const [nx, ny] of nb) {
      const k = ny * W + nx;
      if (extraBlocked && extraBlocked.has(nx + ',' + ny) && k !== s) continue;
      if (!distA.has(k)) { distA.set(k, d + 1); prev.set(k, cur); q.push(k); }
    }
  }
  return { distA, prev };
}
function pathTo(st, bfsRes, tx, ty) {
  const W = st.W; const tk = ty * W + tx;
  if (!bfsRes.distA.has(tk)) return [];
  const cells = []; let cur = tk;
  while (cur !== undefined) {
    cells.push([cur % W, Math.floor(cur / W)]);
    if (!bfsRes.prev.has(cur)) break;
    cur = bfsRes.prev.get(cur);
  }
  cells.reverse();
  return cells.map(([cx, cy]) => [(cx + 0.5) * st.S, (cy + 0.5) * st.S]);
}
function segSegDist(x1, y1, x2, y2, x3, y3, x4, y4) {
  // distance between segments (handles intersection via sampling endpoints + crossing check)
  const ptSeg = (px, py, ax, ay, bx, by) => {
    const dx = bx - ax, dy = by - ay; const len2 = dx * dx + dy * dy || 1e-9;
    let t = ((px - ax) * dx + (py - ay) * dy) / len2; t = clamp(t, 0, 1);
    return dist(px, py, ax + t * dx, ay + t * dy);
  };
  const cross = (ax, ay, bx, by, cx2, cy2) => (bx - ax) * (cy2 - ay) - (by - ay) * (cx2 - ax);
  const d1 = cross(x3, y3, x4, y4, x1, y1), d2 = cross(x3, y3, x4, y4, x2, y2);
  const d3 = cross(x1, y1, x2, y2, x3, y3), d4 = cross(x1, y1, x2, y2, x4, y4);
  if (((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))) return 0;
  return Math.min(ptSeg(x1, y1, x3, y3, x4, y4), ptSeg(x2, y2, x3, y3, x4, y4), ptSeg(x3, y3, x1, y1, x2, y2), ptSeg(x4, y4, x1, y1, x2, y2));
}
function hasLOS(st, x1, y1, x2, y2) {
  if (!st.walls) return true;
  const thr = st.S * 0.06;
  for (const w of st.walls) {
    if (!w || w.length < 4) continue;
    if (segSegDist(x1, y1, x2, y2, w[0], w[1], w[2], w[3]) < thr) return false;
  }
  return true;
}
function pointPolyline(px, py, pts) {
  let best = 1e18, bestAlong = 0, acc = 0;
  for (let i = 0; i + 1 < pts.length; i++) {
    const [ax, ay] = pts[i], [bx, by] = pts[i + 1];
    const segLen = dist(ax, ay, bx, by);
    const dx = bx - ax, dy = by - ay; const len2 = dx * dx + dy * dy || 1e-9;
    let t = ((px - ax) * dx + (py - ay) * dy) / len2; t = clamp(t, 0, 1);
    const d = dist(px, py, ax + t * dx, ay + t * dy);
    if (d < best) { best = d; bestAlong = acc + t * segLen; }
    acc += segLen;
  }
  return { d: best, along: bestAlong };
}

function nearestOnPolyline(px, py, pts) {
  let best = 1e18, bx = pts[0][0], by = pts[0][1];
  for (let i = 0; i + 1 < pts.length; i++) {
    const [ax, ay] = pts[i], [bx2, by2] = pts[i + 1];
    const dx = bx2 - ax, dy = by2 - ay; const len2 = dx * dx + dy * dy || 1e-9;
    let t = ((px - ax) * dx + (py - ay) * dy) / len2; t = clamp(t, 0, 1);
    const qx = ax + t * dx, qy = ay + t * dy; const d = dist(px, py, qx, qy);
    if (d < best) { best = d; bx = qx; by = qy; }
  }
  return { d: best, x: bx, y: by };
}
function fleeHeading(me, S, threats) {
  // headings every 15deg; simulate straight move 3.4u/tick for 26 ticks vs threat trajectories
  let best = me.angle, bestScore = -1e18;
  for (let h = 0; h < 360; h += 15) {
    const [vx, vy] = dirVec(h);
    let minD = 1e9;
    for (const th of threats) {
      for (let t = 0; t <= 26; t += 2) {
        const d = dist(me.x + vx * 3.4 * t, me.y + vy * 3.4 * t, th.x + (th.vx || 0) * t, th.y + (th.vy || 0) * t);
        if (d < minD) minD = d;
      }
    }
    const turnPen = Math.abs(diff180(h, me.angle)) * S * 0.004;
    const score = minD - turnPen;
    if (score > bestScore) { bestScore = score; best = h; }
  }
  return best;
}
function closeApproach(me, bx, by, bvx, bvy, S) {
  const rx = bx - me.x, ry = by - me.y;
  const v2 = bvx * bvx + bvy * bvy || 1e-9;
  let t = -(rx * bvx + ry * bvy) / v2; t = clamp(t, 0, 30);
  return { d: Math.hypot(rx + bvx * t, ry + bvy * t), t, cur: Math.hypot(rx, ry) };
}
function probeDodge(simObj, myId, myIdx, nT, desiredByte, t0) {
  const horizon = nT >= 6 ? 11 : nT >= 4 ? 14 : 18;
  const seqs = [];
  const mk = arr => { const rows = []; for (let i = 0; i < horizon; i++) { const row = new Array(nT).fill(0); row[myIdx] = arr(i); rows.push(row); } return rows; };
  seqs.push(mk(() => desiredByte));
  seqs.push(mk(() => F));
  seqs.push(mk(() => F | L));
  seqs.push(mk(() => F | R));
  seqs.push(mk(i => i < 3 ? L : F));
  seqs.push(mk(i => i < 3 ? R : F));
  seqs.push(mk(() => B));
  seqs.push(mk(() => B | L));
  seqs.push(mk(() => B | R));
  seqs.push(mk(i => i < 3 ? (desiredByte & (L | R)) || L : F));
  if (Date.now() - t0 >= 13) return null;
  const res = simObj.probe(seqs, myId);
  let pick = 0;
  if (res[0] && res[0].hit_tick !== null && res[0].hit_tick !== undefined) {
    let bestHit = -1; pick = -1;
    for (let i = 0; i < res.length; i++) {
      const h = res[i].hit_tick;
      if (h === null || h === undefined) { pick = i; break; }
      if (h > bestHit) { bestHit = h; pick = i; }
    }
    if (pick < 0) pick = 0;
  }
  return { byte: seqs[pick][0][myIdx] || 0, changed: pick > 0 };
}

function decide(obs) {
  const t0 = Date.now();
  const out = { round: obs.round, tick: obs.tick, forward: false, backward: false, left: false, right: false, fire: false, thought: '待命' };
  if (!state || state.round !== obs.round) state = newState(obs.round);
  const st = state;
  const tick = obs.tick || 0;
  const me0 = obs.me || {};
  const myId = obs.my_id;
  const tanks = obs.tanks || [];
  const myIdx = Math.max(0, tanks.findIndex(t => t.id === myId));
  const myTank = tanks[myIdx] || {};
  const me = { ...myTank, ...me0, x: (me0.x !== undefined ? me0.x : myTank.x), y: (me0.y !== undefined ? me0.y : myTank.y), angle: (me0.angle !== undefined ? me0.angle : myTank.angle) };
  const alive = me.alive !== false && myTank.alive !== false;
  // velocity tracking
  for (const t of tanks) {
    const p = st.prevPos.get(t.id);
    if (p && p.round === obs.round) st.vel.set(t.id, [t.x - p.x, t.y - p.y]);
    else st.vel.set(t.id, [0, 0]);
    st.prevPos.set(t.id, { x: t.x, y: t.y, round: obs.round });
  }
  if (!alive) { prevFire = false; return out; }
  buildMaze(obs, st);
  const S = st.S || 128;
  const myTeam = me.team !== undefined ? me.team : myTank.team;
  const enemies = tanks.filter(t => t.alive && t.id !== myId && (myTeam == null || t.team !== myTeam));
  const teammates = tanks.filter(t => t.alive && t.id !== myId && myTeam != null && t.team === myTeam);
  const phase = obs.phase || 'playing';

  // team messages
  for (const m of (obs.team_msgs || [])) {
    const mm = /集火(\d)号/.exec(m.text || '');
    if (mm) { st.teamTarget = parseInt(mm[1], 10); st.teamTargetExpire = tick + 250; }
  }
  // own mine positions from seen mines
  for (const mn of (obs.mines || [])) {
    if (mn.owner === myId) {
      if (!st.mineMemory.some(o => dist(o.x, o.y, mn.x, mn.y) < S * 0.3))
        st.mineMemory.push({ x: mn.x, y: mn.y, tick });
    }
  }
  if ((obs.events || []).some(e => e.kind === 'weapon_fired' && e.owner === myId && e.weapon === 'mine')) {
    const [mdx, mdy] = dirVec(me.angle || 0);
    st.mineMemory.push({ x: me.x - mdx * 0.42 * S, y: me.y - mdy * 0.42 * S, tick });
  }
  for (const e of (obs.events || [])) {
    if (e.kind === 'detonated' && e.weapon === 'mine') {
      let bi = -1, bd = 1e9;
      st.mineMemory.forEach((mo, idx) => { const dd = dist(mo.x, mo.y, e.x, e.y); if (dd < bd) { bd = dd; bi = idx; } });
      if (bi >= 0 && bd < S) st.mineMemory.splice(bi, 1);
    }
  }

  if (!enemies.length) {
    // aftermath / no enemy alive: NEVER stand still (own bouncing bullets kill in aftermath).
    // Flee all flying threats, then probe-dodge through the simulator.
    out.thought = phase === 'aftermath' ? '残局稳住' : '待命';
    const threats = [];
    for (const b of (obs.bullets || [])) threats.push({ x: b.x, y: b.y, vx: b.vx || 0, vy: b.vy || 0 });
    for (const p of (obs.projectiles || [])) threats.push({ x: p.x, y: p.y, vx: p.vx || 0, vy: p.vy || 0 });
    if (threats.length) {
      const hd = fleeHeading(me, S, threats);
      const d = diff180(hd, me.angle);
      out.left = d < -4; out.right = d > 4;
      out.forward = Math.abs(d) < 65;
      out.backward = Math.abs(d) > 135;
    }
    if (sim && threats.some(t => dist(me.x, me.y, t.x, t.y) < 2.6 * S)) {
      try {
        sim.load_obs(obs);
        const desiredByte = (out.forward ? F : 0) | (out.backward ? B : 0) | (out.left ? L : 0) | (out.right ? R : 0);
        const pick = probeDodge(sim, myId, myIdx, tanks.length, desiredByte, t0);
        if (pick) {
          out.forward = !!(pick.byte & F); out.backward = !!(pick.byte & B);
          out.left = !!(pick.byte & L); out.right = !!(pick.byte & R);
          if (pick.changed) out.thought = '躲弹中';
        }
      } catch (e) { /* keep flee heading */ }
    }
    return finish(out, st, tick, null);
  }

  const [mcx, mcy] = cellOf(st, me.x, me.y);
  st.mineMemory = st.mineMemory.filter(mo => tick - mo.tick < 900);
  const blockedCells = new Set();
  for (const mo of st.mineMemory) { const [cx2, cy2] = cellOf(st, mo.x, mo.y); if (!(cx2 === mcx && cy2 === mcy)) blockedCells.add(cx2 + ',' + cy2); }
  for (const mn of (obs.mines || [])) { const [cx2, cy2] = cellOf(st, mn.x, mn.y); if (!(cx2 === mcx && cy2 === mcy)) blockedCells.add(cx2 + ',' + cy2); }
  const bfsRes = bfs(st, mcx, mcy, blockedCells.size ? blockedCells : null);
  const cellDistTo = (x, y) => { const [cx, cy] = cellOf(st, x, y); const d = bfsRes.distA.get(cy * st.W + cx); return d === undefined ? 999 : d; };

  // predict positions (lead)
  const bulletSpeed = 4.5 * S / 50;
  const predOf = t => {
    const v = st.vel.get(t.id) || [0, 0];
    const d = dist(me.x, me.y, t.x, t.y);
    const lead = clamp(d / bulletSpeed, 0, 30) * 0.75;
    return [t.x + v[0] * lead, t.y + v[1] * lead];
  };

  // choose target: BFS nearest, focus teamTarget if close
  let target = null, targetSteps = 999;
  for (const e of enemies) {
    const s = cellDistTo(e.x, e.y);
    const score = s + dist(me.x, me.y, e.x, e.y) / (S * 100);
    if (!target || score < targetScore) { target = e; targetSteps = s; }
    var targetScore = targetScore === undefined ? score : Math.min(targetScore, score);
  }
  if (st.teamTarget >= 0 && tick < st.teamTargetExpire) {
    const tt = enemies.find(e => e.id === st.teamTarget);
    if (tt && cellDistTo(tt.x, tt.y) <= targetSteps + 2) target = tt;
  }
  const [predX, predY] = predOf(target);
  const distT = dist(me.x, me.y, target.x, target.y);
  const bearPred = bearing(me.x, me.y, predX, predY);
  const losT = hasLOS(st, me.x, me.y, target.x, target.y);

  // crates
  let crate = null, crateSteps = 999;
  for (const c of (obs.crates || [])) {
    const s = cellDistTo(c.x, c.y);
    if (s < crateSteps) { crateSteps = s; crate = c; }
  }
  const weapon = me.weapon || myTank.weapon || 'bullet';
  const wantCrate = crate && weapon === 'bullet' && me.equipment === null &&
    (crateSteps <= 3 || crateSteps < targetSteps) && !(losT && distT < 2 * S);

  // ---- movement goal ----
  let goalX, goalY, goalHeading = null, combat = false;
  const cycle = Math.floor(tick / 26);
  if (st.cycleSide !== (cycle % 2 === 0 ? 1 : -1)) st.cycleSide = (cycle % 2 === 0 ? 1 : -1);
  const ownHoming = (obs.projectiles || []).find(p => p.kind === 'homing' && p.owner === myId);
  const enemyHoming = (obs.projectiles || []).find(p => p.kind === 'homing' && p.owner !== myId && dist(me.x, me.y, p.x, p.y) < 4.5 * S);
  if (ownHoming && weapon !== 'remote') {
    // missile locks onto maze-nearest tank at tick 50 (may be us): maximize path distance from missile
    const [hcx, hcy] = cellOf(st, ownHoming.x, ownHoming.y);
    const bfsH = bfs(st, hcx, hcy, blockedCells.size ? blockedCells : null);
    let bestCell = null, bestScore = -1e9;
    for (const [k, dMe] of bfsRes.distA) {
      if (dMe > 6) continue;
      const dH = bfsH.distA.get(k); if (dH === undefined) continue;
      const cx3 = k % st.W, cy3 = Math.floor(k / st.W);
      const score = dH * 2 - dMe + dist((cx3 + 0.5) * S, (cy3 + 0.5) * S, ownHoming.x, ownHoming.y) / S;
      if (score > bestScore) { bestScore = score; bestCell = [cx3, cy3]; }
    }
    const path = bestCell ? pathTo(st, bfsRes, bestCell[0], bestCell[1]) : [];
    let wp = path.length ? path[path.length - 1] : [ownHoming.x, ownHoming.y];
    for (const p of path) { if (dist(me.x, me.y, p[0], p[1]) > 0.55 * S) { wp = p; break; } wp = p; }
    goalX = wp[0]; goalY = wp[1];
  } else if (wantCrate) {
    goalX = crate.x; goalY = crate.y;
  } else if (losT && distT < 4 * S && phase === 'playing') {
    combat = true;
    const inJink = (tick % 26) >= 16;
    if (distT < 0.85 * S) {
      goalHeading = bearPred; // reverse away keep facing
      out.backward = true;
    } else if (inJink) {
      goalHeading = norm360(bearPred + st.cycleSide * 80);
    } else {
      goalHeading = bearPred;
      if (distT > 2.6 * S) out.forward = true;
      else if (distT < 1.25 * S) out.backward = true;
      else if (Math.floor(tick / 5) % 2 === 0) out.forward = true; else out.backward = true;
    }
    goalX = predX; goalY = predY;
  } else {
    const [tcx, tcy] = cellOf(st, wantCrate ? crate.x : target.x, wantCrate ? crate.y : target.y);
    const path = pathTo(st, bfsRes, tcx, tcy);
    let wp = path.length ? path[path.length - 1] : [target.x, target.y];
    for (const p of path) { if (dist(me.x, me.y, p[0], p[1]) > 0.55 * S) { wp = p; break; } wp = p; }
    goalX = wp[0]; goalY = wp[1];
    if (phase === 'aftermath') {
      // move away from enemies along path: pick waypoint maximizing enemy distance
      let bestP = wp, bestScore = -1;
      for (const p of path) {
        const md = Math.min(...enemies.map(e => dist(p[0], p[1], e.x, e.y)));
        if (md > bestScore) { bestScore = md; bestP = p; }
      }
      goalX = bestP[0]; goalY = bestP[1];
    }
  }

  // steering to goalHeading or goal point
  const desHeading = goalHeading !== null ? goalHeading : bearing(me.x, me.y, goalX, goalY);
  const sdiff = diff180(desHeading, me.angle);
  let wantF = out.forward, wantB = out.backward;
  if (goalHeading === null) {
    if (Math.abs(sdiff) < 50) wantF = true;
    else if (Math.abs(sdiff) > 130) wantB = true;
  } else if (combat) {
    if (Math.abs(sdiff) < 50 && !wantB) wantF = true;
    if (Math.abs(sdiff) > 130) { wantB = true; wantF = false; }
  }
  let left = sdiff < -4, right = sdiff > 4;
  // stuck detection
  if (!st.stuckRef || tick - st.stuckTick > 14) { st.stuckRef = { x: me.x, y: me.y }; st.stuckTick = tick; }
  else if ((wantF || wantB) && tick > st.unstickUntil && dist(me.x, me.y, st.stuckRef.x, st.stuckRef.y) < S * 0.08 && tick - st.stuckTick >= 14) {
    st.unstickUntil = tick + 9; st.unstickSide = (tick % 28 < 14 ? 1 : -1);
  }
  if (tick < st.unstickUntil) { wantF = false; wantB = true; left = st.unstickSide < 0; right = st.unstickSide > 0; }
  if (tick < st.noFwdUntil) { wantF = false; }
  if ((me.my_frag || me0.my_frag) && weapon === 'frag') wantF = false; // don't chase our own bomb burst
  // remote missile steering (tank locked anyway)
  let keys = { forward: !!wantF, backward: !!wantB, left, right };
  // urgent flee overrides: enemy homing nearby, or any bullet predicted to hit us soon
  const allThreats = [];
  for (const b of (obs.bullets || [])) allThreats.push({ x: b.x, y: b.y, vx: b.vx || 0, vy: b.vy || 0 });
  for (const p of (obs.projectiles || [])) {
    if (p.owner !== myId) allThreats.push({ x: p.x, y: p.y, vx: p.vx || 0, vy: p.vy || 0 });
    else if (p.kind === 'fragment' || p.kind === 'gatling') allThreats.push({ x: p.x, y: p.y, vx: p.vx || 0, vy: p.vy || 0 });
  }
  const mineThreats = [];
  for (const mn of (obs.mines || [])) if (dist(me.x, me.y, mn.x, mn.y) < 1.3 * S) mineThreats.push({ x: mn.x, y: mn.y, vx: 0, vy: 0 });
  for (const mo of st.mineMemory) if (tick - mo.tick < 350 && dist(me.x, me.y, mo.x, mo.y) < 0.9 * S) mineThreats.push({ x: mo.x, y: mo.y, vx: 0, vy: 0 });
  let urgentFlee = false;
  if (enemyHoming) urgentFlee = true;
  if (ownHoming && st.homingLaunchTick !== undefined && tick - st.homingLaunchTick < 20) urgentFlee = true;
  if (st.laserFireTick !== undefined && tick - st.laserFireTick <= 9) urgentFlee = true;
  else {
    for (const th of allThreats) {
      const ca = closeApproach(me, th.x, th.y, th.vx, th.vy, S);
      if (ca.cur < 2.2 * S && ca.d < 0.32 * S && ca.t > 0) { urgentFlee = true; break; }
    }
    if (!urgentFlee && mineThreats.length) urgentFlee = true;
    // own active laser beam returning near us
    if (!urgentFlee) {
      for (const lz of (obs.lasers || [])) {
        if (lz.owner === myId && Array.isArray(lz.points) && lz.points.length >= 2) {
          const r = pointPolyline(me.x, me.y, lz.points);
          if (r.d < 0.4 * S) { urgentFlee = true; break; }
        }
      }
    }
  }
  if (urgentFlee && weapon !== 'remote' && !(me.my_death_ray || me0.my_death_ray)) {
    let fleeThreats = allThreats.concat(mineThreats);
    for (const lz of (obs.lasers || [])) {
      if (Array.isArray(lz.points) && lz.points.length >= 2) {
        const np = nearestOnPolyline(me.x, me.y, lz.points);
        if (np.d < 0.5 * S) fleeThreats.push({ x: np.x, y: np.y, vx: 0, vy: 0 });
      }
    }
    if (!fleeThreats.length && enemyHoming) fleeThreats = [enemyHoming];
    let hd = fleeHeading(me, S, fleeThreats.length ? fleeThreats : allThreats);
    // just-fired homing/laser: sprint perpendicular to launch line (missile/beam returns along it)
    const perpSide = baseAngle => {
      const cands = [norm360(baseAngle + 90), norm360(baseAngle - 90)];
      let bestC = cands[0], bestClear = -1;
      for (const ca of cands) {
        const [cvx, cvy] = dirVec(ca);
        const clear = hasLOS(st, me.x, me.y, me.x + cvx * S, me.y + cvy * S) ? 1 : 0;
        if (clear > bestClear) { bestClear = clear; bestC = ca; }
      }
      return bestC;
    };
    if (ownHoming && st.homingLaunchTick !== undefined && tick - st.homingLaunchTick < 20 && st.homingLaunchAngle !== undefined) {
      hd = perpSide(st.homingLaunchAngle);
    } else if (st.laserFireTick !== undefined && tick - st.laserFireTick <= 9 && st.laserFireAngle !== undefined) {
      hd = perpSide(st.laserFireAngle); urgentFlee = true;
    }
    const d0 = diff180(hd, me.angle);
    keys = { forward: Math.abs(d0) < 65, backward: Math.abs(d0) > 135, left: d0 < -4, right: d0 > 4 };
    if (tick < st.noFwdUntil) keys.forward = false;
    if (tick < st.unstickUntil) { keys.forward = false; keys.backward = true; keys.left = st.unstickSide < 0; keys.right = st.unstickSide > 0; }
    left = keys.left; right = keys.right;
  }

  // load sim once (for trace/probe)
  let simOk = false;
  if (sim) {
    try { sim.load_obs(obs); simOk = true; } catch (e) { simOk = false; }
  }

  // ---- weapon decisions ----
  let fireOut = false, holdFire = false, thought = weapon === 'bullet' ? (combat ? '瞄准' : '接敌') : weapon;
  const thoughtMap = { bullet: thought, laser: '激光', frag: '破片弹', gatling: '加特林', homing: '追踪弹', remote: '遥控弹', death_ray: '死光', mine: '地雷' };
  thought = thoughtMap[weapon] || thought;
  const turnDelta = right ? 10 : left ? -10 : 0;
  const postAngle = norm360(me.angle + turnDelta);
  const angTol = distT > 0 ? Math.max(3.5, Math.atan2(0.20 * S, distT) / D2R + 1.5) : 10;
  const errPredPost = Math.abs(diff180(bearPred, postAngle));
  const errPred = Math.abs(diff180(bearPred, me.angle));

  const myFrag = me.my_frag || me0.my_frag;
  const canPulse = !prevFire;

  if (phase !== 'aftermath') {
    if (weapon === 'bullet') {
      const equip = me.equipment || myTank.equipment;
      if (equip && equip.kind === 'el_toro' && equip.phase === 'ready') {
        // ram when aligned close ahead, no teammate ahead
        const mateAhead = teammates.some(t => Math.abs(diff180(bearing(me.x, me.y, t.x, t.y), me.angle)) < 20 && dist(me.x, me.y, t.x, t.y) < 2 * S);
        if (canPulse && errPredPost < 18 && distT < 2.8 * S && losT && !mateAhead) fireOut = true;
      } else if ((me.live_bullets || 0) < (me.max_bullets || 5) && canPulse && tick - st.lastFireTick >= 2 && errPredPost <= angTol + 4) {
        let okFire = false;
        if (simOk) {
          try {
            const [dvx, dvy] = dirVec(postAngle);
            const mx = me.x + dvx * 0.28125 * S, my2 = me.y + dvy * 0.28125 * S;
            const bs = bulletSpeed;
            const tr = sim.trace_bullet(mx, my2, dvx * bs, dvy * bs, myId, 160, 250);
            const hitId = tr.hit;
            const mateIds = new Set(teammates.map(t => t.id));
            if (hitId === myId || mateIds.has(hitId)) okFire = false;
            else if (hitId !== null && hitId !== undefined && hitId >= 0 && enemies.some(e => e.id === hitId)) okFire = true;
            else if (tr.hit_shield) okFire = errPredPost <= angTol;
            else if (Array.isArray(tr.points) && tr.points.length >= 2) {
              const ppts = tr.points.map(p => Array.isArray(p) ? p : [p.x, p.y]).filter(p => isFinite(p[0]) && isFinite(p[1]));
              const r = pointPolyline(predX, predY, ppts);
              // ensure path reaches enemy region before ending / hitting a teammate first
              const mateBlock = teammates.some(t => {
                const rm = pointPolyline(t.x, t.y, ppts);
                return rm.d < 0.18 * S && rm.along < r.along - S * 0.1;
              });
              if (!mateBlock && r.d < 0.20 * S) okFire = true;
            }
          } catch (e) { okFire = errPredPost <= angTol && losT; }
        } else {
          okFire = errPredPost <= angTol && losT && distT < 3.5 * S;
        }
        if (okFire) { fireOut = true; st.lastFireTick = tick; st.noFwdUntil = tick + 2; }
      }
    } else if (weapon === 'laser') {
      if (canPulse && errPred < 22) {
        let okFire = false;
        const aimer = me.my_aimer || me0.my_aimer;
        if (Array.isArray(aimer) && aimer.length >= 2 && Math.abs(diff180(bearPred, me.angle)) < 20) {
          const r = pointPolyline(predX, predY, aimer);
          const mateBlock = teammates.some(t => { const rm = pointPolyline(t.x, t.y, aimer); return rm.d < 0.2 * S && rm.along < r.along - S * 0.1; });
          if (r.d < 0.22 * S && !mateBlock) okFire = true;
        } else if (losT && errPredPost <= angTol + 6 && distT < 5 * S) okFire = true;
        if (!okFire && losT && errPredPost <= angTol + 3 && distT < 3.5 * S) {
          const mateBlock2 = teammates.some(t => Math.abs(diff180(bearing(me.x, me.y, t.x, t.y), me.angle)) < 12 && dist(me.x, me.y, t.x, t.y) < distT);
          if (!mateBlock2) okFire = true;
        }
        if (okFire) {
          // beam continues past the target and reflects; a wall just behind the enemy
          // can send it straight back into us (observed laser suicide). Require clearance.
          const [bvx, bvy] = dirVec(postAngle);
          if (!hasLOS(st, predX, predY, predX + bvx * 1.2 * S, predY + bvy * 1.2 * S)) okFire = false;
        }
        if (okFire) { fireOut = true; thought = '激光放'; st.laserFireTick = tick; st.laserFireAngle = me.angle; }
      }
    } else if (weapon === 'frag') {
      if (myFrag) {
        st.fragAge = tick - st.fragLaunchTick;
        const fdE = dist(myFrag.x, myFrag.y, target.x, target.y);
        const fdMe = dist(myFrag.x, myFrag.y, me.x, me.y);
        const fdMate = teammates.length ? Math.min(...teammates.map(t => dist(myFrag.x, myFrag.y, t.x, t.y))) : 999;
        const v = st.vel.get(target.id) || [0, 0];
        const wallToMe = !hasLOS(st, myFrag.x, myFrag.y, me.x, me.y);
        const wallToMate = teammates.some(t => !hasLOS(st, myFrag.x, myFrag.y, t.x, t.y));
        if (canPulse && (fdMe > 2.6 * S || wallToMe) && (fdMate > 1.8 * S || wallToMate) && (fdE < 0.85 * S || (st.fragAge > 110 && fdE < 1.4 * S))) fireOut = true;
        thought = '破片逼近';
      } else if (canPulse && errPredPost <= angTol + 5 && losT && distT > 2.4 * S && distT < 4.5 * S) {
        fireOut = true; st.fragLaunchTick = tick; thought = '破片放出';
      }
    } else if (weapon === 'gatling') {
      const g = me.gatling || me0.gatling || {};
      const aiming = errPredPost < 14;
      if (g.warmup_left > 0 || g.spinning || (g.shots_left > 0)) {
        if (errPredPost < 45 || g.warmup_left > 0) { holdFire = true; st.gatlingHold++; }
        if (g.shots_left <= 0 && !g.spinning && st.gatlingHold > 60) { holdFire = false; st.gatlingHold = 0; }
      } else if (aiming && losT && distT > 1.35 * S && distT < 5 * S) { holdFire = true; st.gatlingHold = 0; }
      if (holdFire && distT < 1.0 * S) { holdFire = false; st.gatlingHold = 0; }
      else st.gatlingHold = 0;
      thought = '加特林开火';
    } else if (weapon === 'homing') {
      thought = '追踪在飞';
      if (!st.homingFiredFor.startsWith(obs.round + ':') && canPulse && targetSteps >= 1) {
        // gate: missile flies straight 50 ticks first; never fire into a close wall that
        // bounces it straight back into us (observed tick-5/8 suicides). sim trace with
        // owner=-1 (no shooter immunity) previews the straight path.
        let okFire = true;
        const [dvx2, dvy2] = dirVec(postAngle);
        const aheadX = me.x + dvx2 * 1.2 * S, aheadY = me.y + dvy2 * 1.2 * S;
        if (!hasLOS(st, me.x, me.y, aheadX, aheadY)) okFire = false;
        if (okFire && simOk) {
          try {
            const tr = sim.trace_bullet(me.x + dvx2 * 0.28125 * S, me.y + dvy2 * 0.28125 * S, dvx2 * bulletSpeed, dvy2 * bulletSpeed, -1, 60, 250);
            if (tr.hit === myId) okFire = false;
            else if ((tr.hit === null || tr.hit === undefined || tr.hit < 0) && Array.isArray(tr.points) && tr.points.length >= 2) {
              // no straight hit in 60 ticks: missile locks at tick 50 to maze-nearest tank.
              //位置 approx lock point 225u along trace path; only fire if enemy is path-nearer there than us.
              const ppts = tr.points.map(p => Array.isArray(p) ? p : [p.x, p.y]).filter(p => isFinite(p[0]) && isFinite(p[1]));
              let remain = 50 * bulletSpeed, lx = ppts[0][0], ly = ppts[0][1];
              for (let i = 0; i + 1 < ppts.length && remain > 0; i++) {
                const segLen = dist(ppts[i][0], ppts[i][1], ppts[i + 1][0], ppts[i + 1][1]);
                if (segLen >= remain) {
                  const t = segLen > 0 ? remain / segLen : 0;
                  lx = ppts[i][0] + (ppts[i + 1][0] - ppts[i][0]) * t;
                  ly = ppts[i][1] + (ppts[i + 1][1] - ppts[i][1]) * t;
                  remain = 0;
                } else { remain -= segLen; lx = ppts[i + 1][0]; ly = ppts[i + 1][1]; }
              }
              const [lcx, lcy] = cellOf(st, lx, ly);
              const bfsL = bfs(st, lcx, lcy, blockedCells.size ? blockedCells : null);
              const dTo = (x, y) => { const [cx4, cy4] = cellOf(st, x, y); const d = bfsL.distA.get(cy4 * st.W + cx4); return d === undefined ? 999 : d; };
              if (dTo(target.x, target.y) >= dTo(me.x, me.y)) okFire = false;
            }
          } catch (e) { /* keep geometric gate */ }
        }
        if (okFire) { fireOut = true; st.homingFiredFor = obs.round + ':' + tick; st.homingLaunchTick = tick; st.homingLaunchAngle = postAngle; }
      }
      // after firing: move away from missile start cell area = keep navigating but avoid following missile
      if (st.homingFiredFor && keys.forward) { /* fall through */ }
    } else if (weapon === 'remote') {
      const missile = me.my_rc_missile || me0.my_rc_missile;
      if (missile) {
        const mBear = bearing(missile.x, missile.y, predX, predY);
        const velBear = Math.atan2(missile.vx || 0, -(missile.vy || 0)) / D2R;
        // avoid steering the missile back into ourselves (tank is locked stationary)
        const caMe = closeApproach(me, missile.x, missile.y, missile.vx || 0, missile.vy || 0, S);
        const dMe = dist(me.x, me.y, missile.x, missile.y);
        if (dMe < 4.5 * S && caMe.d < 0.65 * S && caMe.t > 0 && caMe.t < 40) {
          const awayBear = bearing(me.x, me.y, missile.x, missile.y); // keep flying away from us
          const md2 = diff180(awayBear, norm360(velBear));
          keys = { forward: false, backward: false, left: md2 < -4, right: md2 > 4 };
          if (!keys.left && !keys.right) keys.right = true;
        } else {
          const md = diff180(mBear, norm360(velBear));
          keys = { forward: false, backward: false, left: md < -6, right: md > 6 };
        }
        thought = '遥控转向';
      } else if (canPulse && errPredPost < 25 && distT < 6 * S) {
        fireOut = true; thought = '遥控放出';
      } else thought = '遥控待发';
    } else if (weapon === 'death_ray') {
      const dr = me.my_death_ray || me0.my_death_ray;
      if (dr) thought = dr.phase === 'charging' ? '死光蓄力' : '死光发射';
      else if (canPulse && errPredPost < 14 && distT > 0.7 * S && distT < 4.5 * S) {
        const mateAhead = teammates.some(t => Math.abs(diff180(bearing(me.x, me.y, t.x, t.y), me.angle)) < 15 && dist(me.x, me.y, t.x, t.y) < distT);
        if (!mateAhead && tick - st.deathFiredTick > 60) { fireOut = true; st.deathFiredTick = tick; thought = '死光蓄力'; }
      }
    } else if (weapon === 'mine') {
      const minesLeft = me.mines_left !== undefined ? me.mines_left : (myTank.mines_left || 0);
      const enemyBehind = Math.abs(diff180(bearing(me.x, me.y, target.x, target.y), me.angle)) > 90;
      const shouldDrop = minesLeft > 0 && canPulse && tick - st.lastMinePulse > 12 &&
        (((enemyBehind && targetSteps <= 2) || distT < 1.4 * S) || (targetSteps > 4 && minesLeft > 0 && tick - st.lastMineDrop > 30));
      if (shouldDrop) { fireOut = true; st.lastMinePulse = tick; st.lastMineDrop = tick; thought = '布雷了'; }
      else thought = '地雷待布';
    }
  }

  // ---- probe dodge when threatened ----
  let threatened = false;
  const threatCheck = (x, y, rad) => dist(me.x, me.y, x, y) < rad;
  for (const b of (obs.bullets || [])) if (threatCheck(b.x, b.y, 2.8 * S)) { threatened = true; break; }
  if (!threatened) for (const p of (obs.projectiles || [])) {
    if (p.owner !== myId && threatCheck(p.x, p.y, 2.4 * S)) { threatened = true; break; }
    if (p.owner === myId && (p.kind === 'fragment' || p.kind === 'gatling') && threatCheck(p.x, p.y, 2.2 * S)) { threatened = true; break; }
  }
  if (!threatened) for (const lz of (obs.lasers || [])) {
    if (Array.isArray(lz.points) && lz.points.length >= 2) {
      const r = pointPolyline(me.x, me.y, lz.points);
      if (r.d < 0.35 * S) { threatened = true; break; }
    }
  }
  if (!threatened) for (const dr of (obs.death_rays || [])) {
    if (dr.phase === 'firing' && dr.owner !== myId && dr.origin && dist(me.x, me.y, dr.origin[0], dr.origin[1]) < 7 * S) { threatened = true; break; }
  }
  if (simOk && threatened && weapon !== 'remote' && !(me.my_death_ray || me0.my_death_ray)) {
    try {
      const desiredByte = (keys.forward ? F : 0) | (keys.backward ? B : 0) | (keys.left ? L : 0) | (keys.right ? R : 0);
      const pick = probeDodge(sim, myId, myIdx, tanks.length, desiredByte, t0);
      if (pick) {
        keys = { forward: !!(pick.byte & F), backward: !!(pick.byte & B), left: !!(pick.byte & L), right: !!(pick.byte & R) };
        if (pick.changed) thought = '躲弹中';
      }
    } catch (e) { /* keep heuristic */ }
  }

  // never reverse onto a remembered own mine (cloaked mines are invisible to sim/probe)
  if (keys.backward) {
    const [rdx, rdy] = dirVec(me.angle || 0);
    const rearX = me.x - rdx * 0.55 * S, rearY = me.y - rdy * 0.55 * S;
    const rearMine = st.mineMemory.some(mo => tick - mo.tick < 600 && dist(mo.x, mo.y, rearX, rearY) < 0.7 * S) ||
      (obs.mines || []).some(mn => dist(mn.x, mn.y, rearX, rearY) < 0.7 * S);
    if (rearMine) { keys.backward = false; keys.forward = false; }
  }
  out.forward = !!keys.forward; out.backward = !!keys.backward; out.left = !!keys.left; out.right = !!keys.right;
  out.fire = holdFire ? true : !!fireOut;
  if (weapon === 'bullet' && !fireOut && !holdFire && tick < st.noFwdUntil) { /* forward already suppressed above via wantF? re-suppress */ out.forward = false; }
  if (wantCrate && !combat) thought = '去拿箱子';
  if (phase === 'aftermath') thought = '残局稳住';
  out.thought = String(thought).slice(0, 8);

  // say
  let say = null;
  if (myTeam != null && tick - st.lastSayTick >= 10) {
    if (st.targetId !== target.id) { say = `集火${target.id}号`; st.lastSayTick = tick; }
    else if (wantCrate) { say = '我去拿箱'; st.lastSayTick = tick; }
    else if (enemies.filter(e => dist(me.x, me.y, e.x, e.y) < 2 * S).length >= 2 && tick % 50 < 10) { say = '被围了救我'; st.lastSayTick = tick; }
  }
  st.targetId = target.id;
  if (say) out.say = say;
  return finish(out, st, tick, null);
}

function finish(out, st, tick, _unused) {
  prevFire = !!out.fire;
  return out;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', line => {
  if (!line || !line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  if (msg.type === 'end') process.exit(0);
  if (msg.type !== 'tick') return;
  let act;
  try { act = decide(msg); }
  catch (e) {
    act = { round: msg.round, tick: msg.tick, forward: false, backward: false, left: false, right: false, fire: false, thought: '出错了' };
    prevFire = false;
  }
  process.stdout.write(JSON.stringify(act) + '\n');
});
