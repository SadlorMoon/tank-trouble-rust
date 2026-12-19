'use strict';

const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');
const { specialFire, steerMissile } = require('./bot_weapons');

const rules = require('./docs/rules.json');
const [FORWARD, BACKWARD, LEFT, RIGHT, FIRE] = [1, 2, 4, 8, 16];
const MOVES = [0, FORWARD, BACKWARD];
const TURNS = [0, LEFT, RIGHT];
const ACTIONS = TURNS.flatMap(turn => MOVES.map(drive => turn | drive));
const SUBSTEPS = rules.tank.substeps_per_tick;
const TURN = rules.tank.turn_deg_per_tick / SUBSTEPS;
const EPS = 1e-6;
const RAD = Math.PI / 180;
const angleDiff = (a, b) => ((a - b + 540) % 360) - 180;
const bearing = (dx, dy) => (Math.atan2(dx, -dy) / RAD + 360) % 360;
const clamp = (value, lower, upper) => Math.max(lower, Math.min(upper, value));

const simulator = new WebAssembly.Instance(new WebAssembly.Module(
    fs.readFileSync(path.join(__dirname, 'sdk', 'sim.wasm')),
)).exports;

function loadBallistics(obs) {
    // The sand box contains just the public walls. Moving hitboxes are handled by the planner.
    const data = Buffer.from(JSON.stringify({ ...obs, me: { ...obs.me, alive: false },
        tanks: obs.tanks.map(tank => ({ ...tank, alive: false })), bullets: [], projectiles: [],
        aimers: [], death_rays: [], lasers: [], mines: [], crates: [], equipment: [], events: [] }));
    const pointer = simulator.sim_alloc(data.length);
    try {
        new Uint8Array(simulator.memory.buffer, pointer, data.length).set(data);
        return simulator.sim_load_obs(pointer, data.length) === 1;
    } finally {
        simulator.sim_dealloc(pointer, data.length);
    }
}

// Earliest intersection of a moving point and a rectangle over one segment.
function entry(x, y, dx, dy, loX, loY, hiX, hiY) {
    if ((dx === 0 && (x < loX || x > hiX)) || (dy === 0 && (y < loY || y > hiY))) return Infinity;
    const nearX = dx === 0 ? -Infinity : ((dx > 0 ? loX : hiX) - x) / dx;
    const farX = dx === 0 ? Infinity : ((dx > 0 ? hiX : loX) - x) / dx;
    const nearY = dy === 0 ? -Infinity : ((dy > 0 ? loY : hiY) - y) / dy;
    const farY = dy === 0 ? Infinity : ((dy > 0 ? hiY : loY) - y) / dy;
    const t = Math.max(nearX, nearY, 0);
    return t <= Math.min(farX, farY, 1) ? t : Infinity;
}

