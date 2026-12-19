//! Maze model: wall lattice, exact ray marching for bullets, OBB tank collision, BFS fields.

use crate::vec::*;

#[derive(Clone, Debug, Default)]
pub struct Maze {
    pub w: usize,
    pub h: usize,
    pub scale: f64,
    pub thick: f64,
    /// vertical wall at line x=k*scale spanning row r: index k*h + r, k in 0..=w
    pub vwall: Vec<bool>,
    /// horizontal wall at line y=j*scale spanning col c: index j*w + c, j in 0..=h
    pub hwall: Vec<bool>,
    pub key: u64,
    // BFS scratch
    dist: Vec<i32>,
    dist_goal: i64,
}

#[inline]
pub fn cell_index(w: usize, cx: i64, cy: i64) -> i64 {
    cy * (w as i64) + cx
}

impl Maze {
    pub fn sync(&mut self, round: u64, m: &crate::protocol::MazeObs) -> bool {
        let mut key = 0u64;
        key = key
            .wrapping_mul(1099511628211)
            .wrapping_add(m.width as u64);
        key = key.wrapping_mul(1099511628211).wrapping_add(m.height as u64);
        key = key
            .wrapping_mul(1099511628211)
            .wrapping_add((m.scale * 1000.0) as u64);
        key = key
            .wrapping_mul(1099511628211)
            .wrapping_add((m.wall_thickness * 1000.0) as u64);
        key = key.wrapping_mul(1099511628211).wrapping_add(m.walls.len() as u64);
        for w in &m.walls {
            for v in w.iter() {
                key = key.wrapping_mul(1099511628211).wrapping_add((*v * 64.0) as i64 as u64);
            }
        }
        key = key.wrapping_mul(1099511628211).wrapping_add(round);
        if key == self.key && !self.vwall.is_empty() {
            return false;
        }
        self.key = key;
        self.w = (m.width.max(1)) as usize;
        self.h = (m.height.max(1)) as usize;
        self.scale = if m.scale > 1.0 { m.scale } else { 80.0 };
        self.thick = if m.wall_thickness > 0.0 {
            m.wall_thickness
        } else {
            0.08 * self.scale
        };
        self.vwall.clear();
        self.vwall.resize((self.w + 1) * self.h, false);
        self.hwall.clear();
        self.hwall.resize((self.h + 1) * self.w, false);
        let s = self.scale;
        for wseg in &m.walls {
            let (x1, y1, x2, y2) = (wseg[0], wseg[1], wseg[2], wseg[3]);
            if (y1 - y2).abs() <= 1e-6 {
                let j = (y1 / s).round() as i64;
                let c0 = (x1.min(x2) / s).round() as i64;
                let c1 = (x1.max(x2) / s).round() as i64;
                if j < 0 || j > self.h as i64 {
                    continue;
                }
                for c in c0..c1.max(c0 + 1) {
                    if c >= 0 && (c as usize) < self.w {
                        self.hwall[j as usize * self.w + c as usize] = true;
                    }
                }
            } else if (x1 - x2).abs() <= 1e-6 {
                let k = (x1 / s).round() as i64;
                let r0 = (y1.min(y2) / s).round() as i64;
                let r1 = (y1.max(y2) / s).round() as i64;
                if k < 0 || k > self.w as i64 {
                    continue;
                }
                for r in r0..r1.max(r0 + 1) {
                    if r >= 0 && (r as usize) < self.h {
                        self.vwall[k as usize * self.h + r as usize] = true;
                    }
                }
            }
        }
        self.dist.clear();
        self.dist_goal = -1;
        true
    }

    #[inline]
    pub fn vwall_at(&self, k: i64, r: i64) -> bool {
        if k < 0 || r < 0 || k > self.w as i64 || r >= self.h as i64 {
            return true; // outside == wall
        }
        self.vwall[k as usize * self.h + r as usize]
    }

