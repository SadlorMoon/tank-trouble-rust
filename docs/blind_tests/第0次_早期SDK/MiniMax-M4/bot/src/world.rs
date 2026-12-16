//! Maze model: wall rectangles, cell connectivity, BFS distances, spatial buckets.

use crate::geom::seg_intersects;
use crate::protocol::MazeObs;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    #[inline]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        self.x0 < x && x < self.x1 && self.y0 < y && y < self.y1
    }

    /// Squared distance from a point to the rectangle (0 when inside).
    #[inline]
    pub fn dist_sq(&self, x: f64, y: f64) -> f64 {
        let dx = if x < self.x0 {
            self.x0 - x
        } else if x > self.x1 {
            x - self.x1
        } else {
            0.0
        };
        let dy = if y < self.y0 {
            self.y0 - y
        } else if y > self.y1 {
            y - self.y1
        } else {
            0.0
        };
        dx * dx + dy * dy
    }
}

pub struct World {
    pub width: usize,
    pub height: usize,
    pub scale: f64,
    pub half_thick: f64,
    pub rects: Vec<Rect>,
    /// open[cy*width+cx]: bit0=N bit1=E bit2=S bit3=W
    pub open: Vec<u8>,
    /// Bucket grid of rect indices (sorted ascending) for fast point queries.
    pub(crate) bcell: f64,
    pub(crate) bnx: usize,
    pub(crate) bny: usize,
    pub(crate) buckets: Vec<Vec<u32>>,
}

const BUCKET_MARGIN: f64 = 24.0;