class World {
    constructor(obs) {
        const { maze } = obs;
        this.ballistics = loadBallistics(obs);
        this.S = maze.scale;
        this.width = maze.width;
        this.height = maze.height;
        this.halfWall = maze.wall_thickness / 2;
        this.halfWidth = rules.geometry.hull_half_width_px * rules.geometry.tank_scale_factor * this.S / 100;
        this.halfLength = rules.geometry.hull_half_height_px * rules.geometry.tank_scale_factor * this.S / 100;
        this.muzzle = rules.geometry.muzzle_offset_scale_ratio * this.S;
        this.bulletSpeed = rules.weapons.bullet.speed_units * this.S / 50;
        const r = this.halfWall;
        this.walls = maze.walls.map(wall => {
            const [x1, y1, x2, y2] = wall.map(Math.floor);
            const loX = Math.min(x1, x2) - r, hiX = Math.max(x1, x2) + r;
            const loY = Math.min(y1, y2) - r, hiY = Math.max(y1, y2) + r;
            return { loX, loY, hiX, hiY, x: (loX + hiX) / 2, y: (loY + hiY) / 2,
                rx: (hiX - loX) / 2, ry: (hiY - loY) / 2 };
        });
        this.cells = Array.from({ length: this.width * this.height }, (_, i) => {
            const x = (i % this.width + 0.5) * this.S;
            const y = (Math.floor(i / this.width) + 0.5) * this.S;
            const margin = this.S * 0.83;
            const walls = this.walls.filter(w => Math.abs(x - w.x) < margin + w.rx && Math.abs(y - w.y) < margin + w.ry);
            return { x, y, walls, neighbors: [] };
        });
        this.cells.forEach((cell, index) => {
            for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
                const col = index % this.width + dx, row = Math.floor(index / this.width) + dy;
                if (col < 0 || col >= this.width || row < 0 || row >= this.height) continue;
                const neighbor = col + row * this.width;
                const p = this.cells[neighbor];
                if (this.clear(cell.x, cell.y, p.x, p.y, this.halfWidth)) cell.neighbors.push(neighbor);
            }
        });
    }

    cellIndex(x, y) {
        return clamp(Math.floor(x / this.S), 0, this.width - 1) +
            clamp(Math.floor(y / this.S), 0, this.height - 1) * this.width;
    }

    clear(x, y, x2, y2, padding = 0) {
        const dx = x2 - x, dy = y2 - y;
        const walls = Math.max(Math.abs(dx), Math.abs(dy)) < this.S * 0.19
            ? this.cells[this.cellIndex(x, y)].walls : this.walls;
        for (const w of walls) {
            if (entry(x, y, dx, dy, w.loX - padding, w.loY - padding, w.hiX + padding, w.hiY + padding) !== Infinity) return false;
        }
        return true;
    }

    fits(x, y, sin, cos) {
        const sx = Math.abs(sin), cx = Math.abs(cos);
        const hw = this.halfWidth - 0.35, hl = this.halfLength - 0.35;
        const ex = hw * cx + hl * sx, ey = hw * sx + hl * cx;
        for (const w of this.cells[this.cellIndex(x, y)].walls) {
            const dx = x - w.x, dy = y - w.y;
            const lateral = Math.abs(dx * cos + dy * sin);
            const longitudinal = dx * sin - dy * cos;
            const lateralWall = w.rx * cx + w.ry * sx;
            const longitudinalWall = w.rx * sx + w.ry * cx;
            if (Math.abs(dx) < ex + w.rx && Math.abs(dy) < ey + w.ry &&
                lateral < hw + lateralWall && Math.abs(longitudinal) < hl + longitudinalWall) return false;
            const gunWidth = this.S * 0.04125, gunTip = this.S * 0.3025 - 0.35;
            const gunCenter = (gunTip + hl) / 2, gunHalf = (gunTip - hl) / 2;
            if (lateral < gunWidth + lateralWall && Math.abs(longitudinal + gunCenter) < gunHalf + longitudinalWall &&
                Math.abs(dx + gunCenter * sin) < gunWidth * cx + gunHalf * sx + w.rx &&
                Math.abs(dy - gunCenter * cos) < gunWidth * sx + gunHalf * cx + w.ry) return false;
        }
        return true;
    }

    move(tank, bits) {
        let { x, y, angle } = tank;
        const speed = bits & FORWARD ? rules.tank.forward_speed_units : bits & BACKWARD ? -rules.tank.reverse_speed_units : 0;
        const stride = speed * this.S / (50 * SUBSTEPS);
        const turn = bits & RIGHT ? TURN : bits & LEFT ? -TURN : 0;
        if (bits === 0) {
            const snapped = (Math.round(angle / 10) * 10 + 360) % 360;
            return angle === snapped ? tank : { x, y, angle: snapped };
        }
        for (let step = 0; step < SUBSTEPS; step++) {
            const nextAngle = angle + turn;
            let sin = Math.sin(nextAngle * RAD), cos = Math.cos(nextAngle * RAD);
            const nx = x + sin * stride, ny = y - cos * stride;
            if (this.fits(nx, ny, sin, cos)) {
                x = nx;
                y = ny;
                angle = nextAngle;
                continue;
            }
            if (turn && this.fits(x, y, sin, cos)) angle = nextAngle;
            sin = Math.sin(angle * RAD);
            cos = Math.cos(angle * RAD);
            const tx = x + sin * stride, ty = y - cos * stride;
            if (this.fits(tx, y, sin, cos)) x = tx;
            if (this.fits(x, ty, sin, cos)) y = ty;
        }
        return { x, y, angle: (Math.round(angle / 10) * 10 + 360) % 360 };
    }

    trace(x, y, vx, vy, ticks, onSegment) {
        let bounces = 0;
        for (let tick = 1; tick <= ticks; tick++) {
            let remaining = 1;
            for (let attempt = 0; remaining > EPS && attempt < 4; attempt++) {
                const dx = vx * remaining, dy = vy * remaining;
                let time = 1, normal = 0;
                const walls = Math.max(Math.abs(dx), Math.abs(dy)) < this.S * 0.30
                    ? this.cells[this.cellIndex(x, y)].walls : this.walls;
                for (const w of walls) {
                    const t = entry(x, y, dx, dy, w.loX, w.loY, w.hiX, w.hiY);
                    if (t >= time || t < EPS) continue;
                    const tx = x + dx * t;
                    normal = Math.abs(tx - (dx > 0 ? w.loX : w.hiX)) < EPS ? 1 : 2;
                    time = t;
                }
                const tx = x + dx * time, ty = y + dy * time;
                if (onSegment(x, y, tx, ty, tick, bounces)) return;
                x = tx;
                y = ty;
                if (!normal) break;
                if (normal === 1) vx = -vx;
                else vy = -vy;
                x += vx * EPS;
                y += vy * EPS;
                remaining *= 1 - time;
                bounces++;
            }
        }
    }

    shellPoints(x, y, vx, vy, ticks) {
        if (!this.ballistics || ticks < 1) return undefined;
        simulator.sim_trace_bullet(x, y, vx, vy, -1, ticks);
        const output = Buffer.from(simulator.memory.buffer, simulator.sim_out_ptr(), simulator.sim_out_len());
        return JSON.parse(output.toString('utf8')).points;
    }

    traceShell(x, y, vx, vy, ticks, onSegment) {
        const speed = Math.hypot(vx, vy);
        if (speed < EPS || ticks < 1) return;
        const points = this.shellPoints(x, y, vx, vy, ticks);
        if (!points) return this.trace(x, y, vx, vy, ticks, onSegment);
        let time = 0;
        for (let i = 1; i < points.length; i++) {
            const [x1, y1] = points[i - 1], [x2, y2] = points[i];
            const duration = Math.hypot(x2 - x1, y2 - y1) / speed;
            const finish = time + duration;
            let from = 0;
            while (time + EPS < finish) {
                const tick = Math.floor(time + EPS) + 1;
                const next = Math.min(tick, finish);
                const fraction = clamp((next - finish + duration) / duration, 0, 1);
                if (onSegment(x1 + from * (x2 - x1), y1 + from * (y2 - y1),
                    x1 + fraction * (x2 - x1), y1 + fraction * (y2 - y1), tick, i - 1)) return;
                from = fraction;
                time = next;
            }
            time = finish;
        }
    }

    route(from, to) {
        const start = this.cellIndex(from.x, from.y), end = this.cellIndex(to.x, to.y);
        if (start === end || this.clear(from.x, from.y, to.x, to.y, this.S * 0.205)) return [to];
        const previous = Array(this.cells.length).fill(-1), queue = [start];
        previous[start] = start;
        for (let i = 0; i < queue.length && previous[end] < 0; i++) {
            const at = queue[i];
            for (const neighbor of this.cells[at].neighbors) {
                if (previous[neighbor] !== -1) continue;
                previous[neighbor] = at;
                queue.push(neighbor);
            }
        }
        if (previous[end] < 0) return [to];
        const points = [to];
        for (let at = end; at !== start; at = previous[at]) points.push(this.cells[at]);
        points.push(this.cells[start]);
        points.reverse();
        let first = 0;
        for (let i = 1; i < points.length; i++) {
            if (!this.clear(from.x, from.y, points[i].x, points[i].y, this.S * 0.215)) continue;
            first = i;
        }
        // At the face of a wall the expanded line test may include the start point.
        if (first === 0 && Math.hypot(from.x - points[0].x, from.y - points[0].y) < this.S * 0.18) first = 1;
        return points.slice(first);
    }
}

