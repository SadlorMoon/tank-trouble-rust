'use strict';

const DEG = Math.PI / 180;
const BULLET_LIFETIME = 250;
const GATLING_LIFETIME = 125;
const HOMING_STARTUP = 50;
const LASER_STEPS = 70;
const LASER_LIFETIME = 8;
const DEATH_RAY_WARMUP = 15;
const DEATH_RAY_ACTIVE = 30;

function addPoint(ticks, tick, x, y, r, owner, hard) {
    ticks[tick].push({ x, y, r, owner, hard });
}

function addPath(ticks, points, first, last, r, owner, hard) {
    for (let i = 1; i < points.length; i += 1) {
        const [x, y] = points[i - 1];
        const [x2, y2] = points[i];
        if (x === x2 && y === y2) continue;
        const segment = { x, y, x2, y2, r, owner, hard, piercesShield: true };
        for (let t = first; t <= last; t += 1) ticks[t].push(segment);
    }
}

function pathCorners(points) {
    if (points.length < 3) return points;
    const corners = [points[0]];
    let previous = points[0];
    let vx = 0;
    let vy = 0;
    for (let i = 1; i < points.length; i += 1) {
        const point = points[i];
        const dx = point[0] - previous[0];
        const dy = point[1] - previous[1];
        if (dx === 0 && dy === 0) continue;
        if (Math.abs(vx * dy - vy * dx) > 1e-6 || vx * dx + vy * dy < 0) {
            corners.push(previous);
        }
        previous = point;
        vx = dx;
        vy = dy;
    }
    corners.push(previous);
    return corners;
}

function addBullets(ticks, obs, geo, myId) {
    for (const bullet of obs.bullets ?? []) {
        let { x, y, vx, vy } = bullet;
        const { owner } = bullet;
        const life = bullet.ticks_left ?? BULLET_LIFETIME;
        const last = Math.min(ticks.length - 1, life);
        const justFired = bullet.ticks_left === BULLET_LIFETIME;
        if (!justFired) addPoint(ticks, 0, x, y, 0, owner, true);
        for (let t = 1; t <= last; t += 1) {
            let bounced;
            [x, y, vx, vy, bounced] = geo.advance(x, y, vx, vy, 7);
            // A new bullet only loses first-move immunity on a bounce.
            if (!(justFired && t === 1 && owner === myId && !bounced)) {
                addPoint(ticks, t, x, y, 0, owner, true);
            }
        }
    }
}

function nearestTank(tanks, x, y) {
    let nearest;
    let best = Infinity;
    for (const tank of tanks) {
        const dx = tank.x - x;
        const dy = tank.y - y;
        const distance = dx * dx + dy * dy;
        if (distance < best) {
            nearest = tank;
            best = distance;
        }
    }
    return nearest;
}

function addProjectiles(ticks, obs, geo, myId, unit) {
    const tanks = (obs.tanks ?? []).filter(tank => tank.alive);
    for (const projectile of obs.projectiles ?? []) {
        let { x, y, vx, vy } = projectile;
        const { owner, angle } = projectile;
        const kind = projectile.kind ?? '';
        const homing = kind.includes('homing');
        const remote = kind.includes('remote') || kind === 'rc' || kind.startsWith('rc_');
        const gatling = kind.includes('gatling');
        const frag = kind === 'frag' || kind === 'frag_shell' || kind === 'frag_grenade';
        const defaultLife = gatling ? GATLING_LIFETIME : BULLET_LIFETIME;
        // Live fragments can report zero ticks_left throughout their visible flight.
        const life = kind === 'fragment' && projectile.ticks_left === 0
            ? ticks.length - 1
            : projectile.ticks_left ?? defaultLife;
        const age = defaultLife - life;
        const last = Math.min(ticks.length - 1, life);
        const steps = homing || remote ? 5 : 7;
        const speed = Math.hypot(vx, vy);
        const steer = remote && Number.isFinite(angle) && speed > 0;
        // The SDK's steering sample fits a 20:7 blend before normalizing speed.
        const steerX = steer ? Math.sin(angle * DEG) * speed * 7 : 0;
        const steerY = steer ? -Math.cos(angle * DEG) * speed * 7 : 0;
        const observedTarget = homing ? tanks.find(tank => tank.id === projectile.target) : undefined;

        for (let t = 0; t <= last; t += 1) {
            if (t > 0) {
                if (steer) {
                    const nextVx = vx * 20 + steerX;
                    const nextVy = vy * 20 + steerY;
                    const length = Math.hypot(nextVx, nextVy) || 1;
                    vx = nextVx * speed / length;
                    vy = nextVy * speed / length;
                }
                if (homing && (observedTarget || age + t >= HOMING_STARTUP)) {
                    const aim = t === 1 && observedTarget ? observedTarget : nearestTank(tanks, x, y);
                    if (aim) {
                        const dx = aim.x - x;
                        const dy = aim.y - y;
                        const distance = Math.hypot(dx, dy) || 1;
                        vx += dx * 0.12 * unit / distance;
                        vy += dy * 0.12 * unit / distance;
                    }
                }
                [x, y, vx, vy] = geo.advance(x, y, vx, vy, steps);
            }
            if (!(gatling && owner === myId && age + t < 2)) {
                addPoint(ticks, t, x, y, 0, owner, true);
            }
            if (frag && owner !== myId && t <= 5) {
                // The enemy can detonate the shell before its nominal path reaches us.
                addPoint(ticks, t, x, y, geo.scale * 0.42, owner, false);
            }
            if (remote && owner !== myId && t >= 2) {
                const steeringRoom = Math.min(geo.scale * 0.35, 0.035 * speed * t * t);
                addPoint(ticks, t, x, y, geo.scale * 0.23 + steeringRoom, owner, false);
            }
        }
    }
}

