//! Tank Trouble Pure-4399 v4.0 Bot v1
#![forbid(unsafe_code)]
use std::collections::VecDeque;
use std::io::{self, BufRead, BufWriter, Write};

mod protocol;
use protocol::*;

const PLAN_PROBES_PX: [(f64, f64); 9] = [
    (-30.5, -40.5), (30.5, -40.5), (-30.5, 40.5), (30.5, 40.5),
    (-7.5, -53.28125), (7.5, -53.28125), (0.0, 40.5), (-30.5, 0.0), (30.5, 0.0),
];

const PROBES_PX: [(f64, f64); 21] = [
    (-30.5, -40.5), (-15.25, -40.5), (15.25, -40.5), (30.5, -40.5),
    (-7.5, -53.28125), (7.5, -53.28125),
    (-30.5, 40.5), (-15.25, 40.5), (0.0, 40.5), (15.25, 40.5), (30.5, 40.5),
    (30.5, -27.0), (30.5, -13.5), (30.5, 0.0), (30.5, 13.5), (30.5, 27.0),
    (-30.5, -27.0), (-30.5, -13.5), (-30.5, 0.0), (-30.5, 13.5), (-30.5, 27.0),
];

#[derive(Clone, Copy)]
struct Rect { x0: f64, y0: f64, x1: f64, y1: f64 }

struct Maze {
    w: usize,
    h: usize,
    s: f64,
    rects: Vec<Rect>,
    cell_rects: Vec<Vec<usize>>,
    open: Vec<u8>,
}

impl Maze {
    fn from_obs(obs: &TickObservation) -> Self {
        let w = obs.maze.width.max(1) as usize;
        let h = obs.maze.height.max(1) as usize;
        let s = obs.maze.scale.max(1.0);
        let t = obs.maze.wall_thickness;
        let half = t * 0.5;
        let mut rects = Vec::with_capacity(obs.maze.walls.len());
        let mut open = vec![0b1111u8; w * h];
        for x in 0..w {
            open[x] &= !1;
            open[(h - 1) * w + x] &= !4;
        }
        for y in 0..h {
            open[y * w] &= !8;
            open[y * w + (w - 1)] &= !2;
        }
        let eps = 0.05 * s;
        for &[x1, y1, x2, y2] in &obs.maze.walls {
            let xa = x1.floor().min(x2.floor());
            let xb = x1.floor().max(x2.floor());
            let ya = y1.floor().min(y2.floor());
            let yb = y1.floor().max(y2.floor());
            rects.push(Rect { x0: xa - half, y0: ya - half, x1: xb + half, y1: yb + half });
            // grid edges (template logic)
            if (y1 - y2).abs() < eps {
                let r = (y1 / s).round() as isize;
                let c0 = (x1.min(x2) / s).round() as isize;
                let c1 = (x1.max(x2) / s).round() as isize;
                for c in c0..c1 {
                    if c >= 0 && (c as usize) < w {
                        let cx = c as usize;
                        if r > 0 && (r as usize) <= h {
                            open[(r as usize - 1) * w + cx] &= !4;
                        }
                        if r >= 0 && (r as usize) < h {
                            open[(r as usize) * w + cx] &= !1;
                        }
                    }
                }
            } else if (x1 - x2).abs() < eps {
                let c = (x1 / s).round() as isize;
                let r0 = (y1.min(y2) / s).round() as isize;
                let r1 = (y1.max(y2) / s).round() as isize;
                for r in r0..r1 {
                    if r >= 0 && (r as usize) < h {
                        let ry = r as usize;
                        if c > 0 && (c as usize) <= w {
                            open[ry * w + (c as usize - 1)] &= !2;
                        }
                        if c >= 0 && (c as usize) < w {
                            open[ry * w + (c as usize)] &= !8;
                        }
                    }
                }
            }
        }
        let mut cell_rects: Vec<Vec<usize>> = vec![Vec::new(); w * h];
        for (i, r) in rects.iter().enumerate() {
            let cx0 = ((r.x0 / s).floor() as isize).clamp(0, w as isize - 1) as usize;
            let cx1 = ((r.x1 / s).floor() as isize).clamp(0, w as isize - 1) as usize;
            let cy0 = ((r.y0 / s).floor() as isize).clamp(0, h as isize - 1) as usize;
            let cy1 = ((r.y1 / s).floor() as isize).clamp(0, h as isize - 1) as usize;
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    cell_rects[cy * w + cx].push(i);
                }
            }
        }
        Maze { w, h, s, rects, cell_rects, open }
    }

    #[inline]
    fn wall_at(&self, x: f64, y: f64) -> bool {
        let cx = ((x / self.s).floor() as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = ((y / self.s).floor() as isize).clamp(0, self.h as isize - 1) as usize;
        for &i in &self.cell_rects[cy * self.w + cx] {
            let r = &self.rects[i];
            if x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1 {
                return true;
            }
        }
        false
    }

    fn cell_of(&self, x: f64, y: f64) -> (usize, usize) {
        let cx = ((x / self.s).floor() as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = ((y / self.s).floor() as isize).clamp(0, self.h as isize - 1) as usize;
        (cx, cy)
    }

    fn cell_center(&self, cx: usize, cy: usize) -> (f64, f64) {
        ((cx as f64 + 0.5) * self.s, (cy as f64 + 0.5) * self.s)
    }

    fn next_waypoint(&self, sx: f64, sy: f64, tx: f64, ty: f64) -> (f64, f64) {
        let (scx, scy) = self.cell_of(sx, sy);
        let (tcx, tcy) = self.cell_of(tx, ty);
        if scx == tcx && scy == tcy {
            return (tx, ty);
        }
        let w = self.w;
        let n = w * self.h;
        let start = scy * w + scx;
        let goal = tcy * w + tcx;
        let mut parent = vec![usize::MAX; n];
        let mut q = VecDeque::with_capacity(n);
        parent[start] = start;
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            if cur == goal { break; }
            let cx = cur % w;
            let cy = cur / w;
            let mask = self.open[cur];
            let mut nb = [usize::MAX; 4];
            if mask & 1 != 0 && cy > 0 { nb[0] = (cy - 1) * w + cx; }
            if mask & 2 != 0 && cx + 1 < w { nb[1] = cy * w + cx + 1; }
            if mask & 4 != 0 && cy + 1 < self.h { nb[2] = (cy + 1) * w + cx; }
            if mask & 8 != 0 && cx > 0 { nb[3] = cy * w + cx - 1; }
            for &v in nb.iter() {
                if v != usize::MAX && parent[v] == usize::MAX {
                    parent[v] = cur;
                    q.push_back(v);
                }
            }
        }
        if parent[goal] == usize::MAX {
            return (tx, ty);
        }
        let mut step = goal;
        while parent[step] != start && parent[step] != step {
            step = parent[step];
        }
        self.cell_center(step % w, step / w)
    }

    // BFS distances (in cells) from a source cell
    fn bfs_dist(&self, scx: usize, scy: usize) -> Vec<usize> {
        let w = self.w;
        let n = w * self.h;
        let mut dist = vec![usize::MAX; n];
        let mut q = VecDeque::new();
        let st = scy * w + scx;
        dist[st] = 0;
        q.push_back(st);
        while let Some(cur) = q.pop_front() {
            let cx = cur % w;
            let cy = cur / w;
            let mask = self.open[cur];
            let mut nb = [usize::MAX; 4];
            if mask & 1 != 0 && cy > 0 { nb[0] = (cy - 1) * w + cx; }
            if mask & 2 != 0 && cx + 1 < w { nb[1] = cy * w + cx + 1; }
            if mask & 4 != 0 && cy + 1 < self.h { nb[2] = (cy + 1) * w + cx; }
            if mask & 8 != 0 && cx > 0 { nb[3] = cy * w + cx - 1; }
            for &v in nb.iter() {
                if v != usize::MAX && dist[v] == usize::MAX {
                    dist[v] = dist[cur] + 1;
                    q.push_back(v);
                }
            }
        }
        dist
    }

    fn flee_target(&self, sx: f64, sy: f64, danger: (f64, f64)) -> (f64, f64) {
        let (scx, scy) = self.cell_of(sx, sy);
        let dist = self.bfs_dist(scx, scy);
        let mut best = (sx, sy);
        let mut best_score = f64::NEG_INFINITY;
        for cy in 0..self.h {
            for cx in 0..self.w {
                let d = dist[cy * self.w + cx];
                if d == usize::MAX || d > 4 { continue; }
                let (px, py) = self.cell_center(cx, cy);
                let dd = ((px - danger.0).powi(2) + (py - danger.1).powi(2)).sqrt() / self.s;
                let score = dd.min(3.5) - 0.35 * d as f64;
                if score > best_score {
                    best_score = score;
                    best = (px, py);
                }
            }
        }
        best
    }
}

#[inline]
fn vec_to_angle(dx: f64, dy: f64) -> f64 {
    dx.atan2(-dy).to_degrees().rem_euclid(360.0)
}

#[inline]
fn angle_diff(cur: f64, target: f64) -> f64 {
    (target - cur + 180.0).rem_euclid(360.0) - 180.0
}

