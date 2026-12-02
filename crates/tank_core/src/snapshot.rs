//! 无头核心向表现层提供的只读数据。

use std::sync::Arc;

use crate::battle::{Battle, RoundPhase};
use crate::math::Point;
use crate::maze::{Maze, WallSegment};
use crate::tank::{Tank, TankId, TankPose, TANK_SCALE_FACTOR};
use crate::{
    AimerSnapshot, CrateSnapshot, DeathRaySnapshot, EquipmentSnapshot, LaserSnapshot, MineSnapshot,
    ProjectileSnapshot, RemoteSignalSnapshot, ToroTrail, WeaponKind,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TankSnapshot {
    pub id: TankId,
    pub pose: TankPose,
    pub alive: bool,
    pub score: u64,
    pub live_bullets: usize,
    pub collision_points: Vec<Point>,
    pub weapon: WeaponKind,
    pub mines_left: u32,
    pub control_locked: bool,
    pub tank_scale: f64,
    pub hull: [Point; 4],
    pub turret: [Point; 4],
    pub turret_profile: &'static [(f64, f64)],
}

impl TankSnapshot {
    /// 用快照公开的武器轮廓查询指定姿态下的线段命中比例。
    pub fn hit_fraction_at(&self, pose: TankPose, from: Point, to: Point) -> Option<f64> {
        let mut shape = Tank::new(self.id, pose, self.tank_scale * 100.0 / TANK_SCALE_FACTOR);
        shape.set_weapon(self.weapon);
        shape.first_hit(from, to.offset(from, -1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulletSnapshot {
    pub owner: TankId,
    pub position: Point,
    pub velocity: Point,
}

/// 一个逻辑 tick 对应的表现数据。墙段以不可变切片共享。
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSnapshot {
    tick: u64,
    round_number: u64,
    phase: RoundPhase,
    dimensions: (u32, u32),
    scale: f64,
    wall_thickness: f64,
    walls: Arc<[WallSegment]>,
    tanks: Vec<TankSnapshot>,
    bullets: Vec<BulletSnapshot>,
    crates: Vec<CrateSnapshot>,
    crate_weapons: Vec<WeaponKind>,
    projectiles: Vec<ProjectileSnapshot>,
    lasers: Vec<LaserSnapshot>,
    aimers: Vec<AimerSnapshot>,
    remote_signals: Vec<RemoteSignalSnapshot>,
    death_rays: Vec<DeathRaySnapshot>,
    mines: Vec<MineSnapshot>,
    equipment: Vec<EquipmentSnapshot>,
    toro_trails: Vec<ToroTrail>,
}

impl RenderSnapshot {
    /// `tick` 由调用方的固定步长模拟提供，初态约定为零。
    pub fn capture(maze: &Maze, tick: u64) -> Self {
        Self {
            tick,
            round_number: 0,
            phase: RoundPhase::Playing,
            dimensions: maze.dimensions(),
            scale: maze.scale(),
            wall_thickness: maze.wall_thickness(),
            walls: maze.shared_wall_segments(),
            tanks: Vec::new(),
            bullets: Vec::new(),
            crates: Vec::new(),
            crate_weapons: Vec::new(),
            projectiles: Vec::new(),
            lasers: Vec::new(),
            aimers: Vec::new(),
            remote_signals: Vec::new(),
            death_rays: Vec::new(),
            mines: Vec::new(),
            equipment: Vec::new(),
            toro_trails: Vec::new(),
        }
    }

    pub fn capture_battle(battle: &Battle) -> Self {
        let mut snapshot = Self::capture(battle.maze(), battle.tick());
        snapshot.round_number = battle.round_number();
        snapshot.phase = battle.phase();
        if matches!(snapshot.phase, RoundPhase::Reset { .. }) {
            return snapshot;
        }
        snapshot.tanks = battle
            .tanks()
            .iter()
            .map(|tank| {
                let [hull, turret] = tank.hitbox_corners();
                TankSnapshot {
                    id: tank.id(),
                    pose: tank.pose(),
                    alive: tank.is_alive(),
                    score: battle.scores()[tank.id()],
                    live_bullets: 0,
                    collision_points: tank.collision_points(),
                    weapon: tank.weapon(),
                    mines_left: tank.mines_left,
                    control_locked: battle.special.locks_control(tank)
                        || (tank.is_alive() && tank.equipment_locks_control()),
                    tank_scale: tank.tank_scale(),
                    hull,
                    turret,
                    turret_profile: tank.turret_outline(),
                }
            })
            .collect();
        snapshot.bullets = battle
            .bullets()
            .iter()
            .map(|bullet| BulletSnapshot {
                owner: bullet.owner(),
                position: bullet.position(),
                velocity: bullet.velocity(),
            })
            .collect();
        for bullet in &snapshot.bullets {
            snapshot.tanks[bullet.owner].live_bullets += 1;
        }
        (snapshot.crates, snapshot.crate_weapons) = battle.crates.views().unzip();
        snapshot.projectiles = battle.special.projectiles().collect();
        snapshot.lasers = battle.special.lasers().collect();
        snapshot.remote_signals = battle
            .special
            .remote_signals(battle.tanks(), snapshot.scale)
            .collect();
        snapshot.death_rays = battle.special.death_rays().cloned().collect();
        snapshot.mines = battle.special.mines().collect();
        snapshot.equipment = battle
            .tanks()
            .iter()
            .filter(|tank| tank.is_alive())
            .filter_map(|tank| tank.equipment.view(tank, snapshot.scale))
            .collect();
        snapshot.toro_trails.clone_from(&battle.special.toro_trails);
        snapshot.aimers = battle
            .special
            .aiming_lines(battle.tanks())
            .cloned()
            .collect();
        for owner in battle.special.live_owners() {
            snapshot.tanks[owner].live_bullets += 1;
        }
        snapshot
    }

    pub const fn tick(&self) -> u64 {
        self.tick
    }

    pub const fn round_number(&self) -> u64 {
        self.round_number
    }

    pub const fn phase(&self) -> RoundPhase {
        self.phase
    }

    pub const fn end_countdown(&self) -> u16 {
        self.phase.end_countdown()
    }

    pub const fn frozen(&self) -> bool {
        self.phase.frozen()
    }

    pub const fn reset_countdown(&self) -> u16 {
        self.phase.reset_countdown()
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        self.dimensions
    }

    pub const fn scale(&self) -> f64 {
        self.scale
    }

    pub const fn wall_thickness(&self) -> f64 {
        self.wall_thickness
    }

    pub fn wall_segments(&self) -> &[WallSegment] {
        &self.walls
    }

    pub fn tanks(&self) -> &[TankSnapshot] {
        &self.tanks
    }

    pub fn bullets(&self) -> &[BulletSnapshot] {
        &self.bullets
    }
    pub fn crates(&self) -> &[CrateSnapshot] {
        &self.crates
    }

    /// 返回与 `crates()[index]` 对应的武器，越界时返回 `None`。
    pub fn crate_weapon(&self, index: usize) -> Option<WeaponKind> {
        self.crate_weapons.get(index).copied()
    }

    /// 武器与 `crates()` 按同一顺序排列。
    pub fn crate_weapons(&self) -> &[WeaponKind] {
        &self.crate_weapons
    }
    pub fn projectiles(&self) -> &[ProjectileSnapshot] {
        &self.projectiles
    }
    pub fn lasers(&self) -> &[LaserSnapshot] {
        &self.lasers
    }
    pub fn remote_signals(&self) -> &[RemoteSignalSnapshot] {
        &self.remote_signals
    }

    pub fn death_rays(&self) -> &[DeathRaySnapshot] {
        &self.death_rays
    }

    pub fn mines(&self) -> &[MineSnapshot] {
        &self.mines
    }

    pub fn equipment(&self) -> &[EquipmentSnapshot] {
        &self.equipment
    }

    pub fn toro_trails(&self) -> &[ToroTrail] {
        &self.toro_trails
    }

    pub fn aimers(&self) -> &[AimerSnapshot] {
        &self.aimers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_shares_immutable_geometry_and_survives_the_maze() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let first = RenderSnapshot::capture(&maze, 0);
        let later = RenderSnapshot::capture(&maze, 25);
        assert_eq!(first.tick(), 0);
        assert_eq!(later.tick(), 25);
        assert_eq!(first.dimensions(), (1, 1));
        assert_eq!(first.scale(), maze.scale());
        assert_eq!(first.wall_thickness(), maze.wall_thickness());
        assert!(std::ptr::eq(first.wall_segments(), maze.wall_segments()));
        assert!(std::ptr::eq(first.wall_segments(), later.wall_segments()));

        drop(maze);
        assert_eq!(first.wall_segments().len(), 4);
        assert!(first.wall_segments().iter().any(|wall| {
            wall.start() == Point::new(0.0, 0.0) && wall.end() == Point::new(first.scale(), 0.0)
        }));
    }
}
