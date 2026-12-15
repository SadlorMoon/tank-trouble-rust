//! 普通弹和各类飞行物共用的炮口、命中与反弹几何。

use crate::battle::SimEvent;
use crate::config::MAX_TANKS;
use crate::equipment::{record_repulsion, repulsion};
use crate::math::Point;
use crate::maze::{Maze, WallHitQuery};
use crate::tank::{Tank, TankId};
use crate::Hit;

pub const BULLET_MUZZLE_OFFSET: f64 = 4.5 / 16.0;
pub const BULLET_SPEED: f64 = 4.5;
pub const BULLET_LIFETIME: u32 = 250;
pub const BULLET_SUBSTEPS: usize = 7;
pub const BULLET_DEADLY_DELAY: u32 = 0;
pub const DEFAULT_LIVE_BULLETS: usize = 5;
pub const MAX_LIVE_BULLETS: usize = 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Bullet {
    owner: TankId,
    position: Point,
    step: Point,
    ticks_left: u32,
    deadly_delay: u32,
}

pub(crate) fn muzzle(tank: &Tank, scale: f64) -> Point {
    tank.pose()
        .position
        .offset(tank.forward(), scale * BULLET_MUZZLE_OFFSET)
}

#[cfg(test)]
pub(crate) fn clear_muzzle(tank: &Tank, maze: &Maze) -> Option<Point> {
    let center = tank.pose().position;
    let position = muzzle(tank, maze.scale());
    let walls = maze.drawn_walls();
    (!walls.hit_wall(position.x, position.y)
        && walls
            .first_entry(center, position.offset(center, -1.0))
            .is_none())
    .then_some(position)
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub(crate) owner: TankId,
    pub(crate) deadly: bool,
    pub(crate) leaving_muzzle: bool,
}

#[cfg(test)]
pub(crate) struct TankContact {
    pub(crate) time: f64,
    pub(crate) victim: TankId,
    pub(crate) normal: Option<Point>,
}

#[cfg(test)]
impl TankContact {
    pub(crate) fn resolve(
        self,
        tanks: &mut [Tank],
        point: Point,
        step: &mut Point,
        events: &mut Vec<SimEvent>,
    ) -> Option<TankId> {
        if let Some(normal) = self.normal {
            *step = reflect(*step, normal);
            if record_repulsion(&mut tanks[self.victim], point) {
                events.push(SimEvent::ShieldHit {
                    shooter: self.victim,
                    owner: self.victim,
                    position: point,
                });
            }
            None
        } else {
            Some(self.victim)
        }
    }
}

pub(crate) fn reflect(vector: Point, normal: Point) -> Point {
    vector.offset(normal, -2.0 * vector.dot(normal) / normal.dot(normal))
}

#[cfg(test)]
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
            let equipment = if tank.equipment().is_some() {
                repulsion(tank, from, delta, scale)
            } else {
                None
            };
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
    let previous = *position;
    let zero_width = maze.wall_thickness() == 0.0;
    let walls = maze.drawn_walls();
    let blocked = |delta: Point| {
        let next = previous.offset(delta, 1.0);
        walls.hit_wall(next.x, next.y)
            || (zero_width && walls.first_entry(previous, delta).is_some())
    };
    if !blocked(*step) {
        *position = previous.offset(*step, 1.0);
        return None;
    }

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
    if !zero_width || !blocked(*step) {
        *position = previous.offset(*step, 1.0);
    }
    Some((flip_x, flip_y))
}

pub(crate) fn hit_tanks_at(
    tanks: &mut [Tank],
    hits: &mut Vec<Hit>,
    owner: TankId,
    position: Point,
    custom_teams: Option<&[u8; MAX_TANKS]>,
    can_hit: impl Fn(&Tank) -> bool,
) -> bool {
    let before = hits.len();
    let tank_count = tanks.len();
    for tank in tanks.iter_mut().filter(|tank| tank.is_alive()) {
        if !crate::battle::same_team(custom_teams, tank_count, owner, tank.id())
            && can_hit(tank)
            && tank.contains(position)
        {
            tank.alive = false;
            hits.push(Hit {
                owner,
                victim: tank.id(),
            });
        }
    }
    hits.len() != before
}