#[inline]
fn dist2(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    (ax - bx) * (ax - bx) + (ay - by) * (ay - by)
}

fn dist_point_seg(px: f64, py: f64, seg: (f64, f64, f64, f64)) -> f64 {
    let (ax, ay, bx, by) = seg;
    let dx = bx - ax;
    let dy = by - ay;
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-12 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0);
    ((px - (ax + t * dx)).powi(2) + (py - (ay + t * dy)).powi(2)).sqrt()
}

fn tank_collides(maze: &Maze, x: f64, y: f64, ang: f64, probes: &[(f64, f64)]) -> bool {
    let ar = ang.to_radians();
    let (sn, cs) = ar.sin_cos();
    for &(lx, ly) in probes {
        let wx = x + cs * lx + sn * (-ly);
        let wy = y + sn * lx + cs * ly;
        if maze.wall_at(wx, wy) {
            return true;
        }
    }
    false
}

fn sim_tank_tick(maze: &Maze, x0: f64, y0: f64, a0: f64, f: bool, b: bool, l: bool, r: bool, probes: &[(f64, f64)]) -> (f64, f64, f64) {
    let s = maze.s;
    let mut x = x0;
    let mut y = y0;
    let mut ang = a0;
    let turn = (r as i32 - l as i32) as f64;
    let mv = if f && b { 4.0 - 2.5 } else if f { 4.0 } else if b { -2.5 } else { 0.0 };
    for _ in 0..5 {
        if turn != 0.0 {
            let na = ang + turn * 2.0;
            if !tank_collides(maze, x, y, na, probes) {
                ang = na;
            }
        }
        if mv != 0.0 {
            let ar = ang.to_radians();
            let fx = ar.sin();
            let fy = -ar.cos();
            let d = mv * s / 50.0 / 5.0;
            let nx = x + fx * d;
            let ny = y + fy * d;
            if !tank_collides(maze, nx, ny, ang, probes) {
                x = nx;
                y = ny;
            }
        }
    }
    let snap = (ang / 10.0).round() * 10.0;
    if !tank_collides(maze, x, y, snap, probes) {
        ang = snap;
    }
    (x, y, ang.rem_euclid(360.0))
}

fn point_hits_tank(px: f64, py: f64, tx: f64, ty: f64, tang: f64, s: f64, exact: bool, radius: f64) -> bool {
    let dx = px - tx;
    let dy = py - ty;
    if !exact {
        return dx * dx + dy * dy <= radius * radius;
    }
    let ar = tang.to_radians();
    let (sn, cs) = ar.sin_cos();
    let lx = dx * cs + dy * sn;
    let lf = dx * sn - dy * cs;
    if lx.abs() <= 0.16775 * s && lf.abs() <= 0.22275 * s {
        return true;
    }
    if lx.abs() <= 0.045 * s && lf >= -0.22275 * s && lf <= 0.306 * s {
        return true;
    }
    false
}

fn bullet_step(x: &mut f64, y: &mut f64, vx: &mut f64, vy: &mut f64, maze: &Maze, substeps: i32) -> bool {
    let n = substeps as f64;
    let mut bounced = false;
    for _ in 0..substeps {
        let nx = *x + *vx / n;
        let ny = *y + *vy / n;
        if !maze.wall_at(nx, ny) {
            *x = nx;
            *y = ny;
        } else if !maze.wall_at(nx, *y) {
            *x = nx;
            *vy = -*vy;
            bounced = true;
        } else if !maze.wall_at(*x, ny) {
            *y = ny;
            *vx = -*vx;
            bounced = true;
        } else {
            *vx = -*vx;
            *vy = -*vy;
            bounced = true;
        }
    }
    bounced
}

// first wall distance along unit dir (dx,dy), up to max_dist
fn first_wall_dist(maze: &Maze, ox: f64, oy: f64, dx: f64, dy: f64, max_dist: f64) -> f64 {
    let mut best = max_dist;
    for r in &maze.rects {
        let (txmin, txmax) = if dx.abs() < 1e-12 {
            if ox >= r.x0 && ox <= r.x1 { (-1e30, 1e30) } else { (1e30, -1e30) }
        } else {
            let a = (r.x0 - ox) / dx;
            let b = (r.x1 - ox) / dx;
            (a.min(b), a.max(b))
        };
        let (tymin, tymax) = if dy.abs() < 1e-12 {
            if oy >= r.y0 && oy <= r.y1 { (-1e30, 1e30) } else { (1e30, -1e30) }
        } else {
            let a = (r.y0 - oy) / dy;
            let b = (r.y1 - oy) / dy;
            (a.min(b), a.max(b))
        };
        let tmin = txmin.max(tymin);
        let tmax = txmax.min(tymax);
        if tmax >= tmin && tmin > 1e-7 && tmin < best {
            best = tmin;
        }
    }
    best
}

fn ray_clear(maze: &Maze, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let d = (dx * dx + dy * dy).sqrt();
    if d < 1e-6 { return true; }
    first_wall_dist(maze, ax, ay, dx / d, dy / d, d) >= d - 1e-4
}

// reflected ray segments up to max_dist
fn raycast_segments(maze: &Maze, ox: f64, oy: f64, dx: f64, dy: f64, max_dist: f64) -> Vec<(f64, f64, f64, f64)> {
    let mut segs = Vec::new();
    let mut x = ox;
    let mut y = oy;
    let mut ux = dx;
    let mut uy = dy;
    let mut remaining = max_dist;
    for _ in 0..12 {
        if remaining <= 1e-6 { break; }
        let mut best = remaining;
        let mut hit = false;
        let mut axis = 0;
        for r in &maze.rects {
            let (txmin, txmax) = if ux.abs() < 1e-12 {
                if x >= r.x0 && x <= r.x1 { (-1e30, 1e30) } else { (1e30, -1e30) }
            } else {
                let a = (r.x0 - x) / ux;
                let b = (r.x1 - x) / ux;
                (a.min(b), a.max(b))
            };
            let (tymin, tymax) = if uy.abs() < 1e-12 {
                if y >= r.y0 && y <= r.y1 { (-1e30, 1e30) } else { (1e30, -1e30) }
            } else {
                let a = (r.y0 - y) / uy;
                let b = (r.y1 - y) / uy;
                (a.min(b), a.max(b))
            };
            let tmin = txmin.max(tymin);
            let tmax = txmax.min(tymax);
            if tmax >= tmin && tmin > 1e-6 && tmin < best {
                best = tmin;
                hit = true;
                axis = if (txmin - tymin).abs() < 1e-9 { 3 } else if txmin > tymin { 1 } else { 2 };
            }
        }
        if !hit {
            segs.push((x, y, x + ux * remaining, y + uy * remaining));
            break;
        }
        let hx = x + ux * best;
        let hy = y + uy * best;
        segs.push((x, y, hx, hy));
        x = hx - ux * 1e-4;
        y = hy - uy * 1e-4;
        if axis == 1 || axis == 3 { ux = -ux; }
        if axis == 2 || axis == 3 { uy = -uy; }
        remaining -= best;
    }
    segs
}

fn seg_closest(segs: &[(f64, f64, f64, f64)], px: f64, py: f64) -> (f64, f64) {
    let mut best_d = 1e30;
    let mut best_cum = 0.0;
    let mut cum = 0.0;
    for &(ax, ay, bx, by) in segs {
        let dx = bx - ax;
        let dy = by - ay;
        let l2 = dx * dx + dy * dy;
        let t = if l2 <= 1e-12 { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0) };
        let cx = ax + t * dx;
        let cy = ay + t * dy;
        let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
        if d < best_d {
            best_d = d;
            best_cum = cum + t * l2.sqrt();
        }
        cum += l2.sqrt();
    }
    (best_d, best_cum)
}

#[derive(Clone, Copy)]
struct Threat {
    // positions at ticks 1..H; None = inactive
    pts: [(f64, f64); 32],
    len: usize,
    is_normal_bullet: bool,
}

impl Threat {
    fn new() -> Self {
        Threat { pts: [(0.0, 0.0); 32], len: 0, is_normal_bullet: false }
    }
}

fn build_threats(obs: &TickObservation, maze: &Maze, s: f64, horizon: usize) -> Vec<Threat> {
    let h = horizon.min(32);
    let mut out = Vec::new();
    for b in &obs.bullets {
        let mut x = b.x;
        let mut y = b.y;
        let mut vx = b.vx;
        let mut vy = b.vy;
        let life = b.ticks_left.unwrap_or(250) as usize;
        let mut th = Threat::new();
        th.is_normal_bullet = true;
        let n = h.min(life);
        for t in 0..n {
            bullet_step(&mut x, &mut y, &mut vx, &mut vy, maze, 7);
            th.pts[t] = (x, y);
            th.len = t + 1;
        }
        if th.len > 0 { out.push(th); }
    }
    for p in &obs.projectiles {
        let mut x = p.x;
        let mut y = p.y;
        let mut vx = p.vx;
        let mut vy = p.vy;
        let life = p.ticks_left.unwrap_or(250) as usize;
        let bounce = !(p.kind.contains("fragment") || p.kind.contains("piece") || p.kind == "fragments");
        let subs: i32 = if p.kind.contains("gatling") { 7 } else { 5 };
        let mut th = Threat::new();
        let n = h.min(life);
        for t in 0..n {
            if bounce {
                bullet_step(&mut x, &mut y, &mut vx, &mut vy, maze, subs);
            } else {
                let mut hit = false;
                let mut cx = x;
                let mut cy = y;
                for _ in 0..subs {
                    let sx = cx + vx / subs as f64;
                    let sy = cy + vy / subs as f64;
                    if maze.wall_at(sx, sy) { hit = true; break; }
                    cx = sx;
                    cy = sy;
                }
                if hit { break; }
                x = cx;
                y = cy;
            }
            th.pts[t] = (x, y);
            th.len = t + 1;
        }
        if th.len > 0 { out.push(th); }
    }
    out
}

