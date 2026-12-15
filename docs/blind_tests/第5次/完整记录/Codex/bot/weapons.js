'use strict';

const {FORWARD, BACK, LEFT, RIGHT, RAD, SIN, COS, TOP, angle, heading, bearing, diff, distance,
  advance, hullMargin, segmentDistance} = require('./physics');

const HORIZON = 14;
const FORECAST = 38;
const MUZZLE = .28125;

function forecast(maze, tank, prior) {
  const pose = {x: tank.x, y: tank.y, a: tank.a, nose: tank.nose};
  const path = [pose];
  const stopped = [pose];
  const middle = [pose];
  const vx = prior ? tank.x - prior.x : 0;
  const vy = prior ? tank.y - prior.y : 0;
  const direction = vx * SIN[tank.a] + vy * COS[tank.a];
  const turn = prior ? diff(tank.a, prior.a) : 0;
  const move = direction > .028 ? FORWARD : direction < -.025 ? BACK : 0;
  const rotate = turn > 5 ? RIGHT : turn < -5 ? LEFT : 0;
  const p = {...pose};
  for (let t = 1; t <= FORECAST; t++) {
    if (!tank.control_locked) maze.drive(p, move | (t <= 2 ? rotate : 0), tank.nose);
    path.push({...p});
    stopped.push(pose);
    middle.push({x: (p.x + pose.x) / 2, y: (p.y + pose.y) / 2, a: p.a, nose: tank.nose});
  }
  tank.motion = [path, middle, stopped];
  tank.moving = !!move;
  tank.move = move;
  tank.rotate = rotate;
}

function muzzle(p, speed) {
  return {x: p.x + MUZZLE * SIN[p.a], y: p.y + MUZZLE * COS[p.a],
    vx: speed * SIN[p.a], vy: speed * COS[p.a], bounce: false};
}

function normalize(p, scale) {
  return {...p, x: p.x / scale, y: p.y / scale, vx: (p.vx || 0) / scale, vy: (p.vy || 0) / scale};
}

function aimRay(maze, shooter, targets, time) {
  const start = muzzle(shooter, 0);
  const x = SIN[shooter.a];
  const y = COS[shooter.a];
  let bend = 0;
  let closest = Infinity;
  for (const other of targets) {
    if (other.id === shooter.id) continue;
    const target = other.motion ? other.motion[0][time] : other;
    const dx = target.x - start.x;
    const dy = target.y - start.y;
    const ahead = dx * x + dy * y;
    const side = dx * -y + dy * x;
    if (ahead < 0 || Math.abs(side) > ahead * .8 || ahead >= closest) continue;
    closest = ahead;
    const limit = Math.min(13, 3 + ahead * 1.85);
    bend = Math.max(-limit, Math.min(limit, Math.atan2(side, ahead) / RAD));
  }
  const a = (shooter.a + bend) * RAD;
  const vx = Math.sin(a);
  const vy = -Math.cos(a);
  const outer = maze.outer;
  const dx = Math.abs(vx) < 1e-9 ? Infinity : (vx > 0 ? outer.maxX - start.x : outer.minX - start.x) / vx;
  const dy = Math.abs(vy) < 1e-9 ? Infinity : (vy > 0 ? outer.maxY - start.y : outer.minY - start.y) / vy;
  const len = Math.min(Math.max(0, dx), Math.max(0, dy), 30);
  return {ax: start.x, ay: start.y, bx: start.x + vx * len, by: start.y + vy * len};
}

