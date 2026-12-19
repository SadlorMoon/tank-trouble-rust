'use strict';
// Item / equipment policies for Tide: all 9 opening items + equipment + crate seeking.
// Interface with brain.js (see decide()):
//   items.active(obs, me)                      -> bool
//   items.control(obs, me, maze, brain, enemies, teammates) -> null | {
//       override: true, action: {forward,...}, thought, name }   full tick takeover
//       override: false, goalCell: [c,r], thought, name }         influence nav only (crate)
//       override: false, fire: true, thought, name }              brain plays, item ORs fire this tick (frag detonate)
//   items.hazards / items.blockedCells / items.inDanger(me)  -> consumed by brain's movement safety hooks
const { DEG, angleDiff, normDeg, tankHitTest } = require('./geom.js');
const { KEY } = require('./simwrap.js');

function wrap180(a) { a = ((a % 360) + 360) % 360; return a > 180 ? a - 360 : a; }
function bearingTo(x, y, tx, ty) { return Math.atan2(tx - x, -(ty - y)) * 180 / Math.PI; }
function muzzleOf(me, S) {
  const a = me.angle * DEG;
  return { x: me.x + 0.28125 * S * Math.sin(a), y: me.y - 0.28125 * S * Math.cos(a) };
}
function dist(a, b) { return Math.hypot(a.x - b.x, a.y - b.y); }
function turnBits(cur, target) {
  const d = wrap180(target - cur);
  if (d > 5) return { left: false, right: true, diff: d };
  if (d < -5) return { left: true, right: false, diff: d };
  return { left: false, right: false, diff: d };
}
function angSteps(cur, target) { return Math.round(Math.abs(wrap180(target - cur)) / 10); }
const IDLE = {};

// ---------------- laser geometry (560 units, 8 ticks, multi-bounce) ----------------
function rayWall(maze, x, y, dx, dy, maxT) {
  const rects = maze.rects;
  let bestT = maxT, nx = 0, ny = 0, hit = false;
  for (let i = 0; i < rects.length; i++) {
    const r = rects[i];
    let tmin = 0, tmax = bestT, axis = -1;
    if (Math.abs(dx) < 1e-12) { if (x < r.x1 || x > r.x2) continue; }
    else {
      let t1 = (r.x1 - x) / dx, t2 = (r.x2 - x) / dx;
      if (t1 > t2) { const tmp = t1; t1 = t2; t2 = tmp; }
      if (t1 > tmin) { tmin = t1; axis = 0; }
      if (t2 < tmax) tmax = t2;
      if (tmin > tmax) continue;
    }
    if (Math.abs(dy) < 1e-12) { if (y < r.y1 || y > r.y2) continue; }
    else {
      let t1 = (r.y1 - y) / dy, t2 = (r.y2 - y) / dy;
      if (t1 > t2) { const tmp = t1; t1 = t2; t2 = tmp; }
      if (t1 > tmin) { tmin = t1; axis = 1; }
      if (t2 < tmax) tmax = t2;
      if (tmin > tmax) continue;
    }
    if (tmin > 1e-6 && tmin < bestT && axis >= 0) { bestT = tmin; nx = axis === 0 ? 1 : 0; ny = axis === 1 ? 1 : 0; hit = true; }
  }
  return { t: bestT, nx, ny, hit };
}
// Polyline of a laser shot from (x,y) along angleDeg (560 units max). pts: [{x,y,d}] with d = path distance (units).
function laserPath(maze, x, y, angleDeg, maxLen) {
  if (maxLen == null) maxLen = 560;
  const pts = [{ x, y, d: 0 }];
  let px = x, py = y, d = 0, guard = 0;
  let dx = Math.sin(angleDeg * DEG), dy = -Math.cos(angleDeg * DEG);
  while (d < maxLen - 1e-6 && guard++ < 32) {
    const r = rayWall(maze, px, py, dx, dy, maxLen - d);
    px += dx * r.t; py += dy * r.t; d += r.t;
    pts.push({ x: px, y: py, d });
    if (!r.hit || d >= maxLen - 1e-6) break;
    if (r.nx) dx = -dx;
    if (r.ny) dy = -dy;
    px += dx * 0.02; py += dy * 0.02;
  }
  return { pts, total: d };
}
// First hit distances of each tank along a laser path. Returns {byId:{id:dist}, order:[{id,dist}] sorted}.
function laserHits(maze, S, path, tanks, skipDist) {
  const pts = path.pts;
  const res = {};
  for (const tk of tanks) {
    if (!tk || !tk.alive) continue;
    let found = null;
    for (let i = 1; i < pts.length && found == null; i++) {
      const a = pts[i - 1], b = pts[i];
      const seg = b.d - a.d;
      if (seg < 1e-9) continue;
      const n = Math.max(1, Math.ceil(seg));
      for (let k = 1; k <= n; k++) {
        const d = a.d + seg * k / n;
        if (d < skipDist) continue;
        const f = (d - a.d) / seg;
        const px = a.x + (b.x - a.x) * f, py = a.y + (b.y - a.y) * f;
        if (tankHitTest(S, tk.x, tk.y, tk.angle, px, py, 0)) { found = d; break; }
      }
    }
    if (found != null) res[tk.id] = found;
  }
  return res;
}

function enemyBear(me, enemy, S) { return bearingTo(me.x, me.y, enemy.x, enemy.y); }

class Items {
  active(obs, me) { return true; }

  constructor(brain) {
    this.brain = brain;
    this.reset();
  }

  reset() {
    this.round = null;
    this.roundStart = 0;
    this.tick = 0;
    this.mineMap = new Map();
    this.hazards = [];
    this.blockedCells = new Set();
    this.prevEnemy = null;
    this.enemyVel = { x: 0, y: 0 };
    this.enemyKey = 0;
    this.enemySpeed = 0;
    this.toro = null;
    this.gatStarted = false;
    this.gatHold = false;
    this.remoteFiredTick = -999;
    this.fragFiredAt = null;
    this.lastBearing = null;
    this.crateChoice = null;
    this.debug = '';
  }

