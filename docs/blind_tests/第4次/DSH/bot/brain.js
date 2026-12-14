'use strict';
// Core combat brain for the Tide bot: bullet duel + navigation + dodge + aim.
// Items and team coordination live in items.js / team.js and are called from decide().
const { Maze, angleDiff, normDeg, DEG, tankHitTest } = require('./geom.js');
const { KEY, BULLET_SPEED } = require('./simwrap.js');

const AIM_TAIL_MAX = 20; // post-fire ticks inspected in the aim probe (covers incoming bullets)
const AIM_HORIZON = 19;  // moving targets: accepted shots have hitAbs <= 18
const AIM_HORIZON_STAT = 27; // stationary targets: accepted shots have hitAbs <= 26
const AIM_HORIZON_SPAWN = 30; // spawn-window shots: accepted only when hitAbs <= 28

// reusable bullet sample buffers (module-level; fillSamples is not reentrant)
const BX = new Float64Array(64), BY = new Float64Array(64);
// Sample a wall-trace polyline at speed*m for m=1..mMax. Returns number of valid samples+1 (index 0 = start).
function fillSamples(pts, speed, mMax) {
  BX[0] = pts[0][0]; BY[0] = pts[0][1];
  const nPts = pts.length;
  let segA = 0, segD0 = 0, have = 1;
  for (let m = 1; m <= mMax; m++) {
    const target = m * speed;
    let done = false;
    while (segA < nPts - 1) {
      const ax = pts[segA][0], ay = pts[segA][1], bx = pts[segA + 1][0], by = pts[segA + 1][1];
      const len = Math.hypot(bx - ax, by - ay);
      if (segD0 + len >= target - 1e-9) {
        const f = len < 1e-9 ? 0 : (target - segD0) / len;
        BX[m] = ax + (bx - ax) * f; BY[m] = ay + (by - ay) * f;
        done = true; have = m + 1;
        break;
      }
      segD0 += len; segA++;
    }
    if (!done) break;
  }
  return have;
}

function bitsToKeys(b) {
  return {
    forward: (b & KEY.F) !== 0, backward: (b & KEY.B) !== 0,
    left: (b & KEY.L) !== 0, right: (b & KEY.R) !== 0, fire: (b & KEY.FIRE) !== 0,
  };
}

function sampleTrace(pts, dist) {
  if (!pts || pts.length === 0) return null;
  if (dist === 0) return { x: pts[0][0], y: pts[0][1] };
  let acc = 0;
  for (let i = 1; i < pts.length; i++) {
    const ax = pts[i - 1][0], ay = pts[i - 1][1], bx = pts[i][0], by = pts[i][1];
    const seg = Math.hypot(bx - ax, by - ay);
    if (seg < 1e-9) continue;
    if (acc + seg >= dist - 1e-9) {
      const f = (dist - acc) / seg;
      return { x: ax + (bx - ax) * f, y: ay + (by - ay) * f };
    }
    acc += seg;
  }
  return null;
}

// self-kill-safe post-fire tails. A forward-moving tank is slower than its own bullet by only 0.5 u/t,
// so holding forward for two ticks after firing puts the bullet inside its own barrel at m=2 (self-kill).
// Every tail here turns >=10 deg or does not hold forward for the first two post-fire ticks.
const TAILS = [
  ['FL2', [KEY.F | KEY.L, KEY.F | KEY.L, KEY.F]],
  ['FR2', [KEY.F | KEY.R, KEY.F | KEY.R, KEY.F]],
  ['L2F', [KEY.L, KEY.L, KEY.F]],
  ['R2F', [KEY.R, KEY.R, KEY.F]],
  ['IDLE', [0]],
  ['BACK', [KEY.B]],
];
function tailKeys(name, L) {
  const spec = TAILS.find(t => t[0] === name)[1];
  const out = new Array(L);
  for (let i = 0; i < L; i++) out[i] = i < spec.length ? spec[i] : spec[spec.length - 1];
  return out;
}

class Brain {
  constructor(sim, opts = {}) {
    this.sim = sim;
    this.opts = opts;
    this.timing = !!opts.timing;
    this.reset();
    this.errors = 0;
  }

  reset() {
    this.round = null;
    this.prev = null;
    this.maze = null;
    this.mazeKey = null;
    this.planDebug = '';
    this.lastAim = null;
    this.forceFire = false;
    this.teamCtx = null;
  }

  // Analytic hazard cost for holding `bits` for the next H ticks (items.js exposes this.items.hazards).
  hazardCost(me, bits, H) {
    const hz = this.items && this.items.hazards;
    if (!hz || !hz.length) return 0;
    const S = this.maze ? this.maze.S : 50;
    let x = me.x, y = me.y, a = me.angle;
    let cost = 0;
    const n = Math.min(H, 14);
    const isArr = Array.isArray(bits);
    for (let t = 1; t <= n; t++) {
      const kb = isArr ? (bits[t - 1] || 0) : bits;
      if (kb & KEY.L) a -= 10; else if (kb & KEY.R) a += 10;
      const ar = a * DEG;
      if (kb & KEY.F) { x += 4 * S / 50 * Math.sin(ar); y -= 4 * S / 50 * Math.cos(ar); }
      else if (kb & KEY.B) { x -= 2.5 * S / 50 * Math.sin(ar); y += 2.5 * S / 50 * Math.cos(ar); }
      for (let i = 0; i < hz.length; i++) {
        const h = hz[i];
        const dx = x - h.x, dy = y - h.y;
        if (dx * dx + dy * dy < h.r * h.r) { cost += 400000 / t; break; }
      }
    }
    for (let i = 0; i < hz.length; i++) {
      const h = hz[i];
      const dx = me.x - h.x, dy = me.y - h.y;
      if (dx * dx + dy * dy < h.r * h.r) { cost += 2000000; break; }
    }
    return cost;
  }

  getMaze(obs) {
    const m = obs.maze;
    const key = m.width + 'x' + m.height + ':' + m.scale.toFixed(4) + ':' + (m.walls ? m.walls.length : 0) + ':' + (m.walls && m.walls[0] ? m.walls[0].join(',') : '');
    if (this.mazeKey !== key) { this.maze = new Maze(m); this.mazeKey = key; }
    return this.maze;
  }

  inferEnemyKey(prevE, curE, S) {
    if (!prevE) return 0;
    const dx = curE.x - prevE.x, dy = curE.y - prevE.y;
    const va = prevE.angle * DEG;
    const fwd = dx * Math.sin(va) - dy * Math.cos(va);
    const turn = angleDiff(curE.angle, prevE.angle);
    let key = 0;
    if (turn > 3) key |= KEY.R; else if (turn < -3) key |= KEY.L;
    if (fwd > 0.03 * S) key |= KEY.F; else if (fwd < -0.012 * S) key |= KEY.B;
    return key;
  }

