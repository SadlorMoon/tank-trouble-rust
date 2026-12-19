'use strict';
// Harrier v1 — simulator-driven tank bot.
// Uses sdk/sim.wasm (bundled) for exact one-tick lookahead, ricochet traces and
// short-horizon survival/offense search. Node.js only, no npm dependencies.
const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');
const { SimClient } = require('./sim_client.js');

let sim;
try { sim = new SimClient(path.join(__dirname, 'sim.wasm')); } catch (e) { sim = null; }
const DEBUG = !!process.env.BOT_DEBUG;
function dbg(...a) { if (DEBUG) { try { fs.writeSync(2, a.map(x => typeof x === 'string' ? x : JSON.stringify(x)).join(' ') + '\n'); } catch (e) {} } }

// The first real observation arrives 500 ms after launch, but the first WASM
// calls still cost ~30 ms of JIT. Do them now so tick 0 always answers in time.
function warmup() {
  if (!sim) return;
  const S = 128;
  const tanks = [];
  for (let i = 0; i < 8; i++) tanks.push({ id: i, x: S * (1 + i % 4), y: S * (1 + Math.floor(i / 4)),
    angle: i * 10, alive: true, weapon: 'bullet', team: i < 4 ? 0 : 1 });
  const o = { maze: { width: 7, height: 5, scale: S, walls: [[S, S, S, 2 * S], [3 * S, 0, 3 * S, S]] },
    tanks, bullets: [{ owner: 1, x: 2 * S, y: 2 * S, vx: 0.09 * S, vy: 0, ticks_left: 200 }],
    protocol: 1, round: 1, tick: 1, phase: 'playing', my_id: 0, type: 'tick', mode: 'classic',
    me: { ...tanks[0], trigger_latched: false, live_bullets: 0, max_bullets: 5, control_locked: false },
    crates: [], mines: [], lasers: [], death_rays: [], projectiles: [], aimers: [], equipment: [], events: [], team_msgs: [] };
  sim.load_obs(o);
  sim.save_slot(0);
  sim.restore_slot(0);
  sim.step([1, 0, 0, 0, 0, 0, 0, 0]);
  sim.trace_bullet(2 * S, 2 * S, 0, -0.09 * S, 0, 250);
  const row = [1, 0, 0, 0, 0, 0, 0, 0];
  const plans = [];
  for (let k = 0; k < 9; k++) plans.push(Array.from({ length: 50 }, () => row.slice()));
  sim.probe(plans, 0);
  sim.restore_slot(0);
}
try { warmup(); } catch (e) { /* keep the pure-JS fallback */ }

const D2R = Math.PI / 180;
const R2D = 180 / Math.PI;
let prevKeys = 0, prevFire = false, lastSay = -100, lastThought = -100;
let thoughtText = '', claimedTarget = null, lastTargetSay = -100;
let claimed = new Map();        // teammate id -> {id, tick}
let lastLaneShot = -100;
let lastMine = -100;
let desiredAngle = null;

function dx(a) { return Math.sin(a * D2R); }
function dy(a) { return -Math.cos(a * D2R); }
function angDiff(a, b) { return ((a - b + 540) % 360) - 180; }
function norm(a) { return ((a % 360) + 360) % 360; }
function degOf(vx, vy) { return norm(Math.atan2(vx, -vy) * R2D); }
function hypot(x, y) { return Math.sqrt(x * x + y * y); }

function emit(o, keys, thought, say) {
  const msg = { round: o.round, tick: o.tick,
    forward: !!(keys & 1), backward: !!(keys & 2), left: !!(keys & 4),
    right: !!(keys & 8), fire: !!(keys & 16) };
  if (thought !== undefined && thought !== null) msg.thought = thought;
  if (say) msg.say = say;
  try { fs.writeSync(1, JSON.stringify(msg) + '\n'); } catch (e) { /* stdout closed */ }
}

