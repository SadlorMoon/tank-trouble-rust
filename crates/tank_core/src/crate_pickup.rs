//! 道具箱刷新、落地动画与四角拾取判定。

use std::sync::Arc;

use crate::{Cell, CrateSettings, GameRng, Maze, Point, Tank, WeaponKind};

pub const CRATESPAWNTIMEBASE: u32 = 350;
pub const CRATESPAWNTIMERANDOM: u32 = 200;
pub const CRATESPAWNMAZESIZESCALE: f64 = 2000.0;
pub const MAX_CRATES: usize = 3;
pub const CRATE_HALF_SIZE: f64 = 10.0;
pub const CRATE_TARGET_SCALE: f64 = 1.5;
pub const AIRDROP_TELEGRAPH_TICKS: u32 = 75;
pub const AIRDROP_INTERVAL_TICKS: u32 = 350;

/// 高价值空投箱奖励类型：强力主武器或独立装备（护盾 / 蛮牛 / 电击盾）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirdropReward {
    Weapon(WeaponKind),
    Equipment(crate::EquipmentKind),
}

/// 空投箱表现快照（`ticks_left > 0` 为 3 秒预告圈，`ticks_left == 0` 为已落地可拾取高价值箱）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirdropSnapshot {
    pub position: Point,
    pub cell: Cell,
    pub ticks_left: u32,
    pub total_ticks: u32,
    pub reward: AirdropReward,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AirdropSystem {
    enabled: bool,
    timer: u32,
    drops: Vec<AirdropSnapshot>,
}

const AIRDROP_POOL: [AirdropReward; 8] = [
    AirdropReward::Weapon(WeaponKind::Laser),
    AirdropReward::Weapon(WeaponKind::DeathRay),
    AirdropReward::Weapon(WeaponKind::Homing),
    AirdropReward::Weapon(WeaponKind::RcMissile),
    AirdropReward::Weapon(WeaponKind::Gatling),
    AirdropReward::Equipment(crate::EquipmentKind::Shield),
    AirdropReward::Equipment(crate::EquipmentKind::ElectroShield),
    AirdropReward::Equipment(crate::EquipmentKind::ElToro),
];

impl AirdropSystem {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            timer: if enabled { AIRDROP_INTERVAL_TICKS / 2 } else { 0 },
            drops: Vec::new(),
        }
    }

    pub(crate) fn reset_round(&mut self) {
        self.drops.clear();
        self.timer = if self.enabled { AIRDROP_INTERVAL_TICKS / 2 } else { 0 };
    }

    pub(crate) fn views(&self) -> &[AirdropSnapshot] {
        &self.drops
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        w.write_bool(self.enabled);
        w.write_u32(self.timer);
        w.write_u32(self.drops.len() as u32);
        for d in &self.drops {
            w.write_point(d.position);
            w.write_cell(d.cell);
            w.write_u32(d.ticks_left);
            w.write_u32(d.total_ticks);
            match d.reward {
                AirdropReward::Weapon(wk) => {
                    w.write_u8(0);
                    w.write_weapon(wk);
                }
                AirdropReward::Equipment(eq) => {
                    w.write_u8(1);
                    w.write_equipment_kind(eq);
                }
            }
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let enabled = r.read_bool()?;
        let timer = r.read_u32()?;
        let len = r.read_len(32)?;
        let mut drops = Vec::with_capacity(len);
        for _ in 0..len {
            let position = r.read_point()?;
            let cell = r.read_cell()?;
            let ticks_left = r.read_u32()?;
            let total_ticks = r.read_u32()?;
            let reward = match r.read_u8()? {
                0 => AirdropReward::Weapon(r.read_weapon()?),
                1 => AirdropReward::Equipment(r.read_equipment_kind()?),
                v => return Err(format!("未知空投奖励类型: {v}")),
            };
            drops.push(AirdropSnapshot {
                position,
                cell,
                ticks_left,
                total_ticks,
                reward,
            });
        }
        Ok(Self {
            enabled,
            timer,
            drops,
        })
    }

    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        rng: &mut impl GameRng,
    ) {
        if !self.enabled {
            return;
        }
        let pickup_r = maze.scale() * 0.42;
        let pickup_r2 = pickup_r * pickup_r;
        self.drops.retain_mut(|drop| {
            if drop.ticks_left > 0 {
                drop.ticks_left -= 1;
                return true;
            }
            for tank in tanks.iter_mut().filter(|t| t.is_alive()) {
                let p = tank.pose().position;
                let dx = p.x - drop.position.x;
                let dy = p.y - drop.position.y;
                if dx * dx + dy * dy <= pickup_r2 {
                    match drop.reward {
                        AirdropReward::Weapon(w) => {
                            if tank.equipment() == Some(crate::EquipmentKind::ElToro) {
                                tank.equipment = crate::equipment::Equipment::None;
                            }
                            tank.set_weapon(w);
                            return false;
                        }
                        AirdropReward::Equipment(eq) => {
                            if eq == crate::EquipmentKind::ElToro && tank.weapon() != WeaponKind::Bullet {
                                tank.set_weapon(WeaponKind::Bullet);
                            }
                            tank.equipment = crate::equipment::Equipment::new(Some(eq));
                            return false;
                        }
                    }
                }
            }
            true
        });

        if self.drops.len() >= 2 {
            return;
        }
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer = AIRDROP_INTERVAL_TICKS;
        let (w, h) = maze.dimensions();
        let center = Point::new(f64::from(w) * maze.scale() * 0.5, f64::from(h) * maze.scale() * 0.5);
        // 优先在偏中路的可达格中选择空投落点，激发团战争夺。
        let origin = tanks
            .iter()
            .find(|t| t.is_alive())
            .and_then(|t| maze.cell_at(t.pose().position))
            .unwrap_or(Cell::new(w / 2, h / 2));
        let mut candidates = maze.reachable_from(origin);
        candidates.retain(|&c| !self.drops.iter().any(|d| d.cell == c));
        if candidates.is_empty() {
            return;
        }
        candidates.sort_by(|&a, &b| {
            let pa = maze.cell_center(a).unwrap_or(center);
            let pb = maze.cell_center(b).unwrap_or(center);
            let da = crate::det_math::hypot(pa.x - center.x, pa.y - center.y);
            let db = crate::det_math::hypot(pb.x - center.x, pb.y - center.y);
            da.total_cmp(&db)
        });
        let top_k = (candidates.len() / 2).max(1);
        let cell = candidates[rng.rand_int(top_k as u32) as usize];
        let position = maze.cell_center(cell).expect("空投格必有效");
        let reward = AIRDROP_POOL[rng.rand_int(AIRDROP_POOL.len() as u32) as usize];
        self.drops.push(AirdropSnapshot {
            position,
            cell,
            ticks_left: AIRDROP_TELEGRAPH_TICKS,
            total_ticks: AIRDROP_TELEGRAPH_TICKS,
            reward,
        });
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
    weapon: WeaponKind,
    scale_speed: f64,
}

