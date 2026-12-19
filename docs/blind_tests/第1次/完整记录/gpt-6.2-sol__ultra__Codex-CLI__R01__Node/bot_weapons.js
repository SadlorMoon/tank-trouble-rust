'use strict';

const DEG = Math.PI / 180;
const LEFT = 4;
const RIGHT = 8;
const MISSILE_TURN = 15;

function angleError(current, desired) {
  return (((desired - current) % 360 + 540) % 360) - 180;
}

function bearing(x, y, targetX, targetY) {
  return Math.atan2(targetX - x, y - targetY) / DEG;
}

function segmentDistanceSquared(x, y, x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const lengthSquared = dx * dx + dy * dy;
  const fraction = lengthSquared === 0 ? 0 : Math.min(1, Math.max(0,
    ((x - x1) * dx + (y - y1) * dy) / lengthSquared));
  const rx = x - x1 - fraction * dx;
  const ry = y - y1 - fraction * dy;
  return rx * rx + ry * ry;
}

function lead(enemy, ticks, world) {
  const x = enemy.x + (enemy.vx || 0) * ticks;
  const y = enemy.y + (enemy.vy || 0) * ticks;
  return world.clear(enemy.x, enemy.y, x, y) ? { x, y } : enemy;
}

function laserShot(obs, enemy, plan, world, muzzleX, muzzleY, ux, uy) {
  const scale = world.S;
  const radius = 0.19 * scale;
  const projected = lead(enemy, 4, world);
  const allies = obs.me.team == null ? [] : (obs.tanks || []).filter(
    (tank) => tank.alive && tank.id !== obs.me.id && tank.team === obs.me.team,
  );
  let enemyHit = false;
  let friendlyHit = false;
  world.trace(muzzleX, muzzleY, ux * 1.4 * scale, uy * 1.4 * scale, 5,
    (x1, y1, x2, y2, tick, bounces) => {
      if (bounces > 4) return true;
      if ((bounces > 0 && segmentDistanceSquared(plan.x, plan.y, x1, y1, x2, y2) < radius ** 2)
        || allies.some((tank) => segmentDistanceSquared(tank.x, tank.y, x1, y1, x2, y2) < radius ** 2)) {
        friendlyHit = true;
        return true;
      }
      if (tick <= 4 && (segmentDistanceSquared(enemy.x, enemy.y, x1, y1, x2, y2) < radius ** 2
        || segmentDistanceSquared(projected.x, projected.y, x1, y1, x2, y2) < (radius * 0.85) ** 2)) {
        enemyHit = true;
      }
      return false;
    });
  return enemyHit && !friendlyHit;
}

function detonateFrag(obs, enemy, plan, world) {
  const frag = obs.me.my_frag;
  if (!frag.can_detonate) return false;
  const target = lead(enemy, 2, world);
  const scale = world.S;
  const enemyDistance = Math.hypot(frag.x - target.x, frag.y - target.y);
  const ownDistance = Math.hypot(frag.x - plan.x, frag.y - plan.y);
  const direct = world.clear(frag.x, frag.y, target.x, target.y);
  const ownDirect = world.clear(frag.x, frag.y, plan.x, plan.y);
  return enemyDistance < scale * (direct ? 1.2 : 0.55)
    && ownDistance > scale * (ownDirect ? 0.85 : 0.58)
    && ownDistance > enemyDistance + scale * (ownDirect ? 0.4 : 0.1);
}

// Null delegates ordinary bullet fire to the caller. Booleans are complete trigger decisions.
function specialFire(obs, enemy, plan, world, quality) {
  const me = obs.me;
  const weapon = me.weapon || 'bullet';
  const toro = weapon === 'bullet' && me.equipment?.kind === 'el_toro';
  if (weapon === 'bullet' && !me.my_frag && !toro) return null;
  if (weapon === 'gatling' && me.gatling?.active) return true;
  if (!enemy || me.control_locked || me.trigger_latched || me.my_rc_missile || me.my_death_ray) return false;
  if (me.my_frag) return detonateFrag(obs, enemy, plan, world);

  const scale = world.S;
  const angle = plan.angle;
  const ux = Math.sin(angle * DEG);
  const uy = -Math.cos(angle * DEG);
  const muzzleX = plan.x + ux * scale * 0.28125;
  const muzzleY = plan.y + uy * scale * 0.28125;
  const distance = Math.hypot(enemy.x - plan.x, enemy.y - plan.y) / scale;
  const error = Math.abs(angleError(angle, bearing(plan.x, plan.y, enemy.x, enemy.y)));

  // The death ray stays active across a broad window and pierces maze walls.
  if (weapon === 'death_ray') {
    const target = lead(enemy, 8, world);
    const predictedError = Math.abs(angleError(angle, bearing(plan.x, plan.y, target.x, target.y)));
    return Math.min(error, predictedError) <= 6.5;
  }
  if (toro) {
    return distance > 0.45 && distance < 2.55 && error < 16
      && world.clear(plan.x, plan.y, enemy.x, enemy.y, 0.1 * scale);
  }

  if (!world.clear(plan.x, plan.y, muzzleX, muzzleY)) return false;
  if (weapon === 'laser') return laserShot(obs, enemy, plan, world, muzzleX, muzzleY, ux, uy);
  const direct = world.clear(muzzleX, muzzleY, enemy.x, enemy.y);

  switch (weapon) {
    case 'frag':
      return distance > 0.45 && (quality >= 0.42 || (direct && distance < 2.8 && error < 13));
    case 'gatling':
      return distance < 2.8 && direct && error < 17;
    case 'homing':
      return distance > 0.5 && (quality >= 0.48 || (direct && distance < 1.5 && error < 9));
    case 'remote': {
      if (enemy.equipment?.kind === 'shield') return false;
      const safeLaunch = world.clear(muzzleX, muzzleY,
        muzzleX + ux * scale * 0.32, muzzleY + uy * scale * 0.32);
      return safeLaunch && direct && distance > 0.55 && distance < 2.15 && error < 16;
    }
    case 'mine': {
      if (me.mines_left === 0 || distance < 0.85 || distance > 3.2 || error > 28) return false;
      const trapX = muzzleX + ux * scale * 0.6;
      const trapY = muzzleY + uy * scale * 0.6;
      return world.clear(muzzleX, muzzleY, trapX, trapY)
        && !(obs.mines || []).some((mine) => mine.owner === me.id
          && Math.hypot(mine.x - trapX, mine.y - trapY) < scale * 0.65);
    }
    default:
      return false;
  }
}