impl World {
    pub fn new(maze: &MazeObs) -> Self {
        let scale = maze.scale.max(1.0);
        let half_thick = (maze.wall_thickness.max(0.0)) / 2.0;
        let width = maze.width.max(1) as usize;
        let height = maze.height.max(1) as usize;

        let mut rects = Vec::with_capacity(maze.walls.len());
        for w in &maze.walls {
            let (x1, y1, x2, y2) = (w[0], w[1], w[2], w[3]);
            if (y1 - y2).abs() < 1e-6 {
                let xa = x1.min(x2);
                let xb = x1.max(x2);
                rects.push(Rect {
                    x0: xa - half_thick,
                    y0: y1 - half_thick,
                    x1: xb + half_thick,
                    y1: y1 + half_thick,
                });
            } else if (x1 - x2).abs() < 1e-6 {
                let ya = y1.min(y2);
                let yb = y1.max(y2);
                rects.push(Rect {
                    x0: x1 - half_thick,
                    y0: ya - half_thick,
                    x1: x1 + half_thick,
                    y1: yb + half_thick,
                });
            }
        }

        // ---- cell connectivity -------------------------------------------------
        let mut open = vec![0b1111u8; width * height];
        for x in 0..width {
            open[x] &= !1;
            open[(height - 1) * width + x] &= !4;
        }
        for y in 0..height {
            open[y * width] &= !8;
            open[y * width + (width - 1)] &= !2;
        }
        let eps = 0.05 * scale;
        for w in &maze.walls {
            let (x1, y1, x2, y2) = (w[0], w[1], w[2], w[3]);
            if (y1 - y2).abs() < eps {
                let r = (y1 / scale).round() as isize;
                let c0 = (x1.min(x2) / scale).round() as isize;
                let c1 = (x1.max(x2) / scale).round() as isize;
                for c in c0..c1 {
                    if c < 0 || c as usize >= width {
                        continue;
                    }
                    let cx = c as usize;
                    if r > 0 && (r as usize) <= height {
                        open[(r as usize - 1) * width + cx] &= !4;
                    }
                    if r >= 0 && (r as usize) < height {
                        open[(r as usize) * width + cx] &= !1;
                    }
                }
            } else if (x1 - x2).abs() < eps {
                let c = (x1 / scale).round() as isize;
                let r0 = (y1.min(y2) / scale).round() as isize;
                let r1 = (y1.max(y2) / scale).round() as isize;
                for r in r0..r1 {
                    if r < 0 || r as usize >= height {
                        continue;
                    }
                    let ry = r as usize;
                    if c > 0 && (c as usize) <= width {
                        open[ry * width + (c as usize - 1)] &= !2;
                    }
                    if c >= 0 && (c as usize) < width {
                        open[ry * width + c as usize] &= !8;
                    }
                }
            }
        }

        // ---- spatial buckets ---------------------------------------------------
        let bcell = scale.max(8.0);
        let ext_x = width as f64 * scale;
        let ext_y = height as f64 * scale;
        let bnx = ((ext_x / bcell).ceil() as usize).max(1) + 1;
        let bny = ((ext_y / bcell).ceil() as usize).max(1) + 1;
        let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); bnx * bny];
        for (i, r) in rects.iter().enumerate() {
            let ix0 = (((r.x0 - BUCKET_MARGIN) / bcell).floor() as isize).max(0) as usize;
            let iy0 = (((r.y0 - BUCKET_MARGIN) / bcell).floor() as isize).max(0) as usize;
            let ix1 = (((r.x1 + BUCKET_MARGIN) / bcell).floor() as isize).max(0) as usize;
            let iy1 = (((r.y1 + BUCKET_MARGIN) / bcell).floor() as isize).max(0) as usize;
            for iy in iy0..=iy1.min(bny - 1) {
                for ix in ix0..=ix1.min(bnx - 1) {
                    buckets[iy * bnx + ix].push(i as u32);
                }
            }
        }

        World {
            width,
            height,
            scale,
            half_thick,
            rects,
            open,
            bcell,
            bnx,
            bny,
            buckets,
        }
    }

    #[inline]
    fn bucket(&self, x: f64, y: f64) -> &[u32] {
        let ix = ((x / self.bcell).floor() as isize).clamp(0, self.bnx as isize - 1) as usize;
        let iy = ((y / self.bcell).floor() as isize).clamp(0, self.bny as isize - 1) as usize;
        &self.buckets[iy * self.bnx + ix]
    }

    /// Lowest-index wall rectangle strictly containing the point (matches the
    /// engine's first-hit scan order).
    pub fn first_rect_containing(&self, x: f64, y: f64) -> Option<usize> {
        let mut best: Option<usize> = None;
        for &i in self.bucket(x, y) {
            if self.rects[i as usize].contains(x, y) {
                best = Some(match best {
                    Some(b) => b.min(i as usize),
                    None => i as usize,
                });
            }
        }
        best
    }

    /// Deepest circle-vs-rect overlap. Returns (rect index, penetration, normal).
    pub fn deepest_circle_pen(&self, x: f64, y: f64, r: f64) -> Option<(usize, f64, (f64, f64))> {
        let mut best: Option<(usize, f64, (f64, f64))> = None;
        for &i in self.bucket(x, y) {
            let rc = &self.rects[i as usize];
            let cx = x.clamp(rc.x0, rc.x1);
            let cy = y.clamp(rc.y0, rc.y1);
            let dx = x - cx;
            let dy = y - cy;
            let d2 = dx * dx + dy * dy;
            if d2 >= r * r {
                continue;
            }
            let (pen, n) = if d2 > 1e-12 {
                let d = d2.sqrt();
                (r - d, (dx / d, dy / d))
            } else {
                // centre inside the rect: push out along the shallowest axis
                let dl = x - rc.x0;
                let dr = rc.x1 - x;
                let dt = y - rc.y0;
                let db = rc.y1 - y;
                let m = dl.min(dr).min(dt).min(db);
                if m == dl {
                    (r + dl, (-1.0, 0.0))
                } else if m == dr {
                    (r + dr, (1.0, 0.0))
                } else if m == dt {
                    (r + dt, (0.0, -1.0))
                } else {
                    (r + db, (0.0, 1.0))
                }
            };
            if best.as_ref().map_or(true, |b| pen > b.1) {
                best = Some((i as usize, pen, n));
            }
        }
        best
    }

    /// Minimum distance from a circle to any wall rectangle (0 when overlapping).
    pub fn clearance(&self, x: f64, y: f64, r: f64) -> f64 {
        let mut best = f64::INFINITY;
        for &i in self.bucket(x, y) {
            let d2 = self.rects[i as usize].dist_sq(x, y);
            if d2 < best {
                best = d2;
            }
        }
        let d = best.sqrt();
        if d < r {
            0.0
        } else {
            d - r
        }
    }

    #[inline]
    pub fn cell_of(&self, x: f64, y: f64) -> (usize, usize) {
        let cx = ((x / self.scale).floor() as isize).clamp(0, self.width as isize - 1) as usize;
        let cy = ((y / self.scale).floor() as isize).clamp(0, self.height as isize - 1) as usize;
        (cx, cy)
    }

    #[inline]
    /// First wall face crossed by a ray. Returns (distance, outward normal).
    pub fn ray_first_hit(&self, x: f64, y: f64, dx: f64, dy: f64, max_len: f64) -> Option<(f64, f64, f64)> {
        let mut best: Option<(f64, f64, f64)> = None;
        for &i in self.bucket(x, y) {
            let r = &self.rects[i as usize];
            let (mut t0, mut t1) = (0.0f64, max_len);
            let (mut nx, mut ny) = (0.0f64, 0.0f64);
            let mut ok = true;
            for (p, d, lo, hi, n_lo, n_hi) in [
                (x, dx, r.x0, r.x1, -1.0f64, 1.0f64),
                (y, dy, r.y0, r.y1, -1.0f64, 1.0f64),
            ] {
                if d.abs() < 1e-9 {
                    if p < lo || p > hi {
                        ok = false;
                        break;
                    }
                    continue;
                }
                let (mut a, mut b) = ((lo - p) / d, (hi - p) / d);
                let mut nn = if d > 0.0 { n_lo } else { n_hi };
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                    nn = -nn;
                }
                if a > t0 {
                    t0 = a;
                    nx = if d > 0.0 { n_lo } else { n_hi };
                    ny = 0.0;
                    let _ = nn;
                }
                t1 = t1.min(b);
                if t0 > t1 {
                    ok = false;
                    break;
                }
            }
            if !ok || t0 <= 0.0 {
                continue;
            }
            if best.map_or(true, |b| t0 < b.0) {
                let (mut ax, mut ay) = (0.0f64, 0.0f64);
                if nx != 0.0 {
                    ax = nx;
                } else {
                    ay = if dy > 0.0 { -1.0 } else { 1.0 };
                }
                best = Some((t0, ax, ay));
            }
        }
        best
    }

    pub fn open_edges(&self, cx: usize, cy: usize) -> u32 {
        self.open.get(cy * self.width + cx).map_or(0, |m| m.count_ones())
    }

    pub fn cell_center(&self, cx: usize, cy: usize) -> (f64, f64) {
        ((cx as f64 + 0.5) * self.scale, (cy as f64 + 0.5) * self.scale)
    }

    /// True when the straight segment between two points crosses no wall centreline.
    pub fn clear_los(&self, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
        let minx = ax.min(bx);
        let maxx = ax.max(bx);
        let miny = ay.min(by);
        let maxy = ay.max(by);
        for r in &self.rects {
            if r.x1 < minx || r.x0 > maxx || r.y1 < miny || r.y0 > maxy {
                continue;
            }
            // test against the centreline of the wall rectangle
            let (wx1, wy1, wx2, wy2) = if (r.x1 - r.x0) > (r.y1 - r.y0) {
                (r.x0 + self.half_thick, (r.y0 + r.y1) * 0.5, r.x1 - self.half_thick, (r.y0 + r.y1) * 0.5)
            } else {
                ((r.x0 + r.x1) * 0.5, r.y0 + self.half_thick, (r.x0 + r.x1) * 0.5, r.y1 - self.half_thick)
            };
            if seg_intersects(ax, ay, bx, by, wx1, wy1, wx2, wy2) {
                return false;
            }
        }
        true
    }

    /// BFS cell distance from a world position to every cell.
    pub fn bfs_from(&self, x: f64, y: f64) -> Vec<i32> {
        let w = self.width;
        let h = self.height;
        let mut dist = vec![-1i32; w * h];
        let mut q: VecDeque<usize> = VecDeque::with_capacity(w * h);
        let (cx, cy) = self.cell_of(x, y);
        let start = cy * w + cx;
        dist[start] = 0;
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            let d = dist[cur];
            let ccx = cur % w;
            let ccy = cur / w;
            let m = self.open[cur];
            let mut visit = |nb: usize| {
                if dist[nb] < 0 {
                    dist[nb] = d + 1;
                    q.push_back(nb);
                }
            };
            if m & 1 != 0 && ccy > 0 {
                visit((ccy - 1) * w + ccx);
            }
            if m & 2 != 0 && ccx + 1 < w {
                visit(ccy * w + ccx + 1);
            }
            if m & 4 != 0 && ccy + 1 < h {
                visit((ccy + 1) * w + ccx);
            }
            if m & 8 != 0 && ccx > 0 {
                visit(ccy * w + ccx - 1);
            }
        }
        dist
    }

    #[inline]
    pub fn field_at(field: &[i32], width: usize, x: f64, y: f64, scale: f64, height: usize) -> i32 {
        let cx = ((x / scale).floor() as isize).clamp(0, width as isize - 1) as usize;
        let cy = ((y / scale).floor() as isize).clamp(0, height as isize - 1) as usize;
        field[cy * width + cx]
    }

    /// Next cell centre on the shortest path from `src` toward `dst`.
    /// Returns `dst` itself when already in the same cell or unreachable.
    pub fn next_waypoint(&self, sx: f64, sy: f64, tx: f64, ty: f64) -> (f64, f64) {
        let (scx, scy) = self.cell_of(sx, sy);
        let (tcx, tcy) = self.cell_of(tx, ty);
        if scx == tcx && scy == tcy {
            return (tx, ty);
        }
        let w = self.width;
        let h = self.height;
        let n = w * h;
        let start = scy * w + scx;
        let goal = tcy * w + tcx;
        let mut parent = vec![usize::MAX; n];
        let mut q = VecDeque::with_capacity(n);
        parent[start] = start;
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            if cur == goal {
                break;
            }
            let ccx = cur % w;
            let ccy = cur / w;
            let m = self.open[cur];
            let mut visit = |nb: usize, q: &mut VecDeque<usize>, parent: &mut Vec<usize>| {
                if parent[nb] == usize::MAX {
                    parent[nb] = cur;
                    q.push_back(nb);
                }
            };
            if m & 1 != 0 && ccy > 0 {
                visit((ccy - 1) * w + ccx, &mut q, &mut parent);
            }
            if m & 2 != 0 && ccx + 1 < w {
                visit(ccy * w + ccx + 1, &mut q, &mut parent);
            }
            if m & 4 != 0 && ccy + 1 < h {
                visit((ccy + 1) * w + ccx, &mut q, &mut parent);
            }
            if m & 8 != 0 && ccx > 0 {
                visit(ccy * w + ccx - 1, &mut q, &mut parent);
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
}
