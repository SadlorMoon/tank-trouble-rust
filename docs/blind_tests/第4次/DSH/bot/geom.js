'use strict';
// Geometry helpers for the Tide bot: maze grid, collision rects, BFS pathing, tank hit regions.

const DEG = Math.PI / 180;

function normDeg(a) { return ((a % 360) + 360) % 360; }
// signed difference target - cur, in (-180, 180]
function angleDiff(target, cur) {
  let d = (target - cur) % 360;
  if (d > 180) d -= 360;
  if (d <= -180) d += 360;
  return d;
}
function fwdVec(angleDeg) { // unit forward vector in world coords (+x right, +y down)
  const a = angleDeg * DEG;
  return { x: Math.sin(a), y: -Math.cos(a) };
}

// collision boxes of raw walls: floor both endpoints, expand by half thickness (doc "sdk-facts")
function wallRects(rawWalls, halfT) {
  const out = [];
  for (const w of rawWalls) {
    const x1 = Math.floor(w.x1), y1 = Math.floor(w.y1), x2 = Math.floor(w.x2), y2 = Math.floor(w.y2);
    out.push({
      x1: Math.min(x1, x2) - halfT, y1: Math.min(y1, y2) - halfT,
      x2: Math.max(x1, x2) + halfT, y2: Math.max(y1, y2) + halfT,
    });
  }
  return out;
}

// does axis-aligned rect overlap any wall rect? (used for point/box safety)
function rectHitsWalls(rects, x1, y1, x2, y2) {
  for (const r of rects) {
    if (x1 <= r.x2 && x2 >= r.x1 && y1 <= r.y2 && y2 >= r.y1) return true;
  }
  return false;
}

// segment vs rect list; returns true if the open segment (a,b) touches any rect inflated by pad
function segHitsRects(rects, ax, ay, bx, by, pad) {
  for (const r of rects) {
    const rx1 = r.x1 - pad, rx2 = r.x2 + pad, ry1 = r.y1 - pad, ry2 = r.y2 + pad;
    if (Math.max(ax, bx) < rx1 || Math.min(ax, bx) > rx2 || Math.max(ay, by) < ry1 || Math.min(ay, by) > ry2) continue;
    let t0 = 0, t1 = 1;
    const dx = bx - ax, dy = by - ay;
    let ok = true;
    for (const [p, q] of [[-dx, ax - rx1], [dx, rx2 - ax], [-dy, ay - ry1], [dy, ry2 - ay]]) {
      if (p === 0) { if (q < 0) { ok = false; break; } }
      else {
        const t = q / p;
        if (p < 0) { if (t > t1) { ok = false; break; } if (t > t0) t0 = t; }
        else { if (t < t0) { ok = false; break; } if (t < t1) t1 = t; }
      }
    }
    if (ok && t0 <= t1) return true;
  }
  return false;
}