    #[inline]
    pub fn hwall_at(&self, j: i64, c: i64) -> bool {
        if j < 0 || c < 0 || j > self.h as i64 || c >= self.w as i64 {
            return true;
        }
        self.hwall[j as usize * self.w + c as usize]
    }

    #[inline]
    pub fn cell_of(&self, x: f64, y: f64) -> (i64, i64) {
        let cx = (x / self.scale).floor();
        let cy = (y / self.scale).floor();
        (
            clampf(cx, 0.0, (self.w - 1) as f64) as i64,
            clampf(cy, 0.0, (self.h - 1) as f64) as i64,
        )
    }

    #[inline]
    pub fn center_of(&self, cx: i64, cy: i64) -> V2 {
        V2::new(
            (cx as f64 + 0.5) * self.scale,
            (cy as f64 + 0.5) * self.scale,
        )
    }

    /// Distance to first wall contact along unit `u` within `maxdist`.
    /// Returns (distance, axis) where axis 1 = vertical wall (x flip), 2 = horizontal (y flip).
    pub fn first_hit(&self, p: V2, u: V2, maxdist: f64) -> Option<(f64, u8)> {
        if maxdist <= 0.0 {
            return None;
        }
        let s = self.scale;
        let th = self.thick * 0.5 + 0.021 * self.scale;
        let mut best: Option<(f64, u8)> = None;
        if u.x.abs() > 1e-7 {
            let dir = if u.x > 0.0 { 1.0 } else { -1.0 };
            let mut k = if dir > 0.0 {
                (p.x / s).floor() + 1.0
            } else {
                (p.x / s).ceil() - 1.0
            };
            let mut guard = 0;
            while guard < 10 {
                guard += 1;
                let face = k * s - dir * th;
                let d = (face - p.x) / u.x;
                if d < -1e-9 {
                    k += dir;
                    continue;
                }
                if d > maxdist {
                    break;
                }
                let hy = p.y + u.y * d;
                let j = (hy / s).floor() as i64;
                if self.vwall_at(k as i64, j) {
                    best = Some((d.max(0.0), 1));
                    break;
                }
                k += dir;
            }
        }
        if u.y.abs() > 1e-7 {
            let dir = if u.y > 0.0 { 1.0 } else { -1.0 };
            let mut j = if dir > 0.0 {
                (p.y / s).floor() + 1.0
            } else {
                (p.y / s).ceil() - 1.0
            };
            let mut guard = 0;
            while guard < 10 {
                guard += 1;
                let face = j * s - dir * th;
                let d = (face - p.y) / u.y;
                if d < -1e-9 {
                    j += dir;
                    continue;
                }
                if d > maxdist {
                    break;
                }
                let hx = p.x + u.x * d;
                let c = (hx / s).floor() as i64;
                if self.hwall_at(j as i64, c) {
                    if best.map_or(true, |(bd, _)| d < bd) {
                        best = Some((d.max(0.0), 2));
                    }
                    break;
                }
                j += dir;
            }
        }
        best
    }

    /// Is this point inside a wall slab?
    pub fn point_in_wall(&self, p: V2) -> bool {
        let s = self.scale;
        let th = self.thick * 0.5;
        let k = (p.x / s).round() as i64;
        if (p.x - k as f64 * s).abs() < th {
            let r = (p.y / s).floor() as i64;
            if self.vwall_at(k, r) {
                return true;
            }
        }
        let j = (p.y / s).round() as i64;
        if (p.y - j as f64 * s).abs() < th {
            let c = (p.x / s).floor() as i64;
            if self.hwall_at(j, c) {
                return true;
            }
        }
        false
    }

