'use strict';

const MESSAGE_INTERVAL = 5;
const MESSAGE_LIFETIME = 12;
const ROUTE_STEP = 4;
const DEG = Math.PI / 180;

function direction(angle) {
    return [Math.sin(angle * DEG), -Math.cos(angle * DEG)];
}

function distance(a, b) {
    return Math.hypot(a.x - b.x, a.y - b.y);
}

function turnDifference(to, from) {
    return (((to - from) % 360 + 540) % 360) - 180;
}

function segmentDistance(x, y, lane) {
    const dx = x - lane.x;
    const dy = y - lane.y;
    const projection = dx * lane.vx + dy * lane.vy;
    const offset = Math.min(lane.length, Math.max(0, projection));
    return Math.hypot(dx - lane.vx * offset, dy - lane.vy * offset);
}

function clearDistance(x, y, vx, vy, walls, limit) {
    for (const [x1, y1, x2, y2] of walls) {
        if (x1 === x2 && Math.abs(vx) > 1e-6) {
            const t = (x1 - x) / vx;
            const atY = y + vy * t;
            if (t > 0 && t < limit && atY >= Math.min(y1, y2) && atY <= Math.max(y1, y2)) {
                limit = t;
            }
        } else if (y1 === y2 && Math.abs(vy) > 1e-6) {
            const t = (y1 - y) / vy;
            const atX = x + vx * t;
            if (t > 0 && t < limit && atX >= Math.min(x1, x2) && atX <= Math.max(x1, x2)) {
                limit = t;
            }
        }
    }
    return limit;
}

class Team {
    constructor() {
        this.reset();
        this.round = undefined;
        this.tick = -1;
    }

    reset() {
        this.active = false;
        this.assignment = new Map();
        this.messages = new Map();
        this.intents = new Map();
        this.previous = new Map();
        this.shots = new Map();
        this.lanes = [];
        this.lastSent = -Infinity;
        this.lastPlan = '';
    }

    parseMessage(text) {
        if (typeof text !== 'string' || text.length > 64) return undefined;
        const [version, ...fields] = text.split(' ');
        const count = version === 'P1' ? 6 : version === 'P2' ? 9 : 0;
        if (!count || fields.length !== count || !fields.every(field => /^(?:-|\d{1,6})$/.test(field))) {
            return undefined;
        }
        const [target, gx, gy, nx, ny, angle, rx, ry, turn] = fields.map(field => field === '-' ? null : Number(field));
        const goal = gx === null && gy === null ? null : [gx, gy];
        const next = nx === null && ny === null && angle === null ? null : [nx, ny, angle];
        const route = version === 'P2' ? [rx, ry, turn] : null;
        if ((goal && !this.onMap(goal)) || (next && (!this.validPose(next) || next[2] >= 360))
            || (route && (!next || !this.validPose(route) || route[2] >= 360))) return undefined;
        return { target, goal, next, route };
    }

    onMap(point) {
        return Number.isFinite(point[0]) && point[0] >= 0 && point[0] <= this.width
            && Number.isFinite(point[1]) && point[1] >= 0 && point[1] <= this.height;
    }

    validPose(pose) {
        return this.onMap(pose) && Number.isFinite(pose[2]);
    }

    update(obs, allies, enemies) {
        if (obs.round !== this.round || obs.tick < this.tick) this.reset();
        const elapsed = obs.tick - this.tick;
        this.round = obs.round;
        this.tick = obs.tick;
        this.me = obs.me;
        this.scale = obs.maze.scale;
        this.width = obs.maze.width * this.scale;
        this.height = obs.maze.height * this.scale;
        this.walls = obs.maze.walls;
        this.allies = allies.filter(ally => ally.alive && ally.team === this.me.team);
        this.enemies = enemies.filter(enemy => enemy.alive);
        this.active = this.me.alive && this.me.team != null && this.allies.length > 0;
        this.lanes = [];
        this.intents.clear();
        if (!this.active) return;

        const alliesById = new Map(this.allies.map(ally => [ally.id, ally]));
        for (const [id, message] of this.messages) {
            if (!alliesById.has(id) || this.tick - message.tick > MESSAGE_LIFETIME) this.messages.delete(id);
        }
        for (const message of obs.team_msgs ?? []) {
            const age = this.tick - message.tick;
            const ally = alliesById.get(message.from);
            if (!ally || !Number.isInteger(age) || age < 1 || age > MESSAGE_LIFETIME) {
                continue;
            }
            const previous = this.messages.get(message.from);
            if (previous && previous.tick >= message.tick) continue;
            const plan = this.parseMessage(message.text);
            if (!plan) continue;
            // The first pose is already observable by the time the message arrives.
            const confirmed = age === 1 && plan.next && this.matchesPose(ally, plan.next, 0.07, 24);
            const goal = plan.next && !confirmed ? null : plan.goal;
            const route = confirmed && plan.route && this.validRoute(plan.next, plan.route) ? plan.route : null;
            this.messages.set(message.from, { ...plan, goal, route, confirmed, tick: message.tick });
        }
        for (const event of obs.events ?? []) {
            if (event.kind === 'weapon_fired' && alliesById.has(event.owner)) {
                this.shots.set(event.owner, { tick: this.tick, angle: event.angle });
            }
        }

        this.assignTargets();
        for (const ally of this.allies) {
            this.trackIntent(ally);
            this.addLanes(ally, elapsed);
            this.previous.set(ally.id, { x: ally.x, y: ally.y });
        }
    }

