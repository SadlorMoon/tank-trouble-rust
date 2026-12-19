'use strict';

const readline = require('node:readline');
const { ArenaGeometry } = require('./geometry');
const { buildHazards } = require('./hazards');
const { Team } = require('./team');
const { escape } = require('./escape');
const { SimClient } = require('./sim_client');
const path = require('node:path');

const RAD = Math.PI / 180;
const HORIZON = 10;
const DIRECTIONS = [[1, 0], [-1, 0], [0, 1], [0, -1]];
const distance = (x, y, a, b) => Math.hypot(x - a, y - b);
const bearing = (x, y, a, b) => Math.atan2(a - x, y - b) / RAD;
const delta = (a, b) => ((((a - b) % 360) + 540) % 360) - 180;
const clamp = (v, low, high) => Math.max(low, Math.min(high, v));

function localBox(x, y, pose, scale, pad = 0) {
    const dx = x - pose[0];
    const dy = y - pose[1];
    if (dx * dx + dy * dy > (0.35 * scale + pad) ** 2) return false;
    const c = Math.cos(pose[2] * RAD);
    const s = Math.sin(pose[2] * RAD);
    const side = Math.abs(dx * c + dy * s);
    const front = dx * s - dy * c;
    return (side <= scale * 0.169 + pad && Math.abs(front) <= scale * 0.224 + pad) ||
        (side <= scale * 0.08 + pad && front >= 0 && front <= scale * 0.302 + pad);
}

function segmentDistance(x, y, ax, ay, bx, by) {
    const dx = bx - ax;
    const dy = by - ay;
    const length = dx * dx + dy * dy;
    const t = length ? clamp(((x - ax) * dx + (y - ay) * dy) / length, 0, 1) : 0;
    return distance(x, y, ax + t * dx, ay + t * dy);
}

class Pilot {
    constructor() {
        this.team = new Team();
        this.sim = new SimClient(path.join(__dirname, 'sim.wasm'));
        this.sim.load_obs({
            maze: { width: 3, height: 3, walls: [] },
            tanks: [{ id: 0, x: 192, y: 192, angle: 90, weapon: 'laser' },
                { id: 1, x: 256, y: 192, angle: 0 }],
        });
        this.sim.probe([[[16, 0], [0, 0], [0, 0]]], 0);
        this.round = null;
        this.history = new Map();
        this.target = null;
        this.lastAction = [0, 0];
        this.lastThought = '';
        this.thoughtAt = -50;
    }

    reset(obs) {
        this.geo = new ArenaGeometry(obs.maze);
        this.round = obs.round;
        this.history.clear();
        this.target = null;
        this.lastAction = [0, 0];
        this.lastThought = '';
        this.thoughtAt = -50;
        this.fireAt = -50;
        this.lastMine = null;
        this.seenMines = [];
        this.fired = [];
        this.ownTrail = [];
        this.recentering = null;
    }

    cell(x, y) {
        const { width, height, scale } = this.geo;
        return clamp(Math.floor(x / scale), 0, width - 1) +
            width * clamp(Math.floor(y / scale), 0, height - 1);
    }

    center(cell) {
        const { width, scale } = this.geo;
        return [(cell % width + 0.5) * scale, (Math.floor(cell / width) + 0.5) * scale];
    }

    routes(me) {
        const { width, height } = this.geo;
        const source = this.cell(me.x, me.y);
        const depth = new Int16Array(width * height).fill(-1);
        const previous = new Int16Array(width * height).fill(-1);
        const queue = [source];
        depth[source] = 0;
        for (let index = 0; index < queue.length; index++) {
            const cell = queue[index];
            const x = cell % width;
            const y = Math.floor(cell / width);
            for (const [dx, dy] of DIRECTIONS) {
                const nx = x + dx;
                const ny = y + dy;
                const next = nx + width * ny;
                if (nx < 0 || nx >= width || ny < 0 || ny >= height || depth[next] >= 0) continue;
                if (this.geo.blockedCell(x, y, nx, ny)) continue;
                depth[next] = depth[cell] + 1;
                previous[next] = cell;
                queue.push(next);
            }
        }
        return { source, depth, previous };
    }