function dangerForecast(ctx) {
  const {maze, obs, me, others} = ctx;
  let guidedNearby = false;
  const clouds = Array.from({length: HORIZON + 1}, () => []);
  const beams = Array.from({length: HORIZON + 1}, () => []);
  const add = (t, x, y, type, radius = 0, strength = 1) => {
    if (Math.abs(x - me.x) + Math.abs(y - me.y) > .65 + t * .12) return;
    clouds[t].push({x, y, type, radius, strength});
  };
  for (const source of [obs.bullets, obs.projectiles]) {
    for (const raw of source || []) {
      const p = normalize(raw, maze.scale);
      const kind = p.kind || 'bullet';
      const speed = Math.hypot(p.vx, p.vy);
      if (speed < .001 || distance(p, me) > .65 + (speed + .08) * HORIZON) continue;
      const limit = Math.min(HORIZON, p.ticks_left ?? HORIZON);
      const fragment = kind === 'fragment' || kind === 'shrapnel' || p.ticks_left == null;
      const guided = kind === 'remote' || kind === 'homing';
      if (guided && distance(p, me) < 2.2) guidedNearby = true;
      for (let t = 1; t <= limit; t++) {
        if (kind === 'homing' && (p.locked || raw.ticks_left - t <= 200)) {
          const victim = p.target === me.id ? me : others.find(other => other.id === p.target);
          if (victim) {
            const position = victim.motion ? victim.motion[0][t] : victim;
            const goal = maze.waypoint(p, position, .03);
            const aim = heading(bearing(goal.x - p.x, goal.y - p.y));
            p.vx += .024 * SIN[aim];
            p.vy += .024 * COS[aim];
            const scale = .09 / Math.max(.09, Math.hypot(p.vx, p.vy));
            p.vx *= scale;
            p.vy *= scale;
          }
        }
        if (!advance(maze, p, guided ? 5 : 7, !fragment)) break;
        if (kind === 'bullet' && p.owner === me.id && raw.ticks_left === 250 && t === 1 && !p.bounce) continue;
        if (kind === 'gatling' && raw.ticks_left > 123 && raw.ticks_left - t > 123) continue;
        add(t, p.x, p.y, kind, guided ? .007 * t : 0, guided && t > 7 ? .55 : 1);
        if (kind === 'frag' && t >= 2 && t % 2 === 0 && distance(p, me) < 1.4
            && maze.clear(p.x, p.y, me.x, me.y, .018)) {
          add(t, p.x, p.y, 'mine', .77, p.owner === me.id ? .15 : .25);
        }
      }
    }
  }
  for (const mine of ctx.mines) {
    if (distance(mine, me) > 2.8) continue;
    for (let t = 1; t <= HORIZON; t++) {
      if (mine.countdown && (mine.detonation_left ?? 6) <= t) {
        if (maze.clear(mine.x, mine.y, me.x, me.y)) add(t, mine.x, mine.y, 'mine', .83, .74);
      } else if ((mine.deadly_delay || 0) <= t && mine.settled) {
        add(t, mine.x, mine.y, 'mine', .36, .45);
      }
    }
  }
  for (const ray of obs.death_rays || []) {
    if (ray.owner === me.id) continue;
    const shooter = others.find(t => t.id === ray.owner);
    const charge = ray.phase === 'charging';
    const line = charge && shooter ? aimRay(maze, shooter, [me, ...others], Math.min(ray.warmup_left, 20)) : {
      ax: ray.origin[0] / maze.scale, ay: ray.origin[1] / maze.scale,
      bx: ray.end[0] / maze.scale, by: ray.end[1] / maze.scale,
    };
    for (let t = charge ? Math.max(1, ray.warmup_left - 1) : 1;
      t <= Math.min(HORIZON, charge ? HORIZON : ray.active_left); t++) beams[t].push(line);
  }
  for (const laser of obs.lasers || []) {
    const shooter = [me, ...others].find(t => t.id === laser.owner);
    if (!shooter) continue;
    const already = Math.floor((laser.points?.length || 0) / 70);
    const ray = muzzle(shooter, .02);
    for (let i = 1; i <= 560; i++) {
      if (!advance(maze, ray, 1)) break;
      if (i <= 7) continue;
      const time = Math.ceil(i / 70) - already;
      if (time >= 1 && (i % 5 === 0 || ray.bounce)) {
        add(time, ray.x, ray.y, 'laser', .016);
        ray.bounce = false;
      }
    }
  }
  predictEnemyFire(ctx, add);
  return {clouds, beams, guidedNearby, active: clouds.some(list => list.length) || beams.some(list => list.length)};
}

