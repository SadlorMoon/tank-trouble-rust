//! 武器槽、炮塔几何和可用的道具箱奖池。

use crate::math::{Aabb, Point};

/// 普通弹和七种特殊武器。尚未实现发射的武器不进入默认奖池。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponKind {
    #[default]
    Bullet,
    Laser,
    Frag,
    Gatling,
    Homing,
    RcMissile,
    DeathRay,
    Mine,
}

impl WeaponKind {
    pub const IMPLEMENTED_SPECIALS: [Self; 7] = [
        Self::Laser,
        Self::Frag,
        Self::Gatling,
        Self::Homing,
        Self::RcMissile,
        Self::DeathRay,
        Self::Mine,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Bullet => "普通弹",
            Self::Laser => "激光",
            Self::Frag => "破片弹",
            Self::Gatling => "加特林",
            Self::Homing => "追踪导弹",
            Self::RcMissile => "遥控导弹",
            Self::DeathRay => "死光",
            Self::Mine => "地雷",
        }
    }

    /// 未缩放的炮塔包围盒，返回左上角和右下角。
    pub const fn turret_bounds(self) -> [Point; 2] {
        let (left, front, right, rear) = match self {
            Self::Bullet => (-22.5, -55.0, 22.5, 22.5),
            Self::Laser => (-23.9, -65.0, 24.0, 22.5),
            Self::Frag => (-22.5, -57.5, 22.5, 22.5),
            Self::Gatling => (-22.5, -57.45, 22.5, 32.5),
            Self::Homing => (-22.5, -65.55, 22.5, 22.5),
            Self::RcMissile => (-22.5, -65.55, 22.5, 33.45),
            Self::DeathRay => (-22.5, -55.25, 22.5, 22.5),
            Self::Mine => (-28.65, -27.7, 28.65, 22.5),
        };
        [Point::new(left, front), Point::new(right, rear)]
    }

    /// 碰撞与调试绘制共用的局部炮塔轮廓。
    pub const fn turret_outline(self) -> &'static [(f64, f64)] {
        match self {
            Self::Bullet => &[
                (-8.0, -55.0),
                (8.0, -55.0),
                (8.0, -23.0),
                (22.5, -10.0),
                (16.2, 22.5),
                (-16.2, 22.5),
                (-22.5, -10.0),
                (-8.0, -23.0),
            ],
            Self::Laser => &[
                (-5.0, -65.0),
                (5.0, -65.0),
                (8.0, -42.0),
                (24.0, -48.6),
                (24.0, 0.0),
                (13.0, 22.5),
                (-13.0, 22.5),
                (-23.9, 0.0),
                (-23.9, -48.6),
                (-8.0, -42.0),
            ],
            Self::Frag => &[
                (-13.0, -51.5),
                (-8.0, -57.5),
                (8.0, -57.5),
                (13.0, -51.5),
                (13.0, -20.0),
                (22.5, -7.0),
                (15.0, 22.5),
                (-15.0, 22.5),
                (-22.5, -7.0),
                (-13.0, -20.0),
            ],
            Self::Gatling => &[
                (-12.0, -57.45),
                (12.0, -57.45),
                (12.0, -25.0),
                (22.5, -16.0),
                (22.5, 15.0),
                (12.0, 32.5),
                (-12.0, 32.5),
                (-22.5, 15.0),
                (-22.5, -16.0),
                (-12.0, -25.0),
            ],
            Self::Homing => &[
                (0.0, -65.55),
                (12.0, -48.55),
                (12.0, -25.0),
                (22.5, -3.0),
                (13.0, 22.5),
                (-13.0, 22.5),
                (-22.5, -3.0),
                (-12.0, -25.0),
                (-12.0, -48.55),
            ],
            Self::RcMissile => &[
                (0.0, -65.55),
                (12.0, -48.55),
                (12.0, -25.0),
                (22.5, -3.0),
                (13.0, 33.45),
                (-13.0, 33.45),
                (-22.5, -3.0),
                (-12.0, -25.0),
                (-12.0, -48.55),
            ],
            Self::DeathRay => &[
                (-8.0, -55.25),
                (8.0, -55.25),
                (8.0, -23.0),
                (22.5, -10.0),
                (16.2, 22.5),
                (-16.2, 22.5),
                (-22.5, -10.0),
                (-8.0, -23.0),
            ],
            Self::Mine => &[
                (-18.0, -27.7),
                (18.0, -27.7),
                (28.65, -10.0),
                (20.0, 22.5),
                (-20.0, 22.5),
                (-28.65, -10.0),
            ],
        }
    }

    pub(crate) fn turret(self) -> Aabb {
        let [min, max] = self.turret_bounds();
        Aabb::new(min, max)
    }

    pub(crate) const fn front_samples(self) -> ([Point; 8], usize) {
        const CORNERS: [Point; 4] = [
            Point::new(-30.5, -40.5),
            Point::new(-15.25, -40.5),
            Point::new(15.25, -40.5),
            Point::new(30.5, -40.5),
        ];
        if matches!(self, Self::Laser) {
            return (
                [
                    CORNERS[0],
                    Point::new(-61.0 / 2.7, -40.5 * 1.2),
                    Point::new(61.0 / 2.7, -40.5 * 1.2),
                    CORNERS[3],
                    Point::new(-15.25, -40.5 * 1.2),
                    Point::new(15.25, -40.5 * 1.2),
                    Point::new(0.0, -87.5 * 11.5 / 16.0),
                    Point::new(0.0, -87.5 * 9.0 / 16.0),
                ],
                8,
            );
        }
        let (width, height, divisor) = match self {
            Self::Bullet => (45.0, 77.5, 16.0),
            Self::Frag => (45.0, 80.0, 16.0),
            Self::Gatling => (45.0, 89.95, 17.0),
            Self::Homing => (45.0, 88.05, 16.0),
            Self::RcMissile => (45.0, 99.0, 16.0),
            Self::DeathRay => (45.0, 77.75, 17.0),
            Self::Mine => (57.3, 50.2, 16.0),
            Self::Laser => unreachable!(),
        };
        let y = -height * 11.0 / divisor;
        (
            [
                CORNERS[0],
                CORNERS[1],
                CORNERS[2],
                CORNERS[3],
                Point::new(-width / 6.0, y),
                Point::new(width / 6.0, y),
                Point::new(0.0, 0.0),
                Point::new(0.0, 0.0),
            ],
            6,
        )
    }
}