function hullHit(x1, y1, x2, y2, tank, halfWidth, halfLength, scale, padding = 0) {
    const sin = Math.sin(tank.angle * RAD), cos = Math.cos(tank.angle * RAD);
    const x = x1 - tank.x, y = y1 - tank.y, dx = x2 - x1, dy = y2 - y1;
    const side = x * cos + y * sin, front = x * sin - y * cos;
    const sideDelta = dx * cos + dy * sin, frontDelta = dx * sin - dy * cos;
    const body = entry(side, front, sideDelta, frontDelta, -halfWidth, -halfLength, halfWidth, halfLength);
    const barrel = scale * 0.04125 + padding;
    const gun = entry(side, front, sideDelta, frontDelta, -barrel, halfLength, barrel, scale * 0.3025 + padding);
    return Math.min(body, gun);
}

function gap(x1, y1, x2, y2, x, y) {
    const dx = x2 - x1, dy = y2 - y1, px = x - x1, py = y - y1;
    const along = clamp((px * dx + py * dy) / (dx * dx + dy * dy || 1), 0, 1);
    return (px - dx * along) ** 2 + (py - dy * along) ** 2;
}

function enemyProjection(world, enemy, duration) {
    const predicted = [enemy];
    let x = enemy.x, y = enemy.y;
    let { vx, vy } = enemy;
    const sin = Math.sin(enemy.angle * RAD), cos = Math.cos(enemy.angle * RAD);
    for (let t = 1; t <= duration; t++) {
        if (world.fits(x + vx, y, sin, cos)) x += vx;
        else vx = 0;
        if (world.fits(x, y + vy, sin, cos)) y += vy;
        else vy = 0;
        predicted.push({ x, y, angle: enemy.angle });
    }
    return predicted;
}