class Maze {
  constructor(maze) {
    this.S = maze.scale;
    this.W = maze.width;
    this.H = maze.height;
    this.halfT = maze.wall_thickness / 2;
    this.rawWalls = (maze.walls || []).map(w => ({ x1: w[0], y1: w[1], x2: w[2], y2: w[3] }));
    this.rects = wallRects(this.rawWalls, this.halfT);
    this.vw = new Set(); // "c,r": vertical wall at grid line c, spanning row r
    this.hw = new Set(); // "c,r": horizontal wall at grid line r, spanning column c
    for (const w of this.rawWalls) {
      if (Math.abs(w.x1 - w.x2) < 1e-4) {
        const c = Math.round(w.x1 / this.S);
        const r0 = Math.round(Math.min(w.y1, w.y2) / this.S);
        const r1 = Math.round(Math.max(w.y1, w.y2) / this.S);
        for (let r = r0; r < r1; r++) this.vw.add(c + ',' + r);
      } else if (Math.abs(w.y1 - w.y2) < 1e-4) {
        const r = Math.round(w.y1 / this.S);
        const c0 = Math.round(Math.min(w.x1, w.x2) / this.S);
        const c1 = Math.round(Math.max(w.x1, w.x2) / this.S);
        for (let c = c0; c < c1; c++) this.hw.add(c + ',' + r);
      }
    }
  }
  cellOf(x, y) {
    const c = Math.max(0, Math.min(this.W - 1, Math.floor((x - 1e-9) / this.S)));
    const r = Math.max(0, Math.min(this.H - 1, Math.floor((y - 1e-9) / this.S)));
    return [c, r];
  }
  center(c, r) { return { x: (c + 0.5) * this.S, y: (r + 0.5) * this.S }; }
  openDir(c, r, dir) {
    // dir: 0=N(-y),1=E(+x),2=S(+y),3=W(-x)
    if (dir === 0) return r > 0 && !this.hw.has(c + ',' + r);
    if (dir === 2) return r < this.H - 1 && !this.hw.has(c + ',' + (r + 1));
    if (dir === 3) return c > 0 && !this.vw.has(c + ',' + r);
    return c < this.W - 1 && !this.vw.has((c + 1) + ',' + r);
  }
  // cells adjacent to (c,r): [{c,r,dir}]
  neighbors(c, r) {
    const out = [];
    if (this.openDir(c, r, 0)) out.push([c, r - 1, 0]);
    if (this.openDir(c, r, 1)) out.push([c + 1, r, 1]);
    if (this.openDir(c, r, 2)) out.push([c, r + 1, 2]);
    if (this.openDir(c, r, 3)) out.push([c - 1, r, 3]);
    return out;
  }
  // BFS shortest path of cells from start [c,r] to any cell satisfying goalFn(c,r).
  // Returns array of [c,r] from start to goal (inclusive), or null.
  bfs(start, goalFn) {
    const [sc, sr] = start;
    if (goalFn(sc, sr)) return [[sc, sr]];
    const key = (c, r) => r * this.W + c;
    const prev = new Map();
    const q = [[sc, sr]];
    prev.set(key(sc, sr), -1);
    let head = 0;
    while (head < q.length) {
      const [c, r] = q[head++];
      for (const [nc, nr] of this.neighbors(c, r)) {
        const k = key(nc, nr);
        if (prev.has(k)) continue;
        prev.set(k, key(c, r));
        if (goalFn(nc, nr)) {
          const path = [];
          let cur = k;
          while (cur !== -1) { path.push([cur % this.W, Math.floor(cur / this.W)]); cur = prev.get(cur); }
          path.reverse();
          return path;
        }
        q.push([nc, nr]);
      }
    }
    return null;
  }
  // grid-based line of sight: walks cells along the segment and verifies no wall crossing
  losClear(x1, y1, x2, y2, pad = 0) {
    return !segHitsRects(this.rects, x1, y1, x2, y2, pad);
  }
  // true if a point is inside a wall rect (inflated by pad)
  pointInWall(x, y, pad = 0) {
    return rectHitsWalls(this.rects, x - pad, y - pad, x + pad, y + pad);
  }
}

// tank hit region test: hull rectangle union barrel box.
// From sim report: hull local |x| <= 0.16775S, |y| <= 0.22275S; barrel |x| <= 0.044S, y in [-0.3025S, -0.22275S].
// (local x right, y down; forward = -y)
function tankHitTest(S, tx, ty, tangle, px, py, grow = 0) {
  const dx = px - tx, dy = py - ty;
  const a = tangle * DEG;
  const s = Math.sin(a), c = Math.cos(a);
  const fx = dx * s - dy * c;          // forward coord (muzzle side positive)
  const rx = dx * c + dy * s;          // right coord
  if (Math.abs(rx) <= 0.16775 * S + grow && Math.abs(fx) <= 0.22275 * S + grow) return true;
  if (Math.abs(rx) <= 0.044 * S + grow && fx >= 0.22275 * S - grow && fx <= 0.3025 * S + grow) return true;
  return false;
}

module.exports = { DEG, normDeg, angleDiff, fwdVec, wallRects, rectHitsWalls, segHitsRects, Maze, tankHitTest };