  navTo(maze, me, goalCell) {
    const S = maze.S;
    const myCell = maze.cellOf(me.x, me.y);
    const [gc, gr] = goalCell;
    const cCenter = maze.center(myCell[0], myCell[1]);
    const distC = Math.hypot(me.x - cCenter.x, me.y - cCenter.y);
    const goalFn = (c, r) => c === gc && r === gr;
    const blocked = this.items && this.items.blockedCells;
    const path = (blocked && blocked.size ? maze.bfs(myCell, goalFn, blocked) : null) || maze.bfs(myCell, goalFn) || [myCell];
    let desired, forwardOK = false;
    if (path.length === 1) {
      desired = Math.atan2(cCenter.x - me.x, -(cCenter.y - me.y)) * 180 / Math.PI;
      forwardOK = distC > 0.07 * S;
    } else {
      const p1 = maze.center(path[1][0], path[1][1]);
      const d1 = Math.atan2(p1.x - me.x, -(p1.y - me.y)) * 180 / Math.PI;
      const diff1 = angleDiff(d1, me.angle);
      if (Math.abs(diff1) <= 38) { desired = d1; forwardOK = true; }
      else if (distC > 0.09 * S) {
        desired = Math.atan2(cCenter.x - me.x, -(cCenter.y - me.y)) * 180 / Math.PI;
        forwardOK = Math.abs(angleDiff(desired, me.angle)) <= 38;
      } else { desired = d1; forwardOK = false; }
    }
    const diff = angleDiff(desired, me.angle);
    let key = 0;
    if (diff > 5) key |= KEY.R; else if (diff < -5) key |= KEY.L;
    if (forwardOK && Math.abs(diff) <= 38) key |= KEY.F;
    // would we want to move at all once aligned? (distC small at goal cell -> stay)
    const move = path.length > 1 || distC > 0.07 * S;
    return { key, desired, diff, cell: myCell, path, move, atGoal: path.length === 1 };
  }

  // Greedy multi-tick nav rollout: turn toward `desired` at 10 deg/tick, move forward when aligned
  // (arc when 10..40 deg off). Used as the preferred probe plan so the dodge probe respects routing.
  navRollout(me, desired, move, H) {
    const keys = new Array(H);
    let ang = me.angle;
    for (let t = 0; t < H; t++) {
      const diff = angleDiff(desired, ang);
      let bits = 0;
      if (diff > 5) { bits |= KEY.R; ang += 10; }
      else if (diff < -5) { bits |= KEY.L; ang -= 10; }
      const err = angleDiff(desired, ang);
      if (move && Math.abs(err) <= 38) bits |= KEY.F;
      keys[t] = bits;
    }
    return keys;
  }

  // Navigation goal: item override > team override (2v2 only) > target cell / orbit.
  chooseGoal(obs, maze, me, target, itemCtl, teamCtx) {
    const myCell = maze.cellOf(me.x, me.y);
    if (itemCtl && itemCtl.goalCell) return { cell: itemCtl.goalCell, reason: 'item' };
    if (teamCtx && teamCtx.goalCell) return { cell: teamCtx.goalCell, reason: 'team' };
    let tCell = maze.cellOf(target.x, target.y);
    const blocked = this.items && this.items.blockedCells;
    if (blocked && blocked.size && blocked.has(tCell[0] + ',' + tCell[1])) {
      // enemy is standing on/near a hazard: approach an adjacent safe cell instead
      let alt = null, altD = Infinity;
      for (const [nc, nr] of maze.neighbors(tCell[0], tCell[1])) {
        if (blocked.has(nc + ',' + nr)) continue;
        const c = maze.center(nc, nr);
        const d = Math.hypot(c.x - me.x, c.y - me.y);
        if (d < altD) { altD = d; alt = [nc, nr]; }
      }
      if (alt) tCell = alt;
    }
    if (tCell[0] === myCell[0] && tCell[1] === myCell[1]) {
      const cands = maze.neighbors(myCell[0], myCell[1]);
      let bestCell = null, bestScore = -1e9;
      for (const [nc, nr] of cands) {
        const c = maze.center(nc, nr);
        const ang = Math.atan2(c.x - me.x, -(c.y - me.y)) * 180 / Math.PI;
        const d = Math.abs(angleDiff(ang, me.angle));
        const exits = maze.neighbors(nc, nr).length;
        const score = (d <= 35 ? 60 : d <= 80 ? 30 : 0) + exits * 6 - d * 0.4;
        if (score > bestScore) { bestScore = score; bestCell = [nc, nr]; }
      }
      if (bestCell) return { cell: bestCell, reason: 'orbit' };
      return { cell: myCell, reason: 'stay' };
    }
    return { cell: tCell, reason: 'enemy' };
  }

  // Earliest tick at which any visible bullet would hit our *static* pose; also closest approach tick.
  bulletThreat(obs, maze, me, myId) {
    const S = maze.S;
    const v = BULLET_SPEED * S / 50;
    let minHit = Infinity, nearTick = Infinity;
    const bullets = obs.bullets || [];
    for (const b of bullets) {
      const sp = Math.hypot(b.vx, b.vy);
      if (sp < 1e-6) continue;
      const maxM = Math.min(b.ticks_left != null ? b.ticks_left : 60, 28);
      if (maxM < 1) continue;
      let tr;
      try { tr = this.sim.trace(obs, b.x, b.y, b.vx, b.vy, maxM, -1); } catch (e) { continue; }
      if (!tr || !tr.points) continue;
      const ownFresh = b.owner === myId && b.ticks_left >= 250;
      let bestNear = Infinity;
      for (let m = ownFresh ? 2 : 1; m <= maxM; m++) {
        const bp = sampleTrace(tr.points, m * v);
        if (!bp) break;
        const d = Math.hypot(bp.x - me.x, bp.y - me.y);
        if (d < bestNear) bestNear = d;
        if (d <= 1.9 * S && tankHitTest(S, me.x, me.y, me.angle, bp.x, bp.y, 0)) {
          if (m < minHit) minHit = m;
        }
      }
      if (bestNear < 1.9 * S) {
        // near miss: also report tick of closest approach roughly
        for (let m = ownFresh ? 2 : 1; m <= maxM; m++) {
          const bp = sampleTrace(tr.points, m * v);
          if (!bp) break;
          const d = Math.hypot(bp.x - me.x, bp.y - me.y);
          if (d <= bestNear + 0.5) { if (m < nearTick) nearTick = m; break; }
        }
      }
    }
    return { minHit, nearTick };
  }