function predictEnemyFire(ctx, add) {
  const {maze, me, enemies, obs} = ctx;
  const immediate = enemies.filter(e => distance(me, e) < (e.weapon === 'laser' ? 3.65 : 2.15))
    .sort((a, b) => distance(me, a) - distance(me, b)).slice(0, 3);
  for (const enemy of immediate) {
    if (enemy.equipment?.kind === 'el_toro' && enemy.equipment.phase !== 'ready') {
      const start = enemy.equipment.phase === 'charge' ? Math.max(1, enemy.equipment.ticks) : 1;
      const p = {x: enemy.x, y: enemy.y, vx: .16 * SIN[enemy.a], vy: .16 * COS[enemy.a]};
      for (let t = start; t <= HORIZON; t++) {
        if (!advance(maze, p, 5, false) || maze.blocked(p.x, p.y, .16)) break;
        add(t, p.x, p.y, 'mine', .39, .9);
      }
    }
    if (enemy.control_locked || enemy.equipment?.kind === 'el_toro' || enemy.mines_left > 0) continue;
    if (obs.events?.some(e => e.kind === 'weapon_fired' && e.owner === enemy.id)) continue;
    const laser = enemy.weapon === 'laser';
    if (!laser && enemy.weapon !== 'bullet' && enemy.weapon !== 'gatling' && enemy.weapon !== 'frag') continue;
    if (enemy.weapon === 'bullet' && enemy.live_bullets >= me.max_bullets) continue;
    const from = bearing(me.x - enemy.x, me.y - enemy.y);
    if (!laser && Math.abs(diff(from, enemy.a)) > 31) continue;
    if (laser) {
      const p = muzzle(enemy, .02);
      if (maze.blocked(p.x, p.y)) continue;
      for (let i = 1; i <= 380; i++) {
        advance(maze, p, 1);
        if (i > 7 && i % 5 === 0) add(1 + Math.ceil(i / 70), p.x, p.y, 'laser', .01, .27);
      }
      continue;
    }
    const p = muzzle(enemy.motion[0][1], enemy.weapon === 'gatling' ? .11 : .09);
    if (maze.blocked(p.x, p.y) || !maze.clear(enemy.x, enemy.y, me.x, me.y, .004)) continue;
    const short = distance(me, enemy) < 1.22;
    const canReply = me.live_bullets < me.max_bullets && Math.abs(diff(angle(from + 180), me.a)) < 19;
    const weight = canReply && !short ? .095 : short ? .36 : .22;
    for (let t = 2; t <= 11; t++) {
      advance(maze, p, 7);
      add(t, p.x, p.y, 'bullet', .014, weight);
    }
  }
}

function riskAt(p, t, hazard, me) {
  let hard = 0;
  let soft = 0;
  for (const point of hazard.clouds[t]) {
    if (Math.abs(point.x - p.x) > .48 + point.radius || Math.abs(point.y - p.y) > .48 + point.radius) continue;
    const margin = point.type === 'mine' ? distance(p, point) - point.radius : hullMargin(point.x, point.y, p) - point.radius;
    if (margin > .145) continue;
    const shield = point.type === 'bullet' && me.equipment?.kind === 'shield' ? .30 : 1;
    if (margin <= .012) hard += (1 + Math.min(.17, .012 - margin) * 3) * point.strength * shield;
    else soft += (.145 - margin) * point.strength * shield;
  }
  for (const beam of hazard.beams[t]) {
    const d = segmentDistance(p.x, p.y, beam.ax, beam.ay, beam.bx, beam.by);
    if (d < .25) hard += 1.8;
    else if (d < .42) soft += .42 - d;
  }
  return hard * Math.max(3.1, 14.4 - t * .71) + soft * (4 - t * .13);
}

function nearHull(p, pose, pad = 0) {
  return Math.abs(p.x - pose.x) < .36 + pad && Math.abs(p.y - pose.y) < .36 + pad
    && hullMargin(p.x, p.y, pose) < pad;
}

function enemyChance(p, target, time, padding) {
  if (distance(p, target) > .42 + Math.min(FORECAST, time) * .08 + padding) return 0;
  const tr = target.motion;
  const t = Math.min(time, FORECAST);
  const major = nearHull(p, tr[0][t], padding);
  if (!target.moving) return major ? .97 : 0;
  return (major ? .56 : 0) + (nearHull(p, tr[1][t], padding) ? .27 : 0) + (nearHull(p, tr[2][t], padding) ? .17 : 0);
}

function alliedRisk(p, allies, t, pad) {
  for (const a of allies) {
    if (nearHull(p, a, pad) || nearHull(p, a.motion[0][Math.min(t, FORECAST)], pad)) return 1;
  }
  return 0;
}