#[derive(Clone)]
struct TraceTank {
    id: usize,
    x: f64,
    y: f64,
    angle: f64,
    alive: bool,
    is_enemy: bool,
    vel: (f64, f64),
    shield_left: u32,
    shield_radius: f64,
}

struct ShotSol {
    angle: f64,
    eta: f64,
    kill: bool,
    bounces: i32,
}

fn trace_candidate_shot(
    maze: &Maze,
    s: f64,
    angle_deg: f64,
    speed: f64,
    max_ticks: usize,
    substeps: i32,
    shooter_id: usize,
    tanks: &[TraceTank],
    is_frag: bool,
) -> Option<(f64, f64, bool, i32)> {
    let ar = angle_deg.to_radians();
    let (sn, cs) = ar.sin_cos();
    let mut x = 0.0;
    let mut y = 0.0;
    // caller passes muzzle via special field? we use me pos? No: we recompute below in wrapper
    let _ = (sn, cs, &mut x, &mut y);
    None
}

// actual trace with explicit muzzle
fn trace_shot_from(
    maze: &Maze,
    s: f64,
    mx: f64,
    my: f64,
    angle_deg: f64,
    speed: f64,
    max_ticks: usize,
    substeps: i32,
    shooter_id: usize,
    tanks: &[TraceTank],
    is_frag: bool,
) -> Option<(f64, f64, bool, i32)> {
    let ar = angle_deg.to_radians();
    let (sn, cs) = ar.sin_cos();
    let mut x = mx;
    let mut y = my;
    let mut vx = sn * speed;
    let mut vy = -cs * speed;
    let mut shields: Vec<u32> = tanks.iter().map(|t| if t.is_enemy { t.shield_left } else { 0 }).collect();
    let mut bounces = 0i32;
    let mut first_friendly: Option<usize> = None;
    let mut first_enemy: Option<usize> = None;
    let mut shield_hit_time: Option<usize> = None;
    let mut frag_near_time: Option<usize> = None;
    for t in 1..=max_ticks {
        if bullet_step(&mut x, &mut y, &mut vx, &mut vy, maze, substeps) {
            bounces += 1;
        }
        // shield circles
        for (i, tk) in tanks.iter().enumerate() {
            if !tk.alive || !tk.is_enemy { continue; }
            if shields[i] > 0 && tk.shield_radius > 0.0 {
                let dx = x - tk.x;
                let dy = y - tk.y;
                let d2 = dx * dx + dy * dy;
                if d2 <= tk.shield_radius * tk.shield_radius {
                    let d = d2.sqrt().max(1e-6);
                    let nx = dx / d;
                    let ny = dy / d;
                    let dot = vx * nx + vy * ny;
                    if dot < 0.0 {
                        vx -= 2.0 * dot * nx;
                        vy -= 2.0 * dot * ny;
                    }
                    x = tk.x + nx * (tk.shield_radius + 0.02);
                    y = tk.y + ny * (tk.shield_radius + 0.02);
                    shields[i] -= 1;
                    bounces += 1;
                    if shield_hit_time.is_none() { shield_hit_time = Some(t); }
                }
            }
        }
        // tank hits
        for tk in tanks.iter() {
            if !tk.alive { continue; }
            if tk.id == shooter_id && t == 1 && bounces == 0 {
                continue;
            }
            let moving = (tk.vel.0.abs() + tk.vel.1.abs()) > 0.015 * s;
            let (tx, ty, exact, rad) = if tk.id != shooter_id && moving {
                (tk.x + tk.vel.0 * t as f64, tk.y + tk.vel.1 * t as f64, false, 0.20 * s)
            } else {
                (tk.x, tk.y, true, 0.0)
            };
            if point_hits_tank(x, y, tx, ty, tk.angle, s, exact, rad) {
                if tk.is_enemy {
                    if first_enemy.is_none() { first_enemy = Some(t); }
                } else if first_friendly.is_none() {
                    first_friendly = Some(t);
                }
            }
        }
        if is_frag && first_enemy.is_none() {
            for tk in tanks.iter() {
                if tk.is_enemy && tk.alive {
                    let d = ((x - tk.x).powi(2) + (y - tk.y).powi(2)).sqrt();
                    if d < 1.25 * s && d > 1e-6 {
                        let dx = (tk.x - x) / d;
                        let dy = (tk.y - y) / d;
                        if first_wall_dist(maze, x, y, dx, dy, d) >= d - 1e-4 {
                            if frag_near_time.is_none() { frag_near_time = Some(t); }
                        }
                    }
                }
            }
        }
        if first_enemy.is_some() || first_friendly.is_some() {
            break;
        }
    }
    if let Some(fe) = first_friendly {
        if first_enemy.map_or(true, |ee| fe <= ee) {
            return None;
        }
    }
    if let Some(ee) = first_enemy {
        return Some((ee as f64, ee as f64, true, bounces));
    }
    if is_frag {
        if let Some(ft) = frag_near_time {
            return Some((20.0 + ft as f64, ft as f64, false, bounces));
        }
    }
    if let Some(st) = shield_hit_time {
        return Some((100.0 + st as f64, st as f64, false, bounces));
    }
    None
}

fn find_projectile_shot(
    maze: &Maze,
    s: f64,
    me_x: f64,
    me_y: f64,
    me_angle: f64,
    speed_units: f64,
    max_ticks: usize,
    substeps: i32,
    shooter_id: usize,
    tanks: &[TraceTank],
    is_frag: bool,
    max_bounces: i32,
) -> Option<ShotSol> {
    let speed = speed_units * s / 50.0;
    let mut best: Option<ShotSol> = None;
    let mut best_score = 1e18;
    for idx in 0..36 {
        let a = idx as f64 * 10.0;
        let ar = a.to_radians();
        let mx = me_x + ar.sin() * 0.28125 * s;
        let my = me_y - ar.cos() * 0.28125 * s;
        if let Some((sc, eta, kill, bounces)) =
            trace_shot_from(maze, s, mx, my, a, speed, max_ticks, substeps, shooter_id, tanks, is_frag)
        {
            if bounces > max_bounces { continue; }
            let turn = (angle_diff(me_angle, a).abs() / 10.0).ceil();
            let total = sc + turn * 0.6 + bounces as f64 * 3.0;
            if total < best_score {
                best_score = total;
                best = Some(ShotSol { angle: a, eta, kill, bounces });
            }
        }
    }
    best
}

fn find_laser_shot(
    maze: &Maze,
    s: f64,
    me_x: f64,
    me_y: f64,
    me_angle: f64,
    shooter_id: usize,
    tanks: &[TraceTank],
) -> Option<ShotSol> {
    let maxdist = 11.2 * s;
    let mut best: Option<ShotSol> = None;
    let mut best_score = 1e18;
    for idx in 0..36 {
        let a = idx as f64 * 10.0;
        let ar = a.to_radians();
        let (sn, cs) = ar.sin_cos();
        let mx = me_x + sn * 0.28125 * s;
        let my = me_y - cs * 0.28125 * s;
        let segs = raycast_segments(maze, mx, my, sn, -cs, maxdist);
        let mut best_enemy: Option<(f64, f64)> = None; // (cum_dist, eta)
        for tk in tanks.iter() {
            if !tk.is_enemy || !tk.alive { continue; }
            let lead = 1.5;
            let px = tk.x + tk.vel.0 * lead;
            let py = tk.y + tk.vel.1 * lead;
            let (d, cum) = seg_closest(&segs, px, py);
            if d <= 0.18 * s {
                let eta = cum / (1.4 * s);
                if best_enemy.map_or(true, |(c, _)| cum < c) {
                    best_enemy = Some((cum, eta));
                }
            }
        }
        let Some((cum_e, eta)) = best_enemy else { continue; };
        // teammate / self blocking
        let mut blocked = false;
        for tk in tanks.iter() {
            if !tk.alive || tk.is_enemy { continue; }
            let (d, cum) = seg_closest(&segs, tk.x, tk.y);
            if tk.id == shooter_id {
                if d < 0.16 * s && cum > 0.14 * s && cum < cum_e { blocked = true; break; }
            } else if d < 0.16 * s && cum < cum_e { blocked = true; break; }
        }
        if blocked { continue; }
        let turn = (angle_diff(me_angle, a).abs() / 10.0).ceil();
        let total = eta + turn * 0.7;
        if total < best_score {
            best_score = total;
            best = Some(ShotSol { angle: a, eta, kill: true, bounces: 0 });
        }
    }
    best
}

