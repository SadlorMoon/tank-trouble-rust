//! Physics approximation: bullets with wall ricochet, tank motion with wall collision.
#![allow(dead_code)]

use crate::geom::*;
use crate::maze::Maze;

pub struct Phys {
    pub scale: f64,
    pub unit: f64,
    pub tank_scale: f64,
    /// chassis half length (bullet hitbox)
    pub chassis_l: f64,
    /// chassis half width
    pub chassis_w: f64,
    /// movement extents (barrel included)
    pub move_fwd: f64,
    pub move_back: f64,
    pub move_side: f64,
    pub bullet_r: f64,
    pub muzzle: f64,
    pub bullet_speed: f64,
    pub tank_speed: f64,
    pub tank_back_speed: f64,
}

impl Phys {
    pub fn new(scale: f64, tank_scale: f64) -> Phys {
        let unit = scale / 50.0;
        Phys {
            scale,
            unit,
            tank_scale,
            chassis_l: 40.5 * tank_scale,
            chassis_w: 30.5 * tank_scale,
            move_fwd: 0.313 * scale,
            move_back: 40.5 * tank_scale,
            move_side: 0.177 * scale,
            bullet_r: 0.5 * unit,
            muzzle: 0.28125 * scale,
            bullet_speed: 4.5 * unit,
            tank_speed: 4.0 * unit,
            tank_back_speed: 2.5 * unit,
        }
    }
    #[inline]
    pub fn hit_obb(&self, c: V2, angle: f64) -> Obb {
        Obb {
            c,
            angle,
            fwd: self.chassis_l,
            back: self.chassis_l,
            half_w: self.chassis_w,
        }
    }
    #[inline]
    pub fn move_obb(&self, c: V2, angle: f64) -> Obb {
        Obb {
            c,
            angle,
            fwd: self.move_fwd,
            back: self.move_back,
            half_w: self.move_side,
        }
    }
    #[inline]
    pub fn muzzle_pos(&self, c: V2, angle: f64) -> V2 {
        c.add(angle_vec(angle).mul(self.muzzle))
    }
    /// Wall expansion radius for bullet collisions.
    #[inline]
    pub fn bullet_wall_r(&self, maze: &Maze) -> f64 {
        maze.wt * 0.5 + self.bullet_r
    }
}

fn reflect(v: V2, n: V2) -> V2 {
    v.sub(n.mul(2.0 * v.dot(n)))
}

/// Returns true if point is inside expanded wall rect.
fn inside_rect(p: V2, r: (f64, f64, f64, f64)) -> bool {
    p.x > r.0 && p.x < r.2 && p.y > r.1 && p.y < r.3
}

/// Advance bullet by one tick. `wall_r` is wall half-thickness + bullet radius.
pub fn advance_bullet(maze: &Maze, p0: V2, v0: V2, wall_r: f64) -> (V2, V2) {
    let speed = v0.len();
    if speed < 1e-9 {
        return (p0, v0);
    }
    let mut p = p0;
    let mut dir = v0.mul(1.0 / speed);
    let mut v = v0;
    let mut rem = speed;
    let mut cand: Vec<u32> = Vec::with_capacity(16);
    for _iter in 0..4 {
        let end = p.add(dir.mul(rem));
        maze.walls_near_seg(p, end, &mut cand);
        let mut best_t = f64::INFINITY;
        let mut best_n = V2::default();
        for &wi in &cand {
            let wall = &maze.walls[wi as usize];
            let (x0, y0, x1, y1) = wall.rect(wall_r);
            if inside_rect(p, (x0, y0, x1, y1)) {
                // Push out via nearest face
                let dx0 = p.x - x0;
                let dx1 = x1 - p.x;
                let dy0 = p.y - y0;
                let dy1 = y1 - p.y;
                let m = dx0.min(dx1).min(dy0).min(dy1);
                let n = if m == dx0 {
                    V2::new(-1.0, 0.0)
                } else if m == dx1 {
                    V2::new(1.0, 0.0)
                } else if m == dy0 {
                    V2::new(0.0, -1.0)
                } else {
                    V2::new(0.0, 1.0)
                };
                p = p.add(n.mul(m + 1e-3));
                v = reflect(v, n);
                dir = v.mul(1.0 / v.len());
                continue;
            }
            if let Some((t, n)) = wall.ray_hit(p, dir, wall_r) {
                if t >= -1e-9 && t <= rem && t < best_t {
                    best_t = t;
                    best_n = n;
                }
            }
        }
        if best_t > rem {
            p = end;
            break;
        }
        let dist = best_t.max(0.0);
        p = p.add(dir.mul(dist));
        rem -= dist;
        if rem < 1e-9 {
            break;
        }
        if best_n.x == 0.0 && best_n.y == 0.0 {
            // Degenerate; nudge forward and stop to avoid loops.
            p = p.add(dir.mul(1e-3));
            break;
        }
        v = reflect(v, best_n);
        p = p.add(best_n.mul(1e-4));
        dir = v.mul(1.0 / v.len());
    }
    (p, v)
}