impl Bullet {
    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            owner,
            position,
            step,
            ticks_left,
            deadly_delay,
        } = self;
        w.write_u8(*owner as u8);
        w.write_point(*position);
        w.write_point(*step);
        w.write_u32(*ticks_left);
        w.write_u32(*deadly_delay);
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        Ok(Self {
            owner: usize::from(r.read_u8()?),
            position: r.read_point()?,
            step: r.read_point()?,
            ticks_left: r.read_positive_ticks()?,
            deadly_delay: r.read_u32()?,
        })
    }

    pub const fn owner(&self) -> TankId {
        self.owner
    }
    pub const fn position(&self) -> Point {
        self.position
    }
    /// 每 tick 的世界坐标位移。
    pub const fn velocity(&self) -> Point {
        Point::new(
            self.step.x * BULLET_SUBSTEPS as f64,
            self.step.y * BULLET_SUBSTEPS as f64,
        )
    }
    pub const fn ticks_left(&self) -> u32 {
        self.ticks_left
    }

    pub(crate) fn from_sim(owner: TankId, position: Point, velocity: Point, ticks_left: u32) -> Self {
        let clamped_ticks = ticks_left.clamp(1, BULLET_LIFETIME);
        let elapsed = BULLET_LIFETIME.saturating_sub(clamped_ticks);
        Self {
            owner,
            position,
            step: Point::new(
                velocity.x / BULLET_SUBSTEPS as f64,
                velocity.y / BULLET_SUBSTEPS as f64,
            ),
            ticks_left: clamped_ticks,
            deadly_delay: BULLET_DEADLY_DELAY.saturating_sub(elapsed),
        }
    }

    pub(crate) fn fire(tank: &Tank, maze: &Maze) -> Self {
        let scale = maze.scale();
        let step_size = BULLET_SPEED / BULLET_SUBSTEPS as f64 * (scale / 50.0);
        Self {
            owner: tank.id(),
            position: muzzle(tank, scale),
            step: Point::new(0.0, 0.0).offset(tank.forward(), step_size),
            ticks_left: BULLET_LIFETIME,
            deadly_delay: BULLET_DEADLY_DELAY,
        }
    }

    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        events: &mut Vec<SimEvent>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
        self.advance_traced(maze, tanks, hits, events, custom_teams, |_, _| {})
    }

    /// `advance`, also reporting each turn: the point before a wall bounce step
    /// (`true`), and the point where equipment turned the bullet (`false`). The SDK
    /// bullet preview uses it, so the preview and the game run the same code.
    pub(crate) fn advance_traced(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        events: &mut Vec<SimEvent>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
        mut turned: impl FnMut(Point, bool),
    ) -> bool {
        let mut leaving_muzzle = self.ticks_left == BULLET_LIFETIME;
        let mut bounce_pos: Option<Point> = None;
        for _ in 0..BULLET_SUBSTEPS {
            let before = self.position;
            let bounced = bounce_step(maze, &mut self.position, &mut self.step).is_some();
            if bounced {
                turned(before, true);
                bounce_pos.get_or_insert(self.position);
            }
            leaving_muzzle &= !bounced;
            for tank in tanks.iter_mut().filter(|tank| tank.is_alive() && tank.equipment().is_some()) {
                // A time of zero means the current point is already in the equipment's shape.
                if let Some((_, normal)) = repulsion(tank, self.position, self.step, maze.scale())
                    .filter(|(time, _)| *time == 0.0)
                {
                    self.step = reflect(self.step, normal);
                    turned(self.position, false);
                    if tank.equipment() == Some(crate::EquipmentKind::ElToro) {
                        tank.toro_visuals.hits.push((self.position, self.step));
                    }
                    if record_repulsion(tank, self.position) {
                        events.push(SimEvent::ShieldHit {
                            shooter:self.owner,
                            owner: tank.id(),
                            position: self.position,
                        });
                    }
                    leaving_muzzle = false;
                }
            }
        }
        if let Some(position) = bounce_pos {
            events.push(SimEvent::BulletBounced {
                owner: self.owner,
                position,
            });
        }
        // 最后一个子步可同时命中重叠的坦克，弹体只移除一次。
        let hit = self.deadly_delay == 0
            && hit_tanks_at(tanks, hits, self.owner, self.position, custom_teams, |tank| {
                tank.id() != self.owner || !(leaving_muzzle || tank.equipment.protects_owner())
            });
        self.deadly_delay = self.deadly_delay.saturating_sub(1);
        self.ticks_left = self.ticks_left.saturating_sub(1);
        if !hit && self.ticks_left == 0 {
            events.push(SimEvent::BulletExpired {
                owner: self.owner,
                position: self.position,
            });
        }
        !hit && self.ticks_left > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, TankPose};

    #[test]
    fn muzzle_speed_substeps_delay_and_lifetime_match_the_specification() {
        assert_eq!(
            (
                BULLET_SUBSTEPS,
                BULLET_DEADLY_DELAY,
                DEFAULT_LIVE_BULLETS,
                MAX_LIVE_BULLETS
            ),
            (7, 0, 5, 10)
        );
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(Cell::new(0, 0)).unwrap();
        let tank = Tank::new(0, TankPose::new(center, 90.0), scale);
        let mut bullet = Bullet::fire(&tank, &maze);
        let mut hits = Vec::new();
        let mut events = Vec::new();
        let start = bullet.position();
        assert!((start.x - center.x - scale * 4.5 / 16.0).abs() < 1e-10);
        assert!((bullet.velocity().x - 4.5 * (scale / 50.0)).abs() < 1e-10);
        assert_eq!(bullet.ticks_left(), 250);
        assert!(bullet.advance(&maze, &mut [tank], &mut hits, &mut events, None));
        assert!((bullet.position().x - start.x - 4.5 * (scale / 50.0)).abs() < 1e-10);
        for _ in 1..249 {
            assert!(bullet.advance(&maze, &mut [], &mut hits, &mut events, None));
        }
        assert!(!bullet.advance(&maze, &mut [], &mut hits, &mut events, None));
        assert!(hits.is_empty());
        assert_eq!(bullet.ticks_left(), 0);
        assert!(matches!(
            events.last(),
            Some(SimEvent::BulletExpired { owner: 0, .. })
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

    #[test]
    fn thick_wall_bounces_check_the_endpoint_even_when_the_segment_clips_a_corner() {
        let maze = Maze::from_passages(
            2,
            2,
            &[
                (Cell::new(0, 0), Cell::new(0, 1)),
                (Cell::new(1, 0), Cell::new(1, 1)),
                (Cell::new(0, 1), Cell::new(1, 1)),
            ],
        )
        .unwrap();
        let scale = maze.scale();
        let half = maze.wall_thickness() / 2.0;
        let mut position = Point::new(scale - half - 1.0, scale + half - 3.0);
        let mut step = Point::new(3.0, 4.0);
        let end = position.offset(step, 1.0);
        assert!(maze.wall_entry_fraction(position, end).is_some());
        assert_eq!(bounce_step(&maze, &mut position, &mut step), None);
        assert_eq!(position, end);
    }

    #[test]
    fn a_zero_width_wall_reflects_a_step_across_its_centerline() {
        let maze = Maze::from_passages(64, 1, &[]).unwrap();
        assert_eq!(maze.wall_thickness(), 0.0);
        let scale = maze.scale();
        let start = Point::new(31.99 * scale, 0.50 * scale);
        let mut position = start;
        let mut step = Point::new(0.02 * scale, 0.0);
        let end = start.offset(step, 1.0);
        assert!(!maze.hit_wall(end.x, end.y));
        assert_eq!(
            bounce_step(&maze, &mut position, &mut step),
            Some((true, false))
        );
        assert_eq!(step, Point::new(-0.02 * scale, 0.0));
        assert_eq!(position, start.offset(step, 1.0));
    }

    #[test]
    fn tank_hits_are_sampled_after_the_last_substep() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(Cell::new(0, 0)).unwrap();
        let target = Tank::new(0, TankPose::new(center, 0.0), scale);
        let shooter = Tank::new(1, TankPose::new(center, 90.0), scale);
        let mut tanks = [target];
        let mut shot = Bullet::fire(&shooter, &maze);
        let y = center.y - 0.3015 * scale;
        shot.position = Point::new(center.x - 0.045 * scale, y);
        let mut direct_hit = shot.clone();
        direct_hit.position.x -= 0.015 * scale;
        assert!(!tanks[0].contains(shot.position));
        assert!(tanks[0].contains(Point::new(center.x, y)));
        let mut hits = Vec::new();
        let mut events = Vec::new();
        assert!(shot.advance(&maze, &mut tanks, &mut hits, &mut events, None));
        assert!(hits.is_empty());
        assert!(!tanks[0].contains(shot.position));
        assert!(!direct_hit.advance(&maze, &mut tanks, &mut hits, &mut events, None));
        assert_eq!(
            hits,
            [Hit {
                owner: 1,
                victim: 0
            }]
        );
    }
}