struct MineMem { x: f64, y: f64, armed_r: f64 }

#[derive(Clone, Copy)]
struct StaticZones {
    mine_r: f64,
}

fn point_wall_dist(maze: &Maze, x: f64, y: f64) -> f64 {
    let mut best = 1e9f64;
    for r in &maze.rects {
        let dx = if x < r.x0 { r.x0 - x } else if x > r.x1 { x - r.x1 } else { 0.0 };
        let dy = if y < r.y0 { r.y0 - y } else if y > r.y1 { y - r.y1 } else { 0.0 };
        let d = (dx * dx + dy * dy).sqrt();
        if d < best { best = d; }
    }
    best
}

fn pose_in_danger(
    maze: &Maze, px: f64, py: f64, pa: f64, threats: &[Threat],
    mines: &[(f64, f64, f64)], beams: &[(f64, f64, f64, f64)],
    aimers: &[(f64, f64, f64, f64)], lasers: &[(f64, f64, f64, f64)],
    shield_left: u32, horizon: usize,
) -> bool {
    let s = maze.s;
    let h = horizon.min(16);
    for th in threats {
        let lim = th.len.min(h);
        for t in 0..lim {
            let (bx, by) = th.pts[t];
            if point_hits_tank(bx, by, px, py, pa, s, true, 0.0) {
                if th.is_normal_bullet && shield_left > 0 { continue; }
                return true;
            }
            let d = ((bx - px).powi(2) + (by - py).powi(2)).sqrt();
            if d < 0.42 * s { return true; }
        }
    }
    for &(mx, my, mr) in mines {
        if ((px - mx).powi(2) + (py - my).powi(2)).sqrt() < mr + 0.15 * s { return true; }
    }
    for &seg in beams.iter().chain(lasers.iter()) {
        if dist_point_seg(px, py, seg) < 0.42 * s { return true; }
    }
    for &seg in aimers {
        if dist_point_seg(px, py, seg) < 0.30 * s { return true; }
    }
    false
}

fn best_safe_cell(
    maze: &Maze, px: f64, py: f64, threats: &[Threat],
    mines: &[(f64, f64, f64)], beams: &[(f64, f64, f64, f64)],
    lasers: &[(f64, f64, f64, f64)],
) -> (f64, f64) {
    let s = maze.s;
    let (scx, scy) = maze.cell_of(px, py);
    let cdist = maze.bfs_dist(scx, scy);
    let mut best_cell = (px, py);
    let mut best_score = -1e18;
    for cy in 0..maze.h {
        for cx in 0..maze.w {
            let d = cdist[cy * maze.w + cx];
            if d == usize::MAX || d > 4 { continue; }
            let (cx_p, cy_p) = maze.cell_center(cx, cy);
            let mut min_d = 4.0 * s;
            for th in threats {
                let lim = th.len.min(24);
                for t in 0..lim {
                    let (bx, by) = th.pts[t];
                    let dd = ((bx - cx_p).powi(2) + (by - cy_p).powi(2)).sqrt();
                    if dd < min_d { min_d = dd; }
                }
            }
            let mut blocked = false;
            for &(mx, my, mr) in mines {
                let dd = ((mx - cx_p).powi(2) + (my - cy_p).powi(2)).sqrt();
                if dd < mr + 0.35 * s { blocked = true; }
                min_d = min_d.min(dd - mr);
            }
            for &seg in beams.iter().chain(lasers.iter()) {
                let dd = dist_point_seg(cx_p, cy_p, seg);
                if dd < 0.35 * s { blocked = true; }
                min_d = min_d.min(dd);
            }
            let wd = point_wall_dist(maze, cx_p, cy_p);
            let mut score = (min_d / s).min(2.5) * 10.0 + (wd / s).min(0.75) * 4.0 - 0.30 * d as f64;
            if blocked { score -= 100.0; }
            if d == 0 { score -= 0.02; }
            if score > best_score {
                best_score = score;
                best_cell = (cx_p, cy_p);
            }
        }
    }
    best_cell
}

fn action_cost(
    maze: &Maze,
    probes: &[(f64, f64)],
    px: f64,
    py: f64,
    pa: f64,
    act: (bool, bool, bool, bool),
    threats: &[Threat],
    mines: &[(f64, f64, f64)], // x,y,radius
    beams: &[(f64, f64, f64, f64)],
    aimers: &[(f64, f64, f64, f64)],
    lasers: &[(f64, f64, f64, f64)],
    shield_left: u32,
    stay: bool,
    waypoint: (f64, f64),
    steer_angle: f64,
    prev_turn: i32,
    horizon: usize,
) -> (f64, bool) {
    let s = maze.s;
    let (f, b, l, r) = act;
    let mut x = px;
    let mut y = py;
    let mut a = pa;
    let mut hazard = 0.0f64;
    let mut was_danger = false;
    let h = horizon.min(14);
    for t in 0..h {
        let (nx, ny, na) = sim_tank_tick(maze, x, y, a, f, b, l, r, probes);
        x = nx; y = ny; a = na;
        let wd = point_wall_dist(maze, x, y);
        if wd < 0.42 * s {
            hazard += (0.42 * s - wd) / s * 40.0;
            if wd < 0.28 * s { hazard += 180.0; }
        }
        for th in threats {
            if t < th.len {
                let (bx, by) = th.pts[t];
                if point_hits_tank(bx, by, x, y, a, s, true, 0.0) {
                    if th.is_normal_bullet && shield_left > 0 {
                        hazard += 25.0;
                        was_danger = true;
                    } else {
                        hazard += 200000.0;
                        was_danger = true;
                    }
                } else {
                    let d = ((bx - x).powi(2) + (by - y).powi(2)).sqrt();
                    if d < 0.55 * s {
                        hazard += (0.55 * s - d) / s * 35.0;
                        if d < 0.40 * s { was_danger = true; }
                    }
                }
            }
        }
        for &(mx, my, mr) in mines {
            let d = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
            if d < mr {
                hazard += 200000.0;
                was_danger = true;
            } else if d < mr + 0.35 * s {
                hazard += (mr + 0.35 * s - d) / s * 30.0;
            }
        }
        for &seg in beams {
            let d = dist_point_seg(x, y, seg);
            if d < 0.30 * s {
                hazard += 200000.0;
                was_danger = true;
            } else if d < 0.65 * s {
                hazard += (0.65 * s - d) / s * 60.0;
                was_danger = true;
            }
        }
        for &seg in lasers {
            let d = dist_point_seg(x, y, seg);
            if d < 0.22 * s {
                hazard += 200000.0;
                was_danger = true;
            } else if d < 0.40 * s {
                hazard += (0.40 * s - d) / s * 50.0;
            }
        }
        for &seg in aimers {
            let d = dist_point_seg(x, y, seg);
            if d < 0.25 * s {
                hazard += 250.0;
                was_danger = true;
            } else if d < 0.45 * s {
                hazard += (0.45 * s - d) / s * 50.0;
            }
        }
    }
    // goal cost from 1 tick
    let (x1, y1, a1) = sim_tank_tick(maze, px, py, pa, f, b, l, r, probes);
    let goal_cost = if stay {
        angle_diff(a1, steer_angle).abs() * 2.0 + ((x1 - px).powi(2) + (y1 - py).powi(2)).sqrt() / s * 8.0
    } else {
        let wang = vec_to_angle(waypoint.0 - x1, waypoint.1 - y1);
        let d1 = ((waypoint.0 - x1).powi(2) + (waypoint.1 - y1).powi(2)).sqrt() / s;
        d1 * 14.0 + angle_diff(a1, wang).abs() * 1.2
    };
    let turn = if r && !l { 1 } else if l && !r { -1 } else { 0 };
    let mut jitter = 0.0;
    if turn != 0 && prev_turn != 0 && turn != prev_turn { jitter += 1.5; }
    (hazard + goal_cost + jitter, was_danger)
}

