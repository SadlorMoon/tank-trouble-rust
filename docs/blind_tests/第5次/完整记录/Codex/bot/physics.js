'use strict';

// Coordinates here are in maze cells. Directions follow the SDK's clockwise convention.
const FORWARD = 1;
const BACK = 2;
const LEFT = 4;
const RIGHT = 8;
const FIRE = 16;
const DRIVE = [0, FORWARD, BACK, LEFT, RIGHT, FORWARD | LEFT, FORWARD | RIGHT, BACK | LEFT, BACK | RIGHT];
const RAD = Math.PI / 180;
const SIN = Array.from({length: 360}, (_, a) => Math.sin(a * RAD));
const COS = Array.from({length: 360}, (_, a) => -Math.cos(a * RAD));
const angle = (degrees) => (degrees % 360 + 360) % 360;
const diff = (target, from) => ((target - from + 540) % 360) - 180;
const bearing = (dx, dy) => angle(Math.atan2(dx, -dy) / RAD);
const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const heading = (degrees) => angle(Math.round(degrees));
const square = (v) => v * v;

const TOP = {bullet: .293, frag: .303, laser: .346, gatling: .32, remote: .374, homing: .333, death_ray: .277, mine: .223, el_toro: .282};
const BODY_W = .16775;
const BODY_L = .22275;

class Maze {
  constructor(data) {
    this.w = data.width;
    this.h = data.height;
    this.scale = data.scale;
    this.half = data.wall_thickness / (2 * data.scale);
    this.columns = Array.from({length: this.w + 1}, (_, i) => Math.floor(i * this.scale + 1e-7) / this.scale);
    this.rows = Array.from({length: this.h + 1}, (_, i) => Math.floor(i * this.scale + 1e-7) / this.scale);
    this.vertical = new Uint8Array((this.w + 1) * this.h);
    this.horizontal = new Uint8Array((this.h + 1) * this.w);
    const half = this.half;
    for (const [x1, y1, x2, y2] of data.walls) {
      const x = Math.round(Math.min(x1, x2) / this.scale);
      const y = Math.round(Math.min(y1, y2) / this.scale);
      if (x1 === x2) {
        const end = Math.round(Math.max(y1, y2) / this.scale);
        for (let j = y; j < end; j++) this.vertical[x * this.h + j] = 1;
      } else if (y1 === y2) {
        const end = Math.round(Math.max(x1, x2) / this.scale);
        for (let j = x; j < end; j++) this.horizontal[y * this.w + j] = 1;
      }
    }
    this.centers = Array.from({length: this.w * this.h}, (_, i) => ({x: i % this.w + .5, y: Math.floor(i / this.w) + .5}));
    this.links = this.centers.map(({x, y}, i) => {
      const col = x | 0;
      const row = y | 0;
      const next = [];
      if (col > 0 && !this.vertical[col * this.h + row]) next.push(i - 1);
      if (col + 1 < this.w && !this.vertical[(col + 1) * this.h + row]) next.push(i + 1);
      if (row > 0 && !this.horizontal[row * this.w + col]) next.push(i - this.w);
      if (row + 1 < this.h && !this.horizontal[(row + 1) * this.w + col]) next.push(i + this.w);
      return next;
    });
    this.distances = this.centers.map((_, goal) => {
      const dist = new Int16Array(this.centers.length).fill(999);
      const queue = [goal];
      dist[goal] = 0;
      for (let i = 0; i < queue.length; i++) {
        for (const next of this.links[queue[i]]) {
          if (dist[next] !== 999) continue;
          dist[next] = dist[queue[i]] + 1;
          queue.push(next);
        }
      }
      return dist;
    });
    this.outer = {minX: half, minY: half, maxX: this.columns[this.w] - half, maxY: this.rows[this.h] - half};
  }

  cell(x, y) {
    const i = Math.max(0, Math.min(this.w - 1, Math.floor(x)));
    const j = Math.max(0, Math.min(this.h - 1, Math.floor(y)));
    return j * this.w + i;
  }

  blocked(x, y, pad = 0) {
    const half = this.half + pad;
    if (x <= half || y <= half || x >= this.columns[this.w] - half || y >= this.rows[this.h] - half) return true;
    const col = (x + .5) | 0;
    const row = (y + .5) | 0;
    if (Math.abs(x - this.columns[col]) <= half) {
      const off = col * this.h;
      if (row < this.h && y >= this.rows[row] - half && this.vertical[off + row]) return true;
      if (row > 0 && y <= this.rows[row] + half && this.vertical[off + row - 1]) return true;
    }
    if (Math.abs(y - this.rows[row]) <= half) {
      const off = row * this.w;
      if (col < this.w && x >= this.columns[col] - half && this.horizontal[off + col]) return true;
      if (col > 0 && x <= this.columns[col] + half && this.horizontal[off + col - 1]) return true;
    }
    return false;
  }