    tracks(obs, tanks, horizon) {
        const tracks = new Map();
        const { scale } = this.geo;
        for (const tank of tanks) {
            const prior = this.history.get(tank.id);
            const elapsed = prior ? obs.tick - prior.tick : 0;
            const dx = elapsed === 1 ? tank.x - prior.x : 0;
            const dy = elapsed === 1 ? tank.y - prior.y : 0;
            let speed = dx * Math.sin(tank.angle * RAD) - dy * Math.cos(tank.angle * RAD);
            if (Math.abs(speed) > scale * 0.18 || tank.control_locked) speed = 0;
            if (prior && elapsed === 1 && Math.abs(speed) > scale * 0.025) {
                speed = speed * 0.78 + prior.speed * 0.22;
            }
            this.history.set(tank.id, { x: tank.x, y: tank.y, speed, tick: obs.tick });
            const positions = [[tank.x, tank.y, tank.angle]];
            const uncertainty = [[tank.x, tank.y, tank.angle]];
            const intent = this.team.intent?.(tank.id)?.path;
            const vx = Math.sin(tank.angle * RAD) * speed;
            const vy = -Math.cos(tank.angle * RAD) * speed;
            for (let t = 1; t <= horizon; t++) {
                const last = positions[t - 1];
                const slow = uncertainty[t - 1];
                const x = last[0] + vx;
                const y = last[1] + vy;
                const sx = slow[0] + vx * 0.44;
                const sy = slow[1] + vy * 0.44;
                const nx = x + Math.sign(vx) * scale * 0.23;
                const ny = y + Math.sign(vy) * scale * 0.23;
                positions.push(intent?.[t] || (this.geo.blocked(nx, ny) ? last : [x, y, tank.angle]));
                uncertainty.push(this.geo.blocked(sx, sy) ? slow : [sx, sy, tank.angle]);
            }
            tracks.set(tank.id, { positions, uncertainty, speed });
        }
        return tracks;
    }

    walkClear(me, x, y) {
        if (!this.geo.clear(me.x, me.y, x, y)) return false;
        const d = distance(me.x, me.y, x, y);
        if (d < 1) return true;
        const s = this.geo.scale * 0.24 / d;
        const ox = (y - me.y) * s;
        const oy = (me.x - x) * s;
        return this.geo.clear(me.x + ox, me.y + oy, x + ox, y + oy) &&
            this.geo.clear(me.x - ox, me.y - oy, x - ox, y - oy);
    }

    waypoint(me, goal, routes) {
        const destination = this.cell(goal.x, goal.y);
        if (this.walkClear(me, goal.x, goal.y) || destination === routes.source) return [goal.x, goal.y];
        if (routes.depth[destination] < 0) return this.center(routes.source);
        const path = [];
        for (let cell = destination; cell !== routes.source; cell = routes.previous[cell]) {
            path.push(this.center(cell));
        }
        path.reverse();
        let point = path[0];
        for (const center of path) {
            if (!this.walkClear(me, ...center)) break;
            point = center;
        }
        if (!this.walkClear(me, ...point)) {
            const here = this.center(routes.source);
            if (distance(me.x, me.y, ...here) > 0.14 * this.geo.scale) return here;
        }
        return point;
    }

    clearCorner(obs, tactics, routes) {
        const me = obs.me;
        const { scale } = this.geo;
        this.ownTrail.push([me.x, me.y]);
        if (this.ownTrail.length > 16) this.ownTrail.shift();
        if (!tactics.goal || tactics.crate || me.control_locked) return;
        if (this.recentering) {
            const { point, until } = this.recentering;
            if (obs.tick < until && distance(me.x, me.y, ...point) > 0.15 * scale) {
                tactics.goal = point;
                tactics.direct = false;
                return;
            }
            this.recentering = null;
            this.ownTrail.length = 0;
        }
        if (this.ownTrail.length < 16 || obs.tick - this.fireAt < 14 ||
            (tactics.direct && tactics.range < 1.85)) return;
        if (this.ownTrail.some(p => distance(me.x, me.y, ...p) > scale * 0.14)) return;
        const point = this.center(routes.source);
        if (distance(me.x, me.y, ...point) < 0.19 * scale) return;
        this.recentering = { point, until: obs.tick + 13 };
        tactics.goal = point;
        tactics.direct = false;
    }