fn tick_hazard(
    maze: &Maze, x: f64, y: f64, a: f64, t: usize,
    threats: &[Threat],
    mines: &[(f64, f64, f64)],
    beams: &[(f64, f64, f64, f64)],
    aimers: &[(f64, f64, f64, f64)],
    lasers: &[(f64, f64, f64, f64)],
    shield_left: u32,
) -> (f64, bool, bool) {
    let s = maze.s;
    let mut hazard = 0.0f64;
    let mut lethal = false;
    let mut danger = false;
    let wd = point_wall_dist(maze, x, y);
    if wd < 0.42 * s {
        hazard += (0.42 * s - wd) / s * 40.0;
        if wd < 0.28 * s { hazard += 180.0; }
    }
    for th in threats {
        if t < th.len {
            let (bx, by) = th.pts[t];
            if point_hits_tank(bx, by, x, y, a, s, true, 0.0) {
                if th.is_normal_bullet && shield_left > 0 {
                    hazard += 25.0;
                    danger = true;
                } else {
                    lethal = true;
                    danger = true;
                }
            } else {
                let d = ((bx - x).powi(2) + (by - y).powi(2)).sqrt();
                if d < 0.55 * s {
                    hazard += (0.55 * s - d) / s * 35.0;
                    if d < 0.42 * s { danger = true; }
                }
            }
        }
    }
    for &(mx, my, mr) in mines {
        let d = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
        if d < mr {
            lethal = true;
            danger = true;
        } else if d < mr + 0.35 * s {
            hazard += (mr + 0.35 * s - d) / s * 30.0;
        }
    }
    for &seg in beams {
        let d = dist_point_seg(x, y, seg);
        if d < 0.30 * s {
            lethal = true;
            danger = true;
        } else if d < 0.65 * s {
            hazard += (0.65 * s - d) / s * 60.0;
            danger = true;
        }
    }
    for &seg in lasers {
        let d = dist_point_seg(x, y, seg);
        if d < 0.22 * s {
            lethal = true;
            danger = true;
        } else if d < 0.40 * s {
            hazard += (0.40 * s - d) / s * 50.0;
        }
    }
    for &seg in aimers {
        let d = dist_point_seg(x, y, seg);
        if d < 0.25 * s {
            hazard += 250.0;
            danger = true;
        } else if d < 0.45 * s {
            hazard += (0.45 * s - d) / s * 50.0;
        }
    }
    (hazard, lethal, danger)
}

fn goal_heuristic(maze: &Maze, x: f64, y: f64, a: f64, stay: bool, start: (f64, f64), waypoint: (f64, f64), steer_angle: f64) -> f64 {
    let s = maze.s;
    if stay {
        angle_diff(a, steer_angle).abs() * 2.0 + ((x - start.0).powi(2) + (y - start.1).powi(2)).sqrt() / s * 8.0
    } else {
        let wang = vec_to_angle(waypoint.0 - x, waypoint.1 - y);
        let d1 = ((waypoint.0 - x).powi(2) + (waypoint.1 - y).powi(2)).sqrt() / s;
        d1 * 14.0 + angle_diff(a, wang).abs() * 1.2
    }
}

#[derive(Clone, Copy)]
struct BeamNode {
    x: f64, y: f64, a: f64,
    cost: f64,
    score: f64,
    root: (bool, bool, bool, bool),
    danger: bool,
}

fn choose_action(
    maze: &Maze,
    probes: &[(f64, f64)],
    px: f64, py: f64, pa: f64,
    threats: &[Threat],
    mines: &[(f64, f64, f64)],
    beams: &[(f64, f64, f64, f64)],
    aimers: &[(f64, f64, f64, f64)],
    lasers: &[(f64, f64, f64, f64)],
    shield_left: u32,
    stay: bool,
    waypoint: (f64, f64),
    steer_angle: f64,
    prev_turn: i32,
    horizon: usize,
) -> ((bool, bool, bool, bool), bool) {
    choose_action_ex(maze, probes, px, py, pa, threats, mines, beams, aimers, lasers, shield_left, stay, waypoint, steer_angle, prev_turn, horizon, 10, 10, 1.0)
}

fn choose_action_ex(
    maze: &Maze,
    probes: &[(f64, f64)],
    px: f64, py: f64, pa: f64,
    threats: &[Threat],
    mines: &[(f64, f64, f64)],
    beams: &[(f64, f64, f64, f64)],
    aimers: &[(f64, f64, f64, f64)],
    lasers: &[(f64, f64, f64, f64)],
    shield_left: u32,
    stay: bool,
    waypoint: (f64, f64),
    steer_angle: f64,
    prev_turn: i32,
    horizon: usize,
    max_depth: usize,
    width: usize,
    goal_scale: f64,
) -> ((bool, bool, bool, bool), bool) {
    let h = horizon.min(max_depth);
    let start = (px, py);
    let mut frontier: Vec<BeamNode> = vec![BeamNode { x: px, y: py, a: pa, cost: 0.0, score: 0.0, root: (false, false, false, false), danger: false }];
    let mut best_leaf: Option<(f64, (bool, bool, bool, bool), bool)> = None;
    for depth in 1..=h {
        let mut next: Vec<BeamNode> = Vec::with_capacity(frontier.len() * 9);
        for node in &frontier {
            for &turn in &[-1i32, 0, 1] {
                for &mv in &[-1i32, 0, 1] {
                    let act = (mv == 1, mv == -1, turn == -1, turn == 1);
                    let (nx, ny, na) = sim_tank_tick(maze, node.x, node.y, node.a, act.0, act.1, act.2, act.3, probes);
                    let (haz, lethal, dg) = tick_hazard(maze, nx, ny, na, depth - 1, threats, mines, beams, aimers, lasers, shield_left);
                    let root = if depth == 1 { act } else { node.root };
                    let mut hz = haz;
                    if depth == 1 {
                        let tn = if act.3 && !act.2 { 1 } else if act.2 && !act.3 { -1 } else { 0 };
                        if tn != 0 && prev_turn != 0 && tn != prev_turn { hz += 1.5; }
                    }
                    if lethal {
                        let c = node.cost + hz + 200000.0 + (h - depth) as f64 * 800.0;
                        if best_leaf.map_or(true, |(bc, _, _)| c < bc) {
                            best_leaf = Some((c, root, true));
                        }
                        continue;
                    }
                    let c = node.cost + hz;
                    let sc = c + goal_heuristic(maze, nx, ny, na, stay, start, waypoint, steer_angle) * goal_scale;
                    next.push(BeamNode { x: nx, y: ny, a: na, cost: c, score: sc, root, danger: node.danger || dg });
                }
            }
        }
        if next.is_empty() { break; }
        // rank by cached score
        next.sort_by(|a, b| a.score.total_cmp(&b.score));
        if next.len() > width { next.truncate(width); }
        if depth == h {
            for node in &next {
                if best_leaf.map_or(true, |(bc, _, _)| node.score < bc) {
                    best_leaf = Some((node.score, node.root, node.danger));
                }
            }
            frontier = next;
            break;
        }
        frontier = next;
    }
    match best_leaf {
        Some((_, root, danger)) => (root, danger),
        None => ((false, false, false, false), false),
    }
}

struct BotState {
    prev_round: u64,
    last_tick: i64,
    prev_tanks: Vec<(usize, f64, f64, f64)>,
    vel: Vec<(usize, f64, f64)>,
    prev_fire: bool,
    prev_turn: i32,
    last_say_tick: i64,
    last_thought_tick: i64,
    last_thought: String,
    mine_mem: Vec<MineMem>,
    mine_retreat_until: i64,
    last_mine_tick: i64,
    last_mine_pos: (f64, f64),
    last_picked_tick: i64,
    last_kill_tick: i64,
    last_enemy_near_say: i64,
    last_charge_say: i64,
}

impl BotState {
    fn new() -> Self {
        BotState {
            prev_round: u64::MAX,
            last_tick: -1,
            prev_tanks: Vec::new(),
            vel: Vec::new(),
            prev_fire: false,
            prev_turn: 0,
            last_say_tick: -100,
            last_thought_tick: -100,
            last_thought: String::new(),
            mine_mem: Vec::new(),
            mine_retreat_until: 0,
            last_mine_tick: -100,
            last_mine_pos: (0.0, 0.0),
            last_picked_tick: -100,
            last_kill_tick: -100,
            last_enemy_near_say: -100,
            last_charge_say: -100,
        }
    }

    fn vel_of(&self, id: usize) -> (f64, f64) {
        self.vel.iter().find(|v| v.0 == id).map(|v| (v.1, v.2)).unwrap_or((0.0, 0.0))
    }

