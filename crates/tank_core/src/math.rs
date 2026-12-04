//! 迷宫局部屏幕坐标中的基础运算。

// 武器脚本使用截断后的圆周率，坦克移动则使用完整精度。
pub(crate) const AS1_WEAPON_PI: f64 = 3_141_593.0 / 1_000_000.0;

pub(crate) fn as1_weapon_direction(rotation: f64) -> Point {
    let angle = (rotation - 90.0) * AS1_WEAPON_PI / 180.0;
    Point::new(crate::det_math::cos(angle), crate::det_math::sin(angle))
}

/// X 向右，Y 向下。各点共享迷宫左上角的局部原点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[inline]
    pub(crate) fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    #[inline]
    pub(crate) fn offset(self, delta: Self, factor: f64) -> Self {
        Self::new(self.x + delta.x * factor, self.y + delta.y * factor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aabb {
    pub(crate) min: Point,
    pub(crate) max: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SegmentEntry {
    // 起点在形状内部时，进入时间可能为负值。
    pub(crate) time: f64,
    pub(crate) x: bool,
    pub(crate) y: bool,
}

impl Aabb {
    pub(crate) const fn new(min: Point, max: Point) -> Self {
        Self { min, max }
    }

    pub(crate) fn corners(self) -> [Point; 4] {
        [
            self.min,
            Point::new(self.max.x, self.min.y),
            self.max,
            Point::new(self.min.x, self.max.y),
        ]
    }

    #[inline]
    pub(crate) fn contains(self, point: Point) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    pub(crate) fn padded(self, padding: f64) -> Self {
        let corner = Point::new(1.0, 1.0);
        Self::new(
            self.min.offset(corner, -padding),
            self.max.offset(corner, padding),
        )
    }

    pub(crate) fn center_and_half(self) -> (Point, Point) {
        let half = Point::new(
            (self.max.x - self.min.x) / 2.0,
            (self.max.y - self.min.y) / 2.0,
        );
        (self.min.offset(half, 1.0), half)
    }

    /// 用世界坐标轴与旋转矩形的本地坐标轴检验分离轴。
    pub(crate) fn overlaps_rotated(self, center: Point, half: Point, right: Point) -> bool {
        let (wall_center, wall_half) = self.center_and_half();
        let dx = center.x - wall_center.x;
        let dy = center.y - wall_center.y;
        let c = right.x.abs();
        let s = right.y.abs();
        dx.abs() <= wall_half.x + half.x * c + half.y * s
            && dy.abs() <= wall_half.y + half.x * s + half.y * c
            && (dx * right.x + dy * right.y).abs() <= half.x + wall_half.x * c + wall_half.y * s
            && (dy * right.x - dx * right.y).abs() <= half.y + wall_half.x * s + wall_half.y * c
    }

    /// 求线段进入闭矩形的时间和面，线段时间区间为 `[0, 1]`。
    pub(crate) fn segment_entry(self, from: Point, delta: Point) -> Option<SegmentEntry> {
        fn interval(start: f64, delta: f64, min: f64, max: f64) -> Option<(f64, f64)> {
            if delta == 0.0 {
                return (min..=max)
                    .contains(&start)
                    .then_some((f64::NEG_INFINITY, f64::INFINITY));
            }
            let first = (min - start) / delta;
            let second = (max - start) / delta;
            Some((first.min(second), first.max(second)))
        }

        let (near_x, far_x) = interval(from.x, delta.x, self.min.x, self.max.x)?;
        let (near_y, far_y) = interval(from.y, delta.y, self.min.y, self.max.y)?;
        let time = near_x.max(near_y);
        let exit = far_x.min(far_y);
        (time <= exit && exit >= 0.0 && time <= 1.0).then_some(SegmentEntry {
            time,
            x: time - near_x <= 1e-12,
            y: time - near_y <= 1e-12,
        })
    }
}

/// 将与 Flash `_rotation` 约定一致的 `angle_deg` 转为朝向单位向量。
/// 0° 朝上，角度顺时针增加。开火方向取 `θ = (angle_deg - 90°)`
/// 的弧度值，屏幕坐标下 `(dx, dy) = (cos θ, sin θ)`。
pub fn direction_from_angle_deg(angle_deg: f64) -> Point {
    let radians = (angle_deg - 90.0).to_radians();
    let (y, x) = crate::det_math::sin_cos(radians);
    Point::new(x, y)
}

/// 点 `p` 到闭线段 `a–b` 的距离平方。端点重合时使用点到点距离。
#[inline]
pub fn squared_distance_to_line(a: Point, b: Point, p: Point) -> f64 {
    let ab_x = b.x - a.x;
    let ab_y = b.y - a.y;
    let ap_x = p.x - a.x;
    let ap_y = p.y - a.y;
    let length_squared = ab_x * ab_x + ab_y * ab_y;
    if length_squared == 0.0 {
        return ap_x * ap_x + ap_y * ap_y;
    }

    let t = ((ap_x * ab_x + ap_y * ab_y) / length_squared).clamp(0.0, 1.0);
    let dx = ap_x - t * ab_x;
    let dy = ap_y - t * ab_y;
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_rotate_clockwise_from_up() {
        for (angle, x, y) in [
            (0.0, 0.0, -1.0),
            (90.0, 1.0, 0.0),
            (180.0, 0.0, 1.0),
            (270.0, -1.0, 0.0),
            (-90.0, -1.0, 0.0),
            (360.0, 0.0, -1.0),
        ] {
            let point = direction_from_angle_deg(angle);
            assert!((point.x - x).abs() < 1e-12);
            assert!((point.y - y).abs() < 1e-12);
        }
    }

    #[test]
    fn squared_distance_uses_projection_or_nearest_endpoint() {
        let a = Point::new(1.0, 1.0);
        let b = Point::new(5.0, 5.0);
        assert_eq!(squared_distance_to_line(a, b, Point::new(4.0, 2.0)), 2.0);
        assert_eq!(squared_distance_to_line(a, b, Point::new(0.0, 0.0)), 2.0);
        assert_eq!(squared_distance_to_line(a, b, Point::new(8.0, 9.0)), 25.0);
        assert_eq!(squared_distance_to_line(b, a, Point::new(4.0, 2.0)), 2.0);
        assert_eq!(squared_distance_to_line(a, b, a), 0.0);
        assert_eq!(squared_distance_to_line(a, b, b), 0.0);
    }

    #[test]
    fn degenerate_segment_is_a_point() {
        let a = Point::new(1.0, 2.0);
        assert_eq!(squared_distance_to_line(a, a, Point::new(4.0, 6.0)), 25.0);
    }
}
