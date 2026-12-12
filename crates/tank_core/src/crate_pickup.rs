//! 道具箱刷新、落地动画与四角拾取判定。

use crate::battle::SimEvent;
use crate::equipment::Equipment;
use crate::{Cell, CrateSettings, EquipmentKind, GameRng, Maze, Point, Tank, WeaponKind};

pub const CRATESPAWNTIMEBASE: u32 = 350;
pub const CRATESPAWNTIMERANDOM: u32 = 200;
pub const CRATESPAWNMAZESIZESCALE: f64 = 2000.0;
pub const MAX_CRATES: usize = 3;
pub const BRAWL_CRATE_INTERVAL_TICKS: u64 = 50;
pub const CRATE_HALF_SIZE: f64 = 10.0;
pub const CRATE_TARGET_SCALE: f64 = 1.5;

/// 默认局内宝箱可刷新的主动/被动装备列表（护盾 + 蛮牛）。
pub const DEFAULT_CRATE_EQUIPMENT: [EquipmentKind; 2] =
    [EquipmentKind::Shield, EquipmentKind::ElToro];

/// 道具箱内包含的奖励类型（武器或装备）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrateReward {
    Weapon(WeaponKind),
    Equipment(EquipmentKind),
}

impl CrateReward {
    pub const fn weapon(self) -> Option<WeaponKind> {
        match self {
            Self::Weapon(w) => Some(w),
            Self::Equipment(_) => None,
        }
    }

    pub const fn equipment(self) -> Option<EquipmentKind> {
        match self {
            Self::Weapon(_) => None,
            Self::Equipment(e) => Some(e),
        }
    }

    pub(crate) fn encode_tag(self) -> u8 {
        match self {
            Self::Weapon(WeaponKind::Bullet) => 0,
            Self::Weapon(WeaponKind::Laser) => 1,
            Self::Weapon(WeaponKind::Frag) => 2,
            Self::Weapon(WeaponKind::Gatling) => 3,
            Self::Weapon(WeaponKind::Homing) => 4,
            Self::Weapon(WeaponKind::RcMissile) => 5,
            Self::Weapon(WeaponKind::DeathRay) => 6,
            Self::Weapon(WeaponKind::Mine) => 7,
            Self::Equipment(EquipmentKind::Shield) => 101,
            Self::Equipment(EquipmentKind::ElToro) => 102,
        }
    }