function shotQuality(world, tank, enemy, predicted, path) {
    const sin = Math.sin(tank.angle * RAD), cos = Math.cos(tank.angle * RAD);
    const x = tank.x + world.muzzle * sin, y = tank.y - world.muzzle * cos;
    const dist = Math.hypot(enemy.x - tank.x, enemy.y - tank.y) / world.S;
    if (dist > 4 || !world.clear(tank.x, tank.y, x, y)) return 0;
    const hw = world.halfWidth, hl = world.halfLength;
    let best = 0, selfHit = false;
    world.traceShell(x, y, world.bulletSpeed * sin, -world.bulletSpeed * cos, dist < 1.7 ? 25 : 35,
        (x1, y1, x2, y2, tick, bounces) => {
            if (bounces > 1) return true;
            const own = path[Math.min(tick + 1, path.length - 1)];
            const projectileAge = tick + 1;
            const projected = predicted[Math.min(projectileAge, predicted.length - 1)];
            const projectedHit = hullHit(x1, y1, x2, y2, projected, hw * 0.91, hl * 0.93, world.S);
            const stillHit = hullHit(x1, y1, x2, y2, enemy, hw * 0.94, hl * 0.94, world.S);
            if (bounces && hullHit(x1, y1, x2, y2, own, hw + 2, hl + 2, world.S, 2) < Math.min(projectedHit, stillHit)) {
                selfHit = true;
                return true;
            }
            if (projectedHit === Infinity && stillHit === Infinity) return false;
            const agreement = projectedHit !== Infinity && stillHit !== Infinity;
            const moving = Math.hypot(enemy.vx, enemy.vy) > world.S * 0.018;
            const reliability = agreement ? 1 : projectedHit !== Infinity ? 0.87 : moving ? 0.60 : 0.82;
            const quality = reliability * (bounces ? 0.79 : 1) / (1 + Math.max(0, tick - 4) * 0.04);
            best = Math.max(best, quality);
            return agreement || tick <= 3;
        });
    return selfHit ? 0 : best;
}

function shortRebound(world, tank) {
    const sin = Math.sin(tank.angle * RAD), cos = Math.cos(tank.angle * RAD);
    const x = tank.x + world.muzzle * sin, y = tank.y - world.muzzle * cos;
    let firstBounce, unsafe = false;
    world.traceShell(x, y, world.bulletSpeed * sin, -world.bulletSpeed * cos, 11, (x1, y1, x2, y2, tick, bounces) => {
        if (!bounces) return tick > 4;
        firstBounce ??= tick;
        unsafe = firstBounce <= 4 && gap(x1, y1, x2, y2, tank.x, tank.y) < (world.S * 0.34) ** 2;
        return unsafe;
    });
    return unsafe;
}

const HORIZON = 10;

