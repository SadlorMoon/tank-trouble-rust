//! Optional equipment and the geometry shared by projectile contacts.

use crate::math::{as1_weapon_direction, Aabb};
use crate::tank::SkidEffects;
use crate::{Hit, Maze, Point, Tank, TankId};

pub const ELTOROCHARGETIME: u32 = 10;
pub const ELTORORUNTIME: u32 = 15;
pub const ELTOROSPEED: f64 = 8.0;
pub const ELTOROSIZE: f64 = 5.0;
pub const ELTORO_MAX_IMPACTS: u32 = 5;
pub const SHIELDSIZE: f64 = 70.0;
pub const SHIELD_MAX_IMPACTS: usize = 2;
pub const ELECTRO_SHIELD_RADIUS_FACTOR: f64 = 0.82;
pub const ELECTRO_SHIELD_MAX_CHARGES: u8 = 3;
pub const ELECTRO_SHIELD_DURATION_TICKS: u32 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentKind {
    ElToro,
    Shield,
    ElectroShield,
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
    ElectroShield {
        owner: TankId,
        center: Point,
        radius: f64,
        charges_left: u8,
        ticks_left: u32,
        pulse_phase: u32,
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
pub(crate) struct ElectroShield {
    charges_left: u8,
    ticks_left: u32,
    pulse_phase: u32,
}

impl ElectroShield {
    fn world_radius(scale: f64) -> f64 {
        ELECTRO_SHIELD_RADIUS_FACTOR * scale
    }

    fn advance(&mut self) -> bool {
        self.pulse_phase = (self.pulse_phase + 1) % 30;
        self.ticks_left = self.ticks_left.saturating_sub(1);
        self.charges_left > 0 && self.ticks_left > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Equipment {
    None,
    ElToro(ElToro),
    Shield(Shield),
    ElectroShield(ElectroShield),
}

impl Equipment {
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
            Self::ElectroShield(ElectroShield {
                charges_left,
                ticks_left,
                pulse_phase,
            }) => {
                w.write_u8(3);
                w.write_u8(charges_left);
                w.write_u32(ticks_left);
                w.write_u32(pulse_phase);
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
            3 => Ok(Self::ElectroShield(ElectroShield {
                charges_left: r.read_u8()?,
                ticks_left: r.read_u32()?,
                pulse_phase: r.read_u32()?,
            })),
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
            Some(EquipmentKind::ElectroShield) => Self::ElectroShield(ElectroShield {
                charges_left: ELECTRO_SHIELD_MAX_CHARGES,
                ticks_left: ELECTRO_SHIELD_DURATION_TICKS,
                pulse_phase: 0,
            }),
        }
    }

    pub(crate) fn kind(self) -> Option<EquipmentKind> {
        match self {
            Self::None => None,
            Self::ElToro(_) => Some(EquipmentKind::ElToro),
            Self::Shield(_) => Some(EquipmentKind::Shield),
            Self::ElectroShield(_) => Some(EquipmentKind::ElectroShield),
        }
    }

    pub(crate) fn trigger(&mut self) {
        if let Self::ElToro(toro) = self {
            if toro.phase == ToroPhase::Ready {
                toro.phase = ToroPhase::Charging {
                    ticks_left: ELTOROCHARGETIME,
                };
            }
        }
    }

    pub(crate) fn protects_owner(self) -> bool {
        matches!(self, Self::ElToro(toro) if matches!(toro.phase, ToroPhase::Running { .. }))
    }

    pub(crate) fn advance_shield(&mut self, alive: bool) {
        match self {
            Self::Shield(shield) => {
                if !alive || !shield.advance() {
                    *self = Self::None;
                }
            }
            Self::ElectroShield(es) => {
                if !alive || !es.advance() {
                    *self = Self::None;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn finish_tick(&mut self, alive: bool) {
        if !alive {
            *self = Self::None;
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
                radius: ELTOROSIZE,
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
            Self::ElectroShield(es) => Some(EquipmentSnapshot::ElectroShield {
                owner,
                center: tank.pose().position,
                radius: ElectroShield::world_radius(scale),
                charges_left: es.charges_left,
                ticks_left: es.ticks_left,
                pulse_phase: es.pulse_phase,
            }),
        }
    }
}

fn horns(tank: &Tank, scale: f64) -> [Point; 2] {
    let forward = as1_weapon_direction(tank.weapon_rotation());
    let side = Point::new(-forward.y, forward.x);
    let front = tank.pose().position.offset(forward, scale * 4.5 / 16.0);
    [-1.0, 1.0].map(|sign| front.offset(side, sign * scale * 3.0 / 16.0))
}

pub(crate) fn advance_toros(
    maze: &Maze,
    tanks: &mut [Tank],
    smooth: bool,
    policy: crate::battle::DamagePolicy,
    trails: &mut Vec<ToroTrail>,
    hits: &mut Vec<Hit>,
    effects: &mut SkidEffects<'_>,
) {
    trails.retain_mut(|trail| {
        trail.age += 1;
        trail.age < 4
    });
    for owner in 0..tanks.len() {
        let Equipment::ElToro(mut toro) = tanks[owner].equipment else {
            continue;
        };
        if !tanks[owner].is_alive() || toro.impacts >= ELTORO_MAX_IMPACTS {
            tanks[owner].equipment = Equipment::None;
            continue;
        }
        let scale = maze.scale();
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
        let forward = as1_weapon_direction(tanks[owner].weapon_rotation());
        let clear = tanks[owner].advance_charge(maze, smooth, ELTOROSPEED, effects);
        let end = horns(&tanks[owner], scale);
    if policy.arena_balanced {
            let mid_start = Point::new((start[0].x + start[1].x) * 0.5, (start[0].y + start[1].y) * 0.5);
            let mid_end = Point::new((end[0].x + end[1].x) * 0.5, (end[0].y + end[1].y) * 0.5);
            let probes = [start[0], start[1], mid_start, end[0], end[1], mid_end];
            for (victim, target) in tanks.iter_mut().enumerate() {
                if victim != owner
                    && target.is_alive()
                    && probes.iter().any(|&p| target.contains(p))
                    && target.apply_lethal_hit()
                {
                    hits.push(Hit { owner, victim });
                }
            }
        }
        toro.phase = ToroPhase::Running {
            ticks_left: run_left - 1,
        };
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
    let time = distance / (-approach + discriminant.sqrt());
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
        Equipment::ElToro(toro) => {
            let [a, b] = toro.horns.unwrap_or_else(|| horns(tank, scale));
            let side = b.offset(a, -1.0);
            let half_width = crate::det_math::hypot(side.x, side.y) / 2.0;
            let side = Point::new(side.x / (2.0 * half_width), side.y / (2.0 * half_width));
            let forward = Point::new(side.y, -side.x);
            let front = a.offset(b.offset(a, -1.0), 0.5);
            let offset = from.offset(front, -1.0);
            let local = Point::new(offset.dot(side), offset.dot(forward));
            let travel = Point::new(delta.dot(side), delta.dot(forward));
            let time = capsule_entry(local, travel, half_width, ELTOROSIZE)?;
            let point = from.offset(delta, time);
            let inside = crate::math::squared_distance_to_line(a, b, from) < ELTOROSIZE.powi(2);
            (front.offset(point, -1.0).dot(delta) > 0.0 && (time > 0.0 || inside))
                .then_some((time, forward))
        }
        Equipment::ElectroShield(es) if es.charges_left > 0 && es.ticks_left > 0 => {
            let offset = from.offset(center, -1.0);
            let radius = ElectroShield::world_radius(scale);
            let time = capsule_entry(Point::new(offset.x - 0.5, offset.y), delta, 0.5, radius)?;
            let normal = offset.offset(delta, time);
            (normal.dot(delta) < 0.0).then_some((time, normal))
        }
        _ => None,
    }
}

pub(crate) fn record_repulsion(tank: &mut Tank, point: Point) {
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
        }
        Equipment::ElectroShield(es) => {
            es.charges_left = es.charges_left.saturating_sub(1);
        }
        Equipment::ElToro(toro) => toro.impacts += 1,
        Equipment::None => {}
    }
}

/// ArenaBalanced 模式：护盾或电击盾可挡下一次特殊武器致命打击（破盾保命一次）。
pub(crate) fn absorb_special_hit(tank: &mut Tank, point: Point) -> bool {
    let center = tank.pose().position;
    match &mut tank.equipment {
        Equipment::Shield(shield) => {
            if shield.drawn_size > 0.0 && shield.target_size > 0.0 {
                shield.target_size = 0.0;
                if let Some(slot) = shield.impacts.iter_mut().find(|impact| impact.is_none()) {
                    *slot = Some(ShieldImpact {
                        offset: point.offset(center, -1.0),
                        age: 0,
                    });
                }
                return true;
            }
        }
        Equipment::ElectroShield(es) => {
            if es.charges_left > 0 && es.ticks_left > 0 {
                es.charges_left = 0;
                return true;
            }
        }
        _ => {}
    }
    false
}

/// 电击护盾近距脉冲反制：在 ArenaBalanced 模式下对进入电弧圈的敌方坦克释放致命电击（消耗 1 格电荷）。
pub(crate) fn advance_electro_zaps(
    tanks: &mut [Tank],
    scale: f64,
    policy: crate::battle::DamagePolicy,
    hits: &mut Vec<Hit>,
) {
    if !policy.arena_balanced {
        return;
    }
    let radius = ElectroShield::world_radius(scale);
    let r2 = radius * radius;
    let tank_count = tanks.len();
    for owner in 0..tank_count {
        let (alive, center, charges, ticks_left) = match tanks[owner].equipment {
            Equipment::ElectroShield(es) if tanks[owner].is_alive() => {
                (true, tanks[owner].pose().position, es.charges_left, es.ticks_left)
            }
            _ => continue,
        };
        if !alive || charges == 0 || ticks_left == 0 {
            continue;
        }
        let mut used = false;
        for victim in 0..tank_count {
            if victim == owner || !tanks[victim].is_alive() {
                continue;
            }
            if !policy.can_damage(tank_count, owner, victim) {
                continue;
            }
            let p = tanks[victim].pose().position;
            let dx = p.x - center.x;
            let dy = p.y - center.y;
            if dx * dx + dy * dy <= r2 && tanks[victim].apply_lethal_hit() {
                hits.push(Hit { owner, victim });
                used = true;
                break;
            }
        }
        if used {
            if let Equipment::ElectroShield(es) = &mut tanks[owner].equipment {
                es.charges_left = es.charges_left.saturating_sub(1);
            }
        }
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
        for left in [1, 0] {
            let mut shot = Bullet::fire(&shooter, &maze);
            assert!(shot.advance(&maze, &mut tanks, &mut hits, crate::battle::DamagePolicy::classic(), 1));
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
        assert!(third.advance(&maze, &mut tanks, &mut hits, crate::battle::DamagePolicy::classic(), 1));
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
        assert!((0..10).any(|_| !after_shrink.advance(&maze, &mut tanks, &mut hits, crate::battle::DamagePolicy::classic(), 1)));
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
        for left in (0..ELTORO_MAX_IMPACTS).rev() {
            let mut step = Point::new(-20.0, 3.0);
            let contact = first_contact(&tanks, start, step, scale, external).unwrap();
            let point = start.offset(step, contact.time);
            assert_eq!(contact.resolve(&mut tanks, point, &mut step), None);
            assert!((step.x - 20.0).abs() < 1e-9 && (step.y - 3.0).abs() < 1e-9);
            assert!(matches!(tanks[0].equipment.view(&tanks[0], scale),
                Some(EquipmentSnapshot::ElToro { impacts_left, .. }) if impacts_left == left));
        }
        assert_eq!(tanks[0].equipment(), Some(EquipmentKind::ElToro));
    }
}