  clear(ax, ay, bx, by, pad = .012) {
    const dx = bx - ax;
    const dy = by - ay;
    const steps = Math.max(1, Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) / (pad > .08 ? .12 : .055)));
    for (let i = 1; i <= steps; i++) {
      if (this.blocked(ax + dx * i / steps, ay + dy * i / steps, pad)) return false;
    }
    return true;
  }

  routeLength(a, b) {
    const from = this.cell(a.x, a.y);
    const to = this.cell(b.x, b.y);
    if (from === to) return distance(a, b);
    const steps = this.distances[to];
    let result = Infinity;
    for (const next of this.links[from]) {
      if (steps[next] >= steps[from]) continue;
      result = Math.min(result, distance(a, this.centers[next]) + steps[next]);
    }
    return result + .35 * distance(this.centers[to], b);
  }

  waypoint(a, target, pad = .18) {
    const from = this.cell(a.x, a.y);
    const to = this.cell(target.x, target.y);
    if (from === to) return target;
    if (distance(a, target) < 2.6 && this.clear(a.x, a.y, target.x, target.y, pad)) return target;
    const steps = this.distances[to];
    let current = from;
    let result = this.centers[from];
    for (let i = 0; i < 3 && current !== to; i++) {
      let best = -1;
      let bestDistance = Infinity;
      for (const next of this.links[current]) {
        if (steps[next] >= steps[current]) continue;
        const d = distance(a, this.centers[next]);
        if (d < bestDistance) {
          bestDistance = d;
          best = next;
        }
      }
      if (best < 0) break;
      const p = best === to ? target : this.centers[best];
      if (i > 0 && !this.clear(a.x, a.y, p.x, p.y, pad)) break;
      result = p;
      current = best;
    }
    return result;
  }

  hullBlocked(x, y, a, nose) {
    if (!this.blocked(x, y, .36)) return false;
    const sx = SIN[a];
    const sy = COS[a];
    const wx = -sy * BODY_W;
    const wy = sx * BODY_W;
    const lx = sx * BODY_L;
    const ly = sy * BODY_L;
    if (this.blocked(x + lx + wx, y + ly + wy) || this.blocked(x + lx - wx, y + ly - wy)
        || this.blocked(x - lx + wx, y - ly + wy) || this.blocked(x - lx - wx, y - ly - wy)) return true;
    if (this.blocked(x + wx, y + wy) || this.blocked(x - wx, y - wy) || this.blocked(x - lx, y - ly)) return true;
    const nx = x + sx * nose;
    const ny = y + sy * nose;
    return this.blocked(nx - sy * .042, ny + sx * .042) || this.blocked(nx + sy * .042, ny - sx * .042);
  }

  drive(p, keys, nose) {
    const speed = (keys & FORWARD ? .08 : 0) - (keys & BACK ? .05 : 0);
    const turn = (keys & RIGHT ? 2 : 0) - (keys & LEFT ? 2 : 0);
    if (!speed && !turn) return;
    const mid = angle(p.a + 3 * turn);
    const a = angle(p.a + 5 * turn);
    const arc = turn ? .998782 : 1;
    const nx = p.x + speed * arc * SIN[mid];
    const ny = p.y + speed * arc * COS[mid];
    if (!this.hullBlocked(nx, ny, a, nose)) {
      p.x = nx;
      p.y = ny;
      const snapped = angle(Math.round(a / 10) * 10);
      p.a = a !== snapped && this.hullBlocked(nx, ny, snapped, nose) ? a : snapped;
      return;
    }
    for (let i = 0; i < 5; i++) {
      const next = angle(p.a + turn);
      if (turn && !this.hullBlocked(p.x, p.y, next, nose)) p.a = next;
      const x = p.x + speed / 5 * SIN[p.a];
      const y = p.y + speed / 5 * COS[p.a];
      if (speed && !this.hullBlocked(x, y, p.a, nose)) {
        p.x = x;
        p.y = y;
      }
    }
  }
}

// The engine checks a discrete point after each substep and reverses axes at a wall.
// The same routine handles the smaller increments of the laser and the guided missile.
function advance(maze, p, substeps, reflect = true) {
  let dx = p.vx / substeps;
  let dy = p.vy / substeps;
  let bounced = false;
  for (let i = 0; i < substeps; i++) {
    if (!maze.blocked(p.x + dx, p.y + dy)) {
      p.x += dx;
      p.y += dy;
      continue;
    }
    if (!reflect) return false;
    const flipX = !maze.blocked(p.x - dx, p.y + dy);
    const flipY = !maze.blocked(p.x + dx, p.y - dy);
    if (flipX || !flipY) dx = -dx;
    if (flipY || !flipX) dy = -dy;
    p.x += dx;
    p.y += dy;
    bounced = true;
  }
  if (bounced) {
    p.vx = dx * substeps;
    p.vy = dy * substeps;
    p.bounce = true;
  }
  return true;
}

function hullMargin(x, y, p) {
  const dx = x - p.x;
  const dy = y - p.y;
  const sx = SIN[p.a];
  const sy = COS[p.a];
  const side = Math.abs(dx * sy - dy * sx);
  const front = dx * sx + dy * sy;
  const body = Math.max(side - BODY_W, Math.abs(front) - BODY_L);
  const barrel = Math.max(side - .05, front - (p.nose || .303), .1 - front);
  return Math.min(body, barrel);
}

function segmentDistance(x, y, ax, ay, bx, by) {
  const dx = bx - ax;
  const dy = by - ay;
  const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(x - ax - t * dx, y - ay - t * dy);
}

function steer(a, goal) {
  const error = diff(goal, a);
  return error > 5 ? RIGHT : error < -5 ? LEFT : 0;
}

function driveToward(p, goal) {
  const dx = goal.x - p.x;
  const dy = goal.y - p.y;
  if (dx * dx + dy * dy < .011) return 0;
  const aim = bearing(dx, dy);
  const error = diff(aim, p.a);
  const reverse = Math.abs(error) > 108;
  const face = reverse ? angle(aim + 180) : aim;
  const limit = Math.abs(diff(face, p.a));
  return steer(p.a, face) | (limit < 42 ? (reverse ? BACK : FORWARD) : 0);
}

module.exports = {FORWARD, BACK, LEFT, RIGHT, FIRE, DRIVE, RAD, SIN, COS, angle, heading, diff,
  bearing, distance, square, TOP, Maze, advance, hullMargin, segmentDistance, steer, driveToward};