    pub(crate) fn decode_tag(tag: u8) -> Result<Self, String> {
        match tag {
            0 => Ok(Self::Weapon(WeaponKind::Bullet)),
            1 => Ok(Self::Weapon(WeaponKind::Laser)),
            2 => Ok(Self::Weapon(WeaponKind::Frag)),
            3 => Ok(Self::Weapon(WeaponKind::Gatling)),
            4 => Ok(Self::Weapon(WeaponKind::Homing)),
            5 => Ok(Self::Weapon(WeaponKind::RcMissile)),
            6 => Ok(Self::Weapon(WeaponKind::DeathRay)),
            7 => Ok(Self::Weapon(WeaponKind::Mine)),
            101 => Ok(Self::Equipment(EquipmentKind::Shield)),
            102 => Ok(Self::Equipment(EquipmentKind::ElToro)),
            v => Err(format!("未知宝箱奖励编号: {v}")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrateSnapshot {
    pub position: Point,
    pub angle_deg: f64,
    /// 局部单位换算为世界单位的系数。
    pub scale: f64,
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct CratePickup {
    cell: Cell,
    view: CrateSnapshot,
    reward: CrateReward,
    scale_speed: f64,
}

impl CratePickup {
    fn new(cell: Cell, maze: &Maze, angle_deg: f64, reward: CrateReward) -> Self {
        Self {
            cell,
            view: CrateSnapshot {
                position: maze.cell_center(cell).expect("道具箱位于有效格内"),
                angle_deg,
                scale: 0.0,
                landed: false,
            },
            reward,
            scale_speed: maze.scale() / 5.0,
        }
    }

    fn animate(&mut self, scale: f64) {
        if self.view.landed {
            return;
        }
        let target = scale * CRATE_TARGET_SCALE;
        let size = self.view.scale * 100.0 + self.scale_speed;
        if size > target {
            self.scale_speed -= scale / 20.0;
        }
        if size < target && self.scale_speed < 0.0 {
            self.view.scale = target / 100.0;
            self.view.landed = true;
            self.scale_speed = 0.0;
        } else {
            self.view.scale = size / 100.0;
        }
    }

    fn touches(&self, tank: &Tank) -> bool {
        let bounds = tank.world_aabb();
        let (sin, cos) = crate::det_math::sin_cos(self.view.angle_deg.to_radians());
        let r = CRATE_HALF_SIZE * self.view.scale;
        [-r, r].into_iter().any(|x| {
            [-r, r].into_iter().any(|y| {
                let delta = Point::new(cos * x - sin * y, sin * x + cos * y);
                bounds.contains(self.view.position.offset(delta, 1.0))
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CrateSystem {
    settings: CrateSettings,
    timer: f64,
    first_wave_done: bool,
    reachable: Vec<Cell>,
    boxes: Vec<CratePickup>,
    enabled: Vec<WeaponKind>,
    enabled_equipment: Vec<EquipmentKind>,
}

impl CrateSystem {
    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            settings,
            timer,
            first_wave_done,
            reachable,
            boxes,
            enabled,
            enabled_equipment,
        } = self;
        w.write_crate_settings(*settings);
        w.write_f64(*timer);
        w.write_bool(*first_wave_done);
        w.write_u32(reachable.len() as u32);
        for &cell in reachable {
            w.write_cell(cell);
        }
        w.write_u32(boxes.len() as u32);
        for b in boxes {
            let CratePickup {
                cell,
                view,
                reward,
                scale_speed,
            } = b;
            w.write_cell(*cell);
            w.write_point(view.position);
            w.write_f64(view.angle_deg);
            w.write_f64(view.scale);
            w.write_bool(view.landed);
            w.write_u8(reward.encode_tag());
            w.write_f64(*scale_speed);
        }
        w.write_u32((enabled.len() + enabled_equipment.len()) as u32);
        for &weapon in enabled {
            w.write_u8(CrateReward::Weapon(weapon).encode_tag());
        }
        for &equip in enabled_equipment {
            w.write_u8(CrateReward::Equipment(equip).encode_tag());
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>, maze: &Maze) -> Result<Self, String> {
        let settings = r.read_crate_settings()?;
        let timer = r.read_f64()?;
        let first_wave_done = r.read_bool()?;
        let r_len = r.read_len(4096)?;
        let mut reachable = Vec::with_capacity(r_len);
        for _ in 0..r_len {
            let cell = r.read_cell()?;
            if maze.cell_center(cell).is_none() { return Err("木箱可达格越界".into()); }
            reachable.push(cell);
        }
        let b_len = r.read_len(64)?;
        let mut boxes = Vec::with_capacity(b_len);
        for _ in 0..b_len {
            let cell = r.read_cell()?;
            if maze.cell_center(cell).is_none() { return Err("木箱所在格越界".into()); }
            let view = CrateSnapshot {
                position: r.read_point()?,
                angle_deg: r.read_f64()?,
                scale: r.read_f64()?,
                landed: r.read_bool()?,
            };
            let reward = CrateReward::decode_tag(r.read_u8()?)?;
            let scale_speed = r.read_f64()?;
            boxes.push(CratePickup {
                cell,
                view,
                reward,
                scale_speed,
            });
        }
        let e_len = r.read_len(16)?;
        let mut enabled = Vec::with_capacity(e_len);
        let mut enabled_equipment = Vec::new();
        for _ in 0..e_len {
            match CrateReward::decode_tag(r.read_u8()?)? {
                CrateReward::Weapon(w) => enabled.push(w),
                CrateReward::Equipment(e) => enabled_equipment.push(e),
            }
        }
        Ok(Self {
            settings,
            timer,
            first_wave_done,
            reachable,
            boxes,
            enabled,
            enabled_equipment,
        })
    }

    pub(crate) fn new(
        maze: &Maze,
        tanks: &[Tank],
        settings: CrateSettings,
        rng: &mut impl GameRng,
    ) -> Self {
        let mut system = Self {
            settings,
            timer: 0.0,
            first_wave_done: false,
            reachable: Vec::new(),
            boxes: Vec::new(),
            enabled: WeaponKind::IMPLEMENTED_SPECIALS.to_vec(),
            enabled_equipment: DEFAULT_CRATE_EQUIPMENT.to_vec(),
        };
        system.reset_round(maze, tanks, rng);
        system
    }

    pub(crate) fn from_sim(maze: &Maze, items: &[(Point, CrateReward, bool)]) -> Self {
        let scale = maze.scale();
        let target_scale = (scale * CRATE_TARGET_SCALE) / 100.0;
        let boxes = items
            .iter()
            .map(|&(position, reward, landed)| CratePickup {
                cell: maze.cell_at(position).unwrap_or(Cell::new(0, 0)),
                view: CrateSnapshot {
                    position,
                    angle_deg: 0.0,
                    scale: if landed { target_scale } else { target_scale * 0.5 },
                    landed,
                },
                reward,
                scale_speed: if landed { 0.0 } else { scale / 5.0 },
            })
            .collect();
        Self {
            settings: CrateSettings::new(0, 1.0),
            timer: f64::INFINITY,
            first_wave_done: true,
            reachable: Vec::new(),
            boxes,
            enabled: Vec::new(),
            enabled_equipment: Vec::new(),
        }
    }

    pub(crate) fn settings(&self) -> CrateSettings {
        self.settings
    }

    pub(crate) fn set_settings(&mut self, settings: CrateSettings) { self.settings = settings; }

    pub(crate) fn brawl_attempt(&mut self, first: bool, maze: &Maze, tanks: &[Tank],
        rng: &mut impl GameRng, events: &mut Vec<SimEvent>) -> crate::DropAttempt {
        self.first_wave_done = true;
        let before = self.boxes.len();
        if before >= self.settings.max_crates() { return crate::DropAttempt::Full; }
        if first { self.try_spawn_fair_first_wave(maze,tanks,rng,events); }
        else { self.try_spawn(maze,tanks,rng,events); }
        match self.boxes.len()-before {
            0 => crate::DropAttempt::NoPosition, n => crate::DropAttempt::Placed(n)
        }
    }

    pub(crate) fn first_wave_done(&self) -> bool {
        self.first_wave_done
    }

    pub(crate) fn reset_round(&mut self, maze: &Maze, tanks: &[Tank], rng: &mut impl GameRng) {
        self.clear();
        self.first_wave_done = false;
        self.timer = Self::base_delay(rng) * self.settings.spawn_interval_multiplier();
        self.reachable = tanks
            .first()
            .and_then(|tank| maze.cell_at(tank.pose().position))
            .map_or_else(Vec::new, |start| maze.reachable_dfs(start));
    }

    pub(crate) fn clear(&mut self) {
        self.boxes.clear();
    }

    fn base_delay(rng: &mut impl GameRng) -> f64 {
        f64::from(CRATESPAWNTIMEBASE + rng.rand_int(CRATESPAWNTIMERANDOM))
    }

    pub(crate) fn set_enabled(&mut self, weapons: &[WeaponKind]) {
        self.enabled = WeaponKind::IMPLEMENTED_SPECIALS
            .into_iter()
            .filter(|weapon| weapons.contains(weapon))
            .collect();
        // 开启全部 7 种武器（标准全道具池）时同时开启护盾与蛮牛；
        // 指定子集（专项训练/单武器测试）或空列表时关闭装备刷新，确保定向测试精确可控。
        if self.enabled.len() == WeaponKind::IMPLEMENTED_SPECIALS.len() {
            self.enabled_equipment = DEFAULT_CRATE_EQUIPMENT.to_vec();
        } else {
            self.enabled_equipment.clear();
        }
    }

    pub(crate) fn set_enabled_equipment(&mut self, equipment: &[EquipmentKind]) {
        self.enabled_equipment = DEFAULT_CRATE_EQUIPMENT
            .into_iter()
            .filter(|equip| equipment.contains(equip))
            .collect();
    }

    pub(crate) fn enabled(&self) -> &[WeaponKind] {
        &self.enabled
    }

    pub(crate) fn enabled_equipment(&self) -> &[EquipmentKind] {
        &self.enabled_equipment
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = (CrateSnapshot, CrateReward)> + '_ {
        self.boxes.iter().map(|item| (item.view, item.reward))
    }

    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        events: &mut Vec<SimEvent>,
    ) {
        self.boxes.retain_mut(|item| {
            if let Some(tank) = tanks.iter_mut().find(|tank| {
                tank.is_alive()
                    && item.touches(tank)
                    && match item.reward {
                        CrateReward::Weapon(_) => {
                            tank.weapon() == WeaponKind::Bullet
                                && tank.equipment() != Some(EquipmentKind::ElToro)
                        }
                        CrateReward::Equipment(EquipmentKind::Shield) => tank.equipment().is_none(),
                        CrateReward::Equipment(EquipmentKind::ElToro) => {
                            tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()
                        }
                    }
            }) {
                match item.reward {
                    CrateReward::Weapon(weapon) => tank.set_weapon(weapon),
                    CrateReward::Equipment(kind) => tank.equipment = Equipment::new(Some(kind)),
                }
                events.push(SimEvent::CratePicked {
                    reward: item.reward,
                    picker: tank.id(),
                    position: item.view.position,
                });
                return false;
            }
            let was_landed = item.view.landed;
            item.animate(maze.scale());
            if !was_landed && item.view.landed {
                events.push(SimEvent::CrateLanded {
                    position: item.view.position,
                });
            }
            true
        });
    }

    pub(crate) fn advance_spawn_timer(
        &mut self,
        maze: &Maze,
        tanks: &[Tank],
        rng: &mut impl GameRng,
        events: &mut Vec<SimEvent>,
    ) -> Option<crate::DropAttempt> {
        self.timer -= 1.0;
        if self.timer <= 0.0 {
            self.timer = (Self::base_delay(rng)
                + CRATESPAWNMAZESIZESCALE / self.reachable.len().max(1) as f64)
                * self.settings.spawn_interval_multiplier();
            let before = self.boxes.len();
            if !self.first_wave_done {
                self.first_wave_done = true;
                self.try_spawn_fair_first_wave(maze, tanks, rng, events);
            } else {
                self.try_spawn(maze, tanks, rng, events);
            }
            // Observation only: retain the original timer, branches and RNG order verbatim.
            return Some(match self.boxes.len() - before {
                0 if before >= self.settings.max_crates() => crate::DropAttempt::Full,
                0 => crate::DropAttempt::NoPosition,
                n => crate::DropAttempt::Placed(n),
            });
        }
        None
    }

    fn roll_reward(&self, rng: &mut impl GameRng) -> Option<CrateReward> {
        let pool_len = self.enabled.len() + self.enabled_equipment.len();
        if pool_len == 0 {
            return None;
        }
        let pick = rng.rand_int(pool_len as u32) as usize;
        Some(if let Some(&weapon) = self.enabled.get(pick) {
            CrateReward::Weapon(weapon)
        } else {
            CrateReward::Equipment(self.enabled_equipment[pick - self.enabled.len()])
        })
    }

    /// 第一波公平等距刷箱：按场上当前剩余存活人数刷出 `ceil(存活数 / 2)` 个箱子（受上限约束），
    /// 每个箱子选在到场上所有存活坦克迷宫最短路径距离最相等的格子；之后所有波次恢复原版随机刷箱。
    fn try_spawn_fair_first_wave(
        &mut self,
        maze: &Maze,
        tanks: &[Tank],
        rng: &mut impl GameRng,
        events: &mut Vec<SimEvent>,
    ) -> bool {
        let cap = self.settings.max_crates();
        if self.boxes.len() >= cap || self.reachable.is_empty() {
            return false;
        }
        let alive_cells: Vec<Cell> = tanks
            .iter()
            .filter(|tank| tank.is_alive())
            .filter_map(|tank| maze.cell_at(tank.pose().position))
            .collect();
        if alive_cells.len() <= 1 {
            return self.try_spawn(maze, tanks, rng, events);
        }
        let desired = ((alive_cells.len() + 1) / 2).min(cap.saturating_sub(self.boxes.len()));
        if desired == 0 {
            return false;
        }
        let fields: Vec<_> = alive_cells
            .iter()
            .filter_map(|&c| maze.distances_from(c))
            .collect();
        if fields.is_empty() {
            return self.try_spawn(maze, tanks, rng, events);
        }

        // 为每个可达候选格计算到全部存活坦克的迷宫距离极差（越小越等距）与均方差
        let mut candidates: Vec<(bool, f64, f64, f64, Cell)> = Vec::new();
        for &cell in &self.reachable {
            if self.boxes.iter().any(|item| item.cell == cell)
                || alive_cells.iter().any(|&tc| tc == cell)
            {
                continue;
            }
            let mut min_d = f64::INFINITY;
            let mut max_d = 0.0_f64;
            let mut sum_d = 0.0_f64;
            let mut valid = true;
            let mut dists = [0.0_f64; crate::MAX_TANKS];
            let count = fields.len().min(crate::MAX_TANKS);
            for (idx, field) in fields.iter().take(count).enumerate() {
                let Some(d) = field.distance_to(cell) else {
                    valid = false;
                    break;
                };
                dists[idx] = d;
                min_d = min_d.min(d);
                max_d = max_d.max(d);
                sum_d += d;
            }
            if !valid {
                continue;
            }
            let mean_d = sum_d / count as f64;
            let abs_dev: f64 = dists[..count].iter().map(|d| (d - mean_d).abs()).sum::<f64>()
                / count as f64;
            let spread = max_d - min_d;
            let too_close = alive_cells
                .iter()
                .any(|&tc| cell.x.abs_diff(tc.x) + cell.y.abs_diff(tc.y) <= 1);
            candidates.push((too_close, spread, abs_dev, mean_d, cell));
        }

        candidates.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.3.total_cmp(&b.3))
                .then_with(|| a.4.x.cmp(&b.4.x))
                .then_with(|| a.4.y.cmp(&b.4.y))
        });

        let mut spawned = 0usize;
        let mut chosen: Vec<Cell> = Vec::with_capacity(desired);
        // 优先挑选彼此不相邻的等距格，若格子紧张再放宽相邻限制
        for allow_adjacent in [false, true] {
            for &(_, _, _, _, cell) in &candidates {
                if spawned >= desired {
                    break;
                }
                if chosen.contains(&cell) {
                    continue;
                }
                if !allow_adjacent
                    && chosen
                        .iter()
                        .any(|&c| cell.x.abs_diff(c.x) + cell.y.abs_diff(c.y) <= 1)
                {
                    continue;
                }
                let Some(reward) = self.roll_reward(rng) else {
                    return spawned > 0;
                };
                let angle_deg = rng.rand_01() * 90.0 - 45.0;
                let pickup = CratePickup::new(cell, maze, angle_deg, reward);
                events.push(SimEvent::CrateSpawned {
                    reward,
                position: pickup.view.position,
                });
                self.boxes.push(pickup);
                chosen.push(cell);
                spawned += 1;
            }
        }
        spawned > 0
    }

    pub(crate) fn try_spawn(
        &mut self,
        maze: &Maze,
        tanks: &[Tank],
        rng: &mut impl GameRng,
        events: &mut Vec<SimEvent>,
    ) -> bool {
        if self.boxes.len() >= self.settings.max_crates() || self.reachable.is_empty() {
            return false;
        }
        let occupied: Vec<_> = tanks
            .iter()
            .filter(|tank| tank.is_alive())
            .filter_map(|tank| maze.cell_at(tank.pose().position))
            .collect();
        let pool = &self.reachable;
        for attempt in 0..6 {
            let cell = pool[rng.rand_int(pool.len() as u32) as usize];
            // AS1 draws a sixth candidate but its spawn condition rejects that attempt.
            if attempt == 5 {
                break;
            }
            if self.boxes.iter().any(|item| item.cell == cell)
                || occupied
                    .iter()
                    .any(|tank| cell.x.abs_diff(tank.x) + cell.y.abs_diff(tank.y) <= 1)
            {
                continue;
            }
            let pool_len = self.enabled.len() + self.enabled_equipment.len();
            if pool_len == 0 {
                return false;
            }
            let angle_deg = rng.rand_01() * 90.0 - 45.0;
            let pick = rng.rand_int(pool_len as u32) as usize;
            let reward = if let Some(&weapon) = self.enabled.get(pick) {
                CrateReward::Weapon(weapon)
            } else {
                CrateReward::Equipment(self.enabled_equipment[pick - self.enabled.len()])
            };
            let pickup = CratePickup::new(cell, maze, angle_deg, reward);
            events.push(SimEvent::CrateSpawned {
                reward,
                position: pickup.view.position,
            });
            self.boxes.push(pickup);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SplitMix64, TankPose};

    fn corridor() -> (Maze, Tank) {
        let edges: Vec<_> = (1..8)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(8, 1, &edges).unwrap();
        let position = maze.cell_center(Cell::new(0, 0)).unwrap();
        let tank = Tank::new(0, TankPose::new(position, 0.0), maze.scale());
        (maze, tank)
    }

    #[test]
    fn timer_area_cap_and_manhattan_spacing_are_enforced() {
        assert_eq!(
            (
                CRATESPAWNTIMEBASE,
                CRATESPAWNTIMERANDOM,
                CRATESPAWNMAZESIZESCALE,
                MAX_CRATES
            ),
            (350, 200, 2000.0, 3)
        );
        let (maze, tank) = corridor();
        let mut rng = SplitMix64::new(7);
        let tanks = [tank];
        let mut system = CrateSystem::new(&maze, &tanks, CrateSettings::default(), &mut rng);
        assert!((350.0..550.0).contains(&system.timer));
        let mut events = Vec::new();
        system.timer = 2.0;
        system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
        assert!(system.boxes.is_empty());
        system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
        assert!((600.0..800.0).contains(&system.timer));
        assert_eq!(system.boxes[0].view.scale, 0.0);
        for _ in 0..8 {
            system.try_spawn(&maze, &tanks, &mut rng, &mut events);
        }
        assert_eq!(system.boxes.len(), 3);
        for (i, item) in system.boxes.iter().enumerate() {
            assert!(item.cell.x >= 2);
            assert!(system.boxes[..i]
                .iter()
                .all(|other| other.cell != item.cell));
        }
    }

    #[test]
    fn first_and_later_crate_spawns_apply_the_configured_multiplier() {
        let (maze, tank) = corridor();
        let tanks = [tank];
        for multiplier in [0.05, 1.0, 2.0] {
            let mut rng = SplitMix64::new(7);
            let first_delay =
                (CrateSystem::base_delay(&mut rng.clone()) * multiplier).ceil() as u32;
            let mut system =
                CrateSystem::new(&maze, &tanks, CrateSettings::new(10, multiplier), &mut rng);
            let mut events = Vec::new();
            for _ in 1..first_delay {
                system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
                assert!(system.boxes.is_empty());
            }
            let later_delay = (CrateSystem::base_delay(&mut rng.clone())
                + CRATESPAWNMAZESIZESCALE / 8.0)
                * multiplier;
            system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
            assert_eq!(system.boxes.len(), 1);
            assert_eq!(system.timer, later_delay);
            for _ in 1..(later_delay.ceil() as u32) {
                system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
                assert_eq!(system.boxes.len(), 1);
            }
            system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
            assert_eq!(system.boxes.len(), 2);
        }
    }

    #[test]
    fn box_overshoots_and_lands_then_only_an_unarmed_tank_can_collect() {
        let (maze, tank) = corridor();
        let mut rng = SplitMix64::new(5);
        let scale = maze.scale();
        let mut tanks = [tank];
        let mut system = CrateSystem::new(&maze, &tanks, CrateSettings::default(), &mut rng);
        system.set_enabled(&[WeaponKind::Mine, WeaponKind::Homing, WeaponKind::Homing]);
        assert_eq!(system.enabled(), &[WeaponKind::Homing, WeaponKind::Mine]);
        system.set_enabled(&[WeaponKind::Homing]);
        tanks[0].set_weapon(WeaponKind::Frag);
        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Weapon(WeaponKind::Homing),
        ));
        let mut events = Vec::new();
        let mut overshot = false;
        for _ in 0..50 {
            system.advance(&maze, &mut tanks, &mut events);
            overshot |= system.boxes[0].view.scale > scale * 1.5 / 100.0;
        }
        assert!(events
            .iter()
            .any(|ev| matches!(ev, SimEvent::CrateLanded { .. })));
        let (item, reward) = system.views().next().unwrap();
        assert_eq!(reward, CrateReward::Weapon(WeaponKind::Homing));
        assert!(overshot && item.landed);
        assert_eq!(item.scale, scale * 1.5 / 100.0);
        assert_eq!(CRATE_HALF_SIZE, 10.0);
        assert_eq!(tanks[0].weapon(), WeaponKind::Frag);
        system.set_enabled(&[WeaponKind::Mine]);
        tanks[0].set_weapon(WeaponKind::Bullet);
        events.clear();
        system.advance(&maze, &mut tanks, &mut events);
        assert!(system.boxes.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Homing);
        assert!(matches!(
            events.as_slice(),
            [SimEvent::CratePicked { picker: 0, .. }]
        ));
    }

    #[test]
    fn default_pool_spawns_shield_and_el_toro_with_authentic_pickup_rules() {
        let (maze, tank) = corridor();
        let mut rng = SplitMix64::new(4399);
        let mut tanks = [tank];
        let mut system = CrateSystem::new(&maze, &tanks, CrateSettings::new(64, 1.0), &mut rng);
        assert_eq!(system.enabled(), &WeaponKind::IMPLEMENTED_SPECIALS);
        assert_eq!(system.enabled_equipment(), &DEFAULT_CRATE_EQUIPMENT);

        // Verify both Shield and ElToro naturally appear in default crate drops.
        let mut seen_shield = false;
        let mut seen_toro = false;
        let mut seen_weapons = 0usize;
        let mut events = Vec::new();
        for _ in 0..80 {
            system.boxes.clear();
            if system.try_spawn(&maze, &tanks, &mut rng, &mut events) {
                match system.boxes[0].reward {
                    CrateReward::Equipment(EquipmentKind::Shield) => seen_shield = true,
                    CrateReward::Equipment(EquipmentKind::ElToro) => seen_toro = true,
                    CrateReward::Weapon(_) => seen_weapons += 1,
                }
            }
        }
        assert!(seen_shield, "Shield must spawn in default crate pool");
        assert!(seen_toro, "ElToro must spawn in default crate pool");
        assert!(seen_weapons > 0, "Weapons must still spawn in default crate pool");

        // Tank with Laser CAN pick up Shield, CANNOT pick up a second Shield or ElToro.
        system.boxes.clear();
        tanks[0].set_weapon(WeaponKind::Laser);
        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Equipment(EquipmentKind::ElToro),
        ));
        system.advance(&maze, &mut tanks, &mut events);
        assert_eq!(system.boxes.len(), 1, "Laser tank must not pick up ElToro");
        assert_eq!(tanks[0].equipment(), None);

        system.boxes.clear();
        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Equipment(EquipmentKind::Shield),
        ));
        system.advance(&maze, &mut tanks, &mut events);
        assert!(system.boxes.is_empty(), "Laser tank must pick up Shield");
        assert_eq!(tanks[0].equipment(), Some(EquipmentKind::Shield));
        assert_eq!(tanks[0].weapon(), WeaponKind::Laser);

        // Tank already holding Shield CANNOT consume a second Shield crate.
        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Equipment(EquipmentKind::Shield),
        ));
        system.advance(&maze, &mut tanks, &mut events);
        assert_eq!(
            system.boxes.len(),
            1,
            "Tank with active Shield must not consume a second Shield crate"
        );