// A cell route supplies a visible waypoint when the missile and enemy are separated by walls.
function missileWaypoint(obs, missile, enemy, world) {
  const distance = Math.hypot(enemy.x - missile.x, enemy.y - missile.y);
  const target = lead(enemy, Math.min(8, distance / (0.09 * world.S)), world);
  if (world.clear(missile.x, missile.y, target.x, target.y)) return target;
  if (world.clear(missile.x, missile.y, enemy.x, enemy.y)) return enemy;

  const { width, height } = obs.maze;
  const scale = world.S;
  const center = (cell) => ({ x: (cell % width + 0.5) * scale, y: (Math.floor(cell / width) + 0.5) * scale });
  const findCell = (point) => {
    const col = Math.min(width - 1, Math.max(0, Math.floor(point.x / scale)));
    const row = Math.min(height - 1, Math.max(0, Math.floor(point.y / scale)));
    return row * width + col;
  };
  const start = findCell(missile);
  const goal = findCell(enemy);
  if (start === goal) return enemy;

  const parent = new Int32Array(width * height).fill(-1);
  const queue = [start];
  parent[start] = start;
  for (let head = 0; head < queue.length && parent[goal] === -1; head++) {
    const cell = queue[head];
    const point = center(cell);
    const neighbors = [];
    if (cell % width > 0) neighbors.push(cell - 1);
    if (cell % width < width - 1) neighbors.push(cell + 1);
    if (cell >= width) neighbors.push(cell - width);
    if (cell < width * (height - 1)) neighbors.push(cell + width);
    for (const neighbor of neighbors) {
      if (parent[neighbor] !== -1) continue;
      const next = center(neighbor);
      if (!world.clear(point.x, point.y, next.x, next.y)) continue;
      parent[neighbor] = cell;
      queue.push(neighbor);
    }
  }
  if (parent[goal] === -1) return center(start);
  for (let cell = goal; cell !== start; cell = parent[cell]) {
    const next = center(cell);
    if (world.clear(missile.x, missile.y, next.x, next.y, 0.025 * scale)) return next;
  }
  return center(start);
}

function steerMissile(obs, enemy, world) {
  const missile = obs.me.my_rc_missile;
  if (!missile || !enemy) return 0;
  const scale = world.S;
  const waypoint = missileWaypoint(obs, missile, enemy, world);
  const speed = scale * 0.09;
  let bestScore = Infinity;
  let action = 0;

  // Check all three first inputs, then correct toward the waypoint over a short horizon.
  for (const turn of [0, -MISSILE_TURN, MISSILE_TURN]) {
    let x = missile.x;
    let y = missile.y;
    let angle = missile.angle + turn;
    const startingError = angleError(angle, bearing(x, y, waypoint.x, waypoint.y));
    let cost = scale * (Math.abs(startingError) / 3600 + (turn === 0 ? 0 : 0.002));
    for (let tick = 0; tick < 6; tick++) {
      if (tick !== 0) {
        const error = angleError(angle, bearing(x, y, waypoint.x, waypoint.y));
        if (Math.abs(error) > MISSILE_TURN / 2) angle += Math.sign(error) * MISSILE_TURN;
      }
      const vx = Math.sin(angle * DEG) * speed;
      const vy = -Math.cos(angle * DEG) * speed;
      world.trace(x, y, vx, vy, 1, (x1, y1, x2, y2, simulatedTick, bounces) => {
        x = x2;
        y = y2;
        if (Math.abs(x2 - x1) + Math.abs(y2 - y1) > 1e-6) {
          angle = bearing(x1, y1, x2, y2);
        }
        if (bounces > 0) cost += scale * 0.12;
        if (segmentDistanceSquared(obs.me.x, obs.me.y, x1, y1, x2, y2) < (scale * 0.2) ** 2) {
          cost += scale * 4;
        }
        return false;
      });
      if (Math.hypot(enemy.x - x, enemy.y - y) < scale * 0.17) {
        cost -= scale * 3;
        break;
      }
      if (Math.hypot(waypoint.x - x, waypoint.y - y) < speed) break;
    }
    const score = cost + Math.hypot(waypoint.x - x, waypoint.y - y);
    if (score < bestScore) {
      bestScore = score;
      action = turn < 0 ? LEFT : turn > 0 ? RIGHT : 0;
    }
  }
  return action;
}

module.exports = { specialFire, steerMissile };