    /// Fast local clearance: distance from `c` to the nearest wall face within one cell.
    pub fn clr(&self, c: V2) -> f64 {
        let s = self.scale;
        let th = self.thick * 0.5;
        let cx = (c.x / s).floor() as i64;
        let cy = (c.y / s).floor() as i64;
        let mut best = 1e9f64;
        for k in (cx - 1)..=(cx + 2) {
            for rr in (cy - 1)..=(cy + 1) {
                if self.vwall_at(k, rr) {
                    let x = k as f64 * s;
                    let y0 = rr as f64 * s;
                    let y1 = (rr as f64 + 1.0) * s;
                    let dx = (c.x - x).abs() - th;
                    let dy = if c.y < y0 {
                        y0 - c.y
                    } else if c.y > y1 {
                        c.y - y1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                    };
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        for j in (cy - 1)..=(cy + 2) {
            for cc in (cx - 1)..=(cx + 1) {
                if self.hwall_at(j, cc) {
                    let y = j as f64 * s;
                    let x0 = cc as f64 * s;
                    let x1 = (cc as f64 + 1.0) * s;
                    let dy = (c.y - y).abs() - th;
                    let dx = if c.x < x0 {
                        x0 - c.x
                    } else if c.x > x1 {
                        c.x - x1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                    };
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        best
    }

    /// Circle-vs-walls test: the engine collides the tank as a disc of radius `r`.
    pub fn circle_blocked(&self, c: V2, r: f64) -> bool {
        let s = self.scale;
        let th = self.thick * 0.5;
        let c0 = ((c.x - r) / s).floor() as i64;
        let c1 = ((c.x + r) / s).floor() as i64;
        let r0 = ((c.y - r) / s).floor() as i64;
        let r1 = ((c.y + r) / s).floor() as i64;
        for k in c0..=(c1 + 1) {
            for rr in r0..=r1 {
                if self.vwall_at(k, rr) {
                    let x = k as f64 * s;
                    let y0 = rr as f64 * s;
                    let y1 = (rr as f64 + 1.0) * s;
                    let dx = (c.x - x).abs() - th;
                    let dy = if c.y < y0 {
                        y0 - c.y
                    } else if c.y > y1 {
                        c.y - y1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.powi(2)).sqrt()
                    };
                    if d < r {
                        return true;
                    }
                }
            }
        }
        for j in r0..=(r1 + 1) {
            for cc in c0..=c1 {
                if self.hwall_at(j, cc) {
                    let y = j as f64 * s;
                    let x0 = cc as f64 * s;
                    let x1 = (cc as f64 + 1.0) * s;
                    let dy = (c.y - y).abs() - th;
                    let dx = if c.x < x0 {
                        x0 - c.x
                    } else if c.x > x1 {
                        c.x - x1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                    };
                    if d < r {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Smallest clearance to any wall face from point c (exact within 2 cells).
    pub fn clearance(&self, c: V2, maxr: f64) -> f64 {
        let s = self.scale;
        let th = self.thick * 0.5;
        let n = (maxr / s).ceil() as i64 + 1;
        let cx = (c.x / s).floor() as i64;
        let cy = (c.y / s).floor() as i64;
        let mut best = maxr;
        for k in (cx - n)..=(cx + n + 1) {
            for rr in (cy - n)..=(cy + n) {
                if self.vwall_at(k, rr) {
                    let x = k as f64 * s;
                    let y0 = rr as f64 * s;
                    let y1 = (rr as f64 + 1.0) * s;
                    let dx = (c.x - x).abs() - th;
                    let dy = if c.y < y0 {
                        y0 - c.y
                    } else if c.y > y1 {
                        c.y - y1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                    };
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        for j in (cy - n)..=(cy + n + 1) {
            for cc in (cx - n)..=(cx + n) {
                if self.hwall_at(j, cc) {
                    let y = j as f64 * s;
                    let x0 = cc as f64 * s;
                    let x1 = (cc as f64 + 1.0) * s;
                    let dy = (c.y - y).abs() - th;
                    let dx = if c.x < x0 {
                        x0 - c.x
                    } else if c.x > x1 {
                        c.x - x1
                    } else {
                        0.0
                    };
                    let d = if dx <= 0.0 && dy <= 0.0 {
                        0.0
                    } else {
                        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                    };
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        best
    }

    /// True when the segment from `a` towards `b` (length limited) hits a wall.
    #[inline]
    pub fn blocked_between(&self, a: V2, b: V2) -> bool {
        let d = b.sub(a);
        let len = d.len();
        if len < 1e-9 {
            return false;
        }
        self.first_hit(a, d.mul(1.0 / len), len).is_some()
    }

    #[inline]
    pub fn los(&self, a: V2, b: V2) -> bool {
        !self.blocked_between(a, b)
    }

    /// Advance a bullet by `dist` along its velocity, reflecting like the engine.
    /// Returns (bounced_this_step, total_bounces_so_far).
    pub fn advance_bullet(&self, pos: &mut V2, vel: &mut V2, dist: f64) -> bool {
        let mut rem = dist;
        let mut bounced = false;
        let mut guard = 0;
        while rem > 1e-9 && guard < 12 {
            guard += 1;
            let sp = vel.len();
            if sp < 1e-9 {
                break;
            }
            let u = vel.mul(1.0 / sp);
            match self.first_hit(*pos, u, rem) {
                None => {
                    *pos = pos.add(u.mul(rem));
                    rem = 0.0;
                }
                Some((d, axis)) => {
                    *pos = pos.add(u.mul(d));
                    rem -= d;
                    if axis == 1 {
                        vel.x = -vel.x;
                    } else {
                        vel.y = -vel.y;
                    }
                    bounced = true;
                }
            }
        }
        bounced
    }

    // ---------- tank OBB ----------

    #[inline]
    fn obb_rect(c: V2, fwd: V2, right: V2, hl: f64, hw: f64, r: (f64, f64, f64, f64)) -> bool {
        let rc = V2::new((r.0 + r.2) * 0.5, (r.1 + r.3) * 0.5);
        let rh = V2::new((r.2 - r.0) * 0.5, (r.3 - r.1) * 0.5);
        let d = c.sub(rc);
        // OBB forward axis
        let rb = rh.x * fwd.x.abs() + rh.y * fwd.y.abs();
        if d.dot(fwd).abs() > hl + rb {
            return false;
        }
        // OBB right axis
        let rb2 = rh.x * right.x.abs() + rh.y * right.y.abs();
        if d.dot(right).abs() > hw + rb2 {
            return false;
        }
        // world x
        let rax = hl * fwd.x.abs() + hw * right.x.abs();
        if d.x.abs() > rax + rh.x {
            return false;
        }
        let ray = hl * fwd.y.abs() + hw * right.y.abs();
        if d.y.abs() > ray + rh.y {
            return false;
        }
        true
    }

    /// Does a tank body (half width hw, half length hl) at c/angle overlap any wall?
    pub fn tank_blocked(&self, c: V2, angle: f64, hw: f64, hl: f64, margin: f64) -> bool {
        let fwd = dir_of(angle);
        let right = V2::new(-fwd.y, fwd.x);
        let hw = hw + margin;
        let hl = hl + margin;
        let s = self.scale;
        let th = self.thick * 0.5;
        let ex = hw * right.x.abs() + hl * fwd.x.abs();
        let ey = hw * right.y.abs() + hl * fwd.y.abs();
        let c0 = ((c.x - ex) / s).floor() as i64;
        let c1 = ((c.x + ex) / s).floor() as i64;
        let r0 = ((c.y - ey) / s).floor() as i64;
        let r1 = ((c.y + ey) / s).floor() as i64;
        for k in c0..=(c1 + 1) {
            for r in r0..=r1 {
                if self.vwall_at(k, r) {
                    if Self::obb_rect(
                        c,
                        fwd,
                        right,
                        hl,
                        hw,
                        (
                            k as f64 * s - th,
                            r as f64 * s,
                            k as f64 * s + th,
                            (r as f64 + 1.0) * s,
                        ),
                    ) {
                        return true;
                    }
                }
            }
        }
        for j in r0..=(r1 + 1) {
            for cc in c0..=c1 {
                if self.hwall_at(j, cc) {
                    if Self::obb_rect(
                        c,
                        fwd,
                        right,
                        hl,
                        hw,
                        (
                            cc as f64 * s,
                            j as f64 * s - th,
                            (cc as f64 + 1.0) * s,
                            j as f64 * s + th,
                        ),
                    ) {
                        return true;
                    }
                }
            }
        }
        false
    }

    // ---------- BFS distance field ----------

    #[inline]
    pub fn open_n(&self, cx: i64, cy: i64) -> bool {
        !self.hwall_at(cy, cx)
    }
    #[inline]
    pub fn open_s(&self, cx: i64, cy: i64) -> bool {
        !self.hwall_at(cy + 1, cx)
    }
    #[inline]
    pub fn open_w(&self, cx: i64, cy: i64) -> bool {
        !self.vwall_at(cx, cy)
    }
    #[inline]
    pub fn open_e(&self, cx: i64, cy: i64) -> bool {
        !self.vwall_at(cx + 1, cy)
    }

    /// Build (or reuse) a BFS distance field towards `goal` cell. Returns index into self.dist.
    pub fn field_to(&mut self, gx: i64, gy: i64) -> i64 {
        let goal = cell_index(self.w, gx, gy);
        if self.dist_goal == goal && self.dist.len() == self.w * self.h {
            return goal;
        }
        let n = self.w * self.h;
        if self.dist.len() != n {
            self.dist.clear();
            self.dist.resize(n, -1);
        } else {
            for v in self.dist.iter_mut() {
                *v = -1;
            }
        }
        let mut q: Vec<i64> = Vec::with_capacity(n);
        self.dist[goal as usize] = 0;
        q.push(goal);
        let mut head = 0;
        while head < q.len() {
            let cur = q[head];
            head += 1;
            let cx = cur % self.w as i64;
            let cy = cur / self.w as i64;
            let d = self.dist[cur as usize] + 1;
            if self.open_n(cx, cy) && cy > 0 {
                let nb = cur - self.w as i64;
                if self.dist[nb as usize] < 0 {
                    self.dist[nb as usize] = d;
                    q.push(nb);
                }
            }
            if self.open_s(cx, cy) && cy + 1 < self.h as i64 {
                let nb = cur + self.w as i64;
                if self.dist[nb as usize] < 0 {
                    self.dist[nb as usize] = d;
                    q.push(nb);
                }
            }
            if self.open_w(cx, cy) && cx > 0 {
                let nb = cur - 1;
                if self.dist[nb as usize] < 0 {
                    self.dist[nb as usize] = d;
                    q.push(nb);
                }
            }
            if self.open_e(cx, cy) && cx + 1 < self.w as i64 {
                let nb = cur + 1;
                if self.dist[nb as usize] < 0 {
                    self.dist[nb as usize] = d;
                    q.push(nb);
                }
            }
        }
        self.dist_goal = goal;
        goal
    }

    #[inline]
    pub fn dist_at(&self, cx: i64, cy: i64) -> i32 {
        if cx < 0 || cy < 0 || cx >= self.w as i64 || cy >= self.h as i64 {
            return -1;
        }
        self.dist[cell_index(self.w, cx, cy) as usize]
    }

    /// Next cell to step into towards the current field goal (assumes field built).
    pub fn next_cell(&self, cx: i64, cy: i64) -> (i64, i64) {
        let here = self.dist_at(cx, cy);
        if here <= 0 {
            return (cx, cy);
        }
        let mut best = (cx, cy, here);
        let mut consider = |nx: i64, ny: i64, ds: &Self| {
            let d = ds.dist_at(nx, ny);
            if d >= 0 && d < best.2 {
                best = (nx, ny, d);
            }
        };
        if self.open_n(cx, cy) && cy > 0 {
            consider(cx, cy - 1, self);
        }
        if self.open_s(cx, cy) && cy + 1 < self.h as i64 {
            consider(cx, cy + 1, self);
        }
        if self.open_w(cx, cy) && cx > 0 {
            consider(cx - 1, cy, self);
        }
        if self.open_e(cx, cy) && cx + 1 < self.w as i64 {
            consider(cx + 1, cy, self);
        }
        (best.0, best.1)
    }
}