    chooseGoal(obs, enemies, routes, tracks) {
        const me = obs.me;
        const { scale } = this.geo;
        let target = null;
        let best = Infinity;
        for (const enemy of enemies) {
            const euclidean = distance(me.x, me.y, enemy.x, enemy.y);
            const sight = this.geo.clear(me.x, me.y, enemy.x, enemy.y);
            const route = routes.depth[this.cell(enemy.x, enemy.y)];
            const shield = enemy.equipment?.kind === 'shield' && !['laser', 'death_ray'].includes(me.weapon);
            const score = (sight ? euclidean - scale * 0.65 : (route < 0 ? 50 : route) * scale + euclidean * 0.13) +
                this.team.targetPenalty(enemy) + (shield ? scale * 0.32 : 0) -
                (this.target === enemy.id ? scale * 0.24 : 0);
            if (score < best) {
                target = enemy;
                best = score;
            }
        }
        this.target = target?.id;
        if (!target) return { target, goal: null, direct: false, crate: false };
        const direct = this.geo.clear(me.x, me.y, target.x, target.y);
        const range = distance(me.x, me.y, target.x, target.y) / scale;
        let crate;
        if (me.weapon === 'bullet' && me.equipment == null && (range > 1.8 || !direct)) {
            let crateScore = Math.min(4.4, Math.max(1.65, best / scale + 0.6));
            for (const item of obs.crates || []) {
                const cells = routes.depth[this.cell(item.x, item.y)];
                if (cells < 0) continue;
                const d = distance(me.x, me.y, item.x, item.y) / scale;
                const enemyDistance = Math.min(...enemies.map(t => distance(t.x, t.y, item.x, item.y) / scale));
                const score = 0.53 * d + 0.55 * cells + (enemyDistance < d * 0.65 ? 1.25 : 0) +
                    (item.weapon === 'remote' ? 0.35 : 0);
                if (score < crateScore) {
                    crateScore = score;
                    crate = item;
                }
            }
        }
        if (crate) return { target, goal: this.waypoint(me, crate, routes), direct: false, crate: true };
        const aim = tracks.get(target.id).positions;
        const leadTicks = clamp(Math.round(range * 8), 1, 14);
        return {
            target,
            goal: this.waypoint(me, target, routes),
            aim: aim[leadTicks],
            crate: false,
            direct,
            range,
        };
    }

    hazardCost(pose, hazards, obs, t) {
        const { scale } = this.geo;
        const me = obs.me;
        const shield = me.equipment?.kind === 'shield' && me.equipment.impacts_left > 0;
        let cost = 0;
        for (const hazard of hazards[t]) {
            const { x, y, r, hard, x2, y2 } = hazard;
            if (x2 !== undefined) {
                const d = segmentDistance(pose[0], pose[1], x, y, x2, y2);
                if (d < r + scale * 0.26) cost += hard ? 120 : 8;
                continue;
            }
            const dx = pose[0] - x;
            const dy = pose[1] - y;
            const square = dx * dx + dy * dy;
            if (hard) {
                if (square > (r + scale * (shield ? 0.69 : 0.44)) ** 2) continue;
                if (shield && square < (r + scale * 0.69) ** 2) {
                    cost += 7;
                } else if (localBox(x, y, pose, scale, r + scale * (hazard.owner === me.id ? 0.036 : 0.022))) {
                    cost += 115;
                } else {
                    cost += 1.8 + Math.max(0, 0.36 - Math.sqrt(square) / scale) * 11;
                }
            } else if (square < r * r) {
                const factor = 1 - Math.sqrt(square) / r;
                cost += hazard.mine ? 2.7 + factor * (hazard.armed ? 46 : 22) : 5 * factor + 0.5;
            }
        }
        return cost;
    }