  decide(obs) {
    if (!this.timing) return this._decide(obs);
    const t0 = process.hrtime.bigint();
    const r = this._decide(obs);
    this.totalMs = Number(process.hrtime.bigint() - t0) / 1e6;
    return r;
  }
  _m(k) { if (this.timing) { const n = process.hrtime.bigint(); this.prof[k] = Number(n - this._pt) / 1e6; this._pt = n; } }

  _decide(obs) {
    if (this.timing) { this.prof = {}; this._pt = process.hrtime.bigint(); }
    const round = obs.round;
    if (round !== this.round) { this.round = round; this.prev = null; this.lastAim = null; this.teamCtx = null; }
    this.lastAimDebug = '';
    this.forceFire = false;
    this.teamCtx = null; // set below by team.plan() only on active 2v2 ticks
    const tim = this.timing ? { t: process.hrtime.bigint() } : null;
    const mark = (k) => { if (tim) { const n = process.hrtime.bigint(); tim[k] = Number(n - tim.t) / 1e6; tim.t = n; } };
    const me = obs.me;
    const myId = obs.my_id;
    const maze = this.getMaze(obs);
    const S = maze.S;
    const tanks = obs.tanks || [];
    const myTeam = me.team;
    const enemies = tanks.filter(t => t.id !== myId && t.alive && (myTeam == null || t.team !== myTeam));
    const teammates = tanks.filter(t => t.id !== myId && t.alive && myTeam != null && t.team === myTeam);
    const allDead = enemies.length === 0;
    const n = tanks.length;

    if (!me.alive || (obs.phase !== 'playing' && obs.phase !== 'aftermath')) {
      this.prev = this.snapshot(obs, enemies);
      return this.finish(obs, { thought: me.alive ? '等待' : '阵亡' });
    }

    const bullets = obs.bullets || [];
    const projectiles = obs.projectiles || [];
    const mines = obs.mines || [];
    const lasers = obs.lasers || [];
    const deathRays = obs.death_rays || [];
    const hasDanger = bullets.length + projectiles.length + mines.length + lasers.length + deathRays.length > 0;

    // Item / equipment hook
    let itemCtl = null;
    try {
      if (this.items && this.items.active(obs, me)) itemCtl = this.items.control(obs, me, maze, this, enemies, teammates);
    } catch (e) { if (this.errors++ < 5) console.error('items err', e && e.stack || e); }
    if (itemCtl && itemCtl.override) {
      this.prev = this.snapshot(obs, enemies);
      this.planDebug = 'item:' + (itemCtl.name || '');
      return this.finish(obs, itemCtl.action || {}, itemCtl.thought || '道具');
    }
    if (itemCtl && itemCtl.fire) this.forceFire = true;
    if (itemCtl && itemCtl.thought) this.planDebug = 'item:' + (itemCtl.name || '') + ' ' + itemCtl.thought;

    // After all enemies dead: only survive existing threats; never fire.
    if (allDead) {
      this.forceFire = false;
      const out = this.dodgeOnly(obs, maze, me, tanks, n);
      this.prev = this.snapshot(obs, enemies);
      return this.finish(obs, out, this.planDebug === 'dodge' ? '残局闪避' : '残局安全');
    }

    // ---- 0. team coordination hook (2v2 only; no-op in 1v1 / TIDE_TEAM=0) ----
    let teamCtx = null;
    if (myTeam != null && this.team) {
      try { teamCtx = this.team.plan(obs, { me, myId, tanks, enemies, teammates, maze, S }); }
      catch (e) { if (this.errors++ < 5) console.error('team err', e && e.stack || e); }
      this.teamCtx = teamCtx;
    }

    // Target: team focus target in 2v2, nearest enemy in 1v1 / team-off.
    // Teammate + other enemy info is only materialised when the team plan is active,
    // so team-off and 1v1 paths stay exactly like exp_move.
    let target = null, targetDist = Infinity;
    let tmTank = null, otherEnemy = null, tmId = null, otherEnemyId = null, tmKey = 0, otherEnemyKey = 0;
    if (teamCtx && teamCtx.targetId != null) {
      target = enemies.find(e => e.id === teamCtx.targetId) || null;
    }
    if (!target) {
      for (const e of enemies) {
        const d = Math.hypot(e.x - me.x, e.y - me.y);
        if (d < targetDist) { targetDist = d; target = e; }
      }
    } else {
      targetDist = Math.hypot(target.x - me.x, target.y - me.y);
    }
    if (teamCtx) {
      const tmAll = tanks.find(t => t.id !== myId && t.team === myTeam);
      if (tmAll && tmAll.alive) tmTank = tmAll;
      otherEnemy = enemies.find(e => e.id !== target.id) || null;
      tmId = tmAll ? tmAll.id : null;
      if (tmTank) tmKey = (this.prev && this.prev.tankById[tmId]) ? this.inferEnemyKey(this.prev.tankById[tmId], tmTank, S) : 0;
      otherEnemyId = otherEnemy ? otherEnemy.id : null;
      if (otherEnemy) otherEnemyKey = (this.prev && this.prev.tankById[otherEnemyId]) ? this.inferEnemyKey(this.prev.tankById[otherEnemyId], otherEnemy, S) : 0;
    }

    // ---- 1. navigation intent ----
    let goal = null, navBits = 0, navInfo = null;
    try {
      goal = this.chooseGoal(obs, maze, me, target, itemCtl, teamCtx);
      if (goal) { navInfo = this.navTo(maze, me, goal.cell); navBits = navInfo.key; }
    } catch (e) { if (this.errors++ < 5) console.error('nav err', e && e.stack || e); }

    // ---- 2. enemy motion model ----
    const enemyId = target.id;
    let primaryKey = 0;
    if (this.prev && this.prev.tankById[enemyId]) primaryKey = this.inferEnemyKey(this.prev.tankById[enemyId], target, S);
    const hypKeys = [];
    const stationaryPrimary = (primaryKey & (KEY.F | KEY.B)) === 0;
    const hypRaw = stationaryPrimary
      ? [primaryKey, 0, KEY.F, KEY.R, KEY.L, KEY.B]
      : [primaryKey, 0, KEY.F, KEY.F | KEY.L, KEY.F | KEY.R, KEY.B];
    for (const k of hypRaw) if (!hypKeys.includes(k)) hypKeys.push(k);
    const hyps = hypKeys.map(k => ({ id: enemyId, key: k }));
    const spawnWindow = obs.tick <= 12 && primaryKey === 0;
    const distUnits = targetDist * 50 / S;
    const bearing = Math.atan2(target.x - me.x, -(target.y - me.y)) * 180 / Math.PI;
    const diffToMe = angleDiff(bearing, target.angle);
    const canEnemyFire = target.alive && (target.live_bullets == null || target.live_bullets < (me.max_bullets || 5));
    // Would an immediate shot from tank `e` along its current angle hit our static pose?
    const vBullet = BULLET_SPEED * S / 50;
    const shotHitsMe = (e, ticks) => {
      if (!e || !e.alive) return false;
      const a = e.angle * DEG;
      const mx = e.x + 0.28125 * S * Math.sin(a);
      const my = e.y - 0.28125 * S * Math.cos(a);
      try {
        const tr = this.sim.trace(obs, mx, my, vBullet * Math.sin(a), -vBullet * Math.cos(a), ticks, -1);
        if (tr && tr.points) {
          for (let m = 1; m <= ticks; m++) {
            const bp = sampleTrace(tr.points, m * vBullet);
            if (!bp) break;
            if (tankHitTest(S, me.x, me.y, me.angle, bp.x, bp.y, 0)) return true;
          }
        }
      } catch (e2) { /* ignore */ }
      return false;
    };
    // Laika holds fire 5-6 ticks after a shot (latched): a freshly spawned enemy bullet means it
    // cannot fire again right now, so the fires-now scenario would be a false alarm.
    const enemyLatched = bullets.some(b => b.owner === enemyId && b.ticks_left >= 245);
    const enemyFireHits = canEnemyFire ? shotHitsMe(target, 26) : false;
    const fireScen = canEnemyFire && !enemyLatched && (Math.abs(diffToMe) <= 18 || enemyFireHits);
    // If Laika is 1-2 turns from aligning it may turn then fire: model turn-then-fire.
    let fireTurnK = 0, fireTurnDir = 0;
    if (canEnemyFire && !enemyLatched && !fireScen && Math.abs(diffToMe) <= 34) {
      const dir = diffToMe > 0 ? KEY.R : KEY.L;
      const step = diffToMe > 0 ? 10 : -10;
      let a = target.angle;
      for (let k = 1; k <= 2; k++) {
        a += step;
        if (Math.abs(angleDiff(bearing, a)) <= 12) { fireTurnK = k; fireTurnDir = dir; break; }
      }
    }
    // 2v2: the other enemy may also be aimed at us and fire on the same tick.
    let otherFireScen = false;
    if (teamCtx && otherEnemy) {
      const canOtherFire = otherEnemy.alive && (otherEnemy.live_bullets == null || otherEnemy.live_bullets < (me.max_bullets || 5));
      if (canOtherFire) {
        const dOther = angleDiff(Math.atan2(otherEnemy.x - me.x, -(otherEnemy.y - me.y)) * 180 / Math.PI, otherEnemy.angle);
        otherFireScen = Math.abs(dOther) <= 18 || shotHitsMe(otherEnemy, 26);
      }
    }
    this._m('setup');

    // ---- 3. threat horizon + aim search ----
    let threat = { minHit: Infinity, nearTick: Infinity };
    try { threat = this.bulletThreat(obs, maze, me, myId); } catch (e) { /* ignore */ }
    const hasHazards = !!(this.items && this.items.hazards && this.items.hazards.length);
    // Classic: skip the probe when no enemy bullet can approach within 12 ticks (move-dev cost saving).
    // Item modes: projectiles/beams/mines also matter -> probe whenever any hazard or non-bullet danger exists.
    // 2v2: the other enemy aiming at us is also a reason to probe.
    const needDodge = threat.nearTick < Infinity || fireScen || otherFireScen || fireTurnK > 0 || hasHazards
      || projectiles.length > 0 || mines.length > 0 || lasers.length > 0 || deathRays.length > 0;
    let H = 12;
    if (threat.minHit < Infinity) H = Math.min(22, Math.max(12, threat.minHit + 5));
    else if (threat.nearTick < Infinity) H = Math.min(22, Math.max(12, threat.nearTick + 6));
    if (fireScen || otherFireScen || fireTurnK > 0) H = Math.max(H, 16);

    let aim = null;
    // Shield keeps normal bullets usable; el_toro overrides the fire key so no bullet aim with it.
    const eqOK = me.equipment == null || me.equipment.kind === 'shield';
    const hzDanger = !!(this.items && this.items.inDanger && this.items.inDanger(me));
    const aimWanted = me.weapon === 'bullet' && eqOK && !me.control_locked && !hzDanger
      && me.live_bullets < (me.max_bullets || 5)
      && (spawnWindow ? distUnits <= 190 : distUnits <= 160);
    this._m('threat');
    if (aimWanted) {
      try {
        const horizon = spawnWindow ? AIM_HORIZON_SPAWN : (stationaryPrimary ? AIM_HORIZON_STAT : AIM_HORIZON);
        const trajs = this.sim.predict(obs, hyps, horizon);
        this._m('predict');
        // Teammate motion is checked by the aim probe (all tanks simulated with inferred
        // keys) plus a cheap geometric pre-filter in findShot; no extra predict needed.
        aim = this.findShot(obs, maze, me, target, hyps, hypKeys, primaryKey, trajs, horizon, tmTank);
        this._m('findShot');
      } catch (e) { if (this.errors++ < 5) console.error('aim err', e && e.stack || e); }
    }

    // ---- 4. aim plan probe: verify kill + survival under primary / enemy-fires-now ----
    let aimBest = null;
    if (aim) {
      try {
        const teamInfo = teamCtx ? {
          tmId: tmTank ? tmId : null, tmKey,
          otherEnemyId: otherEnemy ? otherEnemyId : null, otherKey: otherEnemyKey,
          otherFire: otherFireScen,
          enemyIds: otherEnemy ? [enemyId, otherEnemyId] : [enemyId],
        } : null;
        const r = this.evalAimPlan(obs, myId, enemyId, n, primaryKey, aim, fireScen, threat, hasDanger, teamInfo);
        aimBest = r ? r.best : null;
      } catch (e) { if (this.errors++ < 5) console.error('aim probe err', e && e.stack || e); }
      this._m('aimProbe');
      if (aimBest && aimBest.safe) {
        const outKeys = aimBest.myKeys[0] & 31;
        this.prev = this.snapshot(obs, enemies);
        this.planDebug = 'aimWIN t=' + aim.t + ' a=' + Math.round(aim.angle) + ' tail=' + aimBest.tail + ' kill=' + aimBest.kill + ' hit=' + aim.hitTicks.join('/') + ' hyps=' + aim.nHit + (teamCtx ? ' tg=' + target.id + (teamCtx.dbg ? ' ' + teamCtx.dbg : '') : '');
        const killId = aimBest.killId != null ? aimBest.killId : enemyId;
        if (teamCtx) teamCtx.shot = { id: killId, eta: aimBest.kill, turn: aim.t };
        this._m('pre');
        return this.finish(obs, bitsToKeys(outKeys), teamCtx ? ('集火' + killId + '号') : '瞄准开火');
      }
    }

    // ---- 5. movement / dodge probe ----
    // Candidate plans: greedy nav rollout (routes toward the goal cell, arcs into turns), the exact
    // nav key held, constant keys, and cardinal "turn-then-forward" escape plans (turn k ticks to
    // face an open corridor direction, then drive). Receding horizon: only myKeys[0] is executed.
    const navKeys = navInfo ? this.navRollout(me, navInfo.desired, navInfo.move, H) : new Array(H).fill(navBits);
    const cand = [];
    cand.push({ name: 'nav', keys: navKeys, pref: 100 });
    if (navBits !== 0 && navBits !== KEY.F) cand.push({ name: 'navc', keys: new Array(H).fill(navBits), pref: 45 });
    const consts = [['f', KEY.F, 20], ['none', 0, 10], ['fl', KEY.F | KEY.L, 8], ['fr', KEY.F | KEY.R, 8], ['l', KEY.L, 6], ['r', KEY.R, 6], ['b', KEY.B, 5]];
    for (const [name, bits, pref] of consts) cand.push({ name, keys: new Array(H).fill(bits), pref });
    const myCell0 = maze.cellOf(me.x, me.y);
    for (let di = 0; di < 4; di++) {
      const open = maze.openDir(myCell0[0], myCell0[1], di);
      const a = di * 90;
      const diff = angleDiff(a, me.angle);
      const k = Math.min(H - 1, Math.max(0, Math.round(Math.abs(diff) / 10)));
      const turnKey = diff > 0 ? KEY.R : KEY.L;
      const keys = new Array(H);
      for (let t = 0; t < k; t++) keys[t] = turnKey;
      for (let t = k; t < H; t++) keys[t] = KEY.F;
      cand.push({ name: 'esc' + 'NESW'[di], keys, pref: open ? 14 : 3 });
    }
    const scenKinds = ['base'];
    if (fireScen) scenKinds.push('fire');
    if (fireTurnK > 0) scenKinds.push('turnfire');
    if (otherFireScen) scenKinds.push('fireO');
    const mkEnemy = (kind) => {
      const e = new Array(H).fill(primaryKey);
      if (kind === 'fire') {
        const hold = Math.min(H, 6);
        for (let t = 0; t < hold; t++) e[t] = KEY.FIRE;
      } else if (kind === 'turnfire') {
        for (let t = 0; t < fireTurnK && t < H; t++) e[t] = fireTurnDir;
        for (let t = fireTurnK; t < Math.min(H, fireTurnK + 6); t++) e[t] = KEY.FIRE;
      }
      return e;
    };
    const plans = [];
    for (const c of cand) {
      const hz = this.hazardCost(me, c.keys, H);
      for (const kind of scenKinds) plans.push({ name: c.name, pref: c.pref, myKeys: c.keys, enemyKeys: mkEnemy(kind), scenario: kind, hz });
    }
    const mkRows = (p) => {
      const myKeys = p.myKeys;
      const enemyKeys = p.enemyKeys;
      const rows = [];
      for (let t = 0; t < myKeys.length; t++) {
        const row = new Array(n).fill(0);
        row[myId] = myKeys[t] & 31;
        row[enemyId] = enemyKeys[t] & 31;
        if (teamCtx) {
          if (otherEnemyId != null) row[otherEnemyId] = ((t === 0 && p.scenario === 'fireO') ? (otherEnemyKey | KEY.FIRE) : otherEnemyKey) & 31;
          if (tmId != null) row[tmId] = tmKey & 31;
        }
        rows.push(row);
      }
      return rows;
    };
    const enemyIdSet = teamCtx && otherEnemyId != null ? [enemyId, otherEnemyId] : [enemyId];
    let chosen = null;
    let bestScore = -1e18;
    if (needDodge) {
      try {
        const probePlans = plans.map(p => mkRows(p));
        const res = this.sim.probe(obs, probePlans, -1);
        for (let i = 0; i < plans.length; i++) {
          const p = plans[i];
          const hits = (res[i] && res[i].hits) || [];
          let death = null, kill = null, friendly = null;
          for (const h of hits) {
            if (h.victim === myId) death = death == null ? h.tick : Math.min(death, h.tick);
            else if (h.owner === myId) {
              if (enemyIdSet.indexOf(h.victim) >= 0) kill = kill == null ? h.tick : Math.min(kill, h.tick);
              else if (teamCtx && tmId != null && h.victim === tmId) friendly = friendly == null ? h.tick : Math.min(friendly, h.tick);
            }
          }
          p.death = death; p.kill = kill; p.friendly = friendly;
        }
        const g = new Map();
        for (const p of plans) {
          if (!g.has(p.name)) g.set(p.name, { name: p.name, pref: p.pref, base: null, fire: null, turnfire: null, fireO: null });
          const x = g.get(p.name);
          x[p.scenario] = p;
        }
        for (const x of g.values()) {
          const db = x.base ? x.base.death : null;
          const kill = x.base ? x.base.kill : null;
          const fdeaths = [];
          for (const q of [x.fire, x.turnfire, x.fireO]) if (q && q.death != null) fdeaths.push(q.death);
          const df = fdeaths.length ? Math.min(...fdeaths) : null;
          let fr = null;
          for (const q of [x.base, x.fire, x.turnfire, x.fireO]) if (q && q.friendly != null) fr = fr == null ? q.friendly : Math.min(fr, q.friendly);
          let score;
          if (kill != null && db == null && df == null) score = 1000000 - kill * 10 + x.pref * 10;
          else if (kill != null && (db == null || db >= kill) && (df == null || df >= kill)) score = 300000 - kill * 10 + x.pref;
          else if (kill != null) score = 100000 - kill * 10;
          else if (db == null && df == null) score = 600000 + x.pref * 100;
          else if (db == null) score = 400000 + df * 20 + x.pref * 10;
          else {
            // unavoidable under base: survive as long as possible; a fire-safe plan is a bonus
            const e2 = df == null ? 90 : df;
            score = 100000 + Math.min(db, e2) * 300 + (df == null ? 250 : df * 5) + x.pref;
          }
          score -= (x.base && x.base.hz) || 0;
          if (fr != null) score -= 5000000; // never plan a friendly hit
          x.score = score; x.db = db; x.df = df; x.kill = kill; x.fr = fr;
          if (score > bestScore) { bestScore = score; chosen = x; }
        }
      } catch (e) {
        if (this.errors++ < 5) console.error('dodge probe err', e && e.stack || e);
        chosen = null;
      }
    } else {
      chosen = { name: 'nav', score: 600000, db: null, df: null, fire: null, turnfire: null, fireO: null, kill: null, fr: null, pref: 100, base: { myKeys: navKeys } };
    }
    this._m('dodge');

    // Compare non-safe aim outcome (draw/loss) with movement choice
    if (aimBest && !aimBest.safe) {
      const aScore = aimBest.score;
      if (!chosen || aScore > chosen.score) {
        const outKeys = aimBest.myKeys[0] & 31;
        this.planDebug = 'aimTRADE t=' + aim.t + ' a=' + Math.round(aim.angle) + ' tail=' + aimBest.tail + ' kill=' + aimBest.kill + ' d=' + aimBest.death + ' sc=' + Math.round(aScore) + '/' + Math.round(chosen ? chosen.score : -1) + (teamCtx ? ' tg=' + target.id + (teamCtx.dbg ? ' ' + teamCtx.dbg : '') : '');
        const killId = aimBest.killId != null ? aimBest.killId : enemyId;
        if (teamCtx) teamCtx.shot = { id: killId, eta: aimBest.kill, turn: aim.t };
        const baseThought = aimBest.kill != null && (aimBest.death == null || aimBest.death >= aimBest.kill) ? '换命开火' : '开火';
        this.prev = this.snapshot(obs, enemies);
        this._m('pre');
        return this.finish(obs, bitsToKeys(outKeys), teamCtx ? ('集火' + killId + '号') : baseThought);
      }
    }

    let outKeys;
    let thought = '推进';
    this.planDebug = '';
    if (chosen && chosen.base) {
      outKeys = chosen.base.myKeys[0] & 31;
      const mode = chosen.name;
      if (mode === 'none') thought = '警戒';
      else if (mode === 'b') thought = '后撤';
      else if (mode === 'nav') thought = goal && goal.reason === 'item' ? '抢道具' : '推进';
      else if (chosen.db == null && chosen.df != null) thought = '闪避';
      else if (chosen.db != null) thought = '受困';
      else if (mode !== 'f') thought = '机动';
      this.planDebug = mode + ' db=' + chosen.db + ' df=' + chosen.df + ' kill=' + chosen.kill + ' H=' + H + (aim ? ' aim(t=' + aim.t + ',a=' + Math.round(aim.angle) + ',hit=' + aim.hitTicks.join('/') + ',n=' + aim.nHit + ')' : '') + (teamCtx ? ' tg=' + target.id + (teamCtx.dbg ? ' ' + teamCtx.dbg : '') : '');
    } else {
      outKeys = navBits;
      this.planDebug = 'fallback';
    }
    // 2v2: audience-facing thought names the focus target / role: "集火2号", "护航", "抢箱", "闪避".
    if (teamCtx) {
      if (thought === '抢道具') thought = '抢箱';
      else if (thought === '推进' || thought === '机动' || thought === '警戒') thought = teamCtx.role === 'support' ? '护航' : ('集火' + target.id + '号');
    }

    if ((outKeys & KEY.FIRE) && me.trigger_latched) outKeys &= ~KEY.FIRE;
    if ((outKeys & KEY.FIRE) && me.weapon === 'bullet' && me.live_bullets >= (me.max_bullets || 5)) outKeys &= ~KEY.FIRE;
    this.prev = this.snapshot(obs, enemies);
    this._m('tail');
    return this.finish(obs, bitsToKeys(outKeys), thought);
  }