    fn decide(&mut self, obs: &TickObservation) -> BotAction {
        let me = &obs.me;
        let s = obs.maze.scale.max(1.0);
        let tick = obs.tick as i64;
        // round reset
        if obs.round != self.prev_round || obs.tick == 0 {
            self.prev_round = obs.round;
            self.prev_tanks.clear();
            self.vel.clear();
            self.prev_fire = false;
            self.prev_turn = 0;
            self.last_say_tick = -100;
            self.last_thought_tick = -100;
            self.last_thought.clear();
            self.mine_mem.clear();
            self.mine_retreat_until = 0;
            self.last_mine_tick = -100;
            self.last_picked_tick = -100;
            self.last_kill_tick = -100;
            self.last_enemy_near_say = -100;
            self.last_charge_say = -100;
        }
        // update velocities
        let mut new_vel: Vec<(usize, f64, f64)> = Vec::new();
        if self.last_tick >= 0 && tick == self.last_tick + 1 {
            for t in &obs.tanks {
                if let Some(&(_, px, py, _)) = self.prev_tanks.iter().find(|p| p.0 == t.id) {
                    let dx = t.x - px;
                    let dy = t.y - py;
                    let d = (dx * dx + dy * dy).sqrt();
                    if t.alive && d < 0.12 * s {
                        new_vel.push((t.id, dx, dy));
                    } else {
                        new_vel.push((t.id, 0.0, 0.0));
                    }
                }
            }
        }
        self.vel = new_vel;
        self.prev_tanks = obs.tanks.iter().map(|t| (t.id, t.x, t.y, t.angle)).collect();
        self.last_tick = tick;

        let idle = |thought: Option<String>, say: Option<String>| -> BotAction {
            BotAction {
                round: Some(obs.round), tick: Some(obs.tick),
                forward: false, backward: false, left: false, right: false, fire: false,
                thought, say,
            }
        };

        let active_phase = obs.phase == "playing" || obs.phase == "aftermath";
        if !me.alive || !active_phase {
            self.prev_fire = false;
            return idle(Some("观战中".to_string()), None);
        }

        // mine memory update
        for ev in &obs.events {
            if let SimEventObs::Detonated { weapon, x, y, .. } = ev {
                if weapon == "mine" {
                    self.mine_mem.retain(|m| dist2(m.x, m.y, *x, *y) > (0.8 * s) * (0.8 * s));
                }
            }
            if let SimEventObs::MineSettled { x, y, .. } = ev {
                if !self.mine_mem.iter().any(|m| dist2(m.x, m.y, *x, *y) < (0.4 * s) * (0.4 * s)) {
                    self.mine_mem.push(MineMem { x: *x, y: *y, armed_r: 0.50 * s });
                }
            }
            if let SimEventObs::CratePicked { picker, .. } = ev {
                if *picker == me.id { self.last_picked_tick = tick; }
            }
            if let SimEventObs::Kill { owner, victim, .. } = ev {
                if *owner == me.id && *victim != me.id { self.last_kill_tick = tick; }
            }
        }
        for m in &obs.mines {
            if m.opacity <= 0.0 { continue; }
            if !self.mine_mem.iter().any(|mm| dist2(mm.x, mm.y, m.x, m.y) < (0.4 * s) * (0.4 * s)) {
                self.mine_mem.push(MineMem { x: m.x, y: m.y, armed_r: 0.50 * s });
            }
        }

        let maze = Maze::from_obs(obs);
        let k = 0.55 * s / 100.0;
        let probes: Vec<(f64, f64)> = PROBES_PX.iter().map(|&(x, y)| (x * k, y * k)).collect();
        let plan_probes: Vec<(f64, f64)> = PLAN_PROBES_PX.iter().map(|&(x, y)| (x * k, y * k)).collect();

        let my_team = me.team;
        let is_enemy = |t: &TankObs| -> bool {
            t.alive && t.id != me.id && (my_team.is_none() || t.team != my_team)
        };
        let enemies: Vec<&TankObs> = obs.tanks.iter().filter(|t| is_enemy(t)).collect();

        let say_ready = |st: &mut BotState, text: &str| -> Option<String> {
            if my_team.is_none() { return None; }
            if tick - st.last_say_tick >= 5 {
                st.last_say_tick = tick;
                Some(text.to_string())
            } else { None }
        };

        if enemies.is_empty() {
            if me.my_rc_missile.is_some() {
                // steer missile away from self
                let rc = me.my_rc_missile.as_ref().unwrap();
                let desired = vec_to_angle(rc.x - me.x, rc.y - me.y);
                let diff = angle_diff(rc.angle, desired);
                self.prev_fire = false;
                let mut act = BotAction {
                    round: Some(obs.round), tick: Some(obs.tick),
                    forward: false, backward: false, left: diff < -4.0, right: diff > 4.0, fire: false,
                    thought: None, say: None,
                };
                act.thought = self.thought_update(tick, "导弹飞离");
                return act;
            }
            if me.my_death_ray.is_some() || me.control_locked {
                self.prev_fire = false;
                return idle(Some("残局".to_string()), None);
            }
            return self.survival(obs, tick);
        }
        let target = enemies.iter().min_by(|a, b| {
            let da = dist2(a.x, a.y, me.x, me.y);
            let db = dist2(b.x, b.y, me.x, me.y);
            da.total_cmp(&db)
        }).unwrap();
        let target_id = target.id;
        let tdist = ((target.x - me.x).powi(2) + (target.y - me.y).powi(2)).sqrt();
        let tang = vec_to_angle(target.x - me.x, target.y - me.y);

        // ---- special control-locked states ----
        if let Some(rc) = &me.my_rc_missile {
            // steer missile
            let (mut wx, mut wy) = (target.x, target.y);
            if !ray_clear(&maze, rc.x, rc.y, target.x, target.y) {
                let (nx, ny) = maze.next_waypoint(rc.x, rc.y, target.x, target.y);
                wx = nx; wy = ny;
            }
            let desired = vec_to_angle(wx - rc.x, wy - rc.y);
            let diff = angle_diff(rc.angle, desired);
            let mut act = BotAction {
                round: Some(obs.round), tick: Some(obs.tick),
                forward: false, backward: false, left: diff < -4.0, right: diff > 4.0, fire: false,
                thought: None, say: None,
            };
            self.prev_fire = false;
            let thought = "导弹追踪".to_string();
            let say = say_ready(self, "导弹发射，我动不了");
            act.thought = self.thought_update(tick, &thought);
            act.say = say;
            return act;
        }
        if let Some(dr) = &me.my_death_ray {
            self.prev_fire = false;
            let thought = if dr.phase.contains("fire") || dr.phase.contains("active") { "死光发射" } else { "死光蓄力" }.to_string();
            let act = BotAction {
                round: Some(obs.round), tick: Some(obs.tick),
                forward: false, backward: false, left: false, right: false, fire: false,
                thought: self.thought_update(tick, &thought), say: None,
            };
            return act;
        }
        if me.control_locked {
            // other locked states (toro etc): keep forward
            self.prev_fire = false;
            let thought = "冲锋中".to_string();
            let act = BotAction {
                round: Some(obs.round), tick: Some(obs.tick),
                forward: true, backward: false, left: false, right: false, fire: false,
                thought: self.thought_update(tick, &thought), say: None,
            };
            return act;
        }

        // ---- build tanks for traces ----
        let mut trace_tanks: Vec<TraceTank> = Vec::new();
        for t in &obs.tanks {
            if !t.alive { continue; }
            let is_en = is_enemy(t);
            let (sl, sr) = if is_en {
                match &t.equipment {
                    Some(TankEquipmentObs::Shield { radius, impacts_left, .. }) => (*impacts_left as u32, *radius),
                    _ => (0, 0.0),
                }
            } else { (0, 0.0) };
            let v = if t.id == me.id { (0.0, 0.0) } else { self.vel_of(t.id) };
            trace_tanks.push(TraceTank {
                id: t.id, x: t.x, y: t.y, angle: t.angle, alive: t.alive, is_enemy: is_en,
                vel: v, shield_left: sl, shield_radius: sr,
            });
        }
        let my_shield_left: u32 = match &me.equipment {
            Some(TankEquipmentObs::Shield { impacts_left, .. }) => *impacts_left as u32,
            _ => 0,
        };

        // ---- threats & static zones ----
        let horizon = if me.weapon == "death_ray" { 25 } else { 12 };
        let threats = build_threats(obs, &maze, s, horizon);

        // mines list (memory + visible)
        let mut mine_zones: Vec<(f64, f64, f64)> = Vec::new();
        for m in &self.mine_mem {
            mine_zones.push((m.x, m.y, 0.50 * s));
        }
        for m in &obs.mines {
            if m.opacity <= 0.0 { continue; }
            let armed = m.armed || m.countdown || m.detonation_left.is_some();
            let r = if armed { 1.3 * s } else if m.owner == me.id && m.deadly_delay > 0 { 0.20 * s } else { 0.50 * s };
            mine_zones.push((m.x, m.y, r));
        }
        // enemy beams (death rays + active toro)
        let mut beams: Vec<(f64, f64, f64, f64)> = Vec::new();
        for dr in &obs.death_rays {
            if dr.owner == me.id { continue; }
            beams.push((dr.origin[0], dr.origin[1], dr.end[0], dr.end[1]));
        }
        for t in &obs.tanks {
            if !t.alive || t.id == me.id || !is_enemy(t) { continue; }
            if let Some(TankEquipmentObs::ElToro { phase, .. }) = &t.equipment {
                if phase != "idle" && phase != "ready" && phase != "none" && !phase.is_empty() {
                    let ar = t.angle.to_radians();
                    let fx = ar.sin();
                    let fy = -ar.cos();
                    beams.push((t.x, t.y, t.x + fx * 3.0 * s, t.y + fy * 3.0 * s));
                }
            }
        }
        // enemy laser aimers and active lasers
        let mut aimers: Vec<(f64, f64, f64, f64)> = Vec::new();
        for p in &obs.aimers {
            if p.owner == me.id { continue; }
            for w in p.points.windows(2) {
                aimers.push((w[0][0], w[0][1], w[1][0], w[1][1]));
            }
        }
        let mut lasers: Vec<(f64, f64, f64, f64)> = Vec::new();
        for p in &obs.lasers {
            for w in p.points.windows(2) {
                lasers.push((w[0][0], w[0][1], w[1][0], w[1][1]));
            }
        }

        // ---- weapon-specific planning ----
        let weapon = me.weapon.as_str();
        let mut sol: Option<ShotSol> = None;
        let mut stay = false;
        let mut steer_angle = tang;
        let mut waypoint = (target.x, target.y);
        let mut want_hold_fire = false;
        let mut deathray_fire = false;
        let mut mine_fire = false;
        let mut toro_fire = false;
        let mut frag_detonate = false;
        let mut thought_tag = "巡航";
        let mut retreating = tick < self.mine_retreat_until;

        // frag in flight?
        let frag_active = weapon == "frag" && me.my_frag.is_some();
        if frag_active {
            let fr = me.my_frag.as_ref().unwrap();
            let mut near_enemy = false;
            let mut safe_self = true;
            if fr.can_detonate {
                for tk in &trace_tanks {
                    if tk.is_enemy {
                        let d = ((fr.x - tk.x).powi(2) + (fr.y - tk.y).powi(2)).sqrt();
                        if d < 1.55 * s && ray_clear(&maze, fr.x, fr.y, tk.x, tk.y) {
                            near_enemy = true;
                        }
                    } else {
                        let d = ((fr.x - tk.x).powi(2) + (fr.y - tk.y).powi(2)).sqrt();
                        if d < 0.95 * s { safe_self = false; }
                    }
                }
            }
            if near_enemy && safe_self {
                frag_detonate = true;
                thought_tag = "引爆破片";
            }
        }

        if weapon == "gatling" {
            // direct line gatling
            let clear = ray_clear(&maze, me.x, me.y, target.x, target.y);
            let mut teammate_block = false;
            for tk in &trace_tanks {
                if !tk.is_enemy && tk.id != me.id {
                    if dist_point_seg(tk.x, tk.y, (me.x, me.y, target.x, target.y)) < 0.25 * s
                        && dist2(me.x, me.y, tk.x, tk.y) < tdist * tdist {
                        teammate_block = true;
                    }
                }
            }
            if clear && !teammate_block && tdist < 4.8 * s {
                let speed = 5.5 * s / 50.0;
                let eta = tdist / speed;
                let lead = 0.6 * eta;
                let px = target.x + self.vel_of(target_id).0 * lead;
                let py = target.y + self.vel_of(target_id).1 * lead;
                steer_angle = vec_to_angle(px - me.x, py - me.y);
                stay = true;
                let diff = angle_diff(me.angle, steer_angle).abs();
                if diff < 22.0 {
                    want_hold_fire = true;
                    thought_tag = "加特林扫射";
                } else {
                    thought_tag = "加特林瞄准";
                }
            }
        } else if weapon == "death_ray" {
            steer_angle = tang;
            stay = true;
            thought_tag = "死光瞄准";
            if angle_diff(me.angle, tang).abs() <= 5.5 && tdist < 12.0 * s {
                // teammate in cone?
                let mut mate_in_line = false;
                for tk in &trace_tanks {
                    if !tk.is_enemy && tk.id != me.id {
                        let a2 = vec_to_angle(tk.x - me.x, tk.y - me.y);
                        if angle_diff(a2, tang).abs() < 7.0 && dist2(me.x, me.y, tk.x, tk.y) < (12.0 * s).powi(2) {
                            mate_in_line = true;
                        }
                    }
                }
                // static safety for 25 ticks
                let mut safe = !mate_in_line;
                if safe {
                    for th in &threats {
                        for t in 0..th.len.min(25) {
                            let (bx, by) = th.pts[t];
                            if point_hits_tank(bx, by, me.x, me.y, me.angle, s, true, 0.0) {
                                if th.is_normal_bullet && my_shield_left > 0 { continue; }
                                safe = false;
                                break;
                            }
                        }
                        if !safe { break; }
                    }
                }
                if safe {
                    for &(mx, my, mr) in &mine_zones {
                        if dist2(me.x, me.y, mx, my) < mr * mr { safe = false; }
                    }
                }
                if safe {
                    for seg in beams.iter().chain(lasers.iter()) {
                        if dist_point_seg(me.x, me.y, *seg) < 0.30 * s { safe = false; }
                    }
                }
                if safe {
                    deathray_fire = true;
                    thought_tag = "死光开火";
                }
            }
        } else if weapon == "mine" {
            if retreating {
                // flee from last mine position
                let (fx, fy) = maze.flee_target(me.x, me.y, self.last_mine_pos);
                waypoint = (fx, fy);
                steer_angle = vec_to_angle(fx - me.x, fy - me.y);
                stay = false;
                thought_tag = "布雷撤退";
            } else {
                stay = false;
                waypoint = (target.x, target.y);
                steer_angle = tang;
                if me.mines_left > 0 && tdist < 2.9 * s && angle_diff(me.angle, tang).abs() <= 12.0
                    && tick - self.last_mine_tick > 45
                {
                    let mut mate_block = false;
                    for tk in &trace_tanks {
                        if !tk.is_enemy && tk.id != me.id {
                            let a2 = vec_to_angle(tk.x - me.x, tk.y - me.y);
                            if angle_diff(a2, tang).abs() < 15.0 && dist2(me.x, me.y, tk.x, tk.y) < (3.0 * s).powi(2) {
                                mate_block = true;
                            }
                        }
                    }
                    if !mate_block {
                        mine_fire = true;
                        thought_tag = "布雷";
                    }
                }
            }
        } else {
            // bullet / frag(not active) / laser / homing / remote
            if !frag_active {
                sol = match weapon {
                    "laser" => find_laser_shot(&maze, s, me.x, me.y, me.angle, me.id, &trace_tanks),
                    "homing" => find_projectile_shot(&maze, s, me.x, me.y, me.angle, 4.5, 45, 5, me.id, &trace_tanks, false, 1),
                    "remote" => find_projectile_shot(&maze, s, me.x, me.y, me.angle, 4.5, 32, 5, me.id, &trace_tanks, false, 0),
                    "gatling" => None,
                    "frag" => find_projectile_shot(&maze, s, me.x, me.y, me.angle, 4.5, 80, 7, me.id, &trace_tanks, true, 3),
                    _ => find_projectile_shot(&maze, s, me.x, me.y, me.angle, 4.5, 80, 7, me.id, &trace_tanks, false, 3),
                };
            }
            if let Some(sl) = &sol {
                stay = true;
                steer_angle = sl.angle;
                thought_tag = match weapon {
                    "laser" => "激光瞄准",
                    "homing" => "追踪弹瞄准",
                    "remote" => "遥控弹瞄准",
                    "frag" => "破片弹瞄准",
                    _ => {
                        if matches!(me.equipment, Some(TankEquipmentObs::Shield { .. })) { "架盾射击" } else { "瞄准开火" }
                    }
                };
            } else if !frag_active {
                // choose navigation target: crate or enemy
                let mut nav_target = (target.x, target.y);
                let mut going_crate = false;
                if weapon == "bullet" {
                    let mut best_c: Option<&CrateObs> = None;
                    let mut best_d = 1e18;
                    for c in &obs.crates {
                        let d = dist2(c.x, c.y, me.x, me.y).sqrt();
                        if d < best_d { best_d = d; best_c = Some(c); }
                    }
                    if let Some(c) = best_c {
                        if best_d < tdist * 1.15 || best_d < 1.5 * s {
                            nav_target = (c.x, c.y);
                            going_crate = true;
                        }
                    }
                }
                let (wx, wy) = maze.next_waypoint(me.x, me.y, nav_target.0, nav_target.1);
                waypoint = (wx, wy);
                steer_angle = vec_to_angle(wx - me.x, wy - me.y);
                stay = false;
                thought_tag = if going_crate { "捡道具" } else { "巡航" };
            } else {
                // frag active, not detonating: navigate enemy
                let (wx, wy) = maze.next_waypoint(me.x, me.y, target.x, target.y);
                waypoint = (wx, wy);
                steer_angle = vec_to_angle(wx - me.x, wy - me.y);
                stay = false;
                thought_tag = "破片飞行";
            }
        }

        // el toro trigger check (bullet weapon + el_toro equipment)
        let mut toro_active = false;
        if let Some(TankEquipmentObs::ElToro { phase, .. }) = &me.equipment {
            if phase != "idle" && phase != "ready" && phase != "none" && !phase.is_empty() {
                toro_active = true;
            }
        }
        if weapon == "bullet" && !toro_active {
            if let Some(TankEquipmentObs::ElToro { .. }) = &me.equipment {
                if tdist < 2.7 * s && angle_diff(me.angle, tang).abs() <= 10.0
                    && ray_clear(&maze, me.x, me.y, target.x, target.y)
                {
                    let mut mate_block = false;
                    for tk in &trace_tanks {
                        if !tk.is_enemy && tk.id != me.id {
                            if dist_point_seg(tk.x, tk.y, (me.x, me.y, target.x, target.y)) < 0.25 * s {
                                mate_block = true;
                            }
                        }
                    }
                    if !mate_block {
                        toro_fire = true;
                        stay = true;
                        steer_angle = tang;
                        thought_tag = "蛮牛冲锋";
                    }
                }
            }
        }
        if toro_active {
            steer_angle = tang;
            stay = false;
            waypoint = (target.x, target.y);
            thought_tag = "蛮牛冲锋";
        }

        // ---- movement action ----
        let in_danger = pose_in_danger(
            &maze, me.x, me.y, me.angle, &threats, &mine_zones, &beams, &aimers, &lasers,
            my_shield_left, 14,
        );
        if in_danger && !toro_active {
            let sc = best_safe_cell(&maze, me.x, me.y, &threats, &mine_zones, &beams, &lasers);
            let (swx, swy) = maze.next_waypoint(me.x, me.y, sc.0, sc.1);
            stay = false;
            waypoint = (swx, swy);
            steer_angle = vec_to_angle(swx - me.x, swy - me.y);
            thought_tag = "躲避";
        }
        let (act, was_danger) = if in_danger && !toro_active {
            choose_action_ex(
                &maze, &plan_probes, me.x, me.y, me.angle, &threats, &mine_zones, &beams, &aimers, &lasers,
                my_shield_left, stay, waypoint, steer_angle, self.prev_turn, 14, 12, 12, 0.25,
            )
        } else {
            choose_action(
                &maze, &plan_probes, me.x, me.y, me.angle, &threats, &mine_zones, &beams, &aimers, &lasers,
                my_shield_left, stay, waypoint, steer_angle, self.prev_turn, horizon.min(14),
            )
        };
        let (f, b, l, r) = act;
        if was_danger && !stay { thought_tag = "躲子弹"; }
        if was_danger && stay { thought_tag = "闪避"; }
        let turn_now = if r && !l { 1 } else if l && !r { -1 } else { 0 };
        if turn_now != 0 { self.prev_turn = turn_now; }

        let (x1, y1, a1) = sim_tank_tick(&maze, me.x, me.y, me.angle, f, b, l, r, &probes);

        // ---- firing decision ----
        let mut fire = false;
        if want_hold_fire {
            fire = true;
        } else if deathray_fire {
            fire = !self.prev_fire;
        } else if mine_fire {
            fire = !self.prev_fire;
            if fire {
                self.last_mine_tick = tick;
                self.mine_retreat_until = tick + 38;
                let ar = a1.to_radians();
                self.last_mine_pos = (me.x + ar.sin() * 0.6 * s, me.y - ar.cos() * 0.6 * s);
            }
        } else if toro_fire {
            fire = !self.prev_fire;
        } else if frag_detonate {
            fire = !self.prev_fire;
        } else if let Some(sl) = &sol {
            let recent_own = obs.bullets.iter().filter(|b| b.owner == me.id && b.ticks_left.unwrap_or(250) > 160).count();
            let live_own = obs.bullets.iter().filter(|b| b.owner == me.id).count();
            let own_cap = if enemies.len() <= 1 { 4usize } else { me.max_bullets };
            let clutter_ok = recent_own < 2 || sl.eta <= 15.0;
            if angle_diff(a1, sl.angle).abs() < 0.6 && !self.prev_fire && live_own < own_cap.min(me.max_bullets) && me.live_bullets < me.max_bullets && clutter_ok {
                let moving = ((x1 - me.x).powi(2) + (y1 - me.y).powi(2)).sqrt();
                let mut ok = true;
                if weapon == "remote" && moving > 0.01 * s { ok = false; }
                if weapon == "homing" && moving > 0.01 * s { ok = false; }
                if ok { fire = true; }
            }
        }
        self.prev_fire = fire;

        // ---- thought ----
        let mut thought_text = thought_tag.to_string();
        if toro_active { thought_text = "蛮牛冲锋".to_string(); }
        if let Some(dr) = &me.my_death_ray {
            thought_text = if dr.phase.contains("fire") || dr.phase.contains("active") { "死光发射" } else { "死光蓄力" }.to_string();
        }
        let thought = self.thought_update(tick, &thought_text);

        // ---- say ----
        let mut say: Option<String> = None;
        if my_team.is_some() {
            if tick == 0 {
                say = say_ready(self, "出发！注意别打到队友");
            } else if tick - self.last_picked_tick <= 1 && tick - self.last_picked_tick >= 0 {
                say = say_ready(self, "我拿到道具了，继续打");
            } else if tick - self.last_kill_tick <= 1 && tick - self.last_kill_tick >= 0 {
                say = say_ready(self, "击毁一个敌人！");
            } else if (mine_fire || deathray_fire || toro_fire) && tick - self.last_charge_say > 20 {
                self.last_charge_say = tick;
                say = say_ready(self, "我要放大招了，注意弹道");
            } else if tdist < 1.8 * s && tick - self.last_enemy_near_say > 60 {
                self.last_enemy_near_say = tick;
                say = say_ready(self, "敌人很近，小心走位");
            }
        }

        BotAction {
            round: Some(obs.round), tick: Some(obs.tick),
            forward: f, backward: b, left: l, right: r, fire,
            thought, say,
        }
    }

