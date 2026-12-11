'use strict';

const readline = require('node:readline');
const fs = require('node:fs');
const rules = require('./docs/rules.json');
const { SimClient } = require('./sdk/sim_client.js');
const log = process.env.TANK_BOT_LOG;
const RAD = Math.PI / 180;
const HORIZON = 12;
const ACTIONS = [0, 1, 2, 4, 8, 5, 9, 6, 10];
const direction = Array.from({ length: 3600 }, (_, i) => [Math.sin(i * RAD / 10), -Math.cos(i * RAD / 10)]);
const angle = (dx, dy) => Math.atan2(dx, -dy) / RAD;
const diff = (a, b) => ((((a - b + 180) % 360) + 360) % 360) - 180;
const headingIndex = a => ((Math.round(a * 10) % 3600) + 3600) % 3600;
const heading = a => direction[headingIndex(a)];
const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const sq = x => x * x;
const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
const forward = rules.tank.forward_speed_units / 50;
const reverse = rules.tank.reverse_speed_units / 50;
const bulletSpeed = rules.weapons.bullet.speed_units / 50;
const muzzle = rules.geometry.muzzle_offset_scale_ratio;
const hullX = rules.geometry.hull_half_width_px * rules.geometry.tank_scale_factor / 100;
const hullY = rules.geometry.hull_half_height_px * rules.geometry.tank_scale_factor / 100;
const bodyProbes = [
  [-hullX, -hullY], [hullX, -hullY], [-hullX, hullY], [hullX, hullY],
  [-hullX, 0], [hullX, 0], [0, -hullY], [0, hullY],
];
for (const t of [-.75, -.5, -.25, .25, .5, .75]) {
  bodyProbes.push([t * hullX, -hullY], [t * hullX, hullY], [-hullX, t * hullY], [hullX, t * hullY]);
}
const rotatedProbes = direction.map(([fx, fy]) => {
  const probes = new Float64Array(bodyProbes.length * 2);
  bodyProbes.forEach(([x, y], i) => {
    probes[2 * i] = -y * fx - x * fy;
    probes[2 * i + 1] = -y * fy + x * fx;
  });
  return probes;
});
const probeNose = { bullet: .293047, frag: .3025, laser: .3459, gatling: .3201, homing: .3329, remote: .3743, death_ray: .2767 };

class Maze {
  constructor(raw) {
    const { width, height, scale, walls, wall_thickness: thickness } = raw;
    this.w = width;
    this.h = height;
    this.s = scale;
    this.boxes = Array.from({ length: width * height }, () => []);
    const edges = new Set();
    for (const [ax, ay, bx, by] of walls) {
      const x0 = Math.round(Math.min(ax, bx) / scale);
      const x1 = Math.round(Math.max(ax, bx) / scale);
      const y0 = Math.round(Math.min(ay, by) / scale);
      const y1 = Math.round(Math.max(ay, by) / scale);
      if (x0 === x1) {
        for (let y = y0; y < y1; y++) edges.add('v' + x0 + ',' + y);
      } else {
        for (let x = x0; x < x1; x++) edges.add('h' + x + ',' + y0);
      }
      const half = thickness / 2;
      const box = [
        (Math.floor(Math.min(ax, bx)) - half) / scale,
        (Math.floor(Math.min(ay, by)) - half) / scale,
        (Math.floor(Math.max(ax, bx)) + half) / scale,
        (Math.floor(Math.max(ay, by)) + half) / scale,
      ];
      for (let y = Math.max(0, Math.floor(box[1])); y <= Math.min(height - 1, Math.floor(box[3])); y++) {
        for (let x = Math.max(0, Math.floor(box[0])); x <= Math.min(width - 1, Math.floor(box[2])); x++) {
          this.boxes[y * width + x].push(box);
        }
      }
    }
    this.neighbors = this.boxes.map((_, i) => {
      const x = i % width, y = (i / width) | 0;
      const adj = [];
      if (x > 0 && !edges.has('v' + x + ',' + y)) adj.push(i - 1);
      if (x + 1 < width && !edges.has('v' + (x + 1) + ',' + y)) adj.push(i + 1);
      if (y > 0 && !edges.has('h' + x + ',' + y)) adj.push(i - width);
      if (y + 1 < height && !edges.has('h' + x + ',' + (y + 1))) adj.push(i + width);
      return adj;
    });
    this.centers = this.boxes.map((_, i) => ({ x: i % width + .5, y: ((i / width) | 0) + .5 }));
  }

