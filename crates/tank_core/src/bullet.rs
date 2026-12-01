//! 普通弹和各类飞行物共用的炮口、命中与反弹几何。

use crate::equipment::{record_repulsion, repulsion};
use crate::math::Point;
use crate::maze::Maze;
use crate::tank::{Tank, TankId};

pub const BULLET_MUZZLE_OFFSET: f64 = 4.5 / 16.0;
pub const BULLET_SPEED: f64 = 4.5;
pub const BULLET_LIFETIME: u32 = 250;
pub const BULLET_SUBSTEPS: usize = 7;
pub const BULLET_DEADLY_DELAY: u32 = 0;
pub const MAX_LIVE_BULLETS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Bullet {
    owner: TankId,
    position: Point,
    velocity: Point,
    ticks_left: u32,
    deadly_delay: u32,
}

pub(crate) enum BulletStep {
    Active,
    Hit(TankId),
    Expired,
}

pub(crate) fn muzzle(tank: &Tank, scale: f64) -> Point {
    tank.pose()
        .position
        .offset(tank.forward(), scale * BULLET_MUZZLE_OFFSET)
}

pub(crate) fn clear_muzzle(tank: &Tank, maze: &Maze) -> Option<Point> {
    let center = tank.pose().position;
    let position = muzzle(tank, maze.scale());
    (!maze.hit_wall(position.x, position.y)
        && maze
            .first_wall_entry(center, position.offset(center, -1.0))
            .is_none())
    .then_some(position)
}

#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub(crate) owner: TankId,
    pub(crate) deadly: bool,
    pub(crate) leaving_muzzle: bool,
}

pub(crate) struct TankContact {
    pub(crate) time: f64,
    victim: TankId,
    normal: Option<Point>,
}

impl TankContact {
    pub(crate) fn resolve(
        self,
        tanks: &mut [Tank],
        point: Point,
        step: &mut Point,
    ) -> Option<TankId> {
        if let Some(normal) = self.normal {
            *step = reflect(*step, normal);
            record_repulsion(&mut tanks[self.victim], point);
            None
        } else {
            Some(self.victim)
        }
    }
}

pub(crate) fn reflect(vector: Point, normal: Point) -> Point {
    vector.offset(normal, -2.0 * vector.dot(normal) / normal.dot(normal))
}

pub(crate) fn first_contact(
    tanks: &[Tank],
    from: Point,
    delta: Point,
    scale: f64,
    shot: Shot,
) -> Option<TankContact> {
    tanks
        .iter()
        .filter(|tank| tank.is_alive())
        .filter_map(|tank| {
            let victim = tank.id();
            let equipment = repulsion(tank, from, delta, scale);
            let skip_hull = victim == shot.owner
                && (tank.equipment.protects_owner()
                    || (shot.leaving_muzzle && tank.contains(from)));
            let hull = if shot.deadly && !skip_hull {
                tank.first_hit(from, delta)
            } else {
                None
            };
            match (hull, equipment) {
                (Some(time), Some((shield, normal))) if shield <= time => Some(TankContact {
                    time: shield,
                    victim,
                    normal: Some(normal),
                }),
                (Some(time), _) => Some(TankContact {
                    time,
                    victim,
                    normal: None,
                }),
                (None, Some((time, normal))) => Some(TankContact {
                    time,
                    victim,
                    normal: Some(normal),
                }),
                (None, None) => None,
            }
        })
        .min_by(|a, b| a.time.total_cmp(&b.time).then(a.victim.cmp(&b.victim)))
}

/// 每次碰墙从旧坐标检查两个轴的反向试探点。返回是否发生反射。
pub(crate) fn bounce_step(
    maze: &Maze,
    position: &mut Point,
    step: &mut Point,
) -> Option<(bool, bool)> {
    let next = position.offset(*step, 1.0);
    if !maze.hit_wall(next.x, next.y) && maze.first_wall_entry(*position, *step).is_none() {
        *position = next;
        return None;
    }

    let blocked = |delta: Point| {
        let next = position.offset(delta, 1.0);
        maze.hit_wall(next.x, next.y) || maze.first_wall_entry(*position, delta).is_some()
    };
    let x_inverted = blocked(Point::new(-step.x, step.y));
    let y_inverted = blocked(Point::new(step.x, -step.y));
    let (flip_x, flip_y) = match (x_inverted, y_inverted) {
        (true, false) => (false, true),
        (false, true) => (true, false),
        _ => (true, true),
    };
    if flip_x {
        step.x = -step.x;
    }
    if flip_y {
        step.y = -step.y;
    }
    if !blocked(*step) {
        *position = position.offset(*step, 1.0);
    }
    Some((flip_x, flip_y))
}