    fn survival(&mut self, obs: &TickObservation, tick: i64) -> BotAction {
        let me = &obs.me;
        let s = obs.maze.scale.max(1.0);
        let maze = Maze::from_obs(obs);
        let k = 0.55 * s / 100.0;
        let probes: Vec<(f64, f64)> = PLAN_PROBES_PX.iter().map(|&(x, y)| (x * k, y * k)).collect();
        let threats = build_threats(obs, &maze, s, 28);
        let my_shield_left: u32 = match &me.equipment {
            Some(TankEquipmentObs::Shield { impacts_left, .. }) => *impacts_left as u32,
            _ => 0,
        };
        let mut mine_zones: Vec<(f64, f64, f64)> = Vec::new();
        for m in &self.mine_mem { mine_zones.push((m.x, m.y, 0.50 * s)); }
        for m in &obs.mines {
            if m.opacity <= 0.0 { continue; }
            let armed = m.armed || m.countdown || m.detonation_left.is_some();
            let r = if armed { 1.3 * s } else if m.owner == me.id && m.deadly_delay > 0 { 0.20 * s } else { 0.50 * s };
            mine_zones.push((m.x, m.y, r));
        }
        let mut beams: Vec<(f64, f64, f64, f64)> = Vec::new();
        for dr in &obs.death_rays {
            if dr.owner == me.id { continue; }
            beams.push((dr.origin[0], dr.origin[1], dr.end[0], dr.end[1]));
        }
        for t in &obs.tanks {
            if !t.alive || t.id == me.id { continue; }
            let is_en = me.team.is_none() || t.team != me.team;
            if !is_en { continue; }
            if let Some(TankEquipmentObs::ElToro { phase, .. }) = &t.equipment {
                if phase != "idle" && phase != "ready" && phase != "none" && !phase.is_empty() {
                    let ar = t.angle.to_radians();
                    beams.push((t.x, t.y, t.x + ar.sin() * 3.0 * s, t.y - ar.cos() * 3.0 * s));
                }
            }
        }
        let mut aimers: Vec<(f64, f64, f64, f64)> = Vec::new();
        for p in &obs.aimers {
            if p.owner == me.id { continue; }
            for w in p.points.windows(2) { aimers.push((w[0][0], w[0][1], w[1][0], w[1][1])); }
        }
        let mut lasers: Vec<(f64, f64, f64, f64)> = Vec::new();
        for p in &obs.lasers {
            for w in p.points.windows(2) { lasers.push((w[0][0], w[0][1], w[1][0], w[1][1])); }
        }
        let best_cell = best_safe_cell(&maze, me.x, me.y, &threats, &mine_zones, &beams, &lasers);
        let (wx, wy) = maze.next_waypoint(me.x, me.y, best_cell.0, best_cell.1);
        let steer = vec_to_angle(wx - me.x, wy - me.y);
        let (act, was_danger) = choose_action_ex(
            &maze, &probes, me.x, me.y, me.angle, &threats, &mine_zones, &beams, &aimers, &lasers,
            my_shield_left, false, (wx, wy), steer, self.prev_turn, 16, 16, 14, 0.08,
        );
        let (f, b, l, r) = act;
        let turn_now = if r && !l { 1 } else if l && !r { -1 } else { 0 };
        if turn_now != 0 { self.prev_turn = turn_now; }
        self.prev_fire = false;
        let text = if was_danger { "残局闪避" } else { "残局求生" };
        let say = if me.team.is_some() && tick - self.last_say_tick >= 25 {
            self.last_say_tick = tick;
            Some("赢了，稳住别中弹".to_string())
        } else { None };
        BotAction {
            round: Some(obs.round), tick: Some(obs.tick),
            forward: f, backward: b, left: l, right: r, fire: false,
            thought: self.thought_update(tick, text), say,
        }
    }

    fn thought_update(&mut self, tick: i64, text: &str) -> Option<String> {
        let t: String = text.chars().take(8).collect();
        if tick - self.last_thought_tick >= 5 && (t != self.last_thought || tick - self.last_thought_tick >= 40) {
            self.last_thought_tick = tick;
            self.last_thought = t.clone();
            Some(t)
        } else {
            None
        }
    }
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::with_capacity(16384);
    let mut bot = BotState::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() { continue; }
        if trimmed.contains("\"type\":\"end\"") || trimmed.contains("\"type\": \"end\"") {
            break;
        }
        let action = match serde_json::from_str::<TickObservation>(trimmed) {
            Ok(obs) => {
                let mut act = bot.decide(&obs);
                act.round = Some(obs.round);
                act.tick = Some(obs.tick);
                act
            }
            Err(_) => BotAction::default(),
        };
        if serde_json::to_writer(&mut writer, &action).is_err() { break; }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() { break; }
    }
}