  // ---------------- per-tick bookkeeping ----------------
  update(obs, me, maze, brain, enemies) {
    const S = maze.S;
    const tick = obs.tick;
    const enemy = enemies[0] || null;
    // enemy motion model (for leading / prediction)
    if (enemy) {
      if (this.prevEnemy && this.prevEnemy.tick < tick) {
        const dt = tick - this.prevEnemy.tick;
        const vx = (enemy.x - this.prevEnemy.x) / dt, vy = (enemy.y - this.prevEnemy.y) / dt;
        // smooth a little
        this.enemyVel.x = this.enemyVel.x * 0.4 + vx * 0.6;
        this.enemyVel.y = this.enemyVel.y * 0.4 + vy * 0.6;
        this.enemySpeed = Math.hypot(this.enemyVel.x, this.enemyVel.y);
        if (this.prevEnemy.angle != null) {
          this.enemyKey = brain.inferEnemyKey({ x: this.prevEnemy.x, y: this.prevEnemy.y, angle: this.prevEnemy.angle, alive: true }, enemy, S);
        }
      } else {
        this.enemyVel.x = 0; this.enemyVel.y = 0; this.enemySpeed = 0; this.enemyKey = 0;
      }
      this.prevEnemy = { tick, x: enemy.x, y: enemy.y, angle: enemy.angle, weapon: enemy.weapon, equipment: enemy.equipment, locked: !!enemy.control_locked };
    } else {
      this.enemyVel.x = 0; this.enemyVel.y = 0; this.enemySpeed = 0; this.enemyKey = 0;
      this.prevEnemy = null;
    }
    if (this.enemySpeed < 0.004 * S) { this.enemySpeed = 0; this.enemyVel.x = 0; this.enemyVel.y = 0; }

    // mines memory from events + obs.mines
    for (const ev of obs.events || []) {
      if (ev.kind === 'mine_settled') this.addMine(ev.x, ev.y, ev.owner, tick);
      else if (ev.kind === 'mine_armed') this.armMine(ev.x, ev.y, ev.owner, tick);
      else if (ev.kind === 'detonated' && ev.weapon === 'mine') this.dropMine(ev.x, ev.y);
    }
    const seen = new Set();
    for (const m of obs.mines || []) {
      const key = this.mineKey(m.x, m.y);
      seen.add(key);
      let h = this.mineMap.get(key);
      if (!h) { h = { x: m.x, y: m.y, owner: m.owner, settled: !!m.settled, deadly: false, hidden: false, armed: false, armedAt: null, lastSeen: tick }; this.mineMap.set(key, h); }
      h.x = m.x; h.y = m.y; h.lastSeen = tick; h.settled = !!m.settled;
      if (m.deadly_delay != null && m.deadly_delay <= 0) h.deadly = true;
      if (m.armed) { if (!h.armed) { h.armed = true; h.armedAt = tick; } }
    }
    for (const [k, h] of this.mineMap) {
      if (h.armed) { if (tick > h.armedAt + 9) this.mineMap.delete(k); }
      else if (!seen.has(k) && h.settled) { h.hidden = true; h.deadly = true; }
    }

    // hazards for movement safety
    const hz = [];
    const blocked = new Set();
    for (const h of this.mineMap.values()) {
      if (h.armed) {
        if (tick - h.armedAt <= 8) {
          hz.push({ x: h.x, y: h.y, r: 2.7 * S, kind: 'mine_armed' });
          for (let c = 0; c < maze.W; c++) for (let r = 0; r < maze.H; r++) {
            const cc = maze.center(c, r);
            if (Math.hypot(cc.x - h.x, cc.y - h.y) < 2.0 * S) blocked.add(c + ',' + r);
          }
        }
      } else {
        hz.push({ x: h.x, y: h.y, r: 0.5 * S, kind: 'mine' });
        for (let c = 0; c < maze.W; c++) for (let r = 0; r < maze.H; r++) {
          const cc = maze.center(c, r);
          if (Math.hypot(cc.x - h.x, cc.y - h.y) < 0.55 * S) blocked.add(c + ',' + r);
        }
      }
    }
    // frag projectiles (ours and enemy): sample next ~8 ticks along velocity as moving hazards
    const projs = obs.projectiles || [];
    for (const p of projs) {
      if (p.kind === 'frag') {
        const vx = p.vx || 0, vy = p.vy || 0;
        if (p.owner === me.id || Math.hypot(p.x - me.x, p.y - me.y) < 2.2 * S) {
          for (let k = 0; k < 8; k++) hz.push({ x: p.x + vx * k, y: p.y + vy * k, r: 0.42 * S, kind: 'frag' });
        }
      } else if (p.kind === 'remote') {
        // enemy remote missile: sample its next ticks along velocity as a moving hazard
        const vx = p.vx || 0, vy = p.vy || 0;
        if (p.owner !== me.id && (p.x - me.x) * (p.x - me.x) + (p.y - me.y) * (p.y - me.y) < (3.5 * S) * (3.5 * S)) {
          for (let k = 0; k < 7; k++) hz.push({ x: p.x + vx * k, y: p.y + vy * k, r: 0.45 * S, kind: 'remote' });
        }
      } else if (p.kind === 'homing') {
        if (p.locked && p.target === me.id) {
          hz.push({ x: p.x, y: p.y, r: 1.3 * S, kind: 'homing' });
        } else if (!p.locked && p.ticks_left != null && p.ticks_left <= 212) {
          hz.push({ x: p.x, y: p.y, r: 1.7 * S, kind: 'homing_arm' });
        }
      }
    }
    // enemy death ray (charging/firing): avoid the beam line.
    // During charge the hidden aim-assist bends the beam toward the target (us), so use origin->me;
    // during firing the published origin->end is exact.
    for (const d of obs.death_rays || []) {
      if (d.owner === me.id) continue;
      const ox = d.origin[0], oy = d.origin[1];
      const ang = d.phase === 'firing' ? bearingTo(ox, oy, d.end[0], d.end[1]) : bearingTo(ox, oy, me.x, me.y);
      const dx = Math.sin(ang * DEG), dy = -Math.cos(ang * DEG);
      const len = d.phase === 'firing' ? Math.hypot(d.end[0] - ox, d.end[1] - oy) : 650 * S / 50;
      for (let r = 0; r <= len; r += 0.4 * S) {
        hz.push({ x: ox + dx * r, y: oy + dy * r, r: 0.42 * S, kind: 'dr' });
      }
    }
    // enemy el_toro charging/running: it will charge straight along its current angle for ~2.9S
    for (const eq of obs.equipment || []) {
      if (eq.owner === me.id || eq.kind !== 'el_toro') continue;
      if (eq.phase !== 'charge' && eq.phase !== 'running') continue;
      const t = obs.tanks.find(tt => tt.id === eq.owner);
      if (!t) continue;
      const dx = Math.sin(t.angle * DEG), dy = -Math.cos(t.angle * DEG);
      const reach = (eq.phase === 'charge' ? 2.9 : 1.9) * S;
      for (let r = 0.3 * S; r <= reach; r += 0.4 * S) hz.push({ x: t.x + dx * r, y: t.y + dy * r, r: 0.38 * S, kind: 'toro' });
    }
    // enemy laser: aimer preview (first 200 units) + active beam points
    for (const a of obs.aimers || []) {
      if (a.owner === me.id || !a.points || a.points.length < 2) continue;
      this.samplePolyHazards(hz, a.points, 0.35 * S, 0.42 * S, 'aimer');
    }
    for (const l of obs.lasers || []) {
      if (l.owner === me.id || !l.points || l.points.length < 2) continue;
      this.samplePolyHazards(hz, l.points, 0.9 * S, 0.45 * S, 'laser');
    }
    this.hazards = hz;
    this.blockedCells = blocked;
    this.S = S;
  }