// Distance from point to a polyline (used for laser aimers).
function distToPath(px, py, pts) {
  let best = Infinity;
  for (let i = 0; i + 1 < pts.length; i++) {
    const [ax, ay] = pts[i], [bx, by] = pts[i + 1];
    const vx = bx - ax, vy = by - ay;
    const len2 = vx * vx + vy * vy;
    let t = len2 ? ((px - ax) * vx + (py - ay) * vy) / len2 : 0;
    t = Math.max(0, Math.min(1, t));
    best = Math.min(best, hypot(px - (ax + t * vx), py - (ay + t * vy)));
  }
  return best;
}

function fallback(o, me, enemies, thought) {
  let keys = 0;
  if (enemies.length) {
    const t = enemies.reduce((a, b) => hypot(a.x - me.x, a.y - me.y) < hypot(b.x - me.x, b.y - me.y) ? a : b);
    const goal = norm(Math.atan2(t.x - me.x, -(t.y - me.y)) * R2D);
    const d = angDiff(goal, me.angle);
    if (Math.abs(d) > 8) keys |= d < 0 ? 4 : 8;
    if (Math.abs(d) < 50) keys |= 1;
    if (Math.abs(d) < 14 && !prevFire) keys |= 16;
  }
  return { keys, thought: thought || '接敌', say: null };
}

function decide(o) {
  const me = o.me || {};
  const myId = o.my_id ?? me.id ?? 0;
  const tanks = o.tanks || [];
  const n = Math.max(tanks.length, myId + 1);
  const myTeam = me.team ?? null;
  const enemies = tanks.filter(t => t.alive && t.id !== myId && (myTeam === null || t.team !== myTeam));
  const mates = tanks.filter(t => t.alive && t.id !== myId && myTeam !== null && t.team === myTeam);
  const eSet = new Set(enemies.map(t => t.id));
  const mSet = new Set(mates.map(t => t.id));
  const maze = o.maze || {};
  const S = maze.scale || Math.min(692 / ((maze.width || 11) + 0.125), 400 / ((maze.height || 5) + 0.125));
  const bspeed = 0.09 * S, muzzle = 0.28125 * S;
  const tick = o.tick || 0, round = o.round || 1;
  let thought = '守候', say = null;

  if (!me.alive || !enemies.length) {
    prevFire = false; prevKeys = 0;
    return { keys: 0, thought: me.alive ? '守候' : '观战', say: null };
  }
  // Tick 0 has no bullets or crates: answer immediately, no WASM work, no timeout risk.
  if ((o.tick || 0) === 0) {
    const t = enemies[0];
    const goal = norm(Math.atan2(t.x - me.x, -(t.y - me.y)) * R2D);
    const d = angDiff(goal, me.angle || 0);
    let keys = 0;
    if (Math.abs(d) > 10) keys |= d < 0 ? 4 : 8;
    if (Math.abs(d) < 60) keys |= 1;
    prevFire = false; prevKeys = keys;
    return { keys, thought: '接敌', say: null };
  }

  // Teammate messages: "目标 N 我来打" / "躲弹 别过来" / "我去捡箱子" / "别挡炮线".
  for (const m of (o.team_msgs || [])) {
    const g = /目标\s*(\d+)/.exec(m.text || '');
    if (g) claimed.set(m.from, { id: +g[1], tick: tick });
  }
  for (const [k, v] of claimed) if (tick - v.tick > 100) claimed.delete(k);
  const claimedIds = new Set([...claimed.values()].map(v => v.id));

  // Primary target: prefer one no teammate claimed (actual coordination).
  let target = null, tbest = -Infinity;
  for (const t of enemies) {
    const d = hypot(t.x - me.x, t.y - me.y);
    const score = -d + (claimedIds.has(t.id) ? -2.5 * S : 0);
    if (score > tbest) { tbest = score; target = t; }
  }
  const changedTarget = claimedTarget !== (target ? target.id : null);
  claimedTarget = target ? target.id : null;

  let res;
  try { res = simDecide(o, me, myId, n, enemies, mates, eSet, mSet, S, bspeed, muzzle, target, tick); }
  catch (e) { sim = null; }
  if (!res) res = fallback(o, me, enemies, thought);

  let keys = res.keys;
  // Rising-edge fire for most weapons; gatling needs a held trigger.
  const weapon = me.weapon || 'bullet';
  const gat = me.gatling || {};
  if (res.holdFire) {
    keys |= 16;
  } else if ((keys & 16) && prevFire) {
    keys &= ~16;
  }
  prevFire = !!(keys & 16);

  // thought: short state label, at most one update per 5 ticks.
  thought = res.thought || thought;
  if (thought !== thoughtText && tick - lastThought >= 5) {
    thoughtText = thought; lastThought = tick;
  } else {
    thought = undefined; // omit -> no update
  }

  // say: one short human-readable line, at most one per 5 ticks.
  if (myTeam !== null && tick - lastSay >= 5) {
    if (res.danger) say = '有子弹 我在躲';
    else if (res.blockedMate) say = '别挡炮线 我先停火';
    else if (res.crateSeek) say = '我去捡箱子';
    else if (changedTarget && target) say = '目标 ' + target.id + ' 我来打';
    else if (tick - lastTargetSay >= 80 && target) say = '目标 ' + target.id + ' 继续压';
    if (say) { lastSay = tick; if (say.indexOf('目标') === 0) lastTargetSay = tick; }
  }
  prevKeys = keys;
  return { keys, thought, say };
}

