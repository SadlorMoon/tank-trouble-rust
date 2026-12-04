//! 无头核心向表现层提供的只读数据。

use std::sync::Arc;

use crate::battle::{Battle, RoundPhase, StormSnapshot};
use crate::crate_pickup::AirdropSnapshot;
use crate::math::Point;
use crate::maze::{Maze, WallSegment};
use crate::tank::{first_hit_with_outline, CollisionPoints, TankId, TankPose};
use crate::{
    AimerSnapshot, CrateSnapshot, DeathRaySnapshot, EquipmentSnapshot, LaserSnapshot, MineSnapshot,
    ProjectileSnapshot, RemoteSignalSnapshot, ToroTrail, WeaponKind,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TankSnapshot {
    pub id: TankId,
    pub team: Option<u8>,
    pub pose: TankPose,
    pub alive: bool,
    pub score: u64,
    pub live_bullets: usize,
    pub collision_points: CollisionPoints,
    pub weapon: WeaponKind,
    pub mines_left: u32,
    pub lives: u8,
    pub invuln_ticks: u16,
    pub respawn_delay: u16,
    pub control_locked: bool,
    pub tank_scale: f64,
    pub hull: [Point; 4],
    pub turret: [Point; 4],
    pub turret_profile: &'static [(f64, f64)],
}

impl TankSnapshot {
    /// 用快照公开的武器轮廓查询指定姿态下的线段命中比例。
    pub fn hit_fraction_at(&self, pose: TankPose, from: Point, to: Point) -> Option<f64> {
        first_hit_with_outline(
            pose,
            self.tank_scale,
            self.turret_profile,
            from,
            to.offset(from, -1.0),
        )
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
    airdrops: Vec<AirdropSnapshot>,
    storm: Option<StormSnapshot>,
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
            airdrops: Vec::new(),
            storm: None,
        }
    }

    pub fn capture_battle(battle: &Battle) -> Self {
        let mut snapshot = Self::capture(battle.maze(), battle.tick());
        snapshot.capture_battle_into(battle);
        snapshot
    }

    /// 复用已有 `RenderSnapshot` 的所有内部 `Vec` 容量刷新当前帧快照，消除稳态堆分配。
    pub fn capture_battle_into(&mut self, battle: &Battle) {
        let maze = battle.maze();
        self.tick = battle.tick();
        self.round_number = battle.round_number();
        self.phase = battle.phase();
        self.dimensions = maze.dimensions();
        self.scale = maze.scale();
        self.wall_thickness = maze.wall_thickness();
        if !std::ptr::eq(self.walls.as_ref(), maze.wall_segments()) {
            self.walls = maze.shared_wall_segments();
        }
        self.tanks.clear();
        self.bullets.clear();
        self.crates.clear();
        self.crate_weapons.clear();
        self.projectiles.clear();
        self.lasers.clear();
        self.aimers.clear();
        self.remote_signals.clear();
        self.death_rays.clear();
        self.mines.clear();
        self.equipment.clear();
        self.toro_trails.clear();
        self.airdrops.clear();
        self.storm = battle.storm_snapshot();
        if matches!(self.phase, RoundPhase::Reset { .. }) {
            return;
        }
        let teams = battle.teams();
        let scores = battle.scores();
        self.tanks.extend(battle.tanks().iter().map(|tank| {
            let [hull, turret] = tank.hitbox_corners();
            TankSnapshot {
                id: tank.id(),
                team: teams.get(tank.id()).copied().flatten(),
                pose: tank.pose(),
                alive: tank.is_alive(),
                score: scores[tank.id()],
                live_bullets: 0,
                collision_points: tank.collision_points_inline(),
                weapon: tank.weapon(),
                mines_left: tank.mines_left,
                lives: tank.lives(),
                invuln_ticks: tank.invuln_ticks(),
                respawn_delay: tank.respawn_delay(),
                control_locked: battle.special.locks_control(tank)
                    || (tank.is_alive() && tank.equipment_locks_control()),
                tank_scale: tank.tank_scale(),
                hull,
                turret,
                turret_profile: tank.turret_outline(),
            }
        }));
        self.bullets.extend(battle.bullets().iter().map(|bullet| BulletSnapshot {
            owner: bullet.owner(),
            position: bullet.position(),
            velocity: bullet.velocity(),
        }));
        for bullet in &self.bullets {
            self.tanks[bullet.owner].live_bullets += 1;
        }
        for (crate_view, weapon) in battle.crates.views() {
            self.crates.push(crate_view);
            self.crate_weapons.push(weapon);
        }
        self.projectiles.extend(battle.special.projectiles());
        self.lasers.extend(battle.special.lasers());
        self.remote_signals
            .extend(battle.special.remote_signals(battle.tanks(), self.scale));
        self.death_rays
            .extend(battle.special.death_rays().cloned());
        self.mines.extend(battle.special.mines());
        self.equipment.extend(
            battle
                .tanks()
                .iter()
                .filter(|tank| tank.is_alive())
                .filter_map(|tank| tank.equipment.view(tank, self.scale)),
        );
        self.toro_trails.extend_from_slice(&battle.special.toro_trails);
        self.airdrops.extend_from_slice(battle.airdrops.views());
        self.aimers
            .extend(battle.special.aiming_lines(battle.tanks()).cloned());
        for owner in battle.special.live_owners() {
            self.tanks[owner].live_bullets += 1;
        }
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

    pub fn airdrops(&self) -> &[AirdropSnapshot] {
        &self.airdrops
    }

    pub const fn storm(&self) -> Option<StormSnapshot> {
        self.storm
    }

    /// 返回按 4399 可见性规则裁剪后的视角快照，用于人类客户端与 AI 信息公平。
    ///
    /// 4399 原版地雷落地并进入潜伏后 `_alpha = 0`（对所有玩家不可见，直到有坦克进入触发圈显形），
    /// 因此裁剪所有 `opacity <= 0.0` 的隐形地雷，避免客户端或 AI 读取潜伏雷坐标。
    pub fn visible_for(&self, _viewer: Option<TankId>) -> Self {
        let mut filtered = self.clone();
        filtered.mines.retain(|mine| mine.opacity > 0.0);
        filtered
    }

    /// 计算跨平台一致的 64 位 FNV-1a 状态校验和（零堆分配），
    /// 供远程联机服务端/客户端周期性比对失步（Desync）及回放验真。
    pub fn state_checksum(&self) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0100_0000_01b3;
        #[inline]
        fn mix(h: &mut u64, v: u64) {
            *h ^= v;
            *h = h.wrapping_mul(PRIME);
        }
        #[inline]
        fn mix_f64(h: &mut u64, v: f64) {
            // 规范化 -0.0 与 +0.0，避免符号位差异
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            mix(h, bits);
        }

        let mut h = OFFSET;
        mix(&mut h, self.round_number);
        mix(&mut h, self.tick);
        let (phase_tag, phase_ticks) = match self.phase {
            RoundPhase::Playing => (0u64, 0u64),
            RoundPhase::Aftermath { ticks_left } => (1, u64::from(ticks_left)),
            RoundPhase::Frozen { ticks_left } => (2, u64::from(ticks_left)),
            RoundPhase::Reset { ticks_left } => (3, u64::from(ticks_left)),
        };
        mix(&mut h, phase_tag);
        mix(&mut h, phase_ticks);
        mix(&mut h, u64::from(self.dimensions.0));
        mix(&mut h, u64::from(self.dimensions.1));
        mix_f64(&mut h, self.scale);

        mix(&mut h, self.tanks.len() as u64);
        for t in &self.tanks {
            mix(&mut h, t.id as u64);
            mix(&mut h, u64::from(t.alive));
            mix(&mut h, u64::from(t.control_locked));
            mix(&mut h, t.score);
            mix(&mut h, t.weapon as u64);
            mix(&mut h, t.live_bullets as u64);
            mix(&mut h, t.team.map_or(255u64, u64::from));
            mix_f64(&mut h, t.pose.position.x);
            mix_f64(&mut h, t.pose.position.y);
            mix_f64(&mut h, t.pose.angle_deg);
            // 仅在启用多命/无敌状态时混入，确保 Classic4399 的 6 条黄金哈希零漂移。
            if t.lives != 1 || t.invuln_ticks != 0 || t.respawn_delay != 0 {
                mix(&mut h, u64::from(t.lives));
                mix(&mut h, u64::from(t.invuln_ticks));
                mix(&mut h, u64::from(t.respawn_delay));
            }
        }

        mix(&mut h, self.bullets.len() as u64);
        for b in &self.bullets {
            mix(&mut h, b.owner as u64);
            mix_f64(&mut h, b.position.x);
            mix_f64(&mut h, b.position.y);
            mix_f64(&mut h, b.velocity.x);
            mix_f64(&mut h, b.velocity.y);
        }

        mix(&mut h, self.projectiles.len() as u64);
        for p in &self.projectiles {
            mix(&mut h, p.owner as u64);
            mix(&mut h, p.kind as u64);
            mix(&mut h, u64::from(p.homing_active));
            mix(&mut h, p.homing_target.map_or(u64::MAX, |id| id as u64));
            mix_f64(&mut h, p.position.x);
            mix_f64(&mut h, p.position.y);
            mix_f64(&mut h, p.velocity.x);
            mix_f64(&mut h, p.velocity.y);
            mix_f64(&mut h, p.angle_deg);
        }

        mix(&mut h, self.crates.len() as u64);
        for (i, c) in self.crates.iter().enumerate() {
            mix(&mut h, u64::from(c.landed));
            mix(&mut h, self.crate_weapons.get(i).map_or(255u64, |&w| w as u64));
            mix_f64(&mut h, c.position.x);
            mix_f64(&mut h, c.position.y);
        }

        mix(&mut h, self.mines.len() as u64);
        for m in &self.mines {
            mix(&mut h, m.owner as u64);
            mix(&mut h, u64::from(m.armed));
            mix(&mut h, u64::from(m.settled));
            mix(&mut h, m.detonation_left.map_or(u64::MAX, u64::from));
            mix_f64(&mut h, m.position.x);
            mix_f64(&mut h, m.position.y);
        }

        mix(&mut h, self.equipment.len() as u64);
        for eq in &self.equipment {
            match *eq {
                EquipmentSnapshot::Shield {
                    owner,
                    radius,
                    impacts_left,
                    wave_phase,
                    ..
                } => {
                    mix(&mut h, 1);
                    mix(&mut h, owner as u64);
                    mix(&mut h, impacts_left as u64);
                    mix(&mut h, u64::from(wave_phase));
                    mix_f64(&mut h, radius);
                }
                EquipmentSnapshot::ElToro {
                    owner,
                    phase,
                    impacts_left,
                    ..
                } => {
                    mix(&mut h, 2);
                    mix(&mut h, owner as u64);
                    mix(&mut h, u64::from(impacts_left));
                    let (pt, pl) = match phase {
                        crate::equipment::ToroPhase::Ready => (0u64, 0u64),
                        crate::equipment::ToroPhase::Charging { ticks_left } => {
                            (1, u64::from(ticks_left))
                        }
                        crate::equipment::ToroPhase::Running { ticks_left } => {
                            (2, u64::from(ticks_left))
                        }
                    };
                    mix(&mut h, pt);
                    mix(&mut h, pl);
                }
                EquipmentSnapshot::ElectroShield {
                    owner,
                    radius,
                    charges_left,
                    ticks_left,
                    pulse_phase,
                    ..
                } => {
                    mix(&mut h, 3);
                    mix(&mut h, owner as u64);
                    mix(&mut h, u64::from(charges_left));
                    mix(&mut h, u64::from(ticks_left));
                    mix(&mut h, u64::from(pulse_phase));
                    mix_f64(&mut h, radius);
                }
            }
        }

        if !self.airdrops.is_empty() {
            mix(&mut h, 0xA10D_0001);
            mix(&mut h, self.airdrops.len() as u64);
            for d in &self.airdrops {
                mix(&mut h, u64::from(d.ticks_left));
                mix_f64(&mut h, d.position.x);
                mix_f64(&mut h, d.position.y);
            }
        }
        if let Some(s) = self.storm {
            mix(&mut h, 0x5700_0001);
            mix(&mut h, u64::from(s.active));
            mix(&mut h, u64::from(s.ticks_until_start));
            mix_f64(&mut h, s.radius);
        }

        mix(&mut h, self.lasers.len() as u64);
        for l in &self.lasers {
            mix(&mut h, l.owner as u64);
            mix(&mut h, l.points.len() as u64);
            if let Some(last) = l.points.last() {
                mix_f64(&mut h, last.x);
                mix_f64(&mut h, last.y);
            }
        }

        mix(&mut h, self.death_rays.len() as u64);
        for d in &self.death_rays {
            mix(&mut h, d.owner as u64);
            mix(&mut h, u64::from(d.warmup_left));
            mix(&mut h, u64::from(d.active_left));
            mix(&mut h, d.points.len() as u64);
        }

        h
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

    #[test]
    fn visible_for_hides_settled_invisible_mines_and_keeps_revealed_ones() {
        use crate::config::BattleSettings;
        use crate::tank::{TankInput, TankPose};
        use crate::Cell;
        use crate::WeaponKind;

        let maze = Maze::from_passages(
            3,
            1,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
            ],
        )
        .unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(2.5 * s, 0.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Mine));

        // 埋雷首帧：地雷可见
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        battle.step(&[fire, idle]).unwrap();
        let laid = battle.snapshot();
        assert_eq!(laid.mines().len(), 1);
        assert!(laid.mines()[0].opacity > 0.0);
        assert_eq!(laid.visible_for(Some(1)).mines().len(), 1);

        // 坦克 0 远离并等待地雷完成潜伏（opacity == 0.0）
        let mut hidden_seen = false;
        let drive = TankInput {
            forward: true,
            ..TankInput::default()
        };
        for tick in 0..80 {
            let p0 = if tick < 18 { drive } else { idle };
            battle.step(&[p0, idle]).unwrap();
            let snap = battle.snapshot();
            if snap.mines().len() == 1 && snap.mines()[0].opacity == 0.0 {
                assert!(snap.visible_for(Some(0)).mines().is_empty());
                assert!(snap.visible_for(Some(1)).mines().is_empty());
                hidden_seen = true;
                break;
            }
        }
        assert!(
            hidden_seen,
            "mine should settle and become hidden from visible_for"
        );
    }

    #[test]
    fn hit_fraction_at_matches_entity_after_remote_launch_and_with_el_toro() {
        use crate::battle::Battle;
        use crate::equipment::EquipmentKind;
        use crate::maze::Maze;
        use crate::tank::TankInput;

        let mut edges = Vec::new();
        for x in 0..4u32 {
            for y in 0..3u32 {
                if x + 1 < 4 {
                    edges.push((
                        crate::maze::Cell::new(x, y),
                        crate::maze::Cell::new(x + 1, y),
                    ));
                }
                if y + 1 < 3 {
                    edges.push((
                        crate::maze::Cell::new(x, y),
                        crate::maze::Cell::new(x, y + 1),
                    ));
                }
            }
        }
        let maze = Maze::from_passages(4, 3, &edges).unwrap();
        let center = maze.cell_center(crate::maze::Cell::new(1, 1)).unwrap();
        let other = maze.cell_center(crate::maze::Cell::new(3, 1)).unwrap();
        let mut battle = Battle::new(
            maze,
            crate::config::BattleSettings::default(),
            &[TankPose::new(center, 0.0), TankPose::new(other, 180.0)],
        )
        .unwrap();

        // 1) 发射遥控导弹后，原弹头位置已为空弹架，实体与快照都应报告未命中。
        battle.debug_set_weapon(0, WeaponKind::RcMissile);
        let fire = [
            TankInput {
                fire: true,
                ..TankInput::default()
            },
            TankInput::default(),
        ];
        battle.step(&fire).unwrap();
        let snap = battle.snapshot();
        let tank = &battle.tanks()[0];
        let tank_snap = &snap.tanks()[0];
        let scale = tank_snap.tank_scale;
        // 原遥控导弹弹头伸出至本地 y = -52（在底盘 HULL -40.5 之外），发射后空弹架已收缩至 y = -36
        let from = Point::new(
            tank.pose().position.x - 6.0 * scale,
            tank.pose().position.y - 47.0 * scale,
        );
        let to = Point::new(
            tank.pose().position.x + 6.0 * scale,
            tank.pose().position.y - 47.0 * scale,
        );
        assert_eq!(tank.first_hit(from, to.offset(from, -1.0)), None);
        assert_eq!(tank_snap.hit_fraction_at(tank.pose(), from, to), None);

        // 2) 装备蛮牛后，侧角区域（本地 x ∈ [20..35], y = -47，在底盘 HULL 之外）实体与快照应完全一致。
        battle.debug_set_weapon(1, WeaponKind::Bullet);
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        let snap2 = battle.snapshot();
        let toro = &battle.tanks()[1];
        let toro_snap = &snap2.tanks()[1];
        let s2 = toro_snap.tank_scale;
        // 朝向 180° 时本地 (+x, -47) 对应世界 (-x, +47)
        let h_from = Point::new(
            toro.pose().position.x - 42.0 * s2,
            toro.pose().position.y + 47.0 * s2,
        );
        let h_to = Point::new(
            toro.pose().position.x - 18.0 * s2,
            toro.pose().position.y + 47.0 * s2,
        );
        let entity_hit = toro.first_hit(h_from, h_to.offset(h_from, -1.0));
        let snap_hit = toro_snap.hit_fraction_at(toro.pose(), h_from, h_to);
        assert!(entity_hit.is_some(), "entity should hit El Toro horn");
        assert_eq!(snap_hit, entity_hit);
    }
}