    matchesPose(ally, pose, tolerance, rotation) {
        return Math.hypot(ally.x - pose[0], ally.y - pose[1]) <= tolerance * this.scale + 1
            && Math.abs(turnDifference(ally.angle, pose[2])) <= rotation;
    }

    validRoute(from, to) {
        const dx = to[0] - from[0];
        const dy = to[1] - from[1];
        const length = Math.hypot(dx, dy);
        if (length > 0.26 * this.scale + 1 || Math.abs(turnDifference(to[2], from[2])) > 36) return false;
        return length === 0 || clearDistance(from[0], from[1], dx / length, dy / length, this.walls, length) === length;
    }

    trackIntent(ally) {
        const plan = this.messages.get(ally.id);
        if (!plan?.route || ally.control_locked) return;
        const age = this.tick - plan.tick;
        if (age >= ROUTE_STEP) return;

        const [x, y, angle] = plan.next;
        const dx = plan.route[0] - x;
        const dy = plan.route[1] - y;
        const turn = turnDifference(plan.route[2], angle);
        const at = step => {
            const t = (step - 1) / (ROUTE_STEP - 1);
            return [x + dx * t, y + dy * t, angle + turn * t];
        };
        if (!this.matchesPose(ally, at(age), 0.10, 27)) {
            plan.route = null;
            return;
        }
        const path = [[ally.x, ally.y, ally.angle]];
        for (let tick = age + 1; tick <= ROUTE_STEP; tick++) path.push(at(tick));
        this.intents.set(ally.id, { target: plan.target, path });
    }

    intent(allyId) {
        return this.intents.get(allyId);
    }

    assignTargets() {
        if (this.allies.length !== 1 || this.enemies.length !== 2) {
            this.assignment.clear();
            return;
        }
        const [first, second] = [this.me, this.allies[0]].sort((a, b) => a.id - b.id);
        const [left, right] = [...this.enemies].sort((a, b) => a.id - b.id);
        const straight = distance(first, left) + distance(second, right);
        const crossed = distance(first, right) + distance(second, left);
        const previous = this.assignment.get(first.id);
        const switchCost = this.scale * 0.35;
        const straightCost = straight + (previous === right.id ? switchCost : 0);
        const crossedCost = crossed + (previous === left.id ? switchCost : 0);
        const [firstTarget, secondTarget] = straightCost <= crossedCost ? [left, right] : [right, left];
        this.assignment.set(first.id, firstTarget.id);
        this.assignment.set(second.id, secondTarget.id);
    }

    targetPenalty(enemy) {
        if (!this.active || this.enemies.length < 2) return 0;
        const assignment = this.assignment.get(this.me.id);
        const assigned = enemy.id === assignment;
        const base = assigned ? -0.35 : assignment === undefined ? 0 : 0.25;
        let claim = 0;
        for (const ally of this.allies) {
            const plan = this.messages.get(ally.id);
            if (plan?.target !== enemy.id) continue;
            if (!assigned) claim = Math.max(claim, 0.15);
            if (!plan.confirmed || !plan.goal || this.tick - plan.tick > 8) continue;
            const advantage = distance(this.me, enemy) - distance(ally, enemy);
            const tie = 0.20 * this.scale;
            const priority = advantage > tie || (Math.abs(advantage) <= tie && ally.id < this.me.id);
            if (priority) claim = 0.72;
        }
        return this.scale * (base + claim);
    }