function threats(obs, world, enemy) {
    const horizon = enemy ? HORIZON + 3 : 20;
    const frames = Array.from({ length: horizon + 1 }, () => []);
    const danger = (x, y, vx, vy, limit, weight, delay = 0, leavingOwnMuzzle = false, ordinary = false) => {
        const trace = ordinary ? world.traceShell : world.trace;
        trace.call(world, x, y, vx, vy, limit, (x1, y1, x2, y2, tick, bounces) => {
            const index = tick + delay;
            if (index <= horizon && !(leavingOwnMuzzle && tick === 1 && !bounces)) {
                frames[index].push({ x1, y1, x2, y2, weight: weight * (bounces ? 0.86 : 1) });
            }
            return false;
        });
    };
    for (const b of obs.bullets) {
        danger(b.x, b.y, b.vx, b.vy, Math.min(horizon, b.ticks_left ?? horizon), 1, 0,
            b.owner === obs.my_id && b.ticks_left === rules.weapons.bullet.lifetime_ticks, true);
    }
    for (const p of obs.projectiles) danger(p.x, p.y, p.vx, p.vy, Math.min(horizon, p.ticks_left ?? horizon), 0.85);
    for (const beam of obs.lasers) {
        for (let i = 1; i < beam.points.length; i++) {
            const [x1, y1] = beam.points[i - 1], [x2, y2] = beam.points[i];
            for (let t = 1; t <= 3; t++) frames[t].push({ x1, y1, x2, y2, weight: 0.95 });
        }
    }
    for (const ray of obs.death_rays) {
        const [x1, y1] = ray.origin, [x2, y2] = ray.end;
        for (let t = 1; t <= HORIZON; t++) frames[t].push({ x1, y1, x2, y2, weight: 0.95 });
    }
    const distance = enemy ? Math.hypot(obs.me.x - enemy.x, obs.me.y - enemy.y) : Infinity;
    if (distance < world.S * 2.1 && enemy.weapon === 'bullet' && enemy.live_bullets < obs.me.max_bullets &&
        world.clear(enemy.x, enemy.y, obs.me.x, obs.me.y)) {
        for (const turn of [-RIGHT, 0, RIGHT]) {
            const pose = world.move(enemy, turn < 0 ? LEFT : turn);
            const sin = Math.sin(pose.angle * RAD), cos = Math.cos(pose.angle * RAD);
            const x = pose.x + world.muzzle * sin, y = pose.y - world.muzzle * cos;
            if (world.clear(pose.x, pose.y, x, y)) danger(x, y, world.bulletSpeed * sin, -world.bulletSpeed * cos, HORIZON - 1, 0.13, 1);
        }
    }
    return frames;
}

function riskAt(world, me, tank, segments, mines, t) {
    let risk = 0;
    const S = world.S;
    const near = (S * 0.45) ** 2, far = (S * 0.60) ** 2;
    for (const { x1, y1, x2, y2, weight } of segments) {
        if (Math.abs(tank.x - x2) > S * 0.64 && Math.abs(tank.x - x1) > S * 0.64 && (tank.x - x1) * (tank.x - x2) > 0) continue;
        const distance = gap(x1, y1, x2, y2, tank.x, tank.y);
        if (distance > far) continue;
        const padding = S * 0.045 + 0.4;
        const hit = distance < near && hullHit(x1, y1, x2, y2, tank,
            world.halfWidth + padding, world.halfLength + padding, world.S, padding) !== Infinity;
        const value = hit ? 19 : 1.65 * ((far - distance) / far) ** 3;
        risk = Math.max(risk, weight * value);
    }
    for (const mine of mines) {
        const distance = Math.hypot(tank.x - mine.x, tank.y - mine.y);
        if (t >= (mine.detonation_left ?? 7) - 1 && distance < S * 0.64) risk = Math.max(risk, 6 * (1 - distance / S));
        else if (distance < mine.trigger_radius + S * 0.12) risk = Math.max(risk, 0.2);
    }
    return risk * (me.equipment?.kind === 'shield' ? 0.62 : 1);
}

function chooseGoal(world, obs, enemy, duel) {
    const { me } = obs;
    const enemyPath = world.route(me, enemy);
    if (duel && Math.hypot(enemy.x - me.x, enemy.y - me.y) < world.S * 1.6) return { path: enemyPath, crate: false };
    let bestPath = enemyPath;
    let bestValue = Infinity;
    for (const crate of obs.crates) {
        if (!crate.landed || (me.weapon !== 'bullet' && !crate.equip)) continue;
        const path = world.route(me, crate);
        let distance = 0, from = me;
        for (const p of path) {
            distance += Math.hypot(from.x - p.x, from.y - p.y);
            from = p;
        }
        let value = distance / world.S;
        if (crate.equip === 'shield') value -= 1.1;
        else if (crate.weapon === 'frag' || crate.weapon === 'laser' || crate.weapon === 'death_ray') value -= 0.45;
        else if (crate.weapon === 'remote' || crate.weapon === 'mine') value += 0.8;
        if (value < bestValue) {
            bestPath = path;
            bestValue = value;
        }
    }
    return bestValue < (duel ? 0.6 : 3.15) ? { path: bestPath, crate: true } : { path: enemyPath, crate: false };
}

