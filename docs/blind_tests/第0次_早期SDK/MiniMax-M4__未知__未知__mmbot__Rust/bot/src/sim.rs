//! Exact (black-box-fitted) kinematics: bullets vs walls, tanks vs walls,
//! and the bullet-vs-tank hit test.

use crate::geom::{angle_vec, norm_angle};
use crate::world::{Rect, World};

pub const BULLET_SUBSTEPS: usize = 5;
pub const BULLET_RESOLVE_R: f64 = 0.45;

#[derive(Clone, Copy, Debug)]
pub struct Bullet {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

enum Axis {
    X,
    Y,
}

fn entry_axis(px: f64, py: f64, sx: f64, sy: f64, r: &Rect) -> Axis {
    let mut tx: Option<f64> = None;
    let mut ty: Option<f64> = None;
    if sx > 0.0 && px <= r.x0 {
        tx = Some((r.x0 - px) / sx);
    } else if sx < 0.0 && px >= r.x1 {
        tx = Some((r.x1 - px) / sx);
    }
    if sy > 0.0 && py <= r.y0 {
        ty = Some((r.y0 - py) / sy);
    } else if sy < 0.0 && py >= r.y1 {
        ty = Some((r.y1 - py) / sy);
    }
    match (tx, ty) {
        (None, None) => {
            let dl = px - r.x0;
            let dr = r.x1 - px;
            let dt = py - r.y0;
            let db = r.y1 - py;
            let m = dl.min(dr).min(dt).min(db);
            if m == dl || m == dr {
                Axis::X
            } else {
                Axis::Y
            }
        }
        (Some(a), None) => {
            let _ = a;
            Axis::X
        }
        (None, Some(_)) => Axis::Y,
        (Some(a), Some(b)) => {
            if a <= b {
                Axis::X
            } else {
                Axis::Y
            }
        }
    }
}

/// Advance a bouncing projectile by one tick (5 substeps, reflect-about-plane).
pub fn bullet_step(b: &mut Bullet, world: &World) {
    let n = BULLET_SUBSTEPS as f64;
    let mut sx = b.vx / n;
    let mut sy = b.vy / n;
    let mut px = b.x;
    let mut py = b.y;
    for _ in 0..BULLET_SUBSTEPS {
        let nx = px + sx;
        let ny = py + sy;
        match world.first_rect_containing(nx, ny) {
            None => {
                px = nx;
                py = ny;
            }
            Some(ri) => {
                let r = &world.rects[ri];
                match entry_axis(px, py, sx, sy, r) {
                    Axis::X => {
                        let face = if sx > 0.0 { r.x0 - BULLET_RESOLVE_R } else { r.x1 + BULLET_RESOLVE_R };
                        px = 2.0 * face - nx;
                        py = ny;
                        sx = -sx;
                    }
                    Axis::Y => {
                        let face = if sy > 0.0 { r.y0 - BULLET_RESOLVE_R } else { r.y1 + BULLET_RESOLVE_R };
                        px = nx;
                        py = 2.0 * face - ny;
                        sy = -sy;
                    }
                }
            }
        }
    }
    b.x = px;
    b.y = py;
    b.vx = sx * n;
    b.vy = sy * n;
}

/// Advance a non-bouncing projectile (fragments): stops dead on wall contact.
pub fn fragment_step(b: &mut Bullet, world: &World) -> bool {
    let n = BULLET_SUBSTEPS as f64;
    let sx = b.vx / n;
    let sy = b.vy / n;
    let mut px = b.x;
    let mut py = b.y;
    for _ in 0..BULLET_SUBSTEPS {
        let nx = px + sx;
        let ny = py + sy;
        if world.first_rect_containing(nx, ny).is_some() {
            b.x = px;
            b.y = py;
            b.vx = 0.0;
            b.vy = 0.0;
            return true;
        }
        px = nx;
        py = ny;
    }
    b.x = px;
    b.y = py;
    true
}

// ---------------------------------------------------------------------------
// Tank motion
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Tank {
    pub x: f64,
    pub y: f64,
    pub a: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
}

pub const TURN_DEG_PER_TICK: f64 = 10.0;
pub const WALL_DRIFT_DEG_PER_TICK: f64 = 2.0;
pub const SUBSTEPS: usize = 5;

impl Tank {
    pub fn step(&mut self, k: Keys, world: &World, unit: f64, radius: f64) -> bool {
        let turn = (k.right as i32 - k.left as i32) as f64 * TURN_DEG_PER_TICK / SUBSTEPS as f64;
        let speed = ((if k.forward { 4.0 } else { 0.0 }) - (if k.backward { 2.5 } else { 0.0 }))
            * unit
            / SUBSTEPS as f64;
        let mut contact = false;
        for _ in 0..SUBSTEPS {
            self.a = norm_angle(self.a + turn);
            if speed != 0.0 {
                let (dx, dy) = angle_vec(self.a);
                let nx = self.x + dx * speed;
                let ny = self.y + dy * speed;
                match world.deepest_circle_pen(nx, ny, radius) {
                    Some((_, _, n)) => {
                        contact = true;
                        let (hx, hy) = angle_vec(self.a);
                        let s = hx * n.1 - hy * n.0;
                        let sign = if s > 0.0 {
                            1.0
                        } else if s < 0.0 {
                            -1.0
                        } else {
                            0.0
                        };
                        self.a = norm_angle(self.a + sign * WALL_DRIFT_DEG_PER_TICK / SUBSTEPS as f64);
                    }
                    None => {
                        self.x = nx;
                        self.y = ny;
                    }
                }
            }
        }
        contact
    }
}

// ---------------------------------------------------------------------------
// Bullet-vs-tank hit test (fitted: chassis box + forward barrel box)
// ---------------------------------------------------------------------------

/// Chassis half-length / half-width and barrel extents in units of `tank_scale`.
pub const HIT_HL: f64 = 40.5;
pub const HIT_HW: f64 = 30.5;
pub const HIT_BARREL_L: f64 = 52.7;
pub const HIT_BARREL_W: f64 = 8.5;

/// True when a point lies inside the tank's lethal shape. `inflate` widens it
/// (used for dodge margins).
#[inline]
pub fn point_hits_tank(px: f64, py: f64, t: &Tank, ts: f64, inflate: f64) -> bool {
    let dx = px - t.x;
    let dy = py - t.y;
    let (fx, fy) = angle_vec(t.a);
    let f = dx * fx + dy * fy;
    let r = dx * -fy + dy * fx;
    let hl = HIT_HL * ts + inflate;
    let hw = HIT_HW * ts + inflate;
    if f.abs() <= hl && r.abs() <= hw {
        return true;
    }
    let bl = HIT_BARREL_L * ts + inflate;
    let bw = HIT_BARREL_W * ts + inflate;
    f >= -inflate && f <= bl && r.abs() <= bw
}

/// Squared distance from a point to the tank's lethal shape (0 inside).
#[inline]
pub fn point_tank_dist_sq(px: f64, py: f64, t: &Tank, ts: f64) -> f64 {
    let dx = px - t.x;
    let dy = py - t.y;
    let (fx, fy) = angle_vec(t.a);
    let f = dx * fx + dy * fy;
    let r = dx * -fy + dy * fx;
    let hl = HIT_HL * ts;
    let hw = HIT_HW * ts;
    let df = (f.abs() - hl).max(0.0);
    let dr = (r.abs() - hw).max(0.0);
    let d1 = df * df + dr * dr;
    let bl = HIT_BARREL_L * ts;
    let bw = HIT_BARREL_W * ts;
    let df2 = (f - bl).max(0.0).max(-f);
    let dr2 = (r.abs() - bw).max(0.0);
    let d2 = df2 * df2 + dr2 * dr2;
    d1.min(d2)
}