  samplePolyHazards(hz, pts, step, r, kind) {
    let acc = step;
    for (let i = 1; i < pts.length; i++) {
      const ax = pts[i - 1][0], ay = pts[i - 1][1], bx = pts[i][0], by = pts[i][1];
      const seg = Math.hypot(bx - ax, by - ay);
      if (seg < 1e-9) continue;
      let d = acc;
      while (d < seg) { hz.push({ x: ax + (bx - ax) * d / seg, y: ay + (by - ay) * d / seg, r, kind }); d += step; }
      acc = d - seg;
    }
  }

  inDanger(me) {
    const hz = this.hazards;
    if (!hz || !hz.length) return false;
    for (let i = 0; i < hz.length; i++) {
      const h = hz[i];
      const dx = me.x - h.x, dy = me.y - h.y;
      const rr = h.r + 0.12 * (this.S || 50);
      if (dx * dx + dy * dy < rr * rr) return true;
    }
    return false;
  }

  mineKey(x, y) { const S = this.S || 50; return Math.round(x / S * 2) + ':' + Math.round(y / S * 2); }
  addMine(x, y, owner, tick) {
    const key = this.mineKey(x, y);
    let h = this.mineMap.get(key);
    if (!h) { h = { x, y, owner, settled: true, deadly: false, hidden: false, armed: false, armedAt: null, lastSeen: tick }; this.mineMap.set(key, h); }
    else { h.x = x; h.y = y; h.settled = true; h.lastSeen = tick; }
  }
  armMine(x, y, owner, tick) {
    const S = this.S || 50;
    // match nearest hazard of this owner
    let best = null, bd = 1.4 * S;
    for (const h of this.mineMap.values()) {
      if (h.owner !== owner) continue;
      const d = Math.hypot(h.x - x, h.y - y);
      if (d < bd) { bd = d; best = h; }
    }
    if (!best) { best = { x, y, owner, settled: true, deadly: true, hidden: false, armed: false, armedAt: null, lastSeen: tick }; this.mineMap.set(this.mineKey(x, y), best); }
    best.armed = true; best.armedAt = tick; best.deadly = true; best.x = x; best.y = y;
  }
  dropMine(x, y) {
    const S = this.S || 50;
    let bestKey = null, bd = 1.4 * S;
    for (const [k, h] of this.mineMap) {
      const d = Math.hypot(h.x - x, h.y - y);
      if (d < bd) { bd = d; bestKey = k; }
    }
    if (bestKey != null) this.mineMap.delete(bestKey);
  }

  // enemy predicted position `dt` ticks ahead
  predictEnemy(enemy, dt, S) {
    const cap = 0.085 * S * dt;
    let vx = this.enemyVel.x, vy = this.enemyVel.y;
    const sp = Math.hypot(vx, vy);
    if (sp > 0.085 * S) { vx *= 0.085 * S / sp; vy *= 0.085 * S / sp; }
    return { x: enemy.x + vx * dt, y: enemy.y + vy * dt };
  }