        // Unarmed tank with no equipment CAN pick up ElToro, and then cannot pick up Weapon or Shield.
        system.boxes.clear();
        tanks[0].set_weapon(WeaponKind::Bullet);
        tanks[0].equipment = Equipment::None;
        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Equipment(EquipmentKind::ElToro),
        ));
        system.advance(&maze, &mut tanks, &mut events);
        assert!(system.boxes.is_empty(), "Unarmed tank must pick up ElToro");
        assert_eq!(tanks[0].equipment(), Some(EquipmentKind::ElToro));

        system.boxes.push(CratePickup::new(
            Cell::new(0, 0),
            &maze,
            0.0,
            CrateReward::Equipment(EquipmentKind::Shield),
        ));
        system.advance(&maze, &mut tanks, &mut events);
        assert_eq!(system.boxes.len(), 1, "ElToro tank must not pick up Shield");
    }

    #[test]
    fn first_wave_spawns_equidistant_crates_scaled_by_alive_count_then_falls_back_to_original() {
        // 7x1 straight corridor: Tank 0 at (0,0), Tank 1 at (6,0) -> exact equidistant cell is (3,0)!
        let edges: Vec<_> = (1..7)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(7, 1, &edges).unwrap();
        let t0 = Tank::new(0, TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 0.0), maze.scale());
        let t1 = Tank::new(1, TankPose::new(maze.cell_center(Cell::new(6, 0)).unwrap(), 0.0), maze.scale());
        let tanks = [t0, t1];
        let mut rng = SplitMix64::new(4399);
        let mut system = CrateSystem::new(&maze, &tanks, CrateSettings::new(5, 1.0), &mut rng);
        assert!(!system.first_wave_done());
        let mut events = Vec::new();
        system.timer = 1.0;
        system.advance_spawn_timer(&maze, &tanks, &mut rng, &mut events);
        assert!(system.first_wave_done());
        assert_eq!(system.boxes.len(), 1, "2 alive tanks -> 1 equidistant crate on wave 1");
        assert_eq!(events.len(), 1);
        assert_eq!(
            system.boxes[0].cell,
            Cell::new(3, 0),
            "first wave crate must land on the exact equidistant midpoint (3,0)"
        );

        // 5 alive tanks on an open 7x3 grid -> ceil(5/2) = 3 crates on wave 1!
        let mut grid_edges = Vec::new();
        for y in 0..3 {
            for x in 0..7 {
                if x + 1 < 7 {
                    grid_edges.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < 3 {
                    grid_edges.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        let maze5 = Maze::from_passages(7, 3, &grid_edges).unwrap();
        let pos = |x, y| maze5.cell_center(Cell::new(x, y)).unwrap();
        let tanks5 = [
            Tank::new(0, TankPose::new(pos(0, 0), 0.0), maze5.scale()),
            Tank::new(1, TankPose::new(pos(0, 2), 0.0), maze5.scale()),
            Tank::new(2, TankPose::new(pos(6, 0), 0.0), maze5.scale()),
            Tank::new(3, TankPose::new(pos(6, 2), 0.0), maze5.scale()),
            Tank::new(4, TankPose::new(pos(6, 1), 0.0), maze5.scale()),
        ];
        let mut system5 = CrateSystem::new(&maze5, &tanks5, CrateSettings::new(5, 1.0), &mut rng);
        let mut events5 = Vec::new();
        system5.timer = 1.0;
        system5.advance_spawn_timer(&maze5, &tanks5, &mut rng, &mut events5);
        assert_eq!(system5.boxes.len(), 3, "5 alive tanks -> 3 equidistant crates on wave 1");
        assert_eq!(events5.len(), 3);
        for item in &system5.boxes {
            assert!(
                (2..=4).contains(&item.cell.x),
                "equidistant crates for left vs right 2v3 should cluster near the middle columns, got {:?}",
                item.cell
            );
        }
    }
}

#[cfg(test)]
mod mode_contract {
    use super::*;
    use crate::{Battle,BattleOptions,MatchMode,DropAttempt,SplitMix64,TankPose,TankInput};
    #[test]
    fn t12_airborne_contact_eligibility_and_sim_approximation() {
        let maze=Maze::from_passages(2,1,&[(Cell::new(0,0),Cell::new(1,0))]).unwrap();
        let origin=maze.cell_center(Cell::new(0,0)).unwrap();
        let reward=CrateReward::Weapon(WeaponKind::Mine);
        let mut tanks=[Tank::new(0,TankPose::new(origin,0.0),maze.scale())];
        for (cell,eligible,immediate) in [(0,true,true),(1,true,false),(0,false,false)] {
            let mut system=CrateSystem::new(&maze,&tanks,CrateSettings::default(),&mut SplitMix64::new(1));
            system.boxes.push(CratePickup::new(Cell::new(cell,0),&maze,0.0,reward));
            tanks[0].set_weapon(if eligible {WeaponKind::Bullet}else{WeaponKind::Laser});
            let mut events=vec![];
            system.advance(&maze,&mut tanks,&mut events);
            assert_eq!(events.len(),usize::from(immediate));
            for _ in 0..40 {system.advance(&maze,&mut tanks,&mut events);}
            if immediate {
                assert!(matches!(events.as_slice(),[SimEvent::CratePicked{picker:0,..}]));
            } else {
                assert!(matches!(events.as_slice(),[SimEvent::CrateLanded{..}]));
                if cell==0 {
                    tanks[0].set_weapon(WeaponKind::Bullet);
                    system.advance(&maze,&mut tanks,&mut events);
                    assert!(matches!(events.as_slice(),[SimEvent::CrateLanded{..},SimEvent::CratePicked{..}]));
                }
            }
        }
        // Same visible airborne box near the hull edge: true size=0 vs simulator half target.
        let mut actual=CratePickup::new(Cell::new(0,0),&maze,0.0,reward);
        let mismatch=(1..50).find(|offset|{
            actual.view.position.x=origin.x+f64::from(*offset)*maze.scale()/100.0;
            let sim=CrateSystem::from_sim(&maze,&[(actual.view.position,reward,false)]);
            !actual.touches(&tanks[0]) && sim.boxes[0].touches(&tanks[0])
        });
        assert!(mismatch.is_some(),"airborne scale approximation no longer differs: update guide");
    }

    #[test]
    fn t12_capacity_failure_rng_and_pickup_before_schedule(){
        let mut b=Battle::new_configured_round(2,BattleOptions::default(),None,4399,false,false).unwrap();
        b.start_mode(MatchMode::Brawl,4399,0);
        let idle=[TankInput::default();2];
        for _ in 0..124 {b.step(&idle).unwrap();}
        let mut full=b.clone();
        let filler=full.crates.boxes[0].clone();
        full.crates.boxes.resize(3,filler);
        let mut pickup=full.clone();
        let mut failed=b.clone();
        let cell=b.maze().cell_at(b.tanks()[0].pose().position).unwrap();
        failed.crates.reachable=vec![cell];
        pickup.crates.boxes[0]=CratePickup::new(cell,b.maze(),0.0,CrateReward::Weapon(WeaponKind::Mine));
        let rng=&b.mode_state.as_ref().unwrap().rng;
        full.step(&idle).unwrap(); failed.step(&idle).unwrap(); pickup.step(&idle).unwrap();
        assert_eq!(full.last_drop_attempt(),Some(DropAttempt::Full));
        assert_eq!(&full.mode_state.as_ref().unwrap().rng,rng);
        assert_eq!(failed.last_drop_attempt(),Some(DropAttempt::NoPosition));
        assert_ne!(&failed.mode_state.as_ref().unwrap().rng,rng);
        assert!(pickup.last_events().iter().any(|e|matches!(e,SimEvent::CratePicked{picker:0,..})));
        assert_ne!(pickup.last_drop_attempt(),Some(DropAttempt::Full));
        full.crates.boxes.clear();
        for _ in 126..175 {full.step(&idle).unwrap();failed.step(&idle).unwrap();assert_eq!(full.last_drop_attempt(),None);assert_eq!(failed.last_drop_attempt(),None);}
        full.step(&idle).unwrap();failed.step(&idle).unwrap();
        assert!(full.last_drop_attempt().is_some());
        assert_eq!(failed.last_drop_attempt(),Some(DropAttempt::NoPosition));
    }
}