  // After all enemies dead: only avoid existing bullets/projectiles; never fire.
  dodgeOnly(obs, maze, me, tanks, n) {
    const myId = obs.my_id;
    const S = maze.S;
    // 2v2: model the live teammate with its inferred key (better probe positions; dead
    // enemies' / teammate's in-flight bullets are already simulated by the probe).
    let tmId = null, tmKey = 0;
    const myTeam = me.team;
    if (myTeam != null && this.team && this.team.enabled !== false) {
      const tm = tanks.find(t => t.id !== myId && t.team === myTeam);
      if (tm && tm.alive) {
        tmId = tm.id;
        tmKey = (this.prev && this.prev.tankById[tmId]) ? this.inferEnemyKey(this.prev.tankById[tmId], tm, S) : 0;
      }
    }
    let threat = { minHit: Infinity, nearTick: Infinity };
    try { threat = this.bulletThreat(obs, maze, me, myId); } catch (e) { /* ignore */ }
    let H = 16;
    if (threat.minHit < Infinity) H = Math.min(34, Math.max(14, threat.minHit + 8));
    else if (threat.nearTick < Infinity) H = Math.min(30, Math.max(14, threat.nearTick + 8));
    // Candidate plans: constant keys + cardinal "turn k ticks then drive" escapes. Long-lived
    // ricochet bullets cannot be dodged by constant keys alone when the escape needs a 90/180 turn.
    const cand = [];
    const consts = [['none', 0, 10], ['f', KEY.F, 18], ['fl', KEY.F | KEY.L, 9], ['fr', KEY.F | KEY.R, 9], ['l', KEY.L, 6], ['r', KEY.R, 6], ['b', KEY.B, 5]];
    for (const [name, bits, pref] of consts) cand.push({ name, keys: new Array(H).fill(bits), pref });
    const cell = maze.cellOf(me.x, me.y);
    for (let di = 0; di < 4; di++) {
      const open = maze.openDir(cell[0], cell[1], di);
      const a = di * 90;
      const diff = angleDiff(a, me.angle);
      const k = Math.min(H - 1, Math.max(0, Math.round(Math.abs(diff) / 10)));
      const turnKey = diff > 0 ? KEY.R : KEY.L;
      const keys = new Array(H);
      for (let t = 0; t < k; t++) keys[t] = turnKey;
      for (let t = k; t < H; t++) keys[t] = KEY.F;
      cand.push({ name: 'esc' + 'NESW'[di], keys, pref: open ? 16 : 3 });
    }
    const plans = cand.map(c => {
      const rows = [];
      for (let t = 0; t < H; t++) {
        const row = new Array(n).fill(0);
        row[myId] = c.keys[t] & 31;
        if (tmId != null) row[tmId] = tmKey & 31;
        rows.push(row);
      }
      return { name: c.name, pref: c.pref, keys: c.keys, rows, hz: this.hazardCost(me, c.keys, H) };
    });
    let chosen = null;
    try {
      const res = this.sim.probe(obs, plans.map(p => p.rows), -1);
      let best = -1e18;
      for (let i = 0; i < plans.length; i++) {
        const p = plans[i];
        const hits = (res[i] && res[i].hits) || [];
        let death = null;
        for (const h of hits) if (h.victim === myId) death = death == null ? h.tick : Math.min(death, h.tick);
        p.death = death;
        let score = death == null ? 100000 + p.pref * 100 : death * 500 + p.pref * 10;
        score -= p.hz || 0;
        if (score > best) { best = score; chosen = p; }
      }
    } catch (e) { /* fall through */ }
    if (chosen) {
      this.planDebug = chosen.death == null ? 'dodge' : 'dodge-fail';
      return bitsToKeys(chosen.keys[0] & 31);
    }
    this.planDebug = 'idle';
    return { forward: false, backward: false, left: false, right: false, fire: false };
  }