  cell(x, y) {
    return clamp(Math.floor(y), 0, this.h - 1) * this.w + clamp(Math.floor(x), 0, this.w - 1);
  }

  wall(x, y) {
    if (x < 0 || y < 0 || x >= this.w || y >= this.h) return true;
    const boxes = this.boxes[(y | 0) * this.w + (x | 0)];
    for (const b of boxes) {
      if (x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]) return true;
    }
    return false;
  }

  clear(a, b, radius = 0) {
    const dx = b.x - a.x, dy = b.y - a.y;
    const n = Math.ceil(Math.hypot(dx, dy) * 24);
    const ox = radius && -dy * radius / Math.hypot(dx, dy);
    const oy = radius && dx * radius / Math.hypot(dx, dy);
    for (let i = 1; i <= n; i++) {
      const x = a.x + dx * i / n, y = a.y + dy * i / n;
      if (this.wall(x, y) || (radius && (this.wall(x + ox, y + oy) || this.wall(x - ox, y - oy)))) return false;
    }
    return true;
  }

  route(from, to) {
    if (from === to) return [from];
    const previous = new Int32Array(this.centers.length).fill(-1);
    const queue = [from];
    previous[from] = from;
    for (let j = 0; j < queue.length; j++) {
      const v = queue[j];
      for (const w of this.neighbors[v]) {
        if (previous[w] !== -1) continue;
        previous[w] = v;
        queue.push(w);
        if (w !== to) continue;
        const path = [to];
        while (path[0] !== from) path.unshift(previous[path[0]]);
        return path;
      }
    }
    return [from];
  }
}

function pose(t, scale) {
  return { ...t, x: t.x / scale, y: t.y / scale, a: t.angle };
}

function isBlocked(maze, p, nose) {
  if (p.x < 0 || p.y < 0 || p.x >= maze.w || p.y >= maze.h) return true;
  const boxes = maze.boxes[(p.y | 0) * maze.w + (p.x | 0)];
  const reach = Math.max(.28, nose + .045);
  const i = headingIndex(p.a);
  for (const [x0, y0, x1, y1] of boxes) {
    if (p.x < x0 - reach || p.x > x1 + reach || p.y < y0 - reach || p.y > y1 + reach) continue;
    const probes = rotatedProbes[i];
    for (let j = 0; j < probes.length; j += 2) {
      const px = p.x + probes[j];
      const py = p.y + probes[j + 1];
      if (px >= x0 && px <= x1 && py >= y0 && py <= y1) return true;
    }
    if (nose) {
      const [fx, fy] = direction[i];
      for (const lateral of [-.04125, .04125]) {
        const px = p.x + nose * fx - lateral * fy;
        const py = p.y + nose * fy + lateral * fx;
        if (px >= x0 && px <= x1 && py >= y0 && py <= y1) return true;
      }
    }
  }
  return false;
}

function drive(maze, p, key, nose) {
  if (!key) {
    if (p.a % 10 === 0) return p;
    const snapped = { x: p.x, y: p.y, a: Math.round(p.a / 10) * 10 };
    return !isBlocked(maze, snapped, nose) ? snapped : p;
  }
  const speed = (key & 1) ? forward / 5 : (key & 2) ? -reverse / 5 : 0;
  const turn = (key & 4) ? -2 : (key & 8) ? 2 : 0;
  let { x, y, a } = p;
  for (let j = 0; j < 5; j++) {
    a += turn;
    const [fx, fy] = heading(a);
    x += fx * speed;
    y += fy * speed;
  }
  const end = { x, y, a };
  if (!isBlocked(maze, end, nose)) {
    const snapped = { x, y, a: Math.round(a / 10) * 10 };
    return !isBlocked(maze, snapped, nose) ? snapped : end;
  }
  ({ x, y, a } = p);
  for (let j = 0; j < 5; j++) {
    if (turn && !isBlocked(maze, { x, y, a: a + turn }, nose)) a += turn;
    const [fx, fy] = heading(a);
    const next = { x: x + fx * speed, y: y + fy * speed, a };
    if (speed && !isBlocked(maze, next, nose)) ({ x, y } = next);
  }
  return { x, y, a };
}

