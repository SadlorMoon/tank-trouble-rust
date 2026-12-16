//! Angle / vector helpers for the 4399 Flash rotation convention.
//! angle 0 = up (0,-1), 90 = right (1,0), clockwise.

pub fn norm_angle(a: f64) -> f64 {
    let r = a % 360.0;
    if r < 0.0 {
        r + 360.0
    } else {
        r
    }
}

pub fn angle_vec(a_deg: f64) -> (f64, f64) {
    let r = a_deg.to_radians();
    (r.sin(), -r.cos())
}

pub fn vec_to_angle(dx: f64, dy: f64) -> f64 {
    if dx == 0.0 && dy == 0.0 {
        return 0.0;
    }
    norm_angle(dx.atan2(-dy).to_degrees())
}

/// Signed shortest rotation from `cur` to `tgt`, in (-180, 180]. Positive = turn right.
pub fn angle_diff(cur: f64, tgt: f64) -> f64 {
    (tgt - cur + 180.0).rem_euclid(360.0) - 180.0
}

pub fn dist_point_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-12 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0);
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

pub fn seg_intersects(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, dx: f64, dy: f64) -> bool {
    let rx = bx - ax;
    let ry = by - ay;
    let sx = dx - cx;
    let sy = dy - cy;
    let den = rx * sy - ry * sx;
    if den.abs() <= 1e-12 {
        return false;
    }
    let qx = cx - ax;
    let qy = cy - ay;
    let t = (qx * sy - qy * sx) / den;
    let u = (qx * ry - qy * rx) / den;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}