function addMines(ticks, obs, unit) {
    for (const mine of obs.mines ?? []) {
        if (!(mine.opacity > 0)) continue;
        const { x, y, owner } = mine;
        const last = ticks.length - 1;
        const r = (mine.trigger_radius ?? 6.25 * unit) + 14.5 * unit;
        const first = Math.max(0, (mine.deadly_delay ?? 0) - 3);
        if (!mine.countdown) {
            for (let t = first; t <= last; t += 1) ticks[t].push({ x, y, r, owner, hard: false, mine: true });
            continue;
        }
        const detonation = mine.detonation_left ?? 6;
        for (let t = 0; t <= Math.min(last, detonation + 5); t += 1) {
            const radius = t >= detonation ? r + (t - detonation + 3) * 3 * unit : r + 2 * unit;
            ticks[t].push({ x, y, r: radius, owner, hard: false, mine: true, armed: true });
        }
    }
}

function isCharging(phase) {
    return /warm|charg|wind/i.test(phase ?? '');
}

function addLaserFront(ticks, geo, owner, x, y, vx, vy, life, unit) {
    for (let t = 1; t <= life; t += 1) {
        const corners = [[x, y]];
        const endX = x + vx * LASER_STEPS;
        const endY = y + vy * LASER_STEPS;
        if (geo.clear(x, y, endX, endY)) {
            x = endX;
            y = endY;
        } else {
            for (let i = 0; i < LASER_STEPS; i += 1) {
                const previousX = x;
                const previousY = y;
                let bounced;
                [x, y, vx, vy, bounced] = geo.advance(x, y, vx, vy, 1);
                if (bounced) corners.push([previousX, previousY]);
            }
        }
        corners.push([x, y]);
        const hard = t <= 2;
        addPath(ticks, corners, t, t, hard ? 0 : 14 * unit, owner, hard);
    }
}

function addBeams(ticks, obs, geo, myId, unit) {
    const horizon = ticks.length - 1;
    for (const beam of obs.lasers ?? []) {
        const points = pathCorners(beam.points);
        addPath(ticks, points, 0, Math.min(horizon, 2), 0, beam.owner, true);
        if (beam.owner === myId || horizon === 0) continue;

        // A fired laser can have an empty path until the very next observation.
        const launched = beam.points.length === 0 && obs.events?.find(event =>
            event.kind === 'weapon_fired' && event.weapon === 'laser' && event.owner === beam.owner);
        if (launched) {
            const vx = unit * Math.sin(launched.angle * DEG);
            const vy = -unit * Math.cos(launched.angle * DEG);
            addLaserFront(ticks, geo, beam.owner, launched.x, launched.y, vx, vy,
                Math.min(horizon, LASER_LIFETIME), unit);
        } else if (points.length > 1) {
            const age = Math.ceil(beam.points.length / LASER_STEPS);
            const life = Math.min(horizon, 2, LASER_LIFETIME - age);
            if (life < 1) continue;
            const [x, y] = points.at(-1);
            const [px, py] = points.at(-2);
            const distance = Math.hypot(x - px, y - py);
            if (distance === 0) continue;
            addLaserFront(ticks, geo, beam.owner, x, y, (x - px) * unit / distance,
                (y - py) * unit / distance, life, unit);
        }
    }
    for (const aimer of obs.aimers ?? []) {
        if (aimer.owner !== myId) {
            addPath(ticks, pathCorners(aimer.points), 1, Math.min(horizon, 6), 14 * unit, aimer.owner, false);
        }
    }
    for (const ray of obs.death_rays ?? []) {
        if (ray.owner === myId) continue;
        const points = [ray.origin, ray.end];
        const age = ray.tick ?? 0;
        if (isCharging(ray.phase)) {
            const first = Math.max(1, DEATH_RAY_WARMUP - age);
            addPath(ticks, points, 1, Math.min(horizon, first - 1), 15 * unit, ray.owner, false);
            addPath(ticks, points, first, Math.min(horizon, first + DEATH_RAY_ACTIVE - 1), 0, ray.owner, true);
        } else {
            addPath(ticks, points, 0, Math.min(horizon, DEATH_RAY_ACTIVE - age), 0, ray.owner, true);
        }
    }
}

function addCharges(ticks, obs, geo, myId, unit) {
    for (const tank of obs.tanks ?? []) {
        const equipment = tank.equipment;
        if (!tank.alive || tank.id === myId || equipment?.kind !== 'el_toro') continue;
        const charging = isCharging(equipment.phase);
        if (!charging && !/run|ram|active/i.test(equipment.phase ?? '')) continue;
        const first = charging ? Math.max(1, equipment.ticks ?? 10) : 1;
        const last = Math.min(ticks.length - 1, charging ? first + 14 : equipment.ticks ?? 15);
        let { x, y } = tank;
        const dx = 8 * unit * Math.sin(tank.angle * DEG);
        const dy = -8 * unit * Math.cos(tank.angle * DEG);
        for (let t = first; t <= last; t += 1) {
            if (!geo.clear(x, y, x + dx, y + dy)) break;
            x += dx;
            y += dy;
            addPoint(ticks, t, x, y, 22 * unit, tank.id, false);
        }
    }
}

function buildHazards(obs, geo, horizon) {
    const ticks = Array.from({ length: horizon + 1 }, () => []);
    const myId = obs.my_id ?? obs.me?.id;
    const unit = geo.scale / 50;
    addBullets(ticks, obs, geo, myId);
    addProjectiles(ticks, obs, geo, myId, unit);
    addMines(ticks, obs, unit);
    addBeams(ticks, obs, geo, myId, unit);
    addCharges(ticks, obs, geo, myId, unit);
    return ticks;
}

module.exports = { buildHazards };
