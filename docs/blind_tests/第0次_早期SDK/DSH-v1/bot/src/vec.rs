//! Minimal 2D vector + 4399 angle conventions.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

impl V2 {
    #[inline]
    pub fn new(x: f64, y: f64) -> V2 {
        V2 { x, y }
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
    pub fn mul(self, k: f64) -> V2 {
        V2::new(self.x * k, self.y * k)
    }
    #[inline]
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    #[inline]
    pub fn dist(self, o: V2) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }
    #[inline]
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 1e-12 {
            V2::new(self.x / l, self.y / l)
        } else {
            V2::new(0.0, 0.0)
        }
    }
    /// Rotate by `deg` degrees clockwise (same handedness as 4399 angle).
    #[inline]
    pub fn rot(self, deg: f64) -> V2 {
        let r = deg.to_radians();
        let (s, c) = (r.sin(), r.cos());
        V2::new(self.x * c + self.y * s, -self.x * s + self.y * c)
    }
}

/// 4399 heading: 0deg = up (0,-1), clockwise positive.
#[inline]
pub fn dir_of(angle_deg: f64) -> V2 {
    let r = angle_deg.to_radians();
    V2::new(r.sin(), -r.cos())
}

#[inline]
pub fn angle_of(v: V2) -> f64 {
    v.x.atan2(-v.y).to_degrees().rem_euclid(360.0)
}

/// Shortest signed difference target-current in (-180, 180]. Positive => turn right.
#[inline]
pub fn adiff(cur: f64, target: f64) -> f64 {
    (target - cur + 180.0).rem_euclid(360.0) - 180.0
}

#[inline]
pub fn clampf(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Distance from point p to segment ab.
#[inline]
pub fn dist_point_seg(p: V2, a: V2, b: V2) -> f64 {
    let d = b.sub(a);
    let l2 = d.dot(d);
    if l2 <= 1e-12 {
        return p.dist(a);
    }
    let t = clampf(p.sub(a).dot(d) / l2, 0.0, 1.0);
    p.dist(a.add(d.mul(t)))
}

/// Does segment ab come within `r` of segment cd?
#[inline]
pub fn seg_seg_close(a: V2, b: V2, c: V2, d: V2, r: f64) -> bool {
    // cheap: min distance between two segments
    if seg_intersect(a, b, c, d) {
        return true;
    }
    dist_point_seg(a, c, d) < r
        || dist_point_seg(b, c, d) < r
        || dist_point_seg(c, a, b) < r
        || dist_point_seg(d, a, b) < r
}

pub fn seg_intersect(a: V2, b: V2, c: V2, d: V2) -> bool {
    let r = b.sub(a);
    let s = d.sub(c);
    let den = r.x * s.y - r.y * s.x;
    if den.abs() <= 1e-12 {
        return false;
    }
    let qp = c.sub(a);
    let t = (qp.x * s.y - qp.y * s.x) / den;
    let u = (qp.x * r.y - qp.y * r.x) / den;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}