impl CratePickup {
    fn new(cell: Cell, maze: &Maze, angle_deg: f64, weapon: WeaponKind) -> Self {
        Self {
            cell,
            view: CrateSnapshot {
                position: maze.cell_center(cell).expect("道具箱位于有效格内"),
                angle_deg,
                scale: 0.0,
                landed: false,
            },
            weapon,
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
    reachable: Arc<[Cell]>,
    boxes: Vec<CratePickup>,
    enabled: Arc<[WeaponKind]>,
}

impl CrateSystem {
    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            settings,
            timer,
            reachable,
            boxes,
            enabled,
        } = self;
        w.write_crate_settings(*settings);
        w.write_f64(*timer);
        w.write_u32(reachable.len() as u32);
        for &cell in reachable.iter() {
            w.write_cell(cell);
        }
        w.write_u32(boxes.len() as u32);
        for b in boxes {
            let CratePickup {
                cell,
                view,
                weapon,
                scale_speed,
            } = b;
            w.write_cell(*cell);
            w.write_point(view.position);
            w.write_f64(view.angle_deg);
            w.write_f64(view.scale);
            w.write_bool(view.landed);
            w.write_weapon(*weapon);
            w.write_f64(*scale_speed);
        }
        w.write_u32(enabled.len() as u32);
        for &weapon in enabled.iter() {
            w.write_weapon(weapon);
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let settings = r.read_crate_settings()?;
        let timer = r.read_f64()?;
        let r_len = r.read_len(4096)?;
        let mut reachable = Vec::with_capacity(r_len);
        for _ in 0..r_len {
            reachable.push(r.read_cell()?);
        }
        let b_len = r.read_len(64)?;
        let mut boxes = Vec::with_capacity(b_len);
        for _ in 0..b_len {
            let cell = r.read_cell()?;
            let view = CrateSnapshot {
                position: r.read_point()?,
                angle_deg: r.read_f64()?,
                scale: r.read_f64()?,
                landed: r.read_bool()?,
            };
            let weapon = r.read_weapon()?;
            let scale_speed = r.read_f64()?;
            boxes.push(CratePickup {
                cell,
                view,
                weapon,
                scale_speed,
            });
        }
        let e_len = r.read_len(16)?;
        let mut enabled = Vec::with_capacity(e_len);
        for _ in 0..e_len {
            enabled.push(r.read_weapon()?);
        }
        Ok(Self {
            settings,
            timer,
            reachable: Arc::from(reachable),
            boxes,
            enabled: Arc::from(enabled),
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
            timer: Self::base_delay(rng) * settings.spawn_interval_multiplier(),
            reachable: Arc::from([]),
            boxes: Vec::new(),
            enabled: Arc::from(WeaponKind::IMPLEMENTED_SPECIALS),
        };
        system.reset_round(maze, tanks);
        system
    }

    pub(crate) fn settings(&self) -> CrateSettings {
        self.settings
    }

    pub(crate) fn reset_round(&mut self, maze: &Maze, tanks: &[Tank]) {
        self.clear();
        self.reachable = tanks
            .first()
            .and_then(|tank| maze.cell_at(tank.pose().position))
            .map_or_else(
                || Arc::from([]),
                |start| Arc::from(maze.reachable_dfs(start)),
            );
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
            .collect::<Vec<_>>()
            .into();
    }

    pub(crate) fn enabled(&self) -> &[WeaponKind] {
        &self.enabled
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = (CrateSnapshot, WeaponKind)> + '_ {
        self.boxes.iter().map(|item| (item.view, item.weapon))
    }

    pub(crate) fn advance(&mut self, maze: &Maze, tanks: &mut [Tank]) {
        self.boxes.retain_mut(|item| {
            if let Some(tank) = tanks.iter_mut().find(|tank| {
                tank.is_alive()
                    && tank.weapon() == WeaponKind::Bullet
                    && tank.equipment() != Some(crate::EquipmentKind::ElToro)
                    && item.touches(tank)
            }) {
                tank.set_weapon(item.weapon);
                return false;
            }
            item.animate(maze.scale());
            true
        });
    }

    pub(crate) fn advance_spawn_timer(
        &mut self,
        maze: &Maze,
        tanks: &[Tank],
        rng: &mut impl GameRng,
    ) {
        self.timer -= 1.0;
        if self.timer <= 0.0 {
            self.timer = (Self::base_delay(rng)
                + CRATESPAWNMAZESIZESCALE / self.reachable.len().max(1) as f64)
                * self.settings.spawn_interval_multiplier();
            self.try_spawn(maze, tanks, rng);
        }
    }

    pub(crate) fn try_spawn(
        &mut self,
        maze: &Maze,
        tanks: &[Tank],
        rng: &mut impl GameRng,
    ) -> bool {
        if self.boxes.len() >= self.settings.max_crates() || self.reachable.is_empty() {
            return false;
        }
        let occupied: Vec<_> = tanks
            .iter()
            .filter(|tank| tank.is_alive())
            .filter_map(|tank| maze.cell_at(tank.pose().position))
            .collect();
        for attempt in 0..6 {
            let cell = self.reachable[rng.rand_int(self.reachable.len() as u32) as usize];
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
            if self.enabled.is_empty() {
                return false;
            }
            let angle_deg = rng.rand_01() * 90.0 - 45.0;
            let weapon = self.enabled[rng.rand_int(self.enabled.len() as u32) as usize];
            self.boxes
                .push(CratePickup::new(cell, maze, angle_deg, weapon));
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
        system.timer = 2.0;
        system.advance_spawn_timer(&maze, &tanks, &mut rng);
        assert!(system.boxes.is_empty());
        system.advance_spawn_timer(&maze, &tanks, &mut rng);
        assert!((600.0..800.0).contains(&system.timer));
        assert_eq!(system.boxes[0].view.scale, 0.0);
        for _ in 0..8 {
            system.try_spawn(&maze, &tanks, &mut rng);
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
            for _ in 1..first_delay {
                system.advance_spawn_timer(&maze, &tanks, &mut rng);
                assert!(system.boxes.is_empty());
            }
            let later_delay = (CrateSystem::base_delay(&mut rng.clone())
                + CRATESPAWNMAZESIZESCALE / 8.0)
                * multiplier;
            system.advance_spawn_timer(&maze, &tanks, &mut rng);
            assert_eq!(system.boxes.len(), 1);
            assert_eq!(system.timer, later_delay);
            for _ in 1..(later_delay.ceil() as u32) {
                system.advance_spawn_timer(&maze, &tanks, &mut rng);
                assert_eq!(system.boxes.len(), 1);
            }
            system.advance_spawn_timer(&maze, &tanks, &mut rng);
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
            WeaponKind::Homing,
        ));
        let mut overshot = false;
        for _ in 0..50 {
            system.advance(&maze, &mut tanks);
            overshot |= system.boxes[0].view.scale > scale * 1.5 / 100.0;
        }
        let (item, weapon) = system.views().next().unwrap();
        assert_eq!(weapon, WeaponKind::Homing);
        assert!(overshot && item.landed);
        assert_eq!(item.scale, scale * 1.5 / 100.0);
        assert_eq!(CRATE_HALF_SIZE, 10.0);
        assert_eq!(tanks[0].weapon(), WeaponKind::Frag);
        system.set_enabled(&[WeaponKind::Mine]);
        tanks[0].set_weapon(WeaponKind::Bullet);
        system.advance(&maze, &mut tanks);
        assert!(system.boxes.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Homing);
    }
}