    addLanes(ally, elapsed) {
        const scale = this.scale;
        this.lanes.push({ x: ally.x, y: ally.y, vx: 0, vy: 0, length: 0,
            radius: 0.47 * scale, weight: 0.20 * scale });

        const [facingX, facingY] = direction(ally.angle);
        const previous = this.previous.get(ally.id);
        const speed = previous && elapsed > 0 && elapsed <= 3 ? distance(ally, previous) / elapsed : 0;
        const message = this.messages.get(ally.id);
        const intent = this.intent(ally.id);
        const endpoint = intent?.path.at(-1);
        const routeLength = endpoint ? Math.hypot(endpoint[0] - ally.x, endpoint[1] - ally.y) : 0;
        let travelX = 0;
        let travelY = 0;
        let travelLength = 0;
        if (routeLength > 0.045 * scale) {
            travelX = (endpoint[0] - ally.x) / routeLength;
            travelY = (endpoint[1] - ally.y) / routeLength;
            travelLength = Math.min(0.50 * scale, routeLength * 1.6);
        } else if (speed > 0.015 * scale) {
            travelX = (ally.x - previous.x) / (speed * elapsed);
            travelY = (ally.y - previous.y) / (speed * elapsed);
            travelLength = Math.min(0.55 * scale, Math.max(0.23 * scale, speed * 6));
        } else if (message?.goal && this.tick - message.tick <= MESSAGE_INTERVAL + 1) {
            const [gx, gy] = message.goal;
            const goalDistance = Math.hypot(gx - ally.x, gy - ally.y);
            if (goalDistance > 0.2 * scale) {
                travelX = (gx - ally.x) / goalDistance;
                travelY = (gy - ally.y) / goalDistance;
                if (Math.abs(travelX * facingX + travelY * facingY) > 0.8) travelLength = 0.32 * scale;
            }
        }
        if (travelLength > 0) {
            const length = clearDistance(ally.x, ally.y, travelX, travelY, this.walls, travelLength);
            this.lanes.push({ x: ally.x, y: ally.y, vx: travelX, vy: travelY, length,
                radius: 0.30 * scale, weight: 0.10 * scale });
        }

        if (ally.control_locked || ally.weapon === 'mine') return;
        this.addFiringLane(ally, ally.x, ally.y, ally.angle, this.enemies, 0.13, true);

        const focused = intent && this.enemies.find(enemy => enemy.id === intent.target);
        if (!focused) return;
        const sideways = Math.abs((endpoint[0] - ally.x) * facingY - (endpoint[1] - ally.y) * facingX);
        if (sideways > 0.10 * scale || Math.abs(turnDifference(endpoint[2], ally.angle)) > 8) {
            this.addFiringLane(ally, ...endpoint, [focused], 0.09, false);
        }
    }

    addFiringLane(ally, x, y, angle, enemies, weight, useRecent) {
        const scale = this.scale;
        const [facingX, facingY] = direction(angle);
        const reach = ally.weapon === 'laser' || ally.weapon === 'death_ray' ? 3 * scale : 1.8 * scale;
        const end = clearDistance(x, y, facingX, facingY, this.walls, reach);
        const recent = this.shots.get(ally.id);
        const firing = useRecent && recent && this.tick - recent.tick <= 5
            && Math.cos((angle - recent.angle) * DEG) > 0.9;
        const aimed = enemies.some(enemy => {
            const dx = enemy.x - x;
            const dy = enemy.y - y;
            const ahead = dx * facingX + dy * facingY;
            return ahead > 0.30 * scale && ahead <= end + 0.20 * scale
                && Math.abs(dx * facingY - dy * facingX) < 0.25 * scale;
        });
        const muzzle = 0.29 * scale;
        if ((firing || aimed) && end > muzzle) {
            this.lanes.push({ x: x + facingX * muzzle, y: y + facingY * muzzle,
                vx: facingX, vy: facingY, length: end - muzzle,
                radius: 0.32 * scale, weight: weight * scale });
        }
    }

    movePenalty(x, y) {
        let penalty = 0;
        for (const lane of this.lanes) {
            const clearance = segmentDistance(x, y, lane);
            penalty += lane.weight * Math.max(0, 1 - clearance / lane.radius);
        }
        return this.active ? Math.min(penalty, 0.34 * this.scale) : 0;
    }

    say(target, goal, next, route) {
        if (!this.active || this.tick - this.lastSent < MESSAGE_INTERVAL) return undefined;
        const targetId = Number.isInteger(target?.id) ? target.id : '-';
        const hasGoal = goal && this.onMap(goal);
        const hasNext = next && this.validPose(next);
        const hasRoute = hasNext && route && this.validPose(route) && this.validRoute(next, route);
        if (targetId === '-' && !hasGoal && !hasNext) return undefined;
        const angle = hasNext ? ((Math.round(next[2]) % 360) + 360) % 360 : '-';
        const step = 0.25 * this.scale;
        const area = hasGoal ? `${Math.round(goal[0] / step)},${Math.round(goal[1] / step)}` : '-';
        const plan = `${targetId}/${area}/${hasNext ? Math.round(angle / 45) % 8 : '-'}/${hasRoute ? '2' : '1'}`;
        const changingRoute = hasRoute && (Math.hypot(route[0] - next[0], route[1] - next[1]) > this.scale * 0.07
            || Math.abs(turnDifference(route[2], next[2])) > 8);
        if (!changingRoute && plan === this.lastPlan && this.tick - this.lastSent < 2 * MESSAGE_INTERVAL) return undefined;
        const goalText = hasGoal ? `${Math.round(goal[0])} ${Math.round(goal[1])}` : '- -';
        const nextText = hasNext ? `${Math.round(next[0])} ${Math.round(next[1])} ${angle}` : '- - -';
        const routeAngle = hasRoute ? ((Math.round(route[2]) % 360) + 360) % 360 : null;
        const routeText = hasRoute ? ` ${Math.round(route[0])} ${Math.round(route[1])} ${routeAngle}` : '';
        const message = `P${hasRoute ? '2' : '1'} ${targetId} ${goalText} ${nextText}${routeText}`;
        if (message.length > 64) return undefined;
        this.lastSent = this.tick;
        this.lastPlan = plan;
        return message;
    }
}

module.exports = { Team };