function simDecide(o, me, myId, n, enemies, mates, eSet, mSet, S, bspeed, muzzle, target, tick) {
  // Lasers (100-substep aimers, 70-substep beams) and fragment clouds make every
  // simulated tick several times more expensive. Cut the search there to stay in 25 ms.
  const light = (o.aimers || []).length > 0 || (me.my_aimer || []).length > 0 ||
    (o.lasers || []).length > 0 || (o.projectiles || []).length > 15 || n > 4;
  const H = light ? (n > 4 ? 8 : 10) : n <= 2 ? 20 : 16;
  const maxPlans = light ? 12 : n <= 2 ? 40 : 30;
  const weapon = me.weapon || 'bullet';
  const equip = me.equipment || null;
  const gat = me.gatling || {};
  const crates = (o.crates || []).filter(c => c && typeof c.x === 'number');
  const angle = me.angle || 0;
  const simOk = sim && sim.load_obs(o);
  if (!simOk) return null;
  if (!sim.save_slot(0)) return null;

  // ---- candidate first-tick driving keys (3 turns x 3 drives) ----
  const combos = [];
  for (const tr of [0, 4, 8]) for (const mv of [0, 1, 2]) combos.push(tr | mv);

  const nextState = new Map();   // combo -> exact state after driving this tick
  const shotScore = new Map();   // combo -> quality of firing from that state
  const fireAllowed = !prevFire && !me.control_locked &&
    !(weapon === 'bullet' && me.trigger_latched) && (me.live_bullets || 0) < (me.max_bullets || 5);

  for (const c of combos) {
    sim.restore_slot(0);
    const row = new Array(n).fill(0); row[myId] = c | (fireAllowed ? 16 : 0);
    const st = sim.step(row);
    const t = st.tanks && st.tanks[myId];
    if (!t) continue;
    nextState.set(c, { x: t.x, y: t.y, angle: t.angle, hits: st.hits || [], st });
    if (weapon === 'bullet' || equip === 'el_toro' || equip === 'shield') {
      // Evaluate the normal bullet just created by this tick's fire (if any).
      let nb = null;
      for (const b of (st.bullets || [])) if (b.owner === myId && b.ticks_left === 250) nb = b;
      if (nb) {
        const r = sim.trace_bullet(nb.x, nb.y, nb.vx, nb.vy, myId, 250, 250);
        shotScore.set(c, gradeShot(r, eSet, mSet, myId, target));
      } else if (fireAllowed) {
        const na = t.angle, mx = t.x + dx(na) * muzzle, my = t.y + dy(na) * muzzle;
        const r = sim.trace_bullet(mx, my, dx(na) * bspeed, dy(na) * bspeed, myId, 250, 250);
        shotScore.set(c, gradeShot(r, eSet, mSet, myId, target));
      }
    }
  }

  // Back to the exact observation state: traces and probe must start from it.
  sim.restore_slot(0);

  // ---- where should the gun point? traces over all 10-degree angles ----
  let bestAngle = null, bestAim = -Infinity;
  if (weapon === 'bullet' || equip) {
    let vDesired = -Infinity;
    for (let a = 0; a < 360; a += (light ? 20 : 10)) {
      const mx = me.x + dx(a) * muzzle, my = me.y + dy(a) * muzzle;
      const r = sim.trace_bullet(mx, my, dx(a) * bspeed, dy(a) * bspeed, myId, 250, 250);
      let q = gradeShot(r, eSet, mSet, myId, target);
      if (q <= 0) continue;
      const turn = Math.abs(angDiff(a, angle)) / 10;
      const v = q - turn * 9;
      if (desiredAngle !== null && a === desiredAngle) vDesired = v;
      if (v > bestAim) { bestAim = v; bestAngle = a; }
    }
    // Commit to the current aim unless another angle is clearly better.
    if (desiredAngle !== null && bestAngle !== desiredAngle && bestAim < vDesired + 45) bestAngle = desiredAngle;
    if (bestAngle !== null) desiredAngle = bestAngle;
  }

  // ---- short-horizon search: survival + kills, exact physics ----
  const plans = [], meta = [];
  function addPlan(rows, first, kind) {
    if (plans.length >= maxPlans) return;
    const padded = rows.slice(0, H);
    while (padded.length < H) padded.push(new Array(n).fill(0));
    plans.push(padded); meta.push({ first, kind });
  }
  const rowOf = (k) => { const r = new Array(n).fill(0); r[myId] = k; return r; };
  for (const c of combos) addPlan(Array.from({ length: H }, () => rowOf(c)), c, 'const');
  if (fireAllowed) for (const c of combos) addPlan(Array.from({ length: H }, () => rowOf(c | 16)), c, 'constfire');
  if (fireAllowed) {
    for (const d of [4, 8]) for (const k of [3, 7, 12]) {
      const rows = [];
      for (let t = 0; t < H; t++) rows.push(rowOf((t < k ? d : 1) | (t === k ? 16 : 0)));
      addPlan(rows, d, 'turnfire');
    }
  }
  for (const d of [4, 8]) for (const k of [4, 9]) {
    const rows = [];
    for (let t = 0; t < H; t++) rows.push(rowOf((t < k ? d : 1)));
    addPlan(rows, d, 'turndrive');
  }

  let results = [];
  try { results = sim.probe(plans, myId); } catch (e) { results = []; }
  const comboScore = new Map(), fireDeath = new Map(), fireKill = new Map();
  combos.forEach(c => { comboScore.set(c, -Infinity); fireDeath.set(c, 0); fireKill.set(c, 0); });
  let anyDanger = false, maxKill = 0;
  for (let i = 0; i < results.length && i < meta.length; i++) {
    const r = results[i], m = meta[i];
    let sc = 0;
    if (r.hit_tick !== null && r.hit_tick !== undefined) {
      sc -= 3000 / (r.hit_tick + 1);
      if (m.kind === 'const' && r.hit_tick <= H / 2) anyDanger = true;
      if (m.kind === 'constfire') fireDeath.set(m.first, Math.max(fireDeath.get(m.first), 1));
    }
    for (const h of (r.hits || [])) {
      if (h.victim === myId) sc -= 800;
      else if (eSet.has(h.victim)) { sc += 500 - (h.tick || 0) * 6; maxKill = Math.max(maxKill, 1); }
      else if (mSet.has(h.victim)) sc -= 300;
      if (m.kind === 'constfire' && eSet.has(h.victim)) fireKill.set(m.first, 1);
    }
    if (m.kind === 'const') sc -= 1; // slight tie-break toward the plain plan
    if (sc > comboScore.get(m.first)) comboScore.set(m.first, sc);
  }

  // ---- longer, cheap lookahead: our own bouncing bullets and delayed specials ----
  const H2 = light ? (n > 4 ? 12 : 20) : n <= 2 ? 55 : 36;
  const longCombs = (light || n > 4) ? [0, 1, 2, 4, 8] : combos;
  const longDeath = new Map(), fireLongDeath = new Map();
  const longPlans = longCombs.map(c => Array.from({ length: H2 }, () => rowOf(c)));
  try { sim.probe(longPlans, myId).forEach((r, i) => longDeath.set(longCombs[i], r.hit_tick)); } catch (e) {}
  if (fireAllowed && n <= 4 && !light) {
    const fp = combos.map(c => Array.from({ length: H2 }, () => rowOf(c | 16)));
    try { sim.probe(fp, myId).forEach((r, i) => fireLongDeath.set(combos[i], r.hit_tick)); } catch (e) {}
  }

  // ---- weapon-specific fire decisions ----
  let wantFire = false, holdFire = false, specialMode = null;
  const nearest = enemies.reduce((a, b) => hypot(a.x - me.x, a.y - me.y) < hypot(b.x - me.x, b.y - me.y) ? a : b);
  const ndist = hypot(nearest.x - me.x, nearest.y - me.y);
  const toEnemy = norm(Math.atan2(nearest.x - me.x, -(nearest.y - me.y)) * R2D);
  const aimErr = Math.abs(angDiff(toEnemy, angle));

  // Remote missile: movement is locked, left/right steer the missile 15 degrees/tick.
  const rc = me.my_rc_missile;
  if (rc && me.control_locked) {
    const rx = rc.x ?? me.x, ry = rc.y ?? me.y;
    let rvx = rc.vx, rvy = rc.vy;
    const cur = (typeof rvx === 'number' && typeof rvy === 'number') ? degOf(rvx, rvy) : (rc.angle ?? angle);
    let goalT = enemies[0], gd = Infinity;
    for (const t of enemies) { const d = hypot(t.x - rx, t.y - ry); if (d < gd) { gd = d; goalT = t; } }
    const goal = norm(Math.atan2(goalT.x - rx, -(goalT.y - ry)) * R2D);
    const d = angDiff(goal, cur);
    return { keys: Math.abs(d) < 4 ? 0 : (d > 0 ? 8 : 4), thought: '遥控中', danger: false };
  }

  if (weapon === 'gatling') {
    const spinning = gat.active || gat.spinning || (gat.shots_left || 0) > 0 || (gat.warmup_left || 0) > 0;
    holdFire = true; wantFire = spinning || aimErr < 25; specialMode = '蓄力中';
  } else if (weapon === 'laser') {
    const pts = Array.isArray(me.my_aimer) ? me.my_aimer :
      (me.my_aimer && (me.my_aimer.points || me.my_aimer.path)) || null;
    let hit = false;
    if (Array.isArray(pts) && pts.length > 1) {
      for (const t of enemies) if (distToPath(t.x, t.y, pts) < 0.22 * S) hit = true;
    } else if (aimErr < 7) hit = true;
    wantFire = hit; specialMode = '瞄准中';
  } else if (weapon === 'frag') {
    const f = me.my_frag;
    let near = false, fd = Infinity;
    if (f && typeof f.x === 'number') {
      fd = hypot(f.x - me.x, f.y - me.y);
      for (const t of enemies) if (hypot(t.x - f.x, t.y - f.y) < 0.55 * S) near = true;
    }
    // While a frag is airborne, fire may only DETONATE it, and only away from us.
    wantFire = f ? (near && fd > 1.0 * S) : (aimErr < 18 && ndist > 1.5 * S && ndist < 5 * S);
    specialMode = '开火';
  } else if (weapon === 'homing') {
    wantFire = aimErr < 30 && ndist > 1.2 * S;
    specialMode = '瞄准中';
  } else if (weapon === 'remote') {
    wantFire = aimErr < 20 && ndist > 1.5 * S;
    specialMode = '遥控中';
  } else if (weapon === 'death_ray') {
    wantFire = aimErr < 35 && !me.my_death_ray;
    specialMode = '蓄力中';
  } else if (weapon === 'mine') {
    // Lay mines while fleeing: the enemy is behind us and far enough away.
    wantFire = (me.mines_left || 0) > 0 && ndist > 1.2 * S && aimErr > 100 && tick - lastMine > 120;
    if (wantFire) lastMine = tick;
    specialMode = '布雷';
  } else if (equip === 'el_toro') {
    wantFire = aimErr < 20 && ndist < 3.5 * S;
  } else if (weapon === 'bullet') {
    // best combo's exact shot decides
    specialMode = null;
  }

  // ---- score every first-tick combo ----
  let best = null, bestScore = -Infinity, bestShot = -Infinity;
  const crateTarget = crates.length ? crates.reduce((a, b) =>
    hypot(a.x - me.x, a.y - me.y) < hypot(b.x - me.x, b.y - me.y) ? a : b) : null;
  for (const c of combos) {
    const ns = nextState.get(c);
    if (!ns) continue;
    let sc = comboScore.get(c);
    if (sc === -Infinity || sc === undefined) sc = 0;
    // penalise dying on the very first simulated tick
    for (const h of ns.hits) if (h.victim === myId) sc -= 4000;
    const q = shotScore.has(c) ? shotScore.get(c) : 0;
    if (weapon === 'bullet' && !equip) {
      sc += q * 1.0;
      if (bestAngle !== null) sc -= 1.2 * Math.abs(angDiff(ns.angle, bestAngle));
    } else if (bestAngle !== null) {
      sc -= 0.2 * Math.abs(angDiff(ns.angle, bestAngle));
    } else if (specialMode) {
      sc -= 0.35 * Math.abs(angDiff(ns.angle, toEnemy));
    }
    // geometry: keep a workable distance, don't hug walls, seek crates a little
    const d = hypot(ns.x - nearest.x, ns.y - nearest.y);
    if (d < 0.75 * S) sc -= 40;
    sc -= 0.015 * Math.abs(d - 2.2 * S);
    if ((c & 1) && hypot(ns.x - me.x, ns.y - me.y) < 0.005 * S) sc -= 25;
    if ((c & 2) && hypot(ns.x - me.x, ns.y - me.y) < 0.005 * S) sc -= 15;
    if (crateTarget) sc -= 0.035 * hypot(ns.x - crateTarget.x, ns.y - crateTarget.y);
    if (c === (prevKeys & 15)) sc += 1.5;
    // small fire preference from probe (kills seen inside the horizon)
    if (fireAllowed && fireKill.get(c)) sc += 60;
    if (fireAllowed && fireDeath.get(c) && (r_hitEarly(results, meta, c))) sc -= 80;
    const ld = longDeath.get(c);
    if (ld !== null && ld !== undefined && ld > H) sc -= 1200 / (ld + 1);
    if (sc > bestScore) { bestScore = sc; best = c; bestShot = q; }
  }
  if (best === null) best = 0;
  dbg('t', tick, 'angle', angle, 'bestAngle', bestAngle, 'best', best, 'score', bestScore.toFixed(1),
      'shot', bestShot.toFixed(1), 'fire', wantFire, 'danger', anyDanger,
      'scores', combos.map(c => c + ':' + (comboScore.get(c) === -Infinity ? 'x' : (comboScore.get(c) || 0).toFixed(0)) + '/' + (shotScore.get(c) === undefined ? '-' : shotScore.get(c).toFixed(0))).join(' '));

  // ---- firing ----
  if (weapon === 'bullet' && !equip) {
    if (bestShot > 25 && fireAllowed) wantFire = true;
    // occasional area-denial shot down a harmless lane, if the slots are free
    else if (fireAllowed && bestShot >= -6 && tick - lastLaneShot > 45 &&
             (me.live_bullets || 0) <= 1 && ndist < 7 * S && !anyDanger) {
      wantFire = true; lastLaneShot = tick;
    }
  }
  if (fireAllowed && fireKill.get(best)) wantFire = true;
  // suppress fire that the short-horizon search says kills us quickly
  if (fireAllowed && fireDeath.get(best) && r_hitEarly(results, meta, best)) wantFire = false;
  // Special weapons have delayed self-damage (fragments, mines, gatling ricochets):
  // the long fire-horizon probe sees deaths the 20-tick search cannot.
  if (fireAllowed && weapon !== 'bullet' && n <= 4) {
    const fd = fireLongDeath.get(best);
    if (fd !== null && fd !== undefined && fd <= H2 * 0.8) wantFire = false;
  }
  if (!fireAllowed) { wantFire = false; }

  let keys = best | (wantFire ? 16 : 0);
  let th;
  if (specialMode) th = specialMode;
  else if (anyDanger) th = '躲子弹';
  else if (wantFire) th = '瞄准开火';
  else if (crateTarget && hypot(crateTarget.x - me.x, crateTarget.y - me.y) < 3 * S) th = '找箱子';
  else if (bestAngle !== null) th = '调整角度';
  else th = '接敌';
  return { keys, holdFire, thought: th, danger: anyDanger,
    crateSeek: !!crateTarget && hypot(crateTarget.x - me.x, crateTarget.y - me.y) < 2 * S,
    blockedMate: (shotScore.get(best) || 0) < -100 };
}