pub(crate) fn advance_bouncing(
    maze: &Maze,
    tanks: &mut [Tank],
    position: &mut Point,
    step: &mut Point,
    mut shot: Shot,
) -> Option<TankId> {
    let start = *position;
    let bounced = bounce_step(maze, position, step);
    let delta = position.offset(start, -1.0);
    shot.leaving_muzzle &= bounced.is_none();
    if let Some(contact) = first_contact(tanks, start, delta, maze.scale(), shot) {
        *position = start.offset(delta, contact.time);
        return contact.resolve(tanks, *position, step);
    }
    None
}

impl Bullet {
    pub const fn owner(&self) -> TankId {
        self.owner
    }
    pub const fn position(&self) -> Point {
        self.position
    }
    /// 每 tick 的世界坐标位移。
    pub const fn velocity(&self) -> Point {
        self.velocity
    }
    pub const fn ticks_left(&self) -> u32 {
        self.ticks_left
    }

    pub(crate) fn fire(tank: &Tank, maze: &Maze) -> Option<Self> {
        let speed = BULLET_SPEED * (maze.scale() / 50.0);
        Some(Self {
            owner: tank.id(),
            position: clear_muzzle(tank, maze)?,
            velocity: Point::new(0.0, 0.0).offset(tank.forward(), speed),
            ticks_left: BULLET_LIFETIME,
            deadly_delay: BULLET_DEADLY_DELAY,
        })
    }

    pub(crate) fn advance(&mut self, maze: &Maze, tanks: &mut [Tank]) -> BulletStep {
        let mut step = Point::new(
            self.velocity.x / BULLET_SUBSTEPS as f64,
            self.velocity.y / BULLET_SUBSTEPS as f64,
        );
        for _ in 0..BULLET_SUBSTEPS {
            if let Some(victim) = advance_bouncing(
                maze,
                tanks,
                &mut self.position,
                &mut step,
                Shot {
                    owner: self.owner,
                    deadly: self.deadly_delay == 0,
                    leaving_muzzle: self.ticks_left == BULLET_LIFETIME,
                },
            ) {
                return BulletStep::Hit(victim);
            }
        }
        self.velocity = Point::new(
            step.x * BULLET_SUBSTEPS as f64,
            step.y * BULLET_SUBSTEPS as f64,
        );
        self.deadly_delay = self.deadly_delay.saturating_sub(1);
        self.ticks_left -= 1;
        if self.ticks_left == 0 {
            BulletStep::Expired
        } else {
            BulletStep::Active
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, TankPose};

    #[test]
    fn muzzle_speed_substeps_delay_and_lifetime_match_the_specification() {
        assert_eq!(
            (BULLET_SUBSTEPS, BULLET_DEADLY_DELAY, MAX_LIVE_BULLETS),
            (7, 0, 5)
        );
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(Cell::new(0, 0)).unwrap();
        let tank = Tank::new(0, TankPose::new(center, 90.0), scale);
        let mut bullet = Bullet::fire(&tank, &maze).unwrap();
        let start = bullet.position();
        assert!((start.x - center.x - scale * 4.5 / 16.0).abs() < 1e-10);
        assert!((bullet.velocity().x - 4.5 * (scale / 50.0)).abs() < 1e-10);
        assert_eq!(bullet.ticks_left(), 250);
        assert!(matches!(bullet.advance(&maze, &mut []), BulletStep::Active));
        assert!((bullet.position().x - start.x - 4.5 * (scale / 50.0)).abs() < 1e-10);
        for _ in 1..249 {
            assert!(matches!(bullet.advance(&maze, &mut []), BulletStep::Active));
        }
        assert!(matches!(
            bullet.advance(&maze, &mut []),
            BulletStep::Expired
        ));
    }

    #[test]
    fn probes_reflect_one_axis_and_reverse_at_a_corner() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let edge = maze.wall_thickness() / 2.0;
        for (start, expected) in [
            (Point::new(edge + 1.0, 90.0), Point::new(2.0, -2.0)),
            (Point::new(90.0, edge + 1.0), Point::new(-2.0, 2.0)),
            (Point::new(edge + 1.0, edge + 1.0), Point::new(2.0, 2.0)),
        ] {
            let mut position = start;
            let mut step = Point::new(-2.0, -2.0);
            assert!(bounce_step(&maze, &mut position, &mut step).is_some());
            assert_eq!(step, expected);
            assert_eq!(position, start.offset(expected, 1.0));
        }
    }
}