function advance(maze, shot, substeps, bounce) {
  for (let j = 0; j < substeps; j++) {
    if (maze.wall(shot.x + shot.vx, shot.y + shot.vy)) {
      if (!bounce) return false;
      const xOK = !maze.wall(shot.x - shot.vx, shot.y + shot.vy);
      const yOK = !maze.wall(shot.x + shot.vx, shot.y - shot.vy);
      if (xOK || !yOK) shot.vx *= -1;
      if (yOK || !xOK) shot.vy *= -1;
      shot.bounces++;
    }
    if (!maze.wall(shot.x + shot.vx, shot.y + shot.vy)) {
      shot.x += shot.vx;
      shot.y += shot.vy;
    }
  }
  return true;
}

function bodyDistance(p, x, y, barrel = true) {
  const dx = x - p.x, dy = y - p.y;
  if (Math.abs(dx) > .48 || Math.abs(dy) > .48) return Math.max(Math.abs(dx), Math.abs(dy)) - .31;
  const [fx, fy] = heading(p.a);
  const longitudinal = dx * fx + dy * fy;
  const lateral = Math.abs(-dx * fy + dy * fx);
  let clearance = Math.max(lateral - hullX, Math.abs(longitudinal) - hullY);
  if (barrel && longitudinal > 0) clearance = Math.min(clearance, Math.max(lateral - .046, longitudinal - .303));
  return clearance;
}

function forecast(obs, maze) {
  const t = Array.from({ length: HORIZON + 1 }, () => []);
  const add = (p, substeps, bounce, spread = 0) => {
    if (!Number.isFinite(p.vx) || !Number.isFinite(p.vy)) return;
    const s = { x: p.x / maze.s, y: p.y / maze.s, vx: p.vx / maze.s / substeps,
      vy: p.vy / maze.s / substeps, bounces: 0 };
    const length = Math.min(HORIZON, p.ticks_left ?? HORIZON);
    for (let i = 1; i <= length; i++) {
      if (!advance(maze, s, substeps, bounce)) break;
      if (i === 1 && p.owner === obs.my_id && p.ticks_left === rules.weapons.bullet.lifetime_ticks && s.bounces === 0) continue;
      t[i].push({ x: s.x, y: s.y, spread: spread * i });
    }
  };
  for (const b of obs.bullets) add(b, 7, true);
  for (const p of obs.projectiles) {
    const movingMissile = p.kind === 'homing' || p.kind === 'remote';
    add(p, movingMissile ? 5 : 7, !movingMissile, movingMissile ? .008 : 0);
  }
  for (const m of obs.mines) {
    if (m.opacity <= 0) continue;
    for (let i = 1; i <= HORIZON; i++) t[i].push({ x: m.x / maze.s, y: m.y / maze.s, spread: .16 });
  }
  return t;
}

function enemyFutures(maze, enemy, prior) {
  const fx = prior ? enemy.x - prior.x : 0;
  const fy = prior ? enemy.y - prior.y : 0;
  const [ux, uy] = heading(enemy.a);
  const along = fx * ux + fy * uy;
  const speed = Math.abs(along) < .013 ? 0 : along > 0 ? 1 : 2;
  const rotation = prior ? diff(enemy.a, prior.a) : 0;
  const turn = rotation < -5 ? 4 : rotation > 5 ? 8 : 0;
  const options = [
    [speed, .39, 9],
    [speed | turn, .28, 5],
    [0, .15, 0],
    [(speed || 1) | 4, .09, 5],
    [(speed || 1) | 8, .09, 5],
  ];
  return options.map(([key, weight, commitment]) => {
    let p = enemy;
    const frames = [p];
    for (let i = 1; i <= 33; i++) {
      if (i <= commitment) p = drive(maze, p, key, probeNose[enemy.weapon] || 0);
      frames.push(p);
    }
    return { frames, weight };
  });
}