    motion(obs, tactics, hazards) {
        const me = obs.me;
        const { scale } = this.geo;
        const { target, goal, aim, direct, range } = tactics;
        const options = [];
        const pose = [me.x, me.y, me.angle];
        const activeShape = me.equipment?.kind === 'el_toro' ? 'el_toro' : me.weapon;
        const startDistance = goal ? distance(me.x, me.y, ...goal) / scale : 0;
        const separation = me.weapon === 'mine' ? 1.68 : 1.06;
        const aimedAtMe = me.equipment?.kind !== 'shield' && obs.tanks.filter(tank => {
            const rangeToMe = distance(me.x, me.y, tank.x, tank.y);
            return tank.alive && tank.id !== me.id && (me.team == null || tank.team !== me.team) &&
                tank.weapon === 'bullet' && tank.live_bullets < 5 && rangeToMe < 2.0 * scale &&
                Math.abs(delta(bearing(tank.x, tank.y, me.x, me.y), tank.angle)) < 44 &&
                this.geo.clear(tank.x, tank.y, me.x, me.y);
        });
        for (let move = -1; move <= 1; move++) {
            for (let turn = -1; turn <= 1; turn++) {
                const first = this.geo.drive(...pose, move, turn, activeShape);
                let best = null;
                for (const turning of turn ? [1, 3, 6] : [0]) {
                    const path = [pose, first];
                    let score = 0;
                    for (let t = 1; t <= HORIZON; t++) {
                        if (t > 1) path.push(this.geo.drive(...path[t - 1], move, t <= turning ? turn : 0, activeShape));
                        score -= this.hazardCost(path[t], hazards, obs, t) * (1.0 - 0.052 * t);
                    }
                    const [x, y, angle] = path[HORIZON];
                    if (goal) {
                        const endDistance = distance(x, y, ...goal) / scale;
                        const approachingTarget = target && distance(goal[0], goal[1], target.x, target.y) < scale * 0.64;
                        const keep = direct && approachingTarget && range < 2.8 ? separation : 0;
                        score += 15 * (Math.abs(startDistance - keep) - Math.abs(endDistance - keep));
                        const pointing = aim && direct && range < 3.8 ? aim : goal;
                        const error = Math.abs(delta(bearing(x, y, pointing[0], pointing[1]), angle));
                        if (direct) {
                            score += 4.6 * Math.cos(error * RAD);
                        } else {
                            const aligned = Math.min(error, (180 - error) + 24);
                            score += 3.5 * Math.cos(aligned * RAD);
                        }
                        if (target && direct && range < 2.2 && range > 0.6 &&
                            target.weapon === 'bullet' && me.weapon === 'bullet') {
                            const e = Math.abs(delta(bearing(target.x, target.y, x, y), target.angle));
                            const clear = this.geo.clear(target.x, target.y, x, y);
                            if (e < 19 && clear) score -= (19 - e) * 0.075;
                        }
                        if (move > 0) score += 0.25;
                        if (move !== 0 && distance(me.x, me.y, x, y) < scale * 0.075) score -= 1.3;
                    } else {
                        score -= move ? 1 + distance(me.x, me.y, x, y) / scale : 0;
                        score -= turn ? 0.16 : 0;
                    }
                    score -= (4 * this.team.movePenalty(x, y) +
                        3 * this.team.movePenalty(path[3][0], path[3][1])) / scale;
                    if (me.weapon === 'gatling' && me.gatling?.active) {
                        score -= this.gatlingRisk(path[1], path, scale, 4);
                    }
                    if (aimedAtMe) {
                        for (const opponent of aimedAtMe) {
                            score -= this.exposure(opponent, pose, path[3], 0.7);
                            score -= this.exposure(opponent, pose, path[7], 1);
                        }
                    }
                    if (move === this.lastAction[0]) score += 0.12;
                    if (turn === this.lastAction[1]) score += 0.12;
                    if (!best || score > best.score) best = { move, turn, path, score, fire: false };
                }
                options.push(best);
            }
        }
        return options.sort((a, b) => b.score - a.score);
    }

    exposure(opponent, start, end, weight) {
        const { scale } = this.geo;
        if (!this.geo.clear(opponent.x, opponent.y, end[0], end[1])) return 0;
        const rx = start[0] - opponent.x;
        const ry = start[1] - opponent.y;
        const range = Math.hypot(rx, ry);
        if (range < 0.25 * scale) return 0;
        const lateral = Math.abs(rx * (end[1] - start[1]) - ry * (end[0] - start[0])) / (range * scale);
        const facing = Math.abs(delta(bearing(opponent.x, opponent.y, end[0], end[1]), opponent.angle));
        return weight * Math.max(0, 1.1 - facing / 57) *
            Math.max(0, 0.38 - lateral) * Math.max(0.6, 1.4 - range / (3.2 * scale)) * 10.4;
    }

