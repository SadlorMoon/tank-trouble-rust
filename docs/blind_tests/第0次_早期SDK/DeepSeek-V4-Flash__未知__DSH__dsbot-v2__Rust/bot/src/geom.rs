//! Basic 2D geometry: vectors, angles, oriented boxes, segments.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

impl V2 {
    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    #[inline]
    pub fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
    #[inline]
    pub fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
    #[inline]
    pub fn mul(self, s: f64) -> V2 {
        V2::new(self.x * s, self.y * s)
    }
    #[inline]
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    #[inline]
    pub fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    #[inline]
    pub fn len2(self) -> f64 {
        self.x * self.x + self.y * self.y
    }
    #[inline]
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l < 1e-12 {
            V2::new(0.0, 0.0)
        } else {
            V2::new(self.x / l, self.y / l)
        }
    }
    #[inline]
    pub fn dist(self, o: V2) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }
    #[inline]
    pub fn dist2(self, o: V2) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        dx * dx + dy * dy
    }
    #[inline]
    pub fn perp(self) -> V2 {
        V2::new(-self.y, self.x)
    }
    #[inline]
    pub fn angle(self) -> f64 {
        // 4399 angle: 0 = up (0,-1), 90 = right (1,0), clockwise positive.
        self.x.atan2(-self.y).to_degrees().rem_euclid(360.0)
    }
}

#[inline]
pub fn angle_vec(deg: f64) -> V2 {
    let r = deg.to_radians();
    V2::new(r.sin(), -r.cos())
}

#[inline]
pub fn normalize_deg(deg: f64) -> f64 {
    deg.rem_euclid(360.0)
}

/// Signed smallest difference to target: >0 means target is clockwise (turn right).
#[inline]
pub fn angle_diff(current: f64, target: f64) -> f64 {
    (target - current + 180.0).rem_euclid(360.0) - 180.0
}

#[inline]
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

#[inline]
pub fn dist_point_seg(p: V2, a: V2, b: V2) -> f64 {
    let ab = b.sub(a);
    let l2 = ab.len2();
    if l2 <= 1e-12 {
        return p.dist(a);
    }
    let t = clamp(p.sub(a).dot(ab) / l2, 0.0, 1.0);
    p.dist(a.add(ab.mul(t)))
}

/// Minimum distance between two segments.
pub fn seg_seg_dist(a0: V2, a1: V2, b0: V2, b1: V2) -> f64 {
    if seg_intersects(a0, a1, b0, b1) {
        return 0.0;
    }
    dist_point_seg(a0, b0, b1)
        .min(dist_point_seg(a1, b0, b1))
        .min(dist_point_seg(b0, a0, a1))
        .min(dist_point_seg(b1, a0, a1))
}

/// Distance between two points moving linearly over t in [0,1].
pub fn dist_moving(a0: V2, av: V2, b0: V2, bv: V2) -> f64 {
    let d0 = a0.sub(b0);
    let dv = av.sub(bv);
    let t = if dv.len2() > 1e-12 {
        clamp(-d0.dot(dv) / dv.len2(), 0.0, 1.0)
    } else {
        0.0
    };
    d0.add(dv.mul(t)).len()
}

/// Union helper reserved for future use.
pub fn dist_two_segments_moving(a0: V2, a1: V2, b0: V2, b1: V2) -> f64 {
    seg_seg_dist(a0, a1, b0, b1)
}

/// Segment intersection (proper or touching). Returns true when segments intersect.
pub fn seg_intersects(a: V2, b: V2, c: V2, d: V2) -> bool {
    let r = b.sub(a);
    let s = d.sub(c);
    let denom = r.cross(s);
    if denom.abs() <= 1e-9 {
        return false;
    }
    let qp = c.sub(a);
    let t = qp.cross(s) / denom;
    let u = qp.cross(r) / denom;
    (-1e-6..=1.0 + 1e-6).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u)
}

