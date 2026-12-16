//! Maze reconstruction, grid navigation, wall queries.
#![allow(dead_code)]

use crate::geom::*;
use crate::protocol::MazeObs;

#[derive(Clone, Copy, Debug)]
pub struct Wall {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub horizontal: bool,
}

impl Wall {
    #[inline]
    pub fn minx(&self) -> f64 {
        self.x1.min(self.x2)
    }
    #[inline]
    pub fn maxx(&self) -> f64 {
        self.x1.max(self.x2)
    }
    #[inline]
    pub fn miny(&self) -> f64 {
        self.y1.min(self.y2)
    }
    #[inline]
    pub fn maxy(&self) -> f64 {
        self.y1.max(self.y2)
    }
    /// Hit rectangle expanded only across the wall thickness (not along its length).
    /// The 4399 engine treats wall ends as flat, so expanding the caps causes false bounces.
    #[inline]
    pub fn rect(&self, r: f64) -> (f64, f64, f64, f64) {
        if self.horizontal {
            (self.minx(), self.miny() - r, self.maxx(), self.maxy() + r)
        } else {
            (self.minx() - r, self.miny(), self.maxx() + r, self.maxy())
        }
    }
    /// Ray vs expanded wall. Returns (entry_t_fraction, normal).
    pub fn ray_hit(&self, p: V2, d: V2, r: f64) -> Option<(f64, V2)> {
        let (x0, y0, x1, y1) = self.rect(r);
        ray_rect_entry(p, d, x0, y0, x1, y1)
    }
    /// Does segment a->b cross this wall expanded by r?
    pub fn seg_hit(&self, a: V2, b: V2, r: f64) -> bool {
        let (x0, y0, x1, y1) = self.rect(r);
        // Liang-Barsky
        let d = b.sub(a);
        let mut t0 = 0.0f64;
        let mut t1 = 1.0f64;
        for (p, dir, lo, hi) in [(a.x, d.x, x0, x1), (a.y, d.y, y0, y1)] {
            if dir.abs() < 1e-12 {
                if p < lo || p > hi {
                    return false;
                }
            } else {
                let mut ta = (lo - p) / dir;
                let mut tb = (hi - p) / dir;
                if ta > tb {
                    std::mem::swap(&mut ta, &mut tb);
                }
                t0 = t0.max(ta);
                t1 = t1.min(tb);
                if t0 > t1 {
                    return false;
                }
            }
        }
        true
    }
}

pub struct Maze {
    pub w: usize,
    pub h: usize,
    pub scale: f64,
    pub wt: f64,
    pub walls: Vec<Wall>,
    /// bit 0=N,1=E,2=S,3=W
    pub open: Vec<u8>,
    /// wall indices touching each cell (9-neighborhood not included; caller expands)
    pub cell_walls: Vec<Vec<u32>>,
    /// Hash of wall geometry to detect maze change.
    pub hash: u64,
}