// Replan freely when every simple maneuver comes close to a lethal trajectory.
function escape(world, obs, shots, point, deadline, aftermath = false) {
    const { me } = obs;
    const quantize = world.S * 0.055;
    let beam = [{ tank: me, bits: 0, risk: 0, merit: 0 }];
    for (let t = 1; t <= HORIZON; t++) {
        if (performance.now() >= deadline) return undefined;
        const distinct = new Map();
        for (const branch of beam) {
            for (const action of ACTIONS) {
                const tank = world.move(branch.tank, action);
                const risk = branch.risk + riskAt(world, me, tank, shots[t], obs.mines, t) / (0.55 + t * 0.68);
                const destination = Math.hypot(tank.x - point.x, tank.y - point.y) / world.S;
                let shelterRisk = riskAt(world, me, tank, shots[t + 2], obs.mines, t + 2);
                if (aftermath && t === HORIZON) {
                    for (let tail = HORIZON + 3; tail < shots.length; tail++) {
                        shelterRisk = Math.max(shelterRisk, riskAt(world, me, tank, shots[tail], obs.mines, tail));
                    }
                }
                const merit = risk + (aftermath ? 0.16 : 0.055) * shelterRisk + (aftermath ? 0.63 : 0.07) * destination;
                const key = `${Math.round(tank.x / quantize)},${Math.round(tank.y / quantize)},${tank.angle}`;
                if (!distinct.has(key) || merit < distinct.get(key).merit) {
                    distinct.set(key, { tank, bits: t === 1 ? action : branch.bits, risk, merit });
                }
            }
        }
        beam = [...distinct.values()].sort((a, b) => a.merit - b.merit).slice(0, 10);
    }
    return beam[0];
}

function findRefuge(world, obs, latestTick, deadline) {
    const { me } = obs;
    const S = world.S;
    const tracks = [];
    // With no opposing tank and the trigger released, the remaining bullet paths are predictable.
    for (const b of obs.bullets) {
        const duration = Math.min(b.ticks_left ?? 120, latestTick - obs.tick);
        const speed = Math.hypot(b.vx, b.vy);
        const points = speed > EPS && world.shellPoints(b.x, b.y, b.vx, b.vy, duration);
        if (!points) continue;
        let time = 0;
        for (let i = 1; i < points.length; i++) {
            const [x1, y1] = points[i - 1], [x2, y2] = points[i];
            const finish = time + Math.hypot(x2 - x1, y2 - y1) / speed;
            if (gap(x1, y1, x2, y2, me.x, me.y) < (S * 2.24) ** 2) tracks.push({ x1, y1, x2, y2, time, finish });
            time = finish;
        }
    }

    let best = { x: me.x, y: me.y, merit: Infinity };
    const clearance = world.clear(me.x, me.y, me.x, me.y, S * 0.18) ? S * 0.18 : S * 0.12;
    const evaluate = (x, y, distance) => {
        const aimError = distance === 0 ? 0 : Math.abs(angleDiff(bearing(x - me.x, y - me.y), me.angle));
        const arrival = distance === 0 ? 0 : Math.min(distance / (S * 0.074) + aimError / 10,
            distance / (S * 0.047) + (180 - aimError) / 10);
        let merit = distance / S * 0.58;
        for (const { x1, y1, x2, y2, time, finish } of tracks) {
            if (finish + 3 < arrival) continue;
            const offset = clamp((arrival - time - 3) / (finish - time || 1), 0, 1);
            const miss = gap(x1 + offset * (x2 - x1), y1 + offset * (y2 - y1), x2, y2, x, y) / (S * S);
            const exposure = Math.max(0, 1 - miss / 0.16);
            merit += exposure * exposure * (5.4 / (1 + Math.max(0, time - arrival) * 0.01));
            if (merit >= best.merit) return;
        }
        best = { x, y, merit };
    };
    evaluate(me.x, me.y, 0);
    for (const cell of world.cells) {
        if (Math.abs(cell.x - me.x) > S * 1.92 || Math.abs(cell.y - me.y) > S * 1.92) continue;
        if (performance.now() >= deadline || best.merit < 0.04) break;
        for (const dx of [-0.22, 0, 0.22]) {
            for (const dy of [-0.22, 0, 0.22]) {
                const x = cell.x + dx * S, y = cell.y + dy * S;
                const distance = Math.hypot(x - me.x, y - me.y);
                if (distance > S * 1.8 || !world.clear(me.x, me.y, x, y, clearance)) continue;
                evaluate(x, y, distance);
            }
        }
    }
    return best;
}