/// Ray (origin + t*dir, t>=0) vs axis-aligned rectangle. Returns (t_enter, normal).
pub fn ray_rect_entry(
    origin: V2,
    dir: V2,
    minx: f64,
    miny: f64,
    maxx: f64,
    maxy: f64,
) -> Option<(f64, V2)> {
    let mut tmin = f64::NEG_INFINITY;
    let mut tmax = f64::INFINITY;
    let mut nmin = V2::default();
    // X slab
    if dir.x.abs() > 1e-12 {
        let inv = 1.0 / dir.x;
        let mut t1 = (minx - origin.x) * inv;
        let mut t2 = (maxx - origin.x) * inv;
        let mut n1 = V2::new(-1.0, 0.0);
        let mut n2 = V2::new(1.0, 0.0);
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            std::mem::swap(&mut n1, &mut n2);
        }
        if t1 > tmin {
            tmin = t1;
            nmin = n1;
        }
        tmax = tmax.min(t2);
    } else if origin.x < minx || origin.x > maxx {
        return None;
    }
    // Y slab
    if dir.y.abs() > 1e-12 {
        let inv = 1.0 / dir.y;
        let mut t1 = (miny - origin.y) * inv;
        let mut t2 = (maxy - origin.y) * inv;
        let mut n1 = V2::new(0.0, -1.0);
        let mut n2 = V2::new(0.0, 1.0);
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            std::mem::swap(&mut n1, &mut n2);
        }
        if t1 > tmin {
            tmin = t1;
            nmin = n1;
        }
        tmax = tmax.min(t2);
    } else if origin.y < miny || origin.y > maxy {
        return None;
    }
    if tmin > tmax || tmax < 0.0 {
        return None;
    }
    if tmin < 0.0 {
        // Origin inside rectangle.
        return Some((0.0, V2::new(0.0, 0.0)));
    }
    Some((tmin, nmin))
}

/// SAT test: asymmetric OBB vs axis-aligned rectangle (expanded by margin).
pub fn obb_hits_aabb(obb: &Obb, x0: f64, y0: f64, x1: f64, y1: f64, margin: f64) -> bool {
    let bx0 = x0 - margin;
    let by0 = y0 - margin;
    let bx1 = x1 + margin;
    let by1 = y1 + margin;
    let bc = V2::new((bx0 + bx1) * 0.5, (by0 + by1) * 0.5);
    let bh = V2::new((bx1 - bx0) * 0.5, (by1 - by0) * 0.5);
    let f = angle_vec(obb.angle);
    let r = f.perp();
    // OBB projected extent (centered at obb.c but asymmetric): use midpoint of the local box.
    let local_c = V2::new((obb.fwd - obb.back) * 0.5, 0.0);
    let oc = obb.c.add(f.mul(local_c.x)).add(r.mul(local_c.y));
    let oh = V2::new((obb.fwd + obb.back) * 0.5, obb.half_w);
    let d = bc.sub(oc);
    let axes = [V2::new(1.0, 0.0), V2::new(0.0, 1.0), f, r];
    for a in axes {
        let ra = bh.x * a.x.abs() + bh.y * a.y.abs();
        let rb = oh.x * a.dot(f).abs() + oh.y * a.dot(r).abs();
        if d.dot(a).abs() > ra + rb {
            return false;
        }
    }
    true
}

/// Oriented box in 4399 angle convention. Local axes: forward=angle_vec, right=perp.
#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub c: V2,
    pub angle: f64,
    /// extent along forward (positive) / backward (negative)
    pub fwd: f64,
    pub back: f64,
    /// extent sideways each way
    pub half_w: f64,
}

impl Obb {
    #[inline]
    pub fn local(&self, p: V2) -> V2 {
        let f = angle_vec(self.angle);
        let r = f.perp();
        let d = p.sub(self.c);
        V2::new(d.dot(f), d.dot(r))
    }
    #[inline]
    pub fn world(&self, local: V2) -> V2 {
        let f = angle_vec(self.angle);
        let r = f.perp();
        self.c.add(f.mul(local.x)).add(r.mul(local.y))
    }
    #[inline]
    pub fn contains_margin(&self, p: V2, m: f64) -> bool {
        let l = self.local(p);
        l.x >= -self.back - m && l.x <= self.fwd + m && l.y.abs() <= self.half_w + m
    }
    /// Distance from point to the box (0 if inside).
    pub fn dist_to_point(&self, p: V2) -> f64 {
        let l = self.local(p);
        let dx = if l.x < -self.back {
            -self.back - l.x
        } else if l.x > self.fwd {
            l.x - self.fwd
        } else {
            0.0
        };
        let dy = if l.y.abs() > self.half_w {
            l.y.abs() - self.half_w
        } else {
            0.0
        };
        dx.hypot(dy)
    }
    /// Segment vs OBB intersection using slab test in local coordinates.
    pub fn seg_hits(&self, a: V2, b: V2, margin: f64) -> bool {
        let la = self.local(a);
        let lb = self.local(b);
        let dir = lb.sub(la);
        // rectangle in local coords
        let minx = -self.back - margin;
        let maxx = self.fwd + margin;
        let miny = -self.half_w - margin;
        let maxy = self.half_w + margin;
        // slab
        let mut t0 = 0.0f64;
        let mut t1 = 1.0f64;
        for (p, d, lo, hi) in [
            (la.x, dir.x, minx, maxx),
            (la.y, dir.y, miny, maxy),
        ] {
            if d.abs() < 1e-12 {
                if p < lo || p > hi {
                    return false;
                }
            } else {
                let mut ta = (lo - p) / d;
                let mut tb = (hi - p) / d;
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