  // Probe candidate aim plans. My rows = [turns][fire][safe tail...]; other tanks use
  // their inferred keys; fire scenarios: primary enemy fires on row 0 and (2v2) the
  // other enemy fires on row 0. `teamInfo` is null in 1v1 (behaviour identical to exp_move).
  evalAimPlan(obs, myId, enemyId, n, primaryKey, aim, fireScen, threat, hasDanger, teamInfo) {
    const t = aim.t;
    const tailLen = t >= 8 ? 14 : AIM_TAIL_MAX;
    const L = t + 1 + tailLen;
    // choose tails: always include move/stay options; when no threat, drop some to save time
    const tailNames = (hasDanger || fireScen || (teamInfo && teamInfo.otherFire) || threat.minHit < Infinity)
      ? ['FL2', 'FR2', 'L2F', 'R2F', 'IDLE', 'BACK']
      : ['FL2', 'FR2', 'IDLE', 'BACK'];
    const variants = [];
    for (const tn of tailNames) {
      const myKeys = new Array(L).fill(0);
      for (let k = 0; k < t; k++) myKeys[k] = aim.turnKey;
      myKeys[t] = KEY.FIRE;
      const tk = tailKeys(tn, L);
      for (let k = t + 1; k < L; k++) myKeys[k] = tk[k];
      variants.push({ tail: tn, myKeys });
    }
    const plans = [];
    const meta = [];
    const fires = [-1];
    if (fireScen) fires.push(enemyId);
    if (teamInfo && teamInfo.otherFire && teamInfo.otherEnemyId != null) fires.push(teamInfo.otherEnemyId);
    for (const v of variants) {
      for (const fireId of fires) {
        const rows = [];
        for (let k = 0; k < L; k++) {
          const row = new Array(n).fill(0);
          row[myId] = v.myKeys[k] & 31;
          row[enemyId] = ((k === 0 && fireId === enemyId) ? (primaryKey | KEY.FIRE) : primaryKey) & 31;
          if (teamInfo) {
            if (teamInfo.otherEnemyId != null) row[teamInfo.otherEnemyId] = ((k === 0 && fireId === teamInfo.otherEnemyId) ? (teamInfo.otherKey | KEY.FIRE) : teamInfo.otherKey) & 31;
            if (teamInfo.tmId != null) row[teamInfo.tmId] = teamInfo.tmKey & 31;
          }
          rows.push(row);
        }
        plans.push(rows);
        meta.push({ v, scenario: fireId === -1 ? 'base' : (fireId === enemyId ? 'fire' : 'fireO') });
      }
    }
    const res = this.sim.probe(obs, plans, -1);
    const per = new Map();
    const enemyIds = teamInfo && teamInfo.enemyIds ? teamInfo.enemyIds : [enemyId];
    for (let i = 0; i < plans.length; i++) {
      const m = meta[i];
      if (!per.has(m.v.tail)) per.set(m.v.tail, { tail: m.v.tail, myKeys: m.v.myKeys, killBase: null, killFire: null, killId: enemyId, deathBase: null, deathFire: null, deathO: null, friendly: null });
      const x = per.get(m.v.tail);
      const hits = (res[i] && res[i].hits) || [];
      let kill = null, death = null, friendly = null;
      for (const h of hits) {
        if (h.owner === myId && enemyIds.indexOf(h.victim) >= 0) {
          if (kill == null || h.tick < kill) { kill = h.tick; x.killId = h.victim; }
        } else if (teamInfo && teamInfo.tmId != null && h.owner === myId && h.victim === teamInfo.tmId) {
          friendly = friendly == null ? h.tick : Math.min(friendly, h.tick);
        }
        if (h.victim === myId) death = death == null ? h.tick : Math.min(death, h.tick);
      }
      if (friendly != null) x.friendly = x.friendly == null ? friendly : Math.min(x.friendly, friendly);
      if (m.scenario === 'base') { x.killBase = kill; x.deathBase = death; }
      else if (m.scenario === 'fire') { x.killFire = kill; x.deathFire = death; }
      else { x.killFire = x.killFire == null ? kill : (kill == null ? x.killFire : Math.min(kill, x.killFire)); x.deathO = x.deathO == null ? death : (death == null ? x.deathO : Math.min(death, x.deathO)); }
    }
    let best = null;
    const prefByTail = { FL2: 6, FR2: 6, L2F: 5, R2F: 5, IDLE: 2, BACK: 1 };
    for (const x of per.values()) {
      const kill = x.killBase != null ? x.killBase : x.killFire;
      const deaths = [x.deathBase, x.deathFire, x.deathO].filter(z => z != null);
      const death = deaths.length ? Math.min(...deaths) : null;
      let score, safe;
      if (x.friendly != null) continue; // never fire through a teammate
      if (kill != null && death == null) { score = 1000000 - kill * 10; safe = true; }
      else if (kill != null && death >= kill) { score = 300000 - kill * 10; safe = false; }
      else if (kill != null) { score = 100000 - kill * 10; safe = false; }
      else continue;
      score += prefByTail[x.tail] || 0;
      if (!best || score > best.score) best = { ...x, kill, death, score, safe };
    }
    if (!best) return null;
    return { best };
  }