function sameLane(world, obs, pose, enemyDistance) {
    const sin = Math.sin(pose.angle * RAD), cos = Math.cos(pose.angle * RAD);
    for (const bullet of obs.bullets) {
        if (bullet.owner !== obs.my_id) continue;
        const dx = bullet.x - pose.x, dy = bullet.y - pose.y;
        const along = dx * sin - dy * cos;
        const across = dx * cos + dy * sin;
        if (along > 0 && along < world.S * Math.min(enemyDistance + 0.25, 2.4) && Math.abs(across) < world.S * 0.075 &&
            bullet.vx * sin - bullet.vy * cos > world.bulletSpeed * 0.99) return true;
    }
    return false;
}

function planMove(obs, world, enemy, previous, lastShot, deadline) {
    const { me } = obs;
    const dist = Math.hypot(enemy.x - me.x, enemy.y - me.y) / world.S;
    const duel = dist < 2.7 && world.clear(me.x, me.y, enemy.x, enemy.y, 1.5);
    const goal = chooseGoal(world, obs, enemy, duel);
    const point = goal.path[0];
    const targetAngle = bearing(point.x - me.x, point.y - me.y);
    const targetDist = Math.hypot(point.x - me.x, point.y - me.y);
    const future = enemyProjection(world, enemy, 23);
    const aimTarget = future[clamp(Math.round(dist / 0.14), 2, 12)];
    const shots = threats(obs, world, enemy);
    const safeToShoot = (me.weapon !== 'bullet' || me.live_bullets < me.max_bullets) && dist < 4;
    const tactical = dist < 2.45 && (duel || goal.path.length <= 4);
    let best;

    plans: for (const steer of TURNS) {
        for (const drive of MOVES) {
            const first = steer | drive;
            const start = world.move(me, first);
            let recoilDanger;
            for (const turnTicks of steer ? [1, 3, 5] : [0]) {
                if (best && performance.now() >= deadline) break plans;
                const path = [me, start];
                let tank = start, accumulatedRisk = 0;
                for (let t = 1; t <= HORIZON; t++) {
                    if (t > 1) {
                        const intended = (!drive && t > turnTicks && !duel && targetDist > world.S * 0.35 &&
                            Math.abs(angleDiff(targetAngle, tank.angle)) < 38) ? FORWARD : drive;
                        tank = world.move(tank, intended | (t <= turnTicks ? steer : 0));
                        path.push(tank);
                    }
                    const score = riskAt(world, me, tank, shots[t], obs.mines, t);
                    accumulatedRisk += score / (0.55 + t * 0.68);
                }
                let merit = -accumulatedRisk * 1.05;
                if (duel && !goal.crate) {
                    const range = Math.hypot(enemy.x - tank.x, enemy.y - tank.y) / world.S;
                    const aim = bearing(aimTarget.x - tank.x, aimTarget.y - tank.y);
                    const error = Math.abs(angleDiff(aim, tank.angle));
                    const errorStart = Math.abs(angleDiff(bearing(aimTarget.x - start.x, aimTarget.y - start.y), start.angle));
                    const ideal = me.weapon === 'frag' ? 1.65 : 0.90;
                    merit -= 1.18 * Math.abs(range - ideal) + 0.18 * Math.abs(error / 32) + errorStart / 225;
                    if (range < 0.58) merit -= 3.4 * (0.58 - range);
                } else {
                    const remaining = Math.hypot(point.x - tank.x, point.y - tank.y) / world.S;
                    const orientation = angleDiff(bearing(point.x - tank.x, point.y - tank.y), tank.angle);
                    merit -= remaining * 2.5 + Math.min(Math.abs(orientation), 180 - Math.abs(orientation) + 19) / 195;
                    merit -= Math.hypot(point.x - start.x, point.y - start.y) / world.S * 0.32;
                    if (tactical && !goal.crate) {
                        const error = Math.abs(angleDiff(bearing(aimTarget.x - tank.x, aimTarget.y - tank.y), tank.angle));
                        merit -= error / 440;
                    }
                }
                if (first === previous) merit += 0.035;
                if (drive === 0) merit -= 0.016;
                const quality = safeToShoot ? shotQuality(world, start, enemy, future, path) : 0;
                const special = specialFire(obs, enemy, start, world, quality);
                let fire = special ?? (quality > (duel ? 0.43 : 0.46) && obs.tick - lastShot >= (quality >= 0.88 ? 2 : 4));
                if (fire && special === null) {
                    recoilDanger ??= shortRebound(world, start);
                    fire = !recoilDanger && (quality >= 0.83 || !sameLane(world, obs, start, dist));
                }
                if (fire) merit += quality * (duel ? 1.08 : 1.28) + (special === true ? 0.60 : 0);
                if (safeToShoot && tactical && quality < 0.85) {
                    const futureShot = shotQuality(world, path[4], future[4], future.slice(4), path.slice(4));
                    merit += futureShot * (duel ? 0.54 : 1.25);
                }
                if (!best || merit > best.merit) best = { bits: first | (fire ? FIRE : 0), merit, quality, risk: accumulatedRisk };
            }
        }
    }
    if (best.risk > 2.25) {
        const dodge = escape(world, obs, shots, point, deadline);
        if (dodge && dodge.risk < best.risk - 0.75) {
            if ((best.bits & 15) === dodge.bits) best.risk = dodge.risk;
            else best = { bits: dodge.bits, risk: dodge.risk, quality: 0, merit: -dodge.risk };
        }
    }
    return best;
}