    shot(obs, option, enemies, allies, tracks) {
        const me = obs.me;
        const { scale } = this.geo;
        const [x, y, angle] = option.path[1];
        const sin = Math.sin(angle * RAD);
        const cos = Math.cos(angle * RAD);
        const normal = me.weapon === 'bullet' || me.weapon === 'mine';
        const toro = normal && me.equipment?.kind === 'el_toro';
        if (toro && me.equipment.phase !== 'ready' && me.equipment.phase !== 'idle' &&
            me.equipment.phase !== 'equipped') return 0;
        if (me.trigger_latched && me.weapon !== 'gatling') return 0;
        if (normal && me.weapon !== 'mine' && !toro && me.live_bullets >= me.max_bullets) return 0;
        if (me.weapon === 'gatling' && me.gatling?.active) return 0;
        if (me.weapon === 'frag' && me.my_frag) {
            if (!me.my_frag.can_detonate) return 0;
            const { x: px, y: py } = me.my_frag;
            const selfSafe = !this.geo.clear(px, py, x, y) || distance(x, y, px, py) > 1.20 * scale;
            return selfSafe && enemies.some(t => distance(px, py, t.x, t.y) < 0.52 * scale && this.geo.clear(px, py, t.x, t.y)) &&
                allies.every(t => distance(px, py, t.x, t.y) > 1.0 * scale || !this.geo.clear(px, py, t.x, t.y)) ? 9 : 0;
        }
        if (me.weapon === 'mine') {
            if (obs.tick - this.fireAt < 5 || option.move !== 1) return 0;
            const exit = option.path[HORIZON];
            if (distance(x, y, exit[0], exit[1]) < 0.35 * scale ||
                (this.lastMine && distance(x, y, ...this.lastMine) < 0.38 * scale)) return 0;
            return allies.every(t => distance(x, y, t.x, t.y) > 0.9 * scale) ? 4.1 : 0;
        }
        if (['death_ray', 'gatling'].includes(me.weapon) || toro) {
            const t = me.weapon === 'death_ray' ? 12 : 8;
            const width = toro ? 0.34 : (me.weapon === 'death_ray' ? 0.27 : 0.42);
            const range = toro ? 2.55 : (me.weapon === 'death_ray' ? 8.0 : 4.7);
            const nearAxis = (p, w) => {
                const dx = (p[0] - x) / scale;
                const dy = (p[1] - y) / scale;
                const along = dx * sin - dy * cos;
                return along > 0.35 && along < range && Math.abs(dx * cos + dy * sin) < w &&
                    this.geo.clear(x, y, p[0], p[1]);
            };
            if (allies.some(a => nearAxis(tracks.get(a.id).positions[t], width + 0.26) ||
                nearAxis([a.x, a.y], width + 0.26))) return 0;
            const aimed = enemies.some(e => nearAxis(tracks.get(e.id).positions[t], width) ||
                nearAxis(tracks.get(e.id).uncertainty[t], width * 0.9) ||
                (me.weapon === 'death_ray' && nearAxis([e.x, e.y], width * 0.76)));
            if (!aimed) return 0;
            if (me.weapon === 'gatling' && this.gatlingRisk(option.path[HORIZON], option.path, scale, HORIZON) > 3) return 0;
            return 8;
        }
        const special = me.weapon !== 'bullet';
        const laser = me.weapon === 'laser';
        const remote = me.weapon === 'remote';
        const length = laser ? 100 : (remote ? 32 : 34);
        let bx = x + 0.28125 * scale * sin;
        let by = y - 0.28125 * scale * cos;
        let vx = 0.09 * scale * sin;
        let vy = -0.09 * scale * cos;
        if (this.geo.blocked(bx, by)) return 0;
        let score = 0;
        let bounced = false;
        for (let t = 1; t <= length; t++) {
            let bounce;
            [bx, by, vx, vy, bounce] = this.geo.advance(bx, by, vx, vy, remote ? 5 : 7);
            bounced ||= bounce;
            const travel = Math.min(t + 1, HORIZON);
            const own = remote ? option.path[1] : option.path[travel];
            if ((t > 1 || bounced) && localBox(bx, by, own, scale, 0.026 * scale)) {
                if (laser || score === 0 || t < 7) return 0;
                break;
            }
            for (const ally of allies) {
                const p = tracks.get(ally.id);
                const a = p.positions[laser ? 3 : Math.min(t + 1, 36)];
                const b = p.uncertainty[laser ? 3 : Math.min(t + 1, 36)];
                const pad = ally.equipment?.kind === 'shield' ? 0.46 : 0.09;
                if (localBox(bx, by, a, scale, pad * scale) || localBox(bx, by, b, scale, pad * scale) ||
                    localBox(bx, by, p.positions[0], scale, 0.06 * scale)) return 0;
            }
            for (const enemy of enemies) {
                const p = tracks.get(enemy.id);
                const index = laser ? 3 : Math.min(t + 1, 36);
                const d1 = distance(bx, by, p.positions[index][0], p.positions[index][1]) / scale;
                const d2 = distance(bx, by, p.uncertainty[index][0], p.uncertainty[index][1]) / scale;
                const d3 = distance(bx, by, enemy.x, enemy.y) / scale;
                const quality = Math.max(1 - d1 / 0.42, 0.84 - d2 / 0.48, 0.70 - d3 / 0.49);
                const urgency = laser ? 1.0 : Math.max(0.35, 1.10 - 0.022 * t);
                score = Math.max(score, 11 * quality * urgency * (bounced ? 0.84 : 1));
            }
            if (score > 7.2 && !laser && allies.length === 0 && t > 5) break;
            if (remote && bounced && t < 5) return 0;
        }
        if (me.weapon === 'frag' && !me.my_frag && score < 1.8) return 0;
        if (remote && score < 2.2) {
            if (obs.tick < 14 || allies.length || !enemies.every(enemy => distance(x, y, enemy.x, enemy.y) > 1.1 * scale) ||
                obs.bullets.some(bullet => distance(x, y, bullet.x, bullet.y) < 1.4 * scale)) return 0;
            const target = enemies.find(enemy => enemy.id === this.target);
            if (!target) return 0;
            const point = this.waypoint({ x, y }, target, this.routes({ x, y }));
            if (distance(x, y, ...point) > scale * 1.05 &&
                Math.abs(delta(bearing(x, y, ...point), angle)) < 14 &&
                this.geo.clear(x, y, x + sin * scale * 1.05, y - cos * scale * 1.05)) return 2.45;
            return 0;
        }
        if (special && score < 1.35) return 0;
        if (!special && score < 5.4) {
            if (me.live_bullets >= me.max_bullets - 1 && score < 4.45) return 0;
            if (this.fired.some(previous => obs.tick - previous.tick < 25 &&
                distance(x, y, previous.x, previous.y) < 0.23 * scale &&
                Math.abs(delta(angle, previous.angle)) <= 8)) return score * 0.37;
        }
        return score;
    }