  // ---------------- main entry ----------------
  control(obs, me, maze, brain, enemies, teammates) {
    if (this.round !== obs.round) { const r = obs.round; this.reset(); this.round = r; }
    const tick = obs.tick;
    if (tick === 0) { this.reset(); this.round = obs.round; }
    this.tick = tick;
    const S = maze.S;
    this.update(obs, me, maze, brain, enemies);
    const enemy = enemies[0] || null;
    const allDead = !enemy || obs.phase === 'aftermath' || obs.phase !== 'playing';

    if (allDead || !me.alive) {
      this.gatHold = false;
      if (!me.alive) return null;
      return this.aftermath(obs, me, maze, brain, S);
    }

    // frag in flight: while it is still near us, reverse so it does not touch our own barrel; once it is
    // away, let the brain navigate/dodge (the frag is a moving hazard) and only press fire (2nd rising
    // edge) to detonate when it is close to the enemy AND far enough from us (fragments reach ~2.3S).
    if (me.my_frag) {
      if (this.fragFiredAt != null && tick - this.fragFiredAt <= 2) {
        return { override: true, action: { backward: true }, thought: '破片退', name: 'frag_back' };
      }
      const f = me.my_frag;
      const dEf = Math.hypot(f.x - enemy.x, f.y - enemy.y);
      const dSf = Math.hypot(f.x - me.x, f.y - me.y);
      // detonate as soon as the frag is far enough that the fragments (~2.3S reach) cannot hit us;
      // the blast still catches the enemy if it is near the frag. This also recovers the bullet weapon.
      if (f.can_detonate && dSf >= 2.6 * S && !me.trigger_latched) {
        return { override: false, fire: true, thought: '引爆', name: 'frag_det' };
      }
      // While the frag is still in flight (weapon still 'frag'), back away from the enemy so the blast
      // (fragments reach ~2.3S) cannot reach us; never re-press fire (that would detonate at once).
      if (me.weapon === 'frag') {
        const b = enemyBear(me, enemy, S);
        const diff = wrap180(b - me.angle);
        if (Math.abs(diff) <= 100) return { override: true, action: { backward: true }, thought: '破片退', name: 'frag_back' };
        return { override: true, action: { forward: true }, thought: '破片退', name: 'frag_back' };
      }
      return { override: false, thought: '破片飞', name: 'frag_wait' };
    }
    // remote missile in flight: steer it
    if (me.my_rc_missile) return this.steerRemote(obs, me, maze, brain, enemy, S);
    // death ray / laser active lock
    if (me.my_death_ray) return { override: true, action: IDLE, thought: '死光', name: 'dr_lock' };
    if (me.control_locked && me.weapon === 'laser') return { override: true, action: IDLE, thought: '激光', name: 'laser_lock' };
    if (me.control_locked && me.weapon === 'remote') return { override: true, action: IDLE, thought: '遥控', name: 'remote_lock' };

    // el_toro equipment: charge/run lock handled via equipment phase
    if (me.equipment && me.equipment.kind === 'el_toro') {
      const ph = me.equipment.phase;
      if (ph === 'charge' || ph === 'running') { this.gatHold = false; return { override: true, action: IDLE, thought: '冲锋', name: 'toro' }; }
      return this.controlElToro(obs, me, maze, brain, enemy, S);
    }

    if (me.weapon === 'laser') return this.controlLaser(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'frag') return this.controlFrag(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'gatling') return this.controlGatling(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'homing') return this.controlHoming(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'remote') return this.controlRemote(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'death_ray') return this.controlDeathRay(obs, me, maze, brain, enemy, S);
    if (me.weapon === 'mine' && me.mines_left > 0) return this.controlMine(obs, me, maze, brain, enemy, S);

    // weapon bullet (possibly with shield / frag in flight / crates)
    if (me.my_frag) {
      const d = this.fragDetonate(obs, me, maze, enemy, S);
      if (d) return d;
    }
    const g = this.crateGoal(obs, me, maze, brain, enemy, S);
    if (g) return { override: false, goalCell: g, name: 'crate', thought: '抢箱' };
    return null;
  }

  // ---------------- aftermath (enemy dead): survive 74 ticks ----------------
  aftermath(obs, me, maze, brain, S) {
    if (me.my_rc_missile) return this.steerRemote(obs, me, maze, brain, null, S);
    if (me.my_frag && !me.trigger_latched && me.my_frag.can_detonate) {
      const dS = Math.hypot(me.my_frag.x - me.x, me.my_frag.y - me.y);
      if (dS > 2.6 * S) return { override: true, action: { fire: true }, thought: '引爆', name: 'frag_end' };
    }
    if (me.equipment && me.equipment.kind === 'el_toro') return { override: true, action: IDLE, thought: '收', name: 'toro_end' };
    return null; // brain.dodgeOnly
  }

  // ---------------- LASER ----------------
  controlLaser(obs, me, maze, brain, enemy, S) {
    const tk = me.angle;
    const tanks = [me, enemy];
    const skip = 0.08 * S;
    const pathNow = laserPath(maze, muzzleOf(me, S).x, muzzleOf(me, S).y, tk, 560);
    const hNow = laserHits(maze, S, pathNow, tanks, skip);
    const selfD = hNow[me.id];
    const enemyD = hNow[enemy.id];
    if (enemyD != null && (selfD == null || enemyD < selfD - 0.3 * S)) {
      return { override: true, action: { fire: true }, thought: '激光', name: 'laser' };
    }
    // search best reachable angle from current position
    const mz = muzzleOf(me, S);
    const dE = dist(me, enemy);
    let best = null;
    for (let a = 0; a < 360; a += 10) {
      const k = angSteps(tk, a);
      if (k > 16) continue;
      const d0 = wrap180(a - tk);
      const dir = d0 >= 0 ? 1 : -1;
      // candidate angle after k turns in that direction; compare both directions
      for (const dr of [1, -1]) {
        const kk = Math.round(Math.abs(wrap180(a - tk)) / 10);
        if (kk > 16) continue;
        // after turning toward a via dr, final angle is a (multiples of 10)
        const path = laserPath(maze, mz.x, mz.y, a, 560);
        const h = laserHits(maze, S, path, tanks, skip);
        const sd = h[me.id], ed = h[enemy.id];
        if (ed == null) continue;
        if (sd != null && sd < ed) continue; // self-hit before enemy
        if (sd != null && sd < ed + 0.5 * S) continue;
        // prefer short enemy distance, short turn time
        const score = kk * 4 + ed / (1.2 * S) + (sd != null ? 8 : 0);
        if (!best || score < best.score) best = { score, a, k: kk, dir: dr };
      }
    }
    if (best) {
      const d0 = wrap180(best.a - tk);
      if (Math.abs(d0) <= 5) {
        // reached hitting angle but current preview missed (should not happen) -> nudge
        return { override: true, action: {}, thought: '激光', name: 'laser_wait' };
      }
      return { override: true, action: d0 > 0 ? { right: true } : { left: true }, thought: '激光瞄', name: 'laser_aim' };
    }
    // no hitting angle from here: close distance / let brain move & dodge
    if (dE > 2.2 * S) return { override: false, thought: '激光近', name: 'laser_nav' };
    // rotate to face enemy to change geometry
    const b = bearingTo(me.x, me.y, enemy.x, enemy.y);
    return { override: true, action: turnBits(me.angle, Math.round(b / 10) * 10), thought: '激光转', name: 'laser_turn' };
  }