function shotBallistic(ctx, plan, weapon) {
  const {maze, me, enemies, allies} = ctx;
  const pose = plan.path[1];
  const gatling = weapon === 'gatling';
  const remote = weapon === 'remote';
  const shell = weapon === 'frag';
  const homing = weapon === 'homing';
  const toro = weapon === 'el_toro';
  const bullet = weapon === 'bullet';
  const p = muzzle(pose, toro ? .16 : gatling ? .11 : .09);
  if (toro) {
    p.x = pose.x;
    p.y = pose.y;
  }
  if (maze.blocked(p.x, p.y, .005)) return 0;
  const steps = remote || homing ? 5 : 7;
  const limit = toro ? 15 : shell || homing ? 37 : 30;
  let reward = 0;
  let penalty = 0;
  let first = 99;
  let shieldContact = false;
  for (let i = 1; i <= limit; i++) {
    const t = i + (toro ? 10 : gatling && !me.gatling?.active ? Math.min(10, me.gatling?.warmup_left || 10) : 1);
    if (!advance(maze, p, steps, !toro)) break;
    if (toro && maze.blocked(p.x, p.y, .17)) break;
    const ourFuture = remote ? pose : plan.path[Math.min(t, HORIZON)];
    const immune = bullet && i === 1 && !p.bounce;
    if (!toro && !immune && (i >= 2 || !gatling) && nearHull(p, ourFuture, .008)) {
      penalty = Math.max(penalty, i < first ? (i <= 11 || remote ? 2.1 : .70) : .12);
    }
    if (alliedRisk(p, allies, t, toro ? .19 : .03)) penalty = Math.max(penalty, i <= first ? 1.7 : .36);
    for (const target of enemies) {
      const shield = bullet && target.equipment?.kind === 'shield' && target.equipment.impacts_left > 0;
      const targetPose = target.motion[0][Math.min(t, FORECAST)];
      const shieldRadius = shield ? Math.max(.23, target.equipment.radius / maze.scale) : 0;
      if (shield && !shieldContact && distance(p, targetPose) < shieldRadius) {
        const dx = p.x - targetPose.x;
        const dy = p.y - targetPose.y;
        const dp = (dx * p.vx + dy * p.vy) / (dx * dx + dy * dy || 1);
        if (dp < 0) {
          p.vx -= 2 * dx * dp;
          p.vy -= 2 * dy * dp;
          shieldContact = true;
          reward = Math.max(reward, .7 / (1 + i * .03));
          continue;
        }
      }
      const chance = shield ? 0 : enemyChance(p, target, t, toro ? .17 : .018);
      if (chance > .45) first = Math.min(first, i);
      reward = Math.max(reward, chance * 2.05 / (1 + i * .035));
      if (shell && i >= 5 && (i % 3 === 0 || chance)) {
        const d = distance(p, targetPose);
        if (d < 1.12 && distance(p, ourFuture) > d + .38
            && maze.clear(p.x, p.y, targetPose.x, targetPose.y)) reward = Math.max(reward, .60 + .52 * (1.12 - d));
      }
    }
    if (first < i - 4 && reward > 1.3 && !allies.length && !p.bounce) break;
  }
  if (homing && reward < .74 && enemies.some(t => distance(pose, t) < 4.4)
      && distance(p, pose) > 1.6 && maze.routeLength(p, pose) > .78 * Math.min(...enemies.map(t => maze.routeLength(p, t)))) reward = .74;
  if (remote && reward < .66 && !p.bounce && enemies.some(t => ctx.maze.routeLength(pose, t) < 3.3)) reward = .66;
  return reward - penalty;
}

function shotLaser(ctx, plan) {
  const {maze, allies, enemies} = ctx;
  const pose = plan.path[1];
  const p = muzzle(pose, .02);
  if (maze.blocked(p.x, p.y)) return 0;
  let best = 0;
  for (let i = 1; i <= 560; i++) {
    advance(maze, p, 1);
    if (i <= 7) continue;
    const t = 1 + Math.ceil(i / 70);
    if (nearHull(p, pose, .015) || alliedRisk(p, allies, t, .04)) return -2;
    if (i % 3 !== 0) continue;
    for (const e of enemies) best = Math.max(best, enemyChance(p, e, t, .016) * (2.55 - .075 * t));
  }
  return best;
}