    gatlingRisk(pose, motion, scale, start) {
        let risk = 0;
        for (const spread of [-9, 0, 9]) {
            const angle = (pose[2] + spread) * RAD;
            let dx = Math.sin(angle) * scale * 0.11;
            let dy = -Math.cos(angle) * scale * 0.11;
            let bx = pose[0] + dx * 2.55;
            let by = pose[1] + dy * 2.55;
            if (this.geo.blocked(bx, by)) {
                risk += 9;
                continue;
            }
            let reflected = false;
            for (let t = 1; t <= 7; t++) {
                let bounced;
                [bx, by, dx, dy, bounced] = this.geo.advance(bx, by, dx, dy);
                reflected ||= bounced;
                if (reflected && localBox(bx, by, motion[Math.min(start + t - 1, HORIZON)], scale, scale * 0.05)) {
                    risk += (8 - t) * 1.35;
                    break;
                }
            }
        }
        return risk;
    }

    beamShots(obs, options, enemies, allies, tracks) {
        if (!enemies.length || obs.me.trigger_latched ||
            !enemies.some(t => distance(obs.me.x, obs.me.y, t.x, t.y) < 6.1 * this.geo.scale)) return new Map();
        const deathRay = obs.me.weapon === 'death_ray';
        if (deathRay && !options.some(option => {
            const [x, y, angle] = option.path[1];
            return enemies.some(enemy => Math.abs(delta(bearing(x, y, enemy.x, enemy.y), angle)) < 37);
        })) return new Map();
        const slots = Math.max(...obs.tanks.map(t => t.id)) + 1;
        const alliesById = new Set(allies.map(t => t.id));
        const enemiesById = new Set(enemies.map(t => t.id));
        const plans = [];
        const considered = options.slice(0, 6);
        for (const option of considered) {
            for (const moving of [false, true]) {
                const plan = Array.from({ length: deathRay ? 22 : 4 }, () => Array(slots).fill(0));
                for (const tank of [...allies, ...enemies]) {
                    const speed = tracks.get(tank.id).speed;
                    const drive = speed > 0.028 * this.geo.scale ? 1 : speed < -0.022 * this.geo.scale ? 2 : 0;
                    for (const row of plan) row[tank.id] = moving ? drive : 0;
                }
                const move = option.move > 0 ? 1 : option.move < 0 ? 2 : 0;
                const turn = option.turn > 0 ? 8 : option.turn < 0 ? 4 : 0;
                for (const row of plan) row[obs.me.id] = move;
                plan[0][obs.me.id] |= turn | 16;
                plans.push(plan);
            }
        }
        this.sim.load_obs(obs);
        const results = this.sim.probe(plans, obs.me.id);
        const scored = new Map();
        for (let i = 0; i < considered.length; i++) {
            const pair = results.slice(i * 2, i * 2 + 2);
            if (pair.some(run => run.hit_tick != null ||
                run.hits.some(hit => alliesById.has(hit.victim) && hit.owner === obs.me.id))) continue;
            const hits = pair.filter(run => run.hits.some(hit => enemiesById.has(hit.victim) && hit.owner === obs.me.id));
            if (hits.length > 0) scored.set(considered[i], hits.length === 2 ? 11.4 : 7.2);
        }
        return scored;
    }