  // ---------------- DEATH RAY ----------------
  // Empirical facts: the beam ignores interior walls (clipped only by the outer boundary), has a small
  // hidden aim-assist that bends it toward the target within ~+-10 deg, and kills on the first firing
  // tick (press + 16). So: turn to face the enemy as fast as possible and press as soon as |diff| <= 11;
  // the enemy acts only from tick 15, so our beam usually fires well before Laika's.
  controlDeathRay(obs, me, maze, brain, enemy, S) {
    // Do not lock ourselves into a 15-tick charge while an enemy bullet is about to hit us
    // (we cannot move during charge/fire): let the brain dodge first, then press.
    let threat = { minHit: Infinity };
    try { threat = brain.bulletThreat(obs, maze, me, obs.my_id); } catch (e) { /* ignore */ }
    if (threat.minHit <= 16) return { override: false, thought: '避弹', name: 'dr_dodge' };
    const bearing = bearingTo(me.x, me.y, enemy.x, enemy.y);
    const diff = wrap180(bearing - me.angle);
    if (Math.abs(diff) <= 11 && !me.trigger_latched) {
      return { override: true, action: { fire: true }, thought: '死光', name: 'dr' };
    }
    const action = {};
    if (diff > 5) action.right = true; else if (diff < -5) action.left = true;
    return { override: true, action, thought: '死光瞄', name: 'dr_aim' };
  }

  // ---------------- REMOTE ----------------
  steerRemote(obs, me, maze, brain, enemy, S) {
    const m = me.my_rc_missile;
    if (!m) return null;
    let desired;
    if (enemy) {
      const dt = 1.5;
      const tx = enemy.x + this.enemyVel.x * dt, ty = enemy.y + this.enemyVel.y * dt;
      // pick the enemy position as target from the missile's *command angle*; pure pursuit
      desired = bearingTo(m.x, m.y, tx, ty);
      const dSelf = Math.hypot(m.x - me.x, m.y - me.y);
      const dEn = Math.hypot(enemy.x - m.x, enemy.y - m.y);
      // Self-hit guard: in 1v1 the enemy tank can be right next to us (tanks overlap); a missile
      // chasing the enemy can clip our own hull first. Predict the next few ticks of the missile
      // and steer outward whenever it would hit us, or when both tanks are very close.
      let selfHit = false;
      try {
        const sp = 4.5 * S / 50;
        const sa = Math.sin(m.angle * DEG), ca = Math.cos(m.angle * DEG);
        for (let k = 1; k <= 4; k++) {
          const px = m.x + sa * sp * k, py = m.y - ca * sp * k;
          if (tankHitTest(S, me.x, me.y, me.angle, px, py, 0.14 * S)) { selfHit = true; break; }
        }
      } catch (e) { /* ignore */ }
      if (selfHit || (dSelf < 1.15 * S && dSelf < dEn + 0.45 * S)) {
        // too close to self: steer away from our hull
        desired = bearingTo(me.x, me.y, m.x, m.y);
      }
    } else {
      desired = bearingTo(me.x, me.y, m.x, m.y);
    }
    const diff = wrap180(desired - m.angle);
    const action = {};
    if (diff > 4) action.right = true; else if (diff < -4) action.left = true;
    return { override: true, action, thought: '遥控', name: 'remote' };
  }

  controlRemote(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    if (me.my_rc_missile) return this.steerRemote(obs, me, maze, brain, enemy, S);
    const dE = dist(me, enemy);
    const bearing = enemyBear(me, enemy, S);
    const diff = wrap180(bearing - me.angle);
    const mz = muzzleOf(me, S);
    const los = maze.losClear(mz.x, mz.y, enemy.x, enemy.y, 0.08 * S);
    const eLocked = !!enemy.control_locked;
    const eToro = enemy.equipment && enemy.equipment.kind === 'el_toro' && enemy.equipment.phase !== 'ready';
    const frozen = tick < 15;
    // enemy laser (charging or firing) is public via aimers/lasers; while it is live our tank must keep
    // dodging (brains's hazard probe) because firing remote locks us in place.
    const enemyLaser = enemy.weapon === 'laser' || (obs.aimers || []).some(a => a.owner === enemy.id) || (obs.lasers || []).some(l => l.owner === enemy.id);
    // enemy death ray (charging/firing): it is a fixed global beam; firing remote would lock us in place.
    // Keep moving off the beam with normal brain dodging; fire remote once the beam is over.
    const enemyDR = enemy.weapon === 'death_ray' || (obs.death_rays || []).some(d => d.owner === enemy.id);
    if (enemyDR) return { override: false, thought: '避死光', name: 'remote_wait' };
    // Fire early: remote is our only ranged kill; the missile steers (15 deg/tick) and bounces, so an
    // aligned shot with a clear line is worth taking at any practical distance (except vs enemy laser,
    // which is instant: only point-blank race; enemy death ray already handled above).
    let want = false;
    if (los && Math.abs(diff) <= 14) {
      if (enemyLaser) want = dE <= 1.8 * S;
      else want = dE <= 9.0 * S;
    }
    if (want && !me.trigger_latched) return { override: true, action: { fire: true }, thought: '遥控', name: 'remote' };
    if (los && Math.abs(diff) <= 34) {
      // clear line: turn in place to align; only creep forward when already aligned
      const action = {};
      if (diff > 4) action.right = true; else if (diff < -4) action.left = true;
      if (Math.abs(diff) <= 10 && dE > 2.4 * S) action.forward = true;
      return { override: true, action, thought: '遥控瞄', name: 'remote_aim' };
    }
    // no clear line: hand over to the brain's BFS navigation + hazard dodge (which also avoids enemy
    // remote/homing missiles); it will come back here as soon as the line is clear.
    return { override: false, thought: '遥控近', name: 'remote_nav' };
  }