const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity, terminal: false });
let world, lastRound, lastEnemy, previous = 0, lastShot = -100, roundSample = [], refuge, aftermathStart;
const traceFile = process.env.TANK_BOT_TRACE;

input.on('line', line => {
    if (!line.trim()) return;
    const deadline = performance.now() + 13;
    const obs = JSON.parse(line);
    if (obs.type === 'end') return;
    const { me, round, tick } = obs;
    if (lastRound !== round) {
        world = new World(obs);
        lastRound = round;
        lastEnemy = undefined;
        previous = 0;
        lastShot = -100;
        roundSample = [];
        refuge = undefined;
        aftermathStart = undefined;
    }
    const enemy = obs.tanks.find(t => t.alive && t.id !== me.id && (me.team == null || t.team !== me.team));
    let result = { bits: 0 };
    if (me.alive && enemy) {
        const observed = lastEnemy?.id === enemy.id;
        enemy.vx = observed ? clamp(enemy.x - lastEnemy.x, -world.S * 0.16, world.S * 0.16) : 0;
        enemy.vy = observed ? clamp(enemy.y - lastEnemy.y, -world.S * 0.16, world.S * 0.16) : 0;
        lastEnemy = enemy;
        for (const event of obs.events) if (event.kind === 'weapon_fired' && event.owner === me.id) lastShot = tick - 1;
        if (me.my_rc_missile) result.bits = steerMissile(obs, enemy, world);
        else if (!me.control_locked) result = planMove(obs, world, enemy, previous, lastShot, deadline);
    } else if (me.alive && !me.control_locked && (obs.bullets.length || obs.projectiles.length)) {
        // A live tank can still lose its win to a returning shot in aftermath.
        aftermathStart ??= tick;
        if (!refuge || tick - refuge.tick >= 8) {
            refuge = { ...findRefuge(world, obs, aftermathStart + rules.round.aftermath_ticks, deadline), tick };
        }
        const shots = threats(obs, world, null);
        if (Math.hypot(refuge.x - me.x, refuge.y - me.y) > world.S * 0.10 ||
            shots.some((segments, t) => riskAt(world, me, me, segments, obs.mines, t) > 0.55)) {
            result = escape(world, obs, shots, refuge, deadline, true) ?? result;
        }
    }
    const bits = result.bits;
    previous = bits & 15;
    const response = { round, tick, forward: !!(bits & FORWARD), backward: !!(bits & BACKWARD),
        left: !!(bits & LEFT), right: !!(bits & RIGHT), fire: !!(bits & FIRE) };
    process.stdout.write(JSON.stringify(response) + '\n');
    if (traceFile) {
        if (tick === 0) roundSample.push({ obs, result });
        roundSample.push({ tick, me, enemy, result, bullets: obs.bullets, projectiles: obs.projectiles, events: obs.events });
        if (roundSample.length > 31) roundSample.splice(1, 1);
        if (obs.events.some(event => event.kind === 'kill') || tick === 1499) {
            fs.appendFileSync(traceFile, JSON.stringify({ round, tick, samples: roundSample }) + '\n');
        }
    }
});