/// Simulated tank step. Returns (new_pos, new_angle, moved_distance).
pub fn step_tank(
    maze: &Maze,
    phys: &Phys,
    p: V2,
    angle: f64,
    turn: i8,
    throttle: i8,
) -> (V2, f64) {
    let na = normalize_deg(angle + turn as f64 * 10.0);
    let mut speed = 0.0;
    if throttle > 0 {
        speed = phys.tank_speed;
    } else if throttle < 0 {
        speed = -phys.tank_back_speed;
    }
    if speed.abs() < 1e-9 {
        return (p, na);
    }
    let d = angle_vec(na).mul(speed);
    let mut cand = Vec::new();
    if !tank_hits_walls(maze, phys, p.add(d), na, &mut cand) {
        return (p.add(d), na);
    }
    // Binary search largest free fraction (engine slides; this is conservative).
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..6 {
        let mid = (lo + hi) * 0.5;
        if tank_hits_walls(maze, phys, p.add(d.mul(mid)), na, &mut cand) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if lo > 0.02 {
        (p.add(d.mul(lo)), na)
    } else {
        (p, na)
    }
}

pub fn tank_hits_walls(
    maze: &Maze,
    phys: &Phys,
    p: V2,
    angle: f64,
    cand: &mut Vec<u32>,
) -> bool {
    let obb = phys.move_obb(p, angle);
    let s = maze.scale;
    let cx0 = ((p.x - phys.move_fwd) / s).floor() as isize - 1;
    let cx1 = ((p.x + phys.move_fwd) / s).floor() as isize + 1;
    let cy0 = ((p.y - phys.move_fwd) / s).floor() as isize - 1;
    let cy1 = ((p.y + phys.move_fwd) / s).floor() as isize + 1;
    cand.clear();
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            if cx < 0 || cy < 0 || cx as usize >= maze.w || cy as usize >= maze.h {
                continue;
            }
            for &wi in &maze.cell_walls[cy as usize * maze.w + cx as usize] {
                if cand.contains(&wi) {
                    continue;
                }
                cand.push(wi);
                let wall = &maze.walls[wi as usize];
                let (x0, y0, x1, y1) = wall.rect(maze.wt * 0.5 + 0.4);
                if obb_hits_aabb(&obb, x0, y0, x1, y1, 0.0) {
                    return true;
                }
            }
        }
    }
    false
}

/// Simulate a bullet path: returns positions at ticks 1..=n, stopping at tanks.
pub struct BulletTrace {
    pub pts: Vec<V2>,
    pub hit_tank: Option<(usize, usize)>, // (index into tanks, tick)
    pub hit_tick: usize,
}

pub struct TraceTank {
    pub pos: V2,
    pub angle: f64,
    pub alive: bool,
    pub id: usize,
    pub team: Option<u8>,
}

/// Trace bullet from start along angle. Checks tank OBB hits each tick.
pub fn trace_bullet(
    maze: &Maze,
    phys: &Phys,
    start: V2,
    angle: f64,
    max_ticks: usize,
    tanks: &[TraceTank],
    ignore_owner_for: usize,
    wall_r: f64,
) -> BulletTrace {
    let mut p = start;
    let mut v = angle_vec(angle).mul(phys.bullet_speed);
    let mut pts = Vec::with_capacity(max_ticks.min(280));
    let mut hit_tank = None;
    let mut hit_tick = max_ticks;
    for t in 1..=max_ticks {
        let (np, nv) = advance_bullet(maze, p, v, wall_r);
        // check segment p->np against tanks
        for (i, tank) in tanks.iter().enumerate() {
            if !tank.alive || tank.id == ignore_owner_for {
                continue;
            }
            let obb = phys.hit_obb(tank.pos, tank.angle);
            if obb.seg_hits(p, np, phys.bullet_r + 0.3) {
                hit_tank = Some((i, t));
                hit_tick = t;
                pts.push(np);
                return BulletTrace {
                    pts,
                    hit_tank,
                    hit_tick,
                };
            }
        }
        pts.push(np);
        p = np;
        v = nv;
    }
    BulletTrace {
        pts,
        hit_tank,
        hit_tick,
    }
}

/// Trace against predicted tank positions (per-tick) rather than static.
pub fn trace_bullet_pred(
    maze: &Maze,
    phys: &Phys,
    start: V2,
    angle: f64,
    max_ticks: usize,
    preds: &[Vec<V2>],
    self_id: usize,
    self_pos: V2,
    self_angle: f64,
) -> (BulletTrace, Option<(usize, usize)>, Option<usize>) {
    let mut p = start;
    let mut v = angle_vec(angle).mul(phys.bullet_speed);
    let mut pts = Vec::with_capacity(max_ticks.min(280));
    let self_obb = phys.hit_obb(self_pos, self_angle);
    let mut self_hit = None;
    let mut target_hit = None;
    let wall_r = phys.bullet_wall_r(maze);
    for t in 1..=max_ticks {
        let (np, nv) = advance_bullet(maze, p, v, wall_r);
        if t > 6 && self_hit.is_none() && self_obb.seg_hits(p, np, phys.bullet_r + 0.6) {
            self_hit = Some(t);
        }
        for (i, pred) in preds.iter().enumerate() {
            if let Some(&pp) = pred.get(t.saturating_sub(1)) {
                if pp.dist(np) < phys.chassis_w + phys.bullet_r + 2.0 {
                    target_hit = Some((i, t));
                }
            }
        }
        if target_hit.is_some() {
            pts.push(np);
            break;
        }
        pts.push(np);
        p = np;
        v = nv;
    }
    let _ = self_id;
    (
        BulletTrace {
            pts,
            hit_tank: None,
            hit_tick: max_ticks,
        },
        target_hit,
        self_hit,
    )
}