  // ---------------- HOMING ----------------
  controlHoming(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    const dE = dist(me, enemy);
    const frozen = tick < 15;
    // aim at where the enemy will be when the missile arrives (straight phase flight time)
    const flight = Math.max(1, dE / (4.5 * S / 50));
    const ePos = frozen ? { x: enemy.x + this.enemyVel.x * Math.min(flight, 8), y: enemy.y + this.enemyVel.y * Math.min(flight, 8) } : this.predictEnemy(enemy, flight, S);
    const bearing = bearingTo(me.x, me.y, ePos.x, ePos.y);
    const diff = wrap180(bearing - me.angle);
    const mz = muzzleOf(me, S);
    const los = maze.losClear(mz.x, mz.y, ePos.x, ePos.y, 0.08 * S);
    const eLocked = !!enemy.control_locked;
    const eToro = enemy.equipment && enemy.equipment.kind === 'el_toro' && enemy.equipment.phase !== 'ready';
    // Homing: straight contact kills; after 50 ticks it arms and tracks the nearest tank to the missile.
    // Fire early (Laika starts at tick 15 and its item kills at ~tick 30-40): a missile launched now
    // reaches / arms near the enemy long before that.
    // Homing: straight contact kills; after 50 ticks it arms and tracks the NEAREST tank to the missile
    // (so firing it through a wall at range risks it bouncing back and locking onto us: self-kill).
    // Policy: only fire with a clear line (or at point-blank / vs locked enemy), otherwise navigate.
    let fire = false;
    if (Math.abs(diff) <= 12) {
      if (los) fire = dE <= (frozen ? 5.5 : (eLocked || eToro ? 4.8 : 4.2)) * S;
      else fire = dE <= (eLocked || eToro ? 2.6 : 1.8) * S;
    }
    if (fire && !me.trigger_latched) return { override: true, action: { fire: true }, thought: '追踪', name: 'homing' };
    if (los && Math.abs(diff) <= 34) {
      const action = {};
      if (diff > 5) action.right = true; else if (diff < -5) action.left = true;
      if (Math.abs(diff) <= 10 && dE > 2.2 * S) action.forward = true;
      return { override: true, action, thought: '追踪瞄', name: 'homing_aim' };
    }
    return { override: false, thought: '追踪近', name: 'homing_nav' };
  }

  // ---------------- FRAG ----------------
  controlFrag(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    const dE = dist(me, enemy);
    const frozen = tick < 15;
    const flight = Math.max(1, dE / (4.5 * S / 50));
    const ePos = frozen ? enemy : this.predictEnemy(enemy, flight, S);
    const bearing = bearingTo(me.x, me.y, ePos.x, ePos.y);
    const diff = wrap180(bearing - me.angle);
    const mz = muzzleOf(me, S);
    const los = maze.losClear(mz.x, mz.y, ePos.x, ePos.y, 0.08 * S);
    const eLocked = !!enemy.control_locked;
    // Frag: bounce projectile; auto-detonates on any tank contact (incl. owner); fragments reach ~2.3S.
    // Only fire with a clear line (else it bounces back at us) and at >=2.2S so the blast cannot reach
    // us; after firing we reverse and retreat (handled in control()). Closer than 2.2S: back off first.
    let fire = false;
    if (Math.abs(diff) <= 10 && los) {
      // close range: only worth the blast risk if the enemy is frozen/locked/stationary; otherwise
      // fire from >=2.2S and retreat while the frag travels.
      const lo = (frozen || eLocked || this.enemySpeed === 0) ? 1.55 * S : 2.2 * S;
      fire = dE >= lo && dE <= (frozen ? 5.0 : (eLocked ? 4.0 : (this.enemySpeed === 0 ? 3.6 : 3.0))) * S;
    }
    if (fire && !me.trigger_latched) {
      this.fragFiredAt = tick;
      return { override: true, action: { fire: true, backward: true }, thought: '破片', name: 'frag' };
    }
    if (Math.abs(diff) <= 38 && dE <= 5.2 * S) {
      const action = {};
      if (diff > 5) action.right = true; else if (diff < -5) action.left = true;
      if (Math.abs(diff) <= 10) {
        if (dE < 2.0 * S) action.backward = true;
        else if (dE > 2.4 * S && los) action.forward = true;
      }
      return { override: true, action, thought: '破片瞄', name: 'frag_aim' };
    }
    return { override: false, thought: '破片近', name: 'frag_nav' };
  }

  fragDetonate(obs, me, maze, enemy, S) {
    const f = me.my_frag;
    if (!f || !f.can_detonate || me.trigger_latched) return null;
    const dE = Math.hypot(f.x - enemy.x, f.y - enemy.y);
    const dS = Math.hypot(f.x - me.x, f.y - me.y);
    const wallSep = !maze.losClear(me.x, me.y, f.x, f.y, 0);
    const safe = dS > 2.4 * S || (wallSep && dS > 1.3 * S);
    if (dE <= 0.85 * S && safe) {
      return { override: false, fire: true, thought: '引爆', name: 'frag_det' };
    }
    return null;
  }