function gradeShot(r, eSet, mSet, myId, target) {
  if (!r || !r.ok) return -20;
  if (r.hit_shield) return -8;
  // A bullet that comes back after many bounces is not a reliable prediction:
  // both we and the target will have moved. Only quick self-hits are truly fatal.
  if (r.hit_tank === myId) {
    const t = r.ticks || 250;
    return t <= 40 ? -350 + t * 3 : -12;
  }
  if (mSet.has(r.hit_tank)) {
    const t = r.ticks || 250;
    return t <= 40 ? -260 : -15;
  }
  if (eSet.has(r.hit_tank)) {
    const bonus = (target && r.hit_tank === target.id) ? 25 : 0;
    return 230 - Math.min(r.ticks || 250, 180) * 1.0 - (r.bounces || 0) * 3 + bonus;
  }
  return -6;
}

function r_hitEarly(results, meta, combo) {
  for (let i = 0; i < results.length && i < meta.length; i++) {
    if (meta[i].kind === 'constfire' && meta[i].first === combo &&
        results[i].hit_tick !== null && results[i].hit_tick !== undefined && results[i].hit_tick <= 6) return true;
  }
  return false;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', line => {
  if (!line.trim()) return;
  let o;
  try { o = JSON.parse(line); } catch (e) { return; }
  if (o.type === 'end') { rl.close(); return; }
  let r;
  try { r = decide(o); } catch (e) {
    const me = o.me || {}, myId = o.my_id ?? 0;
    const es = (o.tanks || []).filter(t => t.alive && t.id !== myId && (me.team === null || me.team === undefined || t.team !== me.team));
    r = fallback(o, me, es, '接敌');
    prevFire = !!(r.keys & 16);
  }
  emit(o, r.keys, r.thought, r.say);
});