function shotQuality(maze, p, key, futures, weapon, shielded) {
  const [fx, fy] = heading(p.a);
  const step = bulletSpeed / 7;
  const ray = { x: p.x + muzzle * fx, y: p.y + muzzle * fy, vx: fx * step, vy: fy * step, bounces: 0 };
  let quality = 0, near = 0, own = p;
  let hitMask = 0;
  for (let i = 1; i <= 29; i++) {
    advance(maze, ray, 7, true);
    if (i <= 9) {
      own = drive(maze, own, key & 3, probeNose[weapon] || 0);
      if ((i > 1 || ray.bounces) && bodyDistance(own, ray.x, ray.y) < .025) return -1;
    }
    for (let f = 0; f < futures.length; f++) {
      const d = bodyDistance(futures[f].frames[i + 1], ray.x, ray.y);
      if (d <= (shielded ? .18 : 0) && !(hitMask & (1 << f))) {
        hitMask |= 1 << f;
        quality += futures[f].weight * (10 / (9 + i)) * (ray.bounces ? .84 : 1);
      }
      if (!ray.bounces && i < 16 && d < .09) near = Math.max(near, .035 * (1 - d / .1));
    }
    if (hitMask === (1 << futures.length) - 1 || ray.bounces > 4) break;
  }
  return quality + near;
}

function chooseWaypoint(maze, me, enemy, crates, stuck) {
  const from = maze.cell(me.x, me.y);
  if (!enemy) return maze.centers[from];
  const enemyCell = maze.cell(enemy.x, enemy.y);
  const enemyRoute = maze.route(from, enemyCell);
  let goal = enemy;
  let route = enemyRoute;
  for (const c of crates) {
    if (!Number.isFinite(c.x) || !Number.isFinite(c.y)) continue;
    const crate = pose(c, maze.s);
    const path = maze.route(from, maze.cell(crate.x, crate.y));
    if (path.length <= route.length + 1 && (dist(me, enemy) > 2.5 || dist(me, crate) < .7)) {
      goal = crate;
      route = path;
    }
  }
  if (stuck > 12 && dist(me, maze.centers[from]) > .13) return maze.centers[from];
  if (route.length === 1 || maze.clear(me, goal, .27)) return goal;
  if (dist(me, maze.centers[from]) > .17 && !maze.clear(me, maze.centers[route[1]], .25)) return maze.centers[from];
  if (route.length >= 3 && maze.clear(me, maze.centers[route[2]], .27)) return maze.centers[route[2]];
  return maze.centers[route[1]];
}

function riskAt(p, points, time) {
  let risk = 0;
  for (const b of points) {
    const d = bodyDistance(p, b.x, b.y) - b.spread;
    if (d < .065) {
      const cost = d < 0 ? 12 - 38 * d : 7 * sq(1 - d / .065);
      risk = Math.max(risk, cost * (1 - .048 * (time - 1)));
    }
  }
  return risk;
}

function possibleShots(maze, enemy, futures, me) {
  const shots = Array.from({ length: HORIZON + 1 }, () => []);
  if (!enemy || !futures || enemy.live_bullets >= 5 || enemy.weapon !== 'bullet' || dist(me, enemy) > 2.6) return shots;
  const towardMe = angle(me.x - enemy.x, me.y - enemy.y);
  if (Math.abs(diff(towardMe, enemy.a)) > 42) return shots;
  for (const turn of [-10, 0, 10]) {
    const next = futures[0].frames[1];
    const a = enemy.a + turn;
    if (Math.abs(diff(towardMe, a)) > 23) continue;
    const [fx, fy] = heading(a);
    const p = { x: next.x + muzzle * fx, y: next.y + muzzle * fy,
      vx: fx * bulletSpeed / 7, vy: fy * bulletSpeed / 7, bounces: 0 };
    for (let t = 2; t <= HORIZON; t++) {
      advance(maze, p, 7, true);
      if (p.bounces) break;
      shots[t].push({ x: p.x, y: p.y, spread: 0 });
    }
  }
  return shots;
}

function wallProximity(maze, p, radius) {
  return Number(maze.wall(p.x + radius, p.y)) + Number(maze.wall(p.x - radius, p.y))
    + Number(maze.wall(p.x, p.y + radius)) + Number(maze.wall(p.x, p.y - radius));
}

function wallWithin(maze, p, radius) {
  return maze.boxes[maze.cell(p.x, p.y)].some(([x0, y0, x1, y1]) =>
    p.x >= x0 - radius && p.x <= x1 + radius && p.y >= y0 - radius && p.y <= y1 + radius);
}

class Bot {
  constructor() {
    this.round = -1;
    this.prior = null;
    this.stuck = 0;
    this.previousKey = 0;
    this.sim = new SimClient();
  }