    rememberMines(obs, hazards) {
        const scale = this.geo.scale;
        for (const event of obs.events || []) {
            if (event.kind === 'detonated' && event.weapon === 'mine') {
                this.seenMines = this.seenMines.filter(m => distance(m.x, m.y, event.x, event.y) > 0.14 * scale);
            }
        }
        for (const mine of obs.mines || []) {
            if (!mine.settled || mine.opacity <= 0) continue;
            let memory = this.seenMines.find(m => distance(m.x, m.y, mine.x, mine.y) < 0.095 * scale);
            if (!memory) {
                memory = { x: mine.x, y: mine.y, owner: mine.owner };
                this.seenMines.push(memory);
            }
            memory.seen = obs.tick;
            memory.armedAt = obs.tick + (mine.deadly_delay || 0);
            memory.countdown = mine.countdown;
            memory.r = mine.trigger_radius + 0.29 * scale;
        }
        this.seenMines = this.seenMines.filter(m => obs.tick - m.seen < (m.countdown ? 10 : 450));
        for (const mine of this.seenMines) {
            if (mine.seen === obs.tick) continue;
            for (let t = 1; t < hazards.length; t++) {
                if (obs.tick + t >= mine.armedAt) hazards[t].push({ ...mine, hard: false, mine: true });
            }
        }
    }

    forecastRays(obs, hazards) {
        const rays = (obs.death_rays || []).filter(ray => ray.owner !== obs.me.id && ray.phase === 'charging');
        if (!rays.length) return;
        const firstFire = Math.max(1, Math.min(...rays.map(ray => 15 - ray.tick)));
        const length = Math.max(...obs.tanks.map(tank => tank.id)) + 1;
        this.sim.load_obs(obs);
        const estimate = this.sim.step_n(Array(length).fill(0), firstFire + 1);
        for (const ray of estimate.death_rays || []) {
            if (!rays.some(original => original.owner === ray.owner) || ray.phase !== 'firing') continue;
            const [x, y] = ray.origin;
            const [x2, y2] = ray.end;
            for (let t = 1; t < hazards.length; t++) {
                const hard = t >= firstFire + 1;
                hazards[t].push({ x, y, x2, y2, hard, r: hard ? 0 : this.geo.scale * 0.12, owner: ray.owner });
            }
        }
    }

    reflectionSafe(obs, option, enemies) {
        const me = obs.me;
        if (me.weapon !== 'bullet' || me.equipment?.kind === 'el_toro' || !enemies.some(enemy =>
            enemy.equipment && distance(me.x, me.y, enemy.x, enemy.y) < 1.18 * this.geo.scale)) return true;
        const slots = Math.max(...obs.tanks.map(tank => tank.id)) + 1;
        const move = option.move > 0 ? 1 : option.move < 0 ? 2 : 0;
        const turn = option.turn > 0 ? 8 : option.turn < 0 ? 4 : 0;
        const plan = Array.from({ length: 5 }, () => {
            const row = Array(slots).fill(0);
            row[me.id] = move;
            return row;
        });
        plan[0][me.id] |= turn | 16;
        this.sim.load_obs(obs);
        const [result] = this.sim.probe([plan], me.id);
        return result.hit_tick == null || result.hit_by !== me.id;
    }

    remote(obs, target, allies, tracks) {
        const missile = obs.me.my_rc_missile;
        if (!missile || !target) return 0;
        const { scale } = this.geo;
        const desired = this.waypoint(missile, target, this.routes(missile));
        const lead = tracks.get(target.id).positions[clamp(Math.round(distance(missile.x, missile.y, target.x, target.y) / scale * 9), 1, 16)];
        let aim = this.geo.clear(missile.x, missile.y, lead[0], lead[1]) ? lead : desired;
        for (const ally of allies) {
            const [ax, ay] = tracks.get(ally.id).positions[4];
            if (distance(missile.x, missile.y, ax, ay) < 1.15 * scale &&
                segmentDistance(ax, ay, missile.x, missile.y, aim[0], aim[1]) < 0.48 * scale) {
                const away = bearing(ax, ay, missile.x, missile.y) * RAD;
                aim = [missile.x + Math.sin(away) * scale, missile.y - Math.cos(away) * scale];
                break;
            }
        }
        const course = bearing(missile.x, missile.y, aim[0], aim[1]);
        const actual = Math.atan2(missile.vx, -missile.vy) / RAD;
        const command = course + clamp(delta(course, actual) * 0.52, -47, 47);
        const error = delta(command, missile.angle);
        return Math.abs(error) < 7 ? 0 : Math.sign(error);
    }