impl Maze {
    pub fn from_obs(m: &MazeObs) -> Maze {
        let w = m.width.max(1) as usize;
        let h = m.height.max(1) as usize;
        let s = m.scale.max(1.0);
        let mut hash = 1469598103934665603u64;
        for &[x1, y1, x2, y2] in &m.walls {
            for v in [x1, y1, x2, y2] {
                hash ^= v.to_bits();
                hash = hash.wrapping_mul(1099511628211);
            }
        }
        hash ^= ((m.width as u64) << 32) ^ (m.height as u64) ^ m.scale.to_bits();
        let mut walls = Vec::with_capacity(m.walls.len());
        for &[x1, y1, x2, y2] in &m.walls {
            walls.push(Wall {
                x1,
                y1,
                x2,
                y2,
                horizontal: (y1 - y2).abs() < 1e-6,
            });
        }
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
        for wall in &walls {
            if wall.horizontal {
                let r = (wall.y1 / s).round() as isize;
                let c0 = (wall.minx() / s).round() as isize;
                let c1 = (wall.maxx() / s).round() as isize;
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
            } else if (wall.x1 - wall.x2).abs() < eps {
                let c = (wall.x1 / s).round() as isize;
                let r0 = (wall.miny() / s).round() as isize;
                let r1 = (wall.maxy() / s).round() as isize;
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
        // cell -> walls touching its expanded bounds
        let mut cell_walls: Vec<Vec<u32>> = vec![Vec::new(); w * h];
        for (i, wall) in walls.iter().enumerate() {
            let paint = 0.5 * s;
            let xx0 = ((wall.minx() - paint) / s).floor() as isize;
            let xx1 = ((wall.maxx() + paint) / s).floor() as isize;
            let yy0 = ((wall.miny() - paint) / s).floor() as isize;
            let yy1 = ((wall.maxy() + paint) / s).floor() as isize;
            for cy in yy0..=yy1 {
                for cx in xx0..=xx1 {
                    if cx >= 0 && (cx as usize) < w && cy >= 0 && (cy as usize) < h {
                        cell_walls[cy as usize * w + cx as usize].push(i as u32);
                    }
                }
            }
        }
        Maze {
            w,
            h,
            scale: s,
            wt: m.wall_thickness,
            walls,
            open,
            cell_walls,
            hash,
        }
    }

    #[inline]
    pub fn cell_of(&self, p: V2) -> (usize, usize) {
        let cx = ((p.x / self.scale).floor() as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = ((p.y / self.scale).floor() as isize).clamp(0, self.h as isize - 1) as usize;
        (cx, cy)
    }

    #[inline]
    pub fn cell_center(&self, cx: usize, cy: usize) -> V2 {
        V2::new(
            (cx as f64 + 0.5) * self.scale,
            (cy as f64 + 0.5) * self.scale,
        )
    }

    #[inline]
    pub fn cell_index(&self, p: V2) -> usize {
        let (cx, cy) = self.cell_of(p);
        cy * self.w + cx
    }

    /// BFS shortest cell path from start to goal. Returns cell indices (excluding start).
    pub fn bfs_path(&self, from: V2, to: V2) -> Vec<usize> {
        let (sx, sy) = self.cell_of(from);
        let (gx, gy) = self.cell_of(to);
        let start = sy * self.w + sx;
        let goal = gy * self.w + gx;
        if start == goal {
            return vec![goal];
        }
        let n = self.w * self.h;
        let mut parent = vec![u32::MAX; n];
        let mut queue = std::collections::VecDeque::with_capacity(64);
        parent[start] = start as u32;
        queue.push_back(start as u32);
        let mut found = false;
        while let Some(cur) = queue.pop_front() {
            let cur = cur as usize;
            if cur == goal {
                found = true;
                break;
            }
            let cx = cur % self.w;
            let cy = cur / self.w;
            let mask = self.open[cur];
            let mut push = |nb: usize, parent: &mut Vec<u32>, q: &mut std::collections::VecDeque<u32>| {
                if parent[nb] == u32::MAX {
                    parent[nb] = cur as u32;
                    q.push_back(nb as u32);
                }
            };
            if mask & 1 != 0 && cy > 0 {
                push((cy - 1) * self.w + cx, &mut parent, &mut queue);
            }
            if mask & 2 != 0 && cx + 1 < self.w {
                push(cy * self.w + cx + 1, &mut parent, &mut queue);
            }
            if mask & 4 != 0 && cy + 1 < self.h {
                push((cy + 1) * self.w + cx, &mut parent, &mut queue);
            }
            if mask & 8 != 0 && cx > 0 {
                push(cy * self.w + cx - 1, &mut parent, &mut queue);
            }
        }
        if !found {
            return vec![goal];
        }
        let mut path = Vec::with_capacity(32);
        let mut cur = goal;
        while cur != start {
            path.push(cur);
            let p = parent[cur];
            if p == u32::MAX || p as usize == cur {
                break;
            }
            cur = p as usize;
        }
        path.reverse();
        path
    }

    /// Next movement waypoint from `from` towards `to`, with lookahead smoothing.
    pub fn next_waypoint(&self, from: V2, to: V2, tank_half_w: f64, lookahead: f64) -> V2 {
        let path = self.bfs_path(from, to);
        if path.is_empty() {
            return to;
        }
        // Try furthest point on path that is directly reachable.
        let mut best = self.cell_center(path[0] % self.w, path[0] / self.w);
        let max_steps = path.len().min((2.0 * lookahead) as usize + 2);
        for k in 0..max_steps {
            let cell = path[k];
            let c = self.cell_center(cell % self.w, cell / self.w);
            if self.line_clear_margin(from, c, tank_half_w * 0.85) {
                best = c;
            } else {
                break;
            }
        }
        // If target is in same cell or near, aim directly.
        if path.len() == 1 {
            if self.line_clear_margin(from, to, tank_half_w * 0.8) {
                return to;
            }
        }
        best
    }

    /// Clear straight line for a body of given half-width margin.
    pub fn line_clear_margin(&self, a: V2, b: V2, margin: f64) -> bool {
        let mut minx = a.x.min(b.x) - margin;
        let mut miny = a.y.min(b.y) - margin;
        let mut maxx = a.x.max(b.x) + margin;
        let mut maxy = a.y.max(b.y) + margin;
        let s = self.scale;
        let cx0 = (minx / s).floor() as isize - 1;
        let cx1 = (maxx / s).floor() as isize + 1;
        let cy0 = (miny / s).floor() as isize - 1;
        let cy1 = (maxy / s).floor() as isize + 1;
        let mut seen = Vec::new();
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                if cx < 0 || cy < 0 || cx as usize >= self.w || cy as usize >= self.h {
                    continue;
                }
                for &wi in &self.cell_walls[cy as usize * self.w + cx as usize] {
                    if seen.contains(&wi) {
                        continue;
                    }
                    seen.push(wi);
                    if self.walls[wi as usize].seg_hit(a, b, margin + self.wt * 0.5) {
                        return false;
                    }
                }
            }
        }
        let _ = (&mut minx, &mut miny, &mut maxx, &mut maxy);
        true
    }

    /// Clearance from a point to the nearest wall surface (negative if overlapping).
    pub fn wall_clearance(&self, p: V2) -> f64 {
        let (cx, cy) = self.cell_of(p);
        let mut best = f64::INFINITY;
        let mut cand: Vec<u32> = Vec::new();
        for yy in cy.saturating_sub(1)..=(cy + 1).min(self.h - 1) {
            for xx in cx.saturating_sub(1)..=(cx + 1).min(self.w - 1) {
                for &wi in &self.cell_walls[yy * self.w + xx] {
                    if !cand.contains(&wi) {
                        cand.push(wi);
                    }
                }
            }
        }
        for wi in cand {
            let w = &self.walls[wi as usize];
            let d = if w.horizontal {
                if p.x >= w.minx() && p.x <= w.maxx() {
                    (p.y - w.y1).abs()
                } else {
                    dist_point_seg(p, V2::new(w.minx(), w.y1), V2::new(w.maxx(), w.y2))
                }
            } else if p.y >= w.miny() && p.y <= w.maxy() {
                (p.x - w.x1).abs()
            } else {
                dist_point_seg(p, V2::new(w.minx(), w.miny()), V2::new(w.maxx(), w.maxy()))
            };
            best = best.min(d);
        }
        best - self.wt * 0.5
    }

    /// Is a point inside the playfield (with optional margin)?
    #[inline]
    pub fn in_bounds(&self, p: V2, margin: f64) -> bool {
        p.x >= margin && p.y >= margin && p.x <= self.w as f64 * self.scale - margin
            && p.y <= self.h as f64 * self.scale - margin
    }

    /// Walls near a short segment (dedup not required for correctness).
    pub fn walls_near_seg<'a>(&'a self, a: V2, b: V2, out: &mut Vec<u32>) {
        out.clear();
        let s = self.scale;
        let minx = a.x.min(b.x) - 1.0;
        let maxx = a.x.max(b.x) + 1.0;
        let miny = a.y.min(b.y) - 1.0;
        let maxy = a.y.max(b.y) + 1.0;
        let cx0 = (minx / s).floor() as isize;
        let cx1 = (maxx / s).floor() as isize;
        let cy0 = (miny / s).floor() as isize;
        let cy1 = (maxy / s).floor() as isize;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                if cx < 0 || cy < 0 || cx as usize >= self.w || cy as usize >= self.h {
                    continue;
                }
                for &wi in &self.cell_walls[cy as usize * self.w + cx as usize] {
                    if !out.contains(&wi) {
                        out.push(wi);
                    }
                }
            }
        }
    }
}