  decide(obs) {
    const deadline = performance.now() + 13;
    if (obs.round !== this.round) {
      this.round = obs.round;
      this.maze = new Maze(obs.maze);
      this.prior = null;
      this.previousMe = null;
      this.previousKey = 0;
      this.stuck = 0;
    }
    const maze = this.maze;
    const me = pose(obs.me, maze.s);
    if (!me.alive || obs.phase === 'frozen') return 0;
    const opponent = obs.tanks.find(t => t.id !== me.id && t.alive && (me.team == null || me.team !== t.team));
    const enemy = opponent ? pose(opponent, maze.s) : null;
    const nose = probeNose[me.weapon] || 0;
    const danger = forecast(obs, maze).map((points, t) => points.filter(p =>
      dist(me, p) < .60 + forward * t + p.spread));
    if (this.previousMe && this.previousKey & 3 && dist(me, this.previousMe) < .011) this.stuck++;
    else this.stuck = Math.max(0, this.stuck - 2);

    const range = enemy ? dist(me, enemy) : Infinity;
    const visible = enemy && range < 6 && maze.clear(me, enemy);
    const waypoint = chooseWaypoint(maze, me, enemy, obs.crates, enemy && range > .7 ? this.stuck : 0);
    const waypointDistance = dist(me, waypoint);
    const futures = enemy && range < 4.5 ? enemyFutures(maze, enemy, this.prior) : null;
    const possible = visible ? possibleShots(maze, enemy, futures, me) : null;
    const shotRisk = range < 1.5 ? .24 : .11;
    const risk = (p, t) => riskAt(p, danger[t], t) + (possible ? shotRisk * riskAt(p, possible[t], t) : 0);
    const aimAt = futures ? futures[0].frames[clamp(Math.round((range - muzzle) / bulletSpeed), 1, 18)] : enemy;
    const targetAngle = enemy ? angle(aimAt.x - me.x, aimAt.y - me.y) : me.a;
    const weapon = me.weapon;
    const canFire = enemy && !me.trigger_latched && (weapon !== 'bullet' || me.live_bullets < me.max_bullets);
    const canAttack = enemy && range < 4.1 && ['bullet', 'frag', 'gatling', 'homing', 'remote'].includes(weapon);
    const ammo = me.max_bullets - me.live_bullets;
    const aimWeight = visible && range < 3.6 && ammo > 0 ? clamp(2.7 - .43 * range, 1.0, 2.55) : 0;
    const exact = !me.control_locked && wallWithin(maze, me, .38) &&
      danger.slice(1, 6).some((points, i) => points.some(p => dist(me, p) < .39 + .045 * i));
    if (exact) {
      this.sim.load_obs(obs);
      this.sim.save_slot(0);
    }
    const policy = (p, key, time) => {
      const traveling = Math.max(0, Math.min(waypointDistance, .72) - .12);
      const pursuit = enemy ? (visible && range < 1.45 ? (ammo > 0 ? .95 : -.7) : 4.2) : .18;
      let value = (waypointDistance - dist(p, waypoint)) * pursuit;
      if (enemy && !aimWeight && traveling) {
        const travelAngle = angle(waypoint.x - p.x, waypoint.y - p.y);
        const e = Math.abs(diff(travelAngle, p.a));
        value += traveling * (1 - Math.min(e, 180 - e + 20) / 110) * 1.9;
      }
      if (aimWeight) {
        const angular = Math.abs(diff(angle(aimAt.x - p.x, aimAt.y - p.y), p.a));
        value += aimWeight * (1 - angular / 125);
        if (range < 1.2) value -= Math.max(0, .65 - dist(p, enemy)) * 3;
      }
      if (key & 3 && !enemy) value -= .025 * time;
      if (!enemy || (visible && range < 2)) value -= .23 * wallProximity(maze, p, .36);
      return value;
    };

    let bestKey = 0, best = -Infinity;
    const keysToTry = [this.previousKey, ...ACTIONS.filter(key => key !== this.previousKey)];
    for (const key of keysToTry) {
      if (me.control_locked && key) continue;
      if (best > -Infinity && performance.now() > deadline) break;
      let first = drive(maze, me, key, nose);
      if (exact) {
        this.sim.restore_slot(0);
        const keys = obs.tanks.map(t => t.id === me.id ? key : 0);
        const simulated = this.sim.step(keys).tanks.find(t => t.id === me.id);
        if (!simulated.alive) continue;
        first = pose(simulated, maze.s);
      }
      let shoot = false, offense = 0;
      if (canAttack && (canFire || weapon === 'gatling') && futures) {
        const direct = Math.abs(diff(targetAngle, first.a));
        if (visible || direct < 70 || range < 1.8) {
          const hit = shotQuality(maze, first, key, futures, weapon, enemy.equipment === 'shield');
          const baseThreshold = visible ? (range < 1.65 ? .065 : .13) : .22;
          const reserveThreshold = weapon === 'bullet' && ammo === 1 && range > .75 ? .50 : 0;
          const threshold = Math.max(baseThreshold, reserveThreshold);
          if (hit > threshold) {
            shoot = true;
            offense = 1.55 * hit + .04;
          }
        }
      }
      if ((canFire || weapon === 'gatling') && enemy) {
        const delta = Math.abs(diff(targetAngle, first.a));
        if (weapon === 'laser' && visible && delta < 8) {
          shoot = true;
          offense = 1.15;
        } else if (weapon === 'death_ray' && visible && delta < 10 && range < 4.5) {
          shoot = true;
          offense = 1.1;
        } else if (weapon === 'mine' && range > 1.3 && range < 3 && key & 1) {
          shoot = true;
        } else if (weapon === 'gatling' && me.gatling && me.gatling.spinning && visible && delta < 30) {
          shoot = true;
        }
      }
      if (weapon === 'frag' && me.my_frag && canFire && enemy) {
        const frag = pose(me.my_frag, maze.s);
        shoot = dist(frag, enemy) < .9 && dist(frag, me) > 1.12 && maze.clear(frag, enemy);
        if (shoot) offense = 1.3;
      }
      const initial = risk(first, 1);
      let motion = policy(first, key, 1) * .28 - initial * 1.6;
      let bestContinuation = -Infinity;
      const continuations = me.control_locked ? [0] : ACTIONS;
      let prefix = first, prefixRisk = initial;
      for (let delay = 1; delay <= 4; delay++) {
        if (delay > 1) {
          prefix = drive(maze, prefix, key, nose);
          prefixRisk = Math.max(prefixRisk, risk(prefix, delay));
        }
        if (!exact && (delay === 2 || delay === 3)) continue;
        for (const next of continuations) {
          let p = prefix, worst = prefixRisk;
          let middle = 0;
          for (let i = delay + 1; i <= HORIZON; i++) {
            p = drive(maze, p, next, nose);
            worst = Math.max(worst, risk(p, i));
            if (i === 6) middle = policy(p, next, i);
          }
          const score = .43 * middle + .44 * policy(p, next, HORIZON) - worst - .024 * (key !== next) * (4 - delay);
          if (score > bestContinuation) bestContinuation = score;
        }
      }
      motion += bestContinuation;
      if (key === this.previousKey) motion += .032;
      if (key & 1) motion += enemy ? .012 : 0;
      const score = motion + offense;
      if (score > best) {
        best = score;
        bestKey = key | (shoot ? 16 : 0);
      }
    }
    this.prior = enemy;
    this.previousMe = me;
    this.previousKey = bestKey & 15;
    return bestKey;
  }
}

const bot = new Bot();
let history = [];
let historyRound = -1;
const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
input.on('line', line => {
  const obs = JSON.parse(line);
  if (obs.type !== 'tick') return;
  const key = bot.decide(obs);
  process.stdout.write(JSON.stringify({
    round: obs.round, tick: obs.tick,
    f: Boolean(key & 1), b: Boolean(key & 2), l: Boolean(key & 4), r: Boolean(key & 8), shoot: Boolean(key & 16),
  }) + '\n');
  if (log) {
    if (historyRound !== obs.round) {
      history = [];
      historyRound = obs.round;
    }
    history.push({ obs, key });
    if (history.length > 15) history.shift();
    if (obs.events.some(e => e.kind === 'kill' && e.victim === obs.my_id)
        || (obs.me.alive && obs.tick > 300 && obs.tick % 300 === 0)) {
      fs.appendFileSync(log, JSON.stringify(history) + '\n');
    }
  }
});