  // ---------------- EL TORO ----------------
  controlElToro(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    const dE = dist(me, enemy);
    const frozen = tick < 15;
    const eLocked = !!enemy.control_locked;
    const eToro = enemy.equipment && enemy.equipment.kind === 'el_toro' && enemy.equipment.phase !== 'ready';
    // enemy toro charging/running: it is committed to a straight lane; step off the lane first (brain
    // dodge with the toro hazard), then ram it while it is still locked/recovering.
    if (eToro && this.inDanger(me)) return { override: false, thought: '闪冲锋', name: 'toro_dodge' };
    // contact time: 10 charge + travel; run 0.16*S/tick; hits when centers ~0.44*S
    let tc = 10 + Math.max(0, (dE - 0.45 * S) / (0.16 * S));
    tc = Math.min(tc, 24);
    let ePos;
    if (frozen) {
      // enemy frozen: it will move a bit from tick 15; predict with velocity if already moving (it isn't)
      ePos = { x: enemy.x, y: enemy.y };
    } else {
      ePos = this.predictEnemy(enemy, tc, S);
    }
    // solve contact time with predicted position
    let ep = ePos;
    for (let it = 0; it < 2; it++) {
      const d2 = Math.hypot(ep.x - me.x, ep.y - me.y);
      const tc2 = Math.min(24, 10 + Math.max(0, (d2 - 0.45 * S) / (0.16 * S)));
      ep = frozen ? ePos : this.predictEnemy(enemy, tc2, S);
    }
    const dP = Math.hypot(ep.x - me.x, ep.y - me.y);
    const bearing = bearingTo(me.x, me.y, ep.x, ep.y);
    const diff = wrap180(bearing - me.angle);
    const los = maze.losClear(me.x, me.y, ep.x, ep.y, 0.12 * S);
    // straight run lane: wall must not stop the run before the enemy (run = 2.4S + hull 0.45S)
    const reach = eLocked || eToro ? 2.75 * S : 2.45 * S;
    // aim-assist / charging is frozen 10 ticks; enemy is stationary while frozen or locked -> easiest kill
    const fire = los && Math.abs(diff) <= 9 && dP <= reach && !me.trigger_latched;
    if (fire) return { override: true, action: { fire: true }, thought: '冲锋', name: 'toro' };
    if (dP <= 3.2 * S) {
      const action = {};
      if (diff > 5) action.right = true; else if (diff < -5) action.left = true;
      if (Math.abs(diff) <= 10 && dP > 1.6 * S && los) action.forward = true;
      return { override: true, action, thought: '冲瞄', name: 'toro_aim' };
    }
    return { override: false, thought: '接近', name: 'toro_nav' };
  }

  // ---------------- MINE ----------------
  // Lay 3 mines toward the enemy when it is safe-ish, then unlock bullets and fight (hazards keep us off mines).
  controlMine(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    if (me.mines_left <= 0) return null;
    const dE = dist(me, enemy);
    // where are our mines? count own hazards
    let ownMines = 0;
    for (const h of this.mineMap.values()) if (h.owner === me.id) ownMines++;
    const pressed = !!me.trigger_latched;
    // press rising edge: eject mine. We want mines on the enemy's approach: face AWAY from enemy while pressing.
    // Eject sequence: press, release, press, release, press (5 ticks), while facing away from the enemy.
    const bearing = enemyBear(me, enemy, S);
    const away = normDeg(bearing + 180);
    const awayDiff = wrap180(away - me.angle);
    const eLocked = !!enemy.control_locked;
    // If enemy is close & facing us (or charging), laying toward it is great. Otherwise lay while it approaches.
    const wantLay = dE <= 3.6 * S || tick < 10 || eLocked;
    if (wantLay) {
      if (Math.abs(awayDiff) <= 12) {
        // face away -> press/release alternate
        if (!pressed) return { override: true, action: { fire: true }, thought: '地雷', name: 'mine' };
        return { override: true, action: {}, thought: '地雷', name: 'mine' };
      }
      // turn to face away (fastest direction)
      return { override: true, action: awayDiff > 0 ? { right: true } : { left: true }, thought: '布雷转', name: 'mine_turn' };
    }
    return { override: false, thought: '地雷近', name: 'mine_nav' };
  }

  // ---------------- GATLING ----------------
  // Hold fire: 10-tick warmup, then 20 bullets every 3 ticks with 11 deg spread. The tank is not locked.
  // While firing NEVER hold forward (a fresh bullet sits inside our own barrel at m=2 -> self-kill);
  // instead back away if the target is close, and release after a short burst (5 bullets).
  controlGatling(obs, me, maze, brain, enemy, S) {
    const tick = obs.tick;
    const dE = dist(me, enemy);
    const g = me.gatling || {};
    const spinning = !!(g.active || g.spinning);
    const shotsLeft = g.shots_left != null ? g.shots_left : 20;
    const fired = 20 - shotsLeft;
    const flight = Math.max(1, dE / (5.5 * S / 50));
    // lead target a little (Laika moves along corridors)
    const ePos = this.predictEnemy(enemy, Math.min(flight * 0.6, 7), S);
    const bearing = bearingTo(me.x, me.y, ePos.x, ePos.y);
    const diff = wrap180(bearing - me.angle);
    const aimAng = Math.round(bearing / 10) * 10;
    const turn = turnBits(me.angle, aimAng);
    const mz = muzzleOf(me, S);
    const los = maze.losClear(mz.x, mz.y, enemy.x, enemy.y, 0.1 * S);
    let threat = { minHit: Infinity, nearTick: Infinity };
    try { threat = brain.bulletThreat(obs, maze, me, obs.my_id); } catch (e) { /* ignore */ }
    const danger = threat.minHit <= 7 || this.inDanger(me);
    // Fire only on a clear sightline; any distance works because the burst is fired while NOT advancing
    // (stationary or backing off), so a fresh bullet cannot touch our barrel at m=2.
    const goodRange = dE >= 0.35 * S && dE <= 7.2 * S;
    const wantFire = Math.abs(diff) <= 14 && los && goodRange && fired < 5;
    const fireNow = wantFire && (spinning || !me.trigger_latched);
    // no clear line / too far to start a burst: hand over to the brain's BFS navigation + hazard dodge
    if (!spinning && !fireNow && (!los || dE > 7.2 * S)) {
      return { override: false, thought: '加特林近', name: 'gatling_nav' };
    }
    let mv = 0;
    if (danger) {
      mv = this.dodgePick(obs, me, maze, brain, enemy, 16, fireNow || spinning);
    } else if (fireNow || spinning) {
      if (dE < 2.3 * S) mv = KEY.B; // back off while firing (never forward)
    } else if (los && Math.abs(diff) <= 12 && dE < 1.7 * S) {
      mv = KEY.B;
    } else if (Math.abs(diff) <= 12 && dE > 3.2 * S) {
      mv = KEY.F;
    } else if (Math.abs(diff) > 50 && dE > 3.4 * S) {
      mv = KEY.F;
    }
    const action = {};
    if (mv & KEY.L) action.left = true;
    if (mv & KEY.R) action.right = true;
    if (mv & KEY.F) action.forward = true;
    if (mv & KEY.B) action.backward = true;
    if (!danger && mv === 0) {
      if (turn.left) action.left = true;
      if (turn.right) action.right = true;
    } else if (danger) {
      if (!(mv & (KEY.L | KEY.R))) { if (turn.left) action.left = true; if (turn.right) action.right = true; }
    }
    action.fire = fireNow;
    return { override: true, action, thought: '加特林', name: 'gatling' };
  }

