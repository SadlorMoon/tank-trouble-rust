//! Optional equipment and the geometry shared by projectile contacts.

use crate::math::{as1_weapon_direction, Aabb};
use crate::tank::SkidEffects;
use crate::{Hit, Maze, Point, Tank, TankId, MAX_TANKS};

pub const ELTOROCHARGETIME: u32 = 10;
pub const ELTORORUNTIME: u32 = 15;
pub const ELTOROSPEED: f64 = 8.0;
pub const ELTOROSIZE: f64 = 5.0;
/// 蛮牛车头反弹护盾半宽比例（覆盖整个车头与两侧前履带角）。
const ELTORO_FRONT_HALF_WIDTH_RATIO: f64 = 4.4 / 16.0;
/// 蛮牛车头反弹护盾中心前伸比例。
const ELTORO_FRONT_OFFSET_RATIO: f64 = 4.0 / 16.0;
/// 蛮牛车头反弹护盾厚度半径比例（按迷宫 scale 等比缩放）。
const ELTORO_SHIELD_RADIUS_RATIO: f64 = 0.14;
/// 蛮牛冲锋撞击敌方坦克的扫掠命中半径比例（约两车半宽之和）。
const ELTORO_RAM_RADIUS_RATIO: f64 = 0.38;
pub const ELTORO_MAX_IMPACTS: u32 = 5;
pub const SHIELDSIZE: f64 = 70.0;
pub const SHIELD_MAX_IMPACTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentKind {
    ElToro,
    Shield,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToroPhase {
    Ready,
    Charging { ticks_left: u32 },
    Running { ticks_left: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShieldImpact {
    /// Impact offset relative to the center of the moving shield.
    pub offset: Point,
    pub age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EquipmentSnapshot {
    ElToro {
        owner: TankId,
        phase: ToroPhase,
        horns: [Point; 2],
        radius: f64,
        impacts_left: u32,
    },
    Shield {
        owner: TankId,
        center: Point,
        radius: f64,
        impacts_left: usize,
        wave_phase: u32,
        impacts: [Option<ShieldImpact>; SHIELD_MAX_IMPACTS],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToroTrail {
    pub owner: TankId,
    pub corners: [Point; 4],
    pub age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ElToro {
    pub(crate) phase: ToroPhase,
    impacts: u32,
    horns: Option<[Point; 2]>,
    trail_edge: Option<[Point; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shield {
    size: f64,
    drawn_size: f64,
    target_size: f64,
    phase: u32,
    impacts: [Option<ShieldImpact>; SHIELD_MAX_IMPACTS],
}

impl Shield {
    fn world_radius(size: f64, scale: f64) -> f64 {
        size * (scale / 100.0)
    }

    fn impacts_left(self) -> usize {
        self.impacts
            .iter()
            .filter(|impact| impact.is_none())
            .count()
    }

    fn advance(&mut self) -> bool {
        self.drawn_size = self.size;
        self.phase = (self.phase + 1) % 42;
        for impact in self.impacts.iter_mut().flatten() {
            impact.age = impact.age.saturating_add(1);
        }
        if self.impacts_left() == 0 {
            self.target_size = 0.0;
        }
        self.size = if self.target_size == 0.0 {
            (self.size - 4.0).max(0.0)
        } else {
            self.size + (self.target_size - self.size).clamp(-2.0, 2.0)
        };
        self.size > 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Equipment {
    None,
    ElToro(ElToro),
    Shield(Shield),
}

impl Equipment {
    pub(crate) fn from_sim_shield(impacts_left: usize, phase: u32) -> Self {
        let left = impacts_left.min(SHIELD_MAX_IMPACTS);
        let used = SHIELD_MAX_IMPACTS.saturating_sub(left);
        let mut impacts = [None; SHIELD_MAX_IMPACTS];
        for slot in impacts.iter_mut().take(used) {
            *slot = Some(ShieldImpact {
                offset: Point::new(0.0, 0.0),
                age: 20,
            });
        }
        let target_size = if left == 0 { 0.0 } else { SHIELDSIZE };
        Self::Shield(Shield {
            size: SHIELDSIZE,
            drawn_size: SHIELDSIZE,
            target_size,
            phase: phase % 42,
            impacts,
        })
    }

    pub(crate) fn from_sim_toro(phase: ToroPhase, impacts_left: u32) -> Self {
        let impacts = ELTORO_MAX_IMPACTS.saturating_sub(impacts_left.min(ELTORO_MAX_IMPACTS));
        Self::ElToro(ElToro {
            phase,
            impacts,
            horns: None,
            trail_edge: None,
        })
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        match *self {
            Self::None => w.write_u8(0),
            Self::ElToro(ElToro {
                phase,
                impacts,
                horns,
                trail_edge,
            }) => {
                w.write_u8(1);
                match phase {
                    ToroPhase::Ready => {
                        w.write_u8(0);
                        w.write_u32(0);
                    }
                    ToroPhase::Charging { ticks_left } => {
                        w.write_u8(1);
                        w.write_u32(ticks_left);
                    }
                    ToroPhase::Running { ticks_left } => {
                        w.write_u8(2);
                        w.write_u32(ticks_left);
                    }
                }
                w.write_u32(impacts);
                w.write_bool(horns.is_some());
                if let Some([a, b]) = horns {
                    w.write_point(a);
                    w.write_point(b);
                }
                w.write_bool(trail_edge.is_some());
                if let Some([a, b]) = trail_edge {
                    w.write_point(a);
                    w.write_point(b);
                }
            }
            Self::Shield(Shield {
                size,
                drawn_size,
                target_size,
                phase,
                impacts,
            }) => {
                w.write_u8(2);
                w.write_f64(size);
                w.write_f64(drawn_size);
                w.write_f64(target_size);
                w.write_u32(phase);
                for imp in impacts {
                    w.write_bool(imp.is_some());
                    if let Some(ShieldImpact { offset, age }) = imp {
                        w.write_point(offset);
                        w.write_u32(age);
                    }
                }
            }
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        match r.read_u8()? {
            0 => Ok(Self::None),
            1 => {
                let ptag = r.read_u8()?;
                let ticks_left = r.read_u32()?;
                let phase = match ptag {
                    0 => ToroPhase::Ready,
                    1 => ToroPhase::Charging { ticks_left },
                    2 => ToroPhase::Running { ticks_left },
                    v => return Err(format!("未知蛮牛阶段: {v}")),
                };
                let impacts = r.read_u32()?;
                let horns = if r.read_bool()? {
                    Some([r.read_point()?, r.read_point()?])
                } else {
                    None
                };
                let trail_edge = if r.read_bool()? {
                    Some([r.read_point()?, r.read_point()?])
                } else {
                    None
                };
                Ok(Self::ElToro(ElToro {
                    phase,
                    impacts,
                    horns,
                    trail_edge,
                }))
            }
            2 => {
                let size = r.read_f64()?;
                let drawn_size = r.read_f64()?;
                let target_size = r.read_f64()?;
                let phase = r.read_u32()?;
                let mut impacts = [None; SHIELD_MAX_IMPACTS];
                for slot in &mut impacts {
                    if r.read_bool()? {
                        let offset = r.read_point()?;
                        let age = r.read_u32()?;
                        *slot = Some(ShieldImpact { offset, age });
                    }
                }
                Ok(Self::Shield(Shield {
                    size,
                    drawn_size,
                    target_size,
                    phase,
                    impacts,
                }))
            }
            v => Err(format!("未知装备编号: {v}")),
        }
    }

    pub(crate) fn new(kind: Option<EquipmentKind>) -> Self {
        match kind {
            None => Self::None,
            Some(EquipmentKind::ElToro) => Self::ElToro(ElToro {
                phase: ToroPhase::Ready,
                impacts: 0,
                horns: None,
                trail_edge: None,
            }),
            Some(EquipmentKind::Shield) => Self::Shield(Shield {
                size: 0.0,
                drawn_size: 0.0,
                target_size: SHIELDSIZE,
                phase: 0,
                impacts: [None; SHIELD_MAX_IMPACTS],
            }),
        }
    }

    pub(crate) fn kind(self) -> Option<EquipmentKind> {
        match self {
            Self::None => None,
            Self::ElToro(_) => Some(EquipmentKind::ElToro),
            Self::Shield(_) => Some(EquipmentKind::Shield),
        }
    }

    pub(crate) fn trigger(&mut self) -> bool {
        if let Self::ElToro(toro) = self {
            if toro.phase == ToroPhase::Ready {
                toro.phase = ToroPhase::Charging {
                    ticks_left: ELTOROCHARGETIME,
                };
                return true;
            }
        }
        false
    }

    pub(crate) fn protects_owner(self) -> bool {
        matches!(self, Self::ElToro(toro) if matches!(toro.phase, ToroPhase::Running { .. }))
    }

    pub(crate) fn advance_shield(&mut self, alive: bool) {
        if let Self::Shield(shield) = self {
            if !alive || !shield.advance() {
                *self = Self::None;
            }
        }
    }

    pub(crate) fn finish_tick(&mut self, alive: bool) {
        if !alive {
            *self = Self::None;
        }
    }

    #[cfg(test)]
    pub(crate) fn shield_impacts_left(self) -> usize {
        match self {
            Self::Shield(shield) => shield.impacts_left(),
            _ => 0,
        }
    }

    pub(crate) fn view(self, tank: &Tank, scale: f64) -> Option<EquipmentSnapshot> {
        let owner = tank.id();
        match self {
            Self::None => None,
            Self::ElToro(toro) => Some(EquipmentSnapshot::ElToro {
                owner,
                phase: toro.phase,
                horns: toro.horns.unwrap_or_else(|| horns(tank, scale)),
                radius: toro_shield_radius(scale),
                impacts_left: ELTORO_MAX_IMPACTS.saturating_sub(toro.impacts),
            }),
            Self::Shield(shield) => Some(EquipmentSnapshot::Shield {
                owner,
                center: tank.pose().position,
                radius: Shield::world_radius(shield.size, scale),
                impacts_left: shield.impacts_left(),
                wave_phase: shield.phase,
                impacts: shield.impacts,
            }),
        }
    }
}

#[inline]
fn toro_shield_radius(scale: f64) -> f64 {
    (scale * ELTORO_SHIELD_RADIUS_RATIO).max(ELTOROSIZE)
}

fn horns(tank: &Tank, scale: f64) -> [Point; 2] {
    let forward = as1_weapon_direction(tank.weapon_rotation());
    let side = Point::new(-forward.y, forward.x);
    let front = tank.pose().position.offset(forward, scale * 4.5 / 16.0);
    [-1.0, 1.0].map(|sign| front.offset(side, sign * scale * 3.0 / 16.0))
}

fn toro_front_bar(tank: &Tank, scale: f64) -> (Point, Point, Point, f64) {
    let forward = as1_weapon_direction(tank.weapon_rotation());
    let side = Point::new(-forward.y, forward.x);
    let front = tank
        .pose()
        .position
        .offset(forward, scale * ELTORO_FRONT_OFFSET_RATIO);
    let half_width = scale * ELTORO_FRONT_HALF_WIDTH_RATIO;
    (front, forward, side, half_width)
}

fn closest_point_on_segment(a: Point, b: Point, p: Point) -> Point {
    let ab = b.offset(a, -1.0);
    let len_sq = ab.dot(ab);
    if len_sq <= f64::EPSILON {
        return a;
    }
    let t = (p.offset(a, -1.0).dot(ab) / len_sq).clamp(0.0, 1.0);
    a.offset(ab, t)
}

pub(crate) fn advance_toros(
    maze: &Maze,
    tanks: &mut [Tank],
    smooth: bool,
    trails: &mut Vec<ToroTrail>,
    hits: &mut Vec<Hit>,
    effects: &mut SkidEffects<'_>,
    custom_teams: Option<&[u8; MAX_TANKS]>,
) {
    trails.retain_mut(|trail| {
        trail.age += 1;
        trail.age < 4
    });
    let tank_count = tanks.len();
    let scale = maze.scale();
    let ram_radius_sq = (scale * ELTORO_RAM_RADIUS_RATIO).powi(2);
    let walls = maze.drawn_walls();

    for owner in 0..tank_count {
        let Equipment::ElToro(mut toro) = tanks[owner].equipment else {
            continue;
        };
        if !tanks[owner].is_alive() || toro.impacts >= ELTORO_MAX_IMPACTS {
            tanks[owner].equipment = Equipment::None;
            continue;
        }
        let start = horns(&tanks[owner], scale);
        toro.horns = Some(start);
        let run_left = match toro.phase {
            ToroPhase::Charging { ticks_left: 1 } => ELTORORUNTIME,
            ToroPhase::Charging { ticks_left } => {
                toro.phase = ToroPhase::Charging {
                    ticks_left: ticks_left - 1,
                };
                0
            }
            ToroPhase::Running { ticks_left } => ticks_left,
            ToroPhase::Ready => 0,
        };
        if run_left == 0 {
            tanks[owner].equipment = Equipment::ElToro(toro);
            continue;
        }
        let prev_pos = tanks[owner].pose().position;
        let forward = as1_weapon_direction(tanks[owner].weapon_rotation());
        let clear = tanks[owner].advance_charge(maze, smooth, ELTOROSPEED, effects);
        tanks[owner].toro_visuals.wall_crash = !clear;
        let new_pos = tanks[owner].pose().position;
        let ram_tip_end = new_pos.offset(forward, scale * 4.5 / 16.0);

        // 蛮牛冲锋扫掠撞击：撞毁路径上的非己方/非同队敌车，并做墙体遮挡校验防隔墙杀。
        for victim in 0..tank_count {
            if victim == owner || !tanks[victim].is_alive() {
                continue;
            }
            if custom_teams.is_some_and(|teams| teams[owner] == teams[victim]) {
                continue;
            }
            let vpos = tanks[victim].pose().position;
            let closest = closest_point_on_segment(prev_pos, ram_tip_end, vpos);
            let diff = vpos.offset(closest, -1.0);
            if diff.dot(diff) <= ram_radius_sq && walls.first_entry(closest, diff).is_none() {
                tanks[victim].alive = false;
                hits.push(Hit { owner, victim });
            }
        }

        toro.phase = ToroPhase::Running {
            ticks_left: run_left - 1,
        };
        let end_horns = horns(&tanks[owner], scale);
        toro.horns = Some(end_horns);
        let trail_edge = start.map(|p| p.offset(forward, -scale * 5.5 / 16.0));
        let [start_left, start_right] = toro.trail_edge.unwrap_or(trail_edge);
        let [end_left, end_right] = trail_edge;
        toro.trail_edge = Some(trail_edge);
        tanks[owner].equipment = if clear && run_left > 1 {
            Equipment::ElToro(toro)
        } else {
            Equipment::None
        };
        trails.push(ToroTrail {
            owner,
            corners: [start_left, end_left, end_right, start_right],
            age: 0,
        });
    }
}

fn circle_entry(from: Point, delta: Point, radius: f64) -> Option<f64> {
    let distance = from.dot(from) - radius * radius;
    let approach = from.dot(delta);
    if distance <= 0.0 {
        return Some(0.0);
    }
    let speed = delta.dot(delta);
    let discriminant = approach * approach - speed * distance;
    if approach >= 0.0 || discriminant < 0.0 {
        return None;
    }
    let time = distance / (-approach + crate::det_math::sqrt(discriminant));
    (time <= 1.0).then_some(time)
}

fn capsule_entry(from: Point, delta: Point, half_width: f64, radius: f64) -> Option<f64> {
    let strip = Aabb::new(
        Point::new(-half_width, -radius),
        Point::new(half_width, radius),
    );
    [
        strip
            .segment_entry(from, delta)
            .map(|entry| entry.time.max(0.0)),
        circle_entry(Point::new(from.x - half_width, from.y), delta, radius),
        circle_entry(Point::new(from.x + half_width, from.y), delta, radius),
    ]
    .into_iter()
    .flatten()
    .min_by(f64::total_cmp)
}

/// Finds the first incoming contact and the normal used to reflect its velocity.
pub(crate) fn repulsion(
    tank: &Tank,
    from: Point,
    delta: Point,
    scale: f64,
) -> Option<(f64, Point)> {
    let center = tank.pose().position;
    match tank.equipment {
        Equipment::Shield(shield) if shield.drawn_size > 0.0 && shield.target_size > 0.0 => {
            let offset = from.offset(center, -1.0);
            let radius = Shield::world_radius(shield.drawn_size, scale);
            let time = capsule_entry(Point::new(offset.x - 0.5, offset.y), delta, 0.5, radius)?;
            let normal = offset.offset(delta, time);
            (normal.dot(delta) < 0.0).then_some((time, normal))
        }
        Equipment::ElToro(_) => {
            let (front, forward, side, half_width) = toro_front_bar(tank, scale);
            let shield_radius = toro_shield_radius(scale);
            let offset = from.offset(front, -1.0);
            let local = Point::new(offset.dot(side), offset.dot(forward));
            let travel = Point::new(delta.dot(side), delta.dot(forward));
            let time = capsule_entry(local, travel, half_width, shield_radius)?;
            let a = front.offset(side, -half_width);
            let b = front.offset(side, half_width);
            let inside = crate::math::squared_distance_to_line(a, b, from) < shield_radius.powi(2);
            (forward.dot(delta) < 0.0 && (time > 0.0 || inside)).then_some((time, forward))
        }
        _ => None,
    }
}

pub(crate) fn record_repulsion(tank: &mut Tank, point: Point) -> bool {
    let center = tank.pose().position;
    match &mut tank.equipment {
        Equipment::Shield(shield) => {
            // 同帧的后续弹体仍按 targetSize 判定，下一次护盾更新才归零。
            shield.target_size -= 10.0;
            if let Some(slot) = shield.impacts.iter_mut().find(|impact| impact.is_none()) {
                *slot = Some(ShieldImpact {
                    offset: point.offset(center, -1.0),
                    age: 0,
                });
            }
            true
        }
        Equipment::ElToro(toro) => {
            toro.impacts += 1;
            false
        }
        Equipment::None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bullet::{first_contact, Shot, BULLET_MUZZLE_OFFSET};
    use crate::{Bullet, Cell, TankPose};

    #[test]
    fn shield_samples_the_collision_radius_before_shrinking_after_one_impact() {
        let scale = 80.0;
        let center = Point::new(200.0, 200.0);
        let mut tank = Tank::new(0, TankPose::new(center, 90.0), scale);
        tank.equipment = Equipment::new(Some(EquipmentKind::Shield));
        for _ in 0..36 {
            tank.equipment.advance_shield(true);
        }
        let from = center.offset(Point::new(0.0, 1.0), 55.0);
        let incoming = Point::new(0.0, -1.0);
        assert_eq!(repulsion(&tank, from, incoming, scale).unwrap().0, 0.0);
        record_repulsion(&mut tank, from);
        tank.equipment.advance_shield(true);
        let Some(EquipmentSnapshot::Shield {
            radius,
            impacts_left,
            ..
        }) = tank.equipment.view(&tank, scale)
        else {
            panic!("shield must remain after one impact");
        };
        assert_eq!(impacts_left, 1);
        assert!((radius - 54.4).abs() < 1e-9);
        assert_eq!(repulsion(&tank, from, incoming, scale).unwrap().0, 0.0);
        tank.equipment.advance_shield(true);
        let entry = repulsion(&tank, from, incoming, scale).unwrap().0;
        assert!((entry - 0.6).abs() < 1e-9);
        for _ in 0..10 {
            tank.equipment.advance_shield(true);
        }
        assert!(matches!(tank.equipment.view(&tank, scale),
            Some(EquipmentSnapshot::Shield { radius, .. }) if radius == 48.0));
    }

    #[test]
    fn shield_finishes_same_tick_reflections_before_the_next_frame_shrinks_it() {
        let maze = Maze::from_passages(8, 8, &[(Cell::new(3, 3), Cell::new(4, 3))]).unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(Cell::new(3, 3)).unwrap();
        let mut tanks = [Tank::new(0, TankPose::new(center, 90.0), scale)];
        let tank = &mut tanks[0];
        tank.equipment = Equipment::new(Some(EquipmentKind::Shield));
        for tick in 1..=300 {
            tank.equipment.advance_shield(true);
            let Some(EquipmentSnapshot::Shield { radius, .. }) = tank.equipment.view(tank, scale)
            else {
                panic!("shield must persist until struck");
            };
            assert!((radius - f64::from(tick.min(35)) * scale / 50.0).abs() < 1e-9);
        }
        let shooter = Tank::new(
            1,
            TankPose::new(
                center.offset(
                    Point::new(1.0, 0.0),
                    (0.7 + BULLET_MUZZLE_OFFSET + 0.03) * scale + 1.0,
                ),
                270.0,
            ),
            scale,
        );
        let mut hits = Vec::new();
        let mut events = Vec::new();
        for left in [1, 0] {
            let mut shot = Bullet::fire(&shooter, &maze);
            assert!(shot.advance(&maze, &mut tanks, &mut hits, &mut events, None));
            assert!(shot.velocity().x > 0.0);
            let shield = tanks[0].equipment.view(&tanks[0], scale).unwrap();
            assert!(
                matches!(shield, EquipmentSnapshot::Shield { impacts_left, impacts, .. }
                if impacts_left == left && impacts[0].unwrap().offset.x > 0.0)
            );
        }
        let tank = &tanks[0];
        let Equipment::Shield(shield) = tank.equipment else {
            unreachable!();
        };
        assert_eq!(shield.size, 70.0);
        assert_eq!(shield.target_size, 50.0);
        let mut third = Bullet::fire(&shooter, &maze);
        assert!(third.advance(&maze, &mut tanks, &mut hits, &mut events, None));
        assert!(hits.is_empty());
        assert!(third.velocity().x > 0.0);
        for elapsed in 1..=17 {
            let tank = &mut tanks[0];
            tank.equipment.advance_shield(true);
            let Equipment::Shield(shield) = tank.equipment else {
                unreachable!();
            };
            assert_eq!(shield.target_size, 0.0);
            assert_eq!(shield.drawn_size, 70.0 - 4.0 * f64::from(elapsed - 1));
            assert!(matches!(tank.equipment.view(tank, scale),
                Some(EquipmentSnapshot::Shield { radius, impacts_left: 0, .. })
                if (radius - (70.0 - 4.0 * f64::from(elapsed)) * scale / 100.0).abs() < 1e-9));
        }
        let mut after_shrink = Bullet::fire(&shooter, &maze);
        assert!((0..10).any(|_| !after_shrink.advance(&maze, &mut tanks, &mut hits, &mut events, None)));
        assert_eq!(
            hits,
            [Hit {
                owner: 1,
                victim: 0
            }]
        );
        tanks[0].equipment.advance_shield(true);
        assert_eq!(tanks[0].equipment(), None);
    }

    #[test]
    fn toro_blocks_incoming_horn_contacts_and_ignores_self_damage_while_running() {
        let scale = 50.0;
        let center = Point::new(100.0, 100.0);
        let mut tanks = [Tank::new(0, TankPose::new(center, 90.0), scale)];
        let self_shot = Shot {
            owner: 0,
            deadly: true,
            leaving_muzzle: false,
        };
        let incoming = Point::new(1.0, 0.0);
        assert!(first_contact(&tanks, center, incoming, scale, self_shot).is_some());
        tanks[0].equipment = Equipment::ElToro(ElToro {
            phase: ToroPhase::Running { ticks_left: 10 },
            impacts: 0,
            horns: None,
            trail_edge: None,
        });
        assert!(first_contact(&tanks, center, incoming, scale, self_shot).is_none());

        let external = Shot {
            owner: 1,
            ..self_shot
        };
        let start = center.offset(Point::new(1.0, 0.0), 25.0);
        let mut events = Vec::new();
        for left in (0..ELTORO_MAX_IMPACTS).rev() {
            let mut step = Point::new(-20.0, 3.0);
            let contact = first_contact(&tanks, start, step, scale, external).unwrap();
            let point = start.offset(step, contact.time);
            assert_eq!(contact.resolve(&mut tanks, point, &mut step, &mut events), None);
            assert!((step.x - 20.0).abs() < 1e-9 && (step.y - 3.0).abs() < 1e-9);
            assert!(matches!(tanks[0].equipment.view(&tanks[0], scale),
                Some(EquipmentSnapshot::ElToro { impacts_left, .. }) if impacts_left == left));
        }
        assert_eq!(tanks[0].equipment(), Some(EquipmentKind::ElToro));
    }

    #[test]
    fn toro_charge_stops_at_wall_without_snapping_back_to_start() {
        use crate::{Battle, BattleSettings, TankInput};
        let maze = Maze::from_passages(
            4,
            1,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
            ],
        )
        .unwrap();
        let scale = maze.scale();
        let start = maze.cell_center(Cell::new(0, 0)).unwrap();
        let far_enemy = maze.cell_center(Cell::new(3, 0)).unwrap();
        let mut battle = Battle::new(
            maze,
            BattleSettings::default(),
            &[TankPose::new(start, 90.0), TankPose::new(far_enemy, 270.0)],
        )
        .unwrap();
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        // Trigger charge (10 ticks) + run into the right wall (15 ticks)
        battle.step(&[fire, idle]).unwrap();
        let mut max_x = start.x;
        for _ in 0..25 {
            battle.step(&[idle, idle]).unwrap();
            let x = battle.tanks()[0].pose().position.x;
            assert!(
                x + 1e-6 >= max_x - scale * 0.35,
                "El Toro snapped back during charge: x={x}, prev_max_x={max_x}, start_x={}",
                start.x
            );
            if x > max_x {
                max_x = x;
            }
        }
        let final_x = battle.tanks()[0].pose().position.x;
        assert!(
            final_x > start.x + scale * 1.5,
            "El Toro must remain forward near the wall, got final_x={final_x} vs start_x={}",
            start.x
        );
    }

    #[test]
    fn toro_charge_rams_enemy_and_respects_teams_and_walls() {
        use crate::{Battle, BattleSettings, KillWeapon, SimEvent, TankInput};
        // 1. Open corridor: P0 rams and destroys P1
        let maze = Maze::from_passages(
            4,
            1,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
            ],
        )
        .unwrap();
        let p0 = maze.cell_center(Cell::new(0, 0)).unwrap();
        let p1 = maze.cell_center(Cell::new(1, 0)).unwrap();
        let mut battle = Battle::new(
            maze.clone(),
            BattleSettings::default(),
            &[TankPose::new(p0, 90.0), TankPose::new(p1, 270.0)],
        )
        .unwrap();
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        battle.step(&[fire, idle]).unwrap();
        let mut toro_killed = false;
        for _ in 0..25 {
            battle.step(&[idle, idle]).unwrap();
            if battle.last_events().iter().any(|ev| {
                matches!(
                    ev,
                    SimEvent::Kill {
                        owner: 0,
                        victim: 1,
                        weapon: KillWeapon::ElToro
                    }
                )
            }) {
                toro_killed = true;
                break;
            }
        }
        assert!(toro_killed, "El Toro charge must ram and kill enemy tank");
        assert!(!battle.tanks()[1].is_alive());
        assert!(battle.tanks()[0].is_alive());

        // 2. Full friendly fire: El Toro charge also rams teammates (team mode only governs win/round settlement)
        let p2 = maze.cell_center(Cell::new(3, 0)).unwrap();
        let mut team_battle = Battle::new(
            maze,
            BattleSettings::default(),
            &[
                TankPose::new(p0, 90.0),
                TankPose::new(p1, 270.0),
                TankPose::new(p2, 270.0),
            ],
        )
        .unwrap();
        team_battle.set_custom_teams(&[0, 0, 1]).unwrap();
        assert!(team_battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        team_battle.step(&[fire, idle, idle]).unwrap();
        for _ in 0..25 {
            team_battle.step(&[idle, idle, idle]).unwrap();
        }
        assert!(
            !team_battle.tanks()[1].is_alive(),
            "Full friendly fire: El Toro ram must also destroy a teammate in its path"
        );

        // 3. Wall between cells blocks ram kill
        let walled = Maze::from_passages(2, 1, &[]).unwrap();
        let wa = walled.cell_center(Cell::new(0, 0)).unwrap();
        let wb = walled.cell_center(Cell::new(1, 0)).unwrap();
        let mut wall_battle = Battle::new(
            walled,
            BattleSettings::default(),
            &[TankPose::new(wa, 90.0), TankPose::new(wb, 270.0)],
        )
        .unwrap();
        assert!(wall_battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        wall_battle.step(&[fire, idle]).unwrap();
        for _ in 0..25 {
            wall_battle.step(&[idle, idle]).unwrap();
        }
        assert!(
            wall_battle.tanks()[1].is_alive(),
            "El Toro must not ram-kill through a maze wall"
        );
    }

    #[test]
    fn toro_wide_front_shield_deflects_corner_bullets_across_entire_front_hull() {
        let maze = Maze::from_passages(
            4,
            4,
            &[
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(1, 1), Cell::new(1, 2)),
                (Cell::new(2, 1), Cell::new(2, 2)),
            ],
        )
        .unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(Cell::new(1, 1)).unwrap();
        // Tank faces right (90 deg); test bullets aimed straight at upper and lower front hull corners!
        let corner_y = scale * 0.20; // beyond hull half-width 0.168*scale
        for sign in [-1.0, 0.0, 1.0] {
            let mut tanks = [
                Tank::new(0, TankPose::new(center, 90.0), scale),
                Tank::new(
                    1,
                    TankPose::new(
                        Point::new(center.x + scale * 0.9, center.y + sign * corner_y),
                        270.0,
                    ),
                    scale,
                ),
            ];
            tanks[0].equipment = Equipment::new(Some(EquipmentKind::ElToro));
            let mut shot = Bullet::fire(&tanks[1], &maze);
            let mut hits = Vec::new();
            let mut events = Vec::new();
            let mut deflected = false;
            for _ in 0..12 {
                let alive = shot.advance(&maze, &mut tanks, &mut hits, &mut events, None);
                assert!(alive, "corner bullet (sign={sign}) should be deflected, not kill");
                assert!(hits.is_empty());
                if shot.velocity().x > 0.0 {
                    deflected = true;
                    break;
                }
            }
            assert!(
                deflected,
                "wide front horn shield must deflect corner bullet (sign={sign})"
            );
        }
    }
}