    action(obs) {
        if (this.round !== obs.round) this.reset(obs);
        const me = obs.me;
        const response = {
            round: obs.round, tick: obs.tick, forward: false, backward: false,
            left: false, right: false, fire: false,
        };
        if (!me.alive || !['playing', 'aftermath'].includes(obs.phase)) {
            if (this.lastThought) {
                this.lastThought = '';
                response.thought = '';
            }
            return response;
        }
        const allies = [];
        const enemies = [];
        for (const tank of obs.tanks) {
            if (!tank.alive || tank.id === me.id) continue;
            (me.team != null && tank.team === me.team ? allies : enemies).push(tank);
        }
        this.team.update(obs, allies, enemies);
        const tracks = this.tracks(obs, [...enemies, ...allies], 36);
        const routes = this.routes(me);
        const tactics = this.chooseGoal(obs, enemies, routes, tracks);
        this.clearCorner(obs, tactics, routes);
        let thought;
        let next;
        let route;
        if (me.control_locked) {
            const turn = this.remote(obs, tactics.target, allies, tracks);
            response.left = turn < 0;
            response.right = turn > 0;
            thought = me.my_rc_missile ? '导弹转向' : '等待射线';
        } else {
            const depth = HORIZON + 4;
            const hazards = buildHazards(obs, this.geo, depth);
            this.forecastRays(obs, hazards);
            this.rememberMines(obs, hazards);
            const options = this.motion(obs, tactics, hazards);
            let best = options[0];
            const avoidance = escape({
                pose: best.path[0],
                shape: me.equipment?.kind === 'el_toro' ? 'el_toro' : me.weapon,
                target: tactics.goal,
                geo: this.geo,
                hazardCost: (pose, tick) => this.hazardCost(pose, hazards, obs, tick),
                base: best,
                depth,
            });
            if (avoidance) best = avoidance;
            if (enemies.length && !avoidance) {
                const beams = ['laser', 'death_ray'].includes(me.weapon)
                    ? this.beamShots(obs, options, enemies, allies, tracks) : null;
                for (const option of options) {
                    if (option.score < options[0].score - 10) break;
                    const value = beams ? beams.get(option) || 0 : this.shot(obs, option, enemies, allies, tracks);
                    if (value < 0.62) continue;
                    const score = option.score + value - (me.live_bullets || 0) * 0.22;
                    if (score > best.score) best = { ...option, score, fire: true };
                }
                if (me.weapon === 'gatling' && (me.gatling?.warmup_left > 0 || me.gatling?.active) &&
                    (this.fireAt === obs.tick - 1)) {
                    best.fire = true;
                }
                if (best.fire && !this.reflectionSafe(obs, best, enemies)) best = options[0];
            }
            response.forward = best.move > 0;
            response.backward = best.move < 0;
            response.left = best.turn < 0;
            response.right = best.turn > 0;
            response.fire = best.fire;
            if (best.fire) {
                this.fireAt = obs.tick;
                if (me.weapon === 'mine') this.lastMine = best.path[1].slice(0, 2);
                if (me.weapon === 'bullet') {
                    const [x, y, angle] = best.path[1];
                    this.fired.push({ tick: obs.tick, x, y, angle });
                    if (this.fired.length > 6) this.fired.shift();
                }
            }
            this.lastAction = [best.move, best.turn];
            next = best.path[1];
            route = best.path[4];
            thought = !enemies.length ? '残局避弹' :
                avoidance ? '紧急换向' : best.fire ? '捕捉火力线' : tactics.crate ? '争夺道具' :
                    tactics.direct ? '保持交战距离' : '沿墙找入口';
        }
        response.say = this.team.say(tactics.target, tactics.goal, next, route);
        if (thought !== this.lastThought && obs.tick - this.thoughtAt >= 6) {
            this.lastThought = thought;
            this.thoughtAt = obs.tick;
            response.thought = thought;
        }
        return response;
    }
}

const pilot = new Pilot();
const input = readline.createInterface({ input: process.stdin, terminal: false, crlfDelay: Infinity });
input.on('line', line => {
    if (!line.trim()) return;
    const obs = JSON.parse(line);
    if (obs.type === 'end') {
        input.close();
        return;
    }
    if (obs.type === 'tick') process.stdout.write(JSON.stringify(pilot.action(obs)) + '\n');
});