  // Pick a movement key byte avoiding bullets AND item hazards (beams/mines/fragments).
  // Candidate plans: constant keys + cardinal "turn k ticks then drive" escapes (needed to leave a
  // death-ray/aimer line sideways); later death scores higher; analytic hazard cost penalizes lines.
  dodgePick(obs, me, maze, brain, enemy, H, noForward) {
    const myId = obs.my_id;
    const n = obs.tanks.length;
    const enemyKey = this.enemyKey || 0;
    const cand = [];
    const consts = [['f', KEY.F, 30], ['none', 0, 20], ['b', KEY.B, 10], ['fl', KEY.F | KEY.L, 8], ['fr', KEY.F | KEY.R, 8], ['bl', KEY.B | KEY.L, 5], ['br', KEY.B | KEY.R, 5], ['l', KEY.L, 3], ['r', KEY.R, 3]];
    for (const [name, bits, pref] of consts) {
      if (noForward && (bits & KEY.F)) continue;
      cand.push({ name, bits, keys: new Array(H).fill(bits), pref });
    }
    if (!noForward) {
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
        cand.push({ name: 'esc' + di, bits: keys[0], keys, pref: open ? 16 : 2 });
      }
    }
    const plans = cand.map(c => {
      const rows = [];
      for (let t = 0; t < H; t++) {
        const row = new Array(n).fill(0);
        row[myId] = c.keys[t] & 31;
        if (enemy) row[enemy.id] = enemyKey;
        rows.push(row);
      }
      return { name: c.name, bits: c.bits, keys: c.keys, rows, pref: c.pref, hz: this.hazardCostFor(me, c.keys, H) };
    });
    let best = null, bestSc = -1e18;
    try {
      const res = brain.sim.probe(obs, plans.map(p => p.rows), -1);
      for (let i = 0; i < plans.length; i++) {
        const p = plans[i];
        const hits = (res[i] && res[i].hits) || [];
        let death = null;
        for (const h of hits) if (h.victim === myId) death = death == null ? h.tick : Math.min(death, h.tick);
        // later death is better; no death is best; hazard cost penalizes staying on beam lines
        const sc = (death == null ? 100000 : death * 500) + p.pref * 100 - p.hz;
        if (sc > bestSc) { bestSc = sc; best = p; }
      }
    } catch (e) { return 0; }
    return best ? best.bits : 0;
  }

  hazardCostFor(me, bits, H) { return this.brain && this.brain.hazardCost ? this.brain.hazardCost(me, bits, H) : 0; }

  // ---------------- CRATES ----------------
  crateGoal(obs, me, maze, brain, enemy, S) {
    const crates = obs.crates;
    if (!crates || !crates.length) return null;
    if (obs.mode === 'item') return null;
    const myCell = maze.cellOf(me.x, me.y);
    const eCell = maze.cellOf(enemy.x, enemy.y);
    const val = { laser: 10, death_ray: 10, remote: 8, homing: 8, el_toro: 8, shield: 6, frag: 5, gatling: 5, mine: 3 };
    const curW = val[me.weapon] || 0;
    const curE = me.equipment ? val[me.equipment.kind] || 0 : 0;
    let best = null;
    for (const c of crates) {
      const cc = maze.cellOf(c.x, c.y);
      // already at/at crate: let brain contact it (it picks up automatically)
      if (cc[0] === myCell[0] && cc[1] === myCell[1]) return cc;
      const w = c.weapon || null, e = c.equip || null;
      const v = val[w || e] || 4;
      // skip if it would replace something at least as good in the same slot
      if (w && me.weapon !== 'bullet' && curW >= v) continue;
      if (e && curE >= v) continue;
      if (w && me.equipment && me.equipment.kind === 'el_toro') continue; // keep el_toro usable (needs bullet)
      // BFS distances
      const pm = maze.bfs(myCell, (a, b) => a === cc[0] && b === cc[1]);
      const pe = maze.bfs(eCell, (a, b) => a === cc[0] && b === cc[1]);
      if (!pm) continue;
      const dm = pm.length, de = pe ? pe.length : 99;
      // race: only chase if we're not clearly slower (allow small contest margin)
      if (dm > de + 1) continue;
      // landed soon? wait near it if we can arrive before landing; don't camp too early far from fight
      const score = v * 10 - dm * 2 - (dm > de ? 4 : 0);
      if (!best || score > best.score) best = { score, cc };
    }
    if (!best) return null;
    return best.cc;
  }
}

module.exports = { Items, _laser: { laserPath, laserHits, rayWall }, _util: { wrap180, bearingTo, muzzleOf } };