  snapshot(obs, enemies) {
    const byId = {};
    // 2v2 needs teammate / other-enemy motion keys too, so snapshot every tank.
    // Alive-only keeps prev-state identical to exp_move's alive-enemy snapshot in 1v1
    // (a dead tank's stale pose never feeds inferEnemyKey).
    const src = (obs.tanks && obs.tanks.length) ? obs.tanks : (enemies || []);
    for (const e of src) if (e.alive !== false) byId[e.id] = { x: e.x, y: e.y, angle: e.angle, alive: e.alive };
    return { tick: obs.tick, tankById: byId };
  }

  finish(obs, action, thought) {
    const res = {
      round: obs.round, tick: obs.tick,
      forward: !!action.forward, backward: !!action.backward,
      left: !!action.left, right: !!action.right, fire: !!(action.fire || this.forceFire),
      thought: (thought || '').slice(0, 8),
    };
    if (this.sayFn) {
      try {
        const s = this.sayFn(obs, action, res);
        if (s) res.say = String(s).slice(0, 64);
      } catch (e) { /* ignore */ }
    }
    return res;
  }

  // ---------- shot search (geometric, wall-only trace + predicted enemy trajectories) ----------
  findShot(obs, maze, me, target, hyps, hypKeys, primaryKey, trajs, maxTArg, tmTank) {
    const S = maze.S;
    const v = BULLET_SPEED * S / 50;
    const maxT = maxTArg || AIM_HORIZON;
    const latched = !!me.trigger_latched;
    const meHit = (px, py, angle) => tankHitTest(S, me.x, me.y, angle, px, py, 0);
    const cands = [{ t: 0, angle: normDeg(me.angle), turnKey: 0 }];
    const stationary = (primaryKey & (KEY.F | KEY.B)) === 0;
    const spawnWindow = obs.tick <= 12 && primaryKey === 0;
    const tMax = spawnWindow ? 18 : 12;
    for (let t = 1; t <= tMax; t++) {
      for (const dir of [-1, 1]) {
        let a = me.angle;
        for (let j = 0; j < t; j++) { a += 10 * dir; a = Math.round(a / 10) * 10; }
        cands.push({ t, angle: normDeg(a), turnKey: dir < 0 ? KEY.L : KEY.R });
      }
    }
    let best = null;
    const candDbg = [];
    for (const c of cands) {
      if (c.t === 0 && latched) continue;
      const fireT = c.t;
      const mMax = maxT - fireT - 1;
      if (mMax < 1) continue;
      const a = c.angle * DEG;
      const mx = me.x + 0.28125 * S * Math.sin(a);
      const my = me.y - 0.28125 * S * Math.cos(a);
      const vx = v * Math.sin(a), vy = -v * Math.cos(a);
      const tr = this.sim.trace(obs, mx, my, vx, vy, mMax, -1);
      if (!tr || !tr.points) continue;
      const pts = tr.points;
      const have = fillSamples(pts, v, mMax);
      const mLim = Math.min(mMax, have - 1);
      if (mLim < 1) continue;
      // primary hypothesis first: if it misses, the candidate is rejected anyway
      const traj0 = trajs[0];
      let primaryHit = null;
      for (let m = 1; m <= mLim; m++) {
        const T = fireT + 1 + m;
        if (T > maxT) break;
        const e = traj0[T - 1];
        if (!e || !e.alive) break;
        if (tankHitTest(S, e.x, e.y, e.angle, BX[m], BY[m], 0)) { primaryHit = m; break; }
      }
      if (primaryHit == null) continue;
      // self-hit risk before reaching the target
      let selfRisk = false;
      for (let m = 2; m <= primaryHit; m++) {
        if (meHit(BX[m], BY[m], c.angle)) { selfRisk = true; break; }
      }
      if (selfRisk) continue;
      // 2v2 geometric pre-filter: reject candidates whose bullet passes through the
      // teammate's current pose early in flight. The authoritative friendly-fire check is
      // the aim probe (evalAimPlan), which simulates all tanks with inferred keys.
      if (tmTank) {
        let tmRisk = false;
        const lim = Math.min(primaryHit, 6);
        for (let m = 1; m <= lim; m++) {
          if (tankHitTest(S, tmTank.x, tmTank.y, tmTank.angle, BX[m], BY[m], 0.02 * S)) { tmRisk = true; break; }
        }
        if (tmRisk) continue;
      }
      const hitOf = {};
      hitOf[hypKeys[0]] = primaryHit;
      let minMissSelf = Infinity;
      for (let h = 1; h < hyps.length; h++) {
        const traj = trajs[h];
        let hit = null;
        for (let m = 1; m <= mLim; m++) {
          const T = fireT + 1 + m;
          if (T > maxT) break;
          const e = traj[T - 1];
          if (!e || !e.alive) break;
          if (tankHitTest(S, e.x, e.y, e.angle, BX[m], BY[m], 0)) { hit = m; break; }
        }
        hitOf[hypKeys[h]] = hit;
        if (hit == null) {
          const lim = Math.min(mLim, 34);
          for (let m = 2; m <= lim; m++) {
            if (meHit(BX[m], BY[m], c.angle)) { if (m < minMissSelf) minMissSelf = m; break; }
          }
        }
      }
      const hitAbs = fireT + 1 + primaryHit;
      let nHit = 0;
      for (const k in hitOf) if (hitOf[k] != null) nHit++;
      const hitF = hitOf[KEY.F] != null;
      const hitIdle = hitOf[0] != null;
      const hitB = hitOf[KEY.B] != null;
      const hitR = hitOf[KEY.R] != null;
      const hitL = hitOf[KEY.L] != null;
      let ok = false;
      if (spawnWindow) {
        if (nHit >= 2 && hitAbs <= 28) ok = true;
      } else if (stationary) {
        if (hitAbs <= 8 && nHit >= 2) ok = true;
        else if (hitAbs <= 12 && nHit >= 2) ok = true;
        else if (hitAbs <= 16 && nHit >= 3) ok = true;
        else if (hitAbs <= 26 && nHit >= 3 && hitIdle && (hitR || hitL) && (primaryKey === KEY.R || primaryKey === KEY.L)) ok = true;
      } else {
        if (hitAbs <= 8 && nHit >= 1) ok = true;
        else if (hitAbs <= 18 && nHit >= 2) ok = true;
      }
      let score = -hitAbs * 50 - c.t * 70 + nHit * 80;
      if (hitF) score += 140;
      if (hitIdle) score += 100;
      if (minMissSelf < 20) score -= 300;
      candDbg.push({ t: c.t, a: Math.round(c.angle), h: hitAbs, n: nHit, s: score, ok });
      if (!ok) continue;
      if (!best || score > best.score) {
        best = { score, t: c.t, angle: c.angle, turnKey: c.turnKey, hitTicks: hypKeys.map(kk => hitOf[kk]), nHit, primaryHitM: primaryHit };
      }
    }
    candDbg.sort((x, y) => y.s - x.s);
    this.lastAimDebug = candDbg.slice(0, 6).map(c => `t${c.t}a${c.a}h${c.h}n${c.n}s${Math.round(c.s)}${c.ok ? '' : 'x'}`).join(' ');
    return best;
  }
}

module.exports = { Brain, bitsToKeys };