function shotDeathRay(ctx, plan) {
  const {maze, allies, enemies, me, others, hazard} = ctx;
  const pose = {...plan.path[1], id: me.id};
  const line = aimRay(maze, pose, others, 15);
  const gap = (p) => segmentDistance(p.x, p.y, line.ax, line.ay, line.bx, line.by);
  if (allies.some(t => gap(t) < .35 || gap(t.motion[0][12]) < .35)) return -2;
  let best = 0;
  for (const e of enemies) {
    let score = 0;
    for (let i = 0; i < 3; i++) {
      const d = Math.min(gap(e.motion[i][15]), gap(e.motion[i][20]));
      if (d < .30) score += (1 - d / .38) * (i === 0 ? 1.55 : .9);
    }
    best = Math.max(best, score);
  }
  if (best > .5 && hazard.active) {
    for (let t = 2; t <= HORIZON; t++) if (riskAt(pose, t, hazard, me) > 3) return 0;
  }
  return best;
}

function fragCommand(ctx, plan) {
  const raw = ctx.obs.me.my_frag || (ctx.obs.projectiles || []).find(p => p.owner === ctx.me.id && p.kind === 'frag');
  if (!raw) return null;
  const {maze, me, allies, enemies} = ctx;
  const frag = normalize(raw, maze.scale);
  if (distance(frag, me) < .74) return false;
  if (allies.some(a => distance(frag, a) < 1.75 && maze.clear(frag.x, frag.y, a.x, a.y))) return false;
  const target = enemies.find(e => distance(frag, e) < 1.17 && maze.clear(frag.x, frag.y, e.x, e.y, .005));
  if (!target) return false;
  const size = distance(target, frag) < .45 ? 1.95 : 2.32;
  for (const t of [1, 3, 6, 9]) {
    const p = plan.path[t];
    if (distance(p, frag) < size && maze.clear(frag.x, frag.y, p.x, p.y, .003)) return false;
  }
  return true;
}

function missileStep(maze, p, turn) {
  p.a = angle(p.a + turn);
  const a = heading(p.a);
  const vx = .74 * p.vx + .26 * .09 * SIN[a];
  const vy = .74 * p.vy + .26 * .09 * COS[a];
  const norm = .09 / Math.hypot(vx, vy);
  p.vx = vx * norm;
  p.vy = vy * norm;
  p.bounce = false;
  advance(maze, p, 5);
  if (p.bounce) p.a = bearing(p.vx, p.vy);
}

function guideRemote(ctx) {
  const {me, maze, enemies, allies} = ctx;
  const raw = ctx.obs.me.my_rc_missile || (ctx.obs.projectiles || []).find(p => p.kind === 'remote' && p.owner === me.id);
  if (!raw) return 0;
  const missile = normalize(raw, maze.scale);
  const t = enemies.reduce((best, e) => !best || maze.routeLength(missile, e) < maze.routeLength(missile, best) ? e : best, null);
  const look = t ? t.motion[0][6] : maze.centers.reduce((best, c) => distance(c, me) > distance(best, me) ? c : best);
  const goal = maze.waypoint(missile, look, .035);
  let bestValue = -Infinity;
  let bestTurn = 0;
  const turns = [0, -15, 15];
  for (const first of turns) {
    for (const follow of turns) {
      const p = {...missile, a: raw.angle ?? bearing(missile.vx, missile.vy)};
      let value = 0;
      for (let i = 1; i <= 12; i++) {
        const want = diff(bearing(goal.x - p.x, goal.y - p.y), p.a);
        missileStep(maze, p, i === 1 ? first : i <= 4 ? follow : Math.abs(want) > 9 ? 15 * Math.sign(want) : 0);
        if (nearHull(p, me, .02) || alliedRisk(p, allies, i, .04)) {
          value -= 9 - i * .13;
          break;
        }
        if (t && enemyChance(p, t, i, .025) > .4) {
          value += 5 - i * .09;
          break;
        }
        if (p.bounce) value -= .22;
      }
      value -= distance(p, goal) + .16 * maze.routeLength(p, look) + .02 * Math.abs(first / 15);
      if (value > bestValue) {
        bestValue = value;
        bestTurn = first;
      }
    }
  }
  return bestTurn < 0 ? LEFT : bestTurn > 0 ? RIGHT : 0;
}

module.exports = {HORIZON, MUZZLE, forecast, normalize, dangerForecast, riskAt,
  shotBallistic, shotLaser, shotDeathRay, fragCommand, guideRemote};
