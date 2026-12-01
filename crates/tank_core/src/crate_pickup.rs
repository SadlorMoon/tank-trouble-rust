//! 道具箱刷新、落地动画与四角拾取判定。

use crate::{Cell, GameRng, Maze, Point, Tank, WeaponKind};

pub const CRATESPAWNTIMEBASE: u32 = 350;
pub const CRATESPAWNTIMERANDOM: u32 = 200;
pub const CRATESPAWNMAZESIZESCALE: f64 = 2000.0;
pub const MAX_CRATES: usize = 3;
pub const CRATE_HALF_SIZE: f64 = 10.0;
pub const CRATE_TARGET_SCALE: f64 = 1.5;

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
    scale_speed: f64,
}

impl CratePickup {
    fn new(cell: Cell, maze: &Maze, rng: &mut impl GameRng) -> Self {
        Self {
            cell,
            view: CrateSnapshot {
                position: maze.cell_center(cell).expect("道具箱位于有效格内"),
                angle_deg: rng.rand_01() * 90.0 - 45.0,
                scale: 0.0,
                landed: false,
            },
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
        let (sin, cos) = self.view.angle_deg.to_radians().sin_cos();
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
    timer: f64,
    reachable: Vec<Cell>,
    boxes: Vec<CratePickup>,
    enabled: Vec<WeaponKind>,
}

impl CrateSystem {
    pub(crate) fn new(maze: &Maze, tanks: &[Tank], rng: &mut impl GameRng) -> Self {
        let mut reachable = Vec::new();
        for cell in tanks
            .iter()
            .filter_map(|tank| maze.cell_at(tank.pose().position))
        {
            if !reachable.contains(&cell) {
                reachable.extend(maze.reachable_from(cell));
            }
        }
        Self {
            timer: Self::base_delay(rng),
            reachable,
            boxes: Vec::new(),
            enabled: WeaponKind::IMPLEMENTED_SPECIALS.to_vec(),
        }
    }

    fn base_delay(rng: &mut impl GameRng) -> f64 {
        f64::from(CRATESPAWNTIMEBASE + rng.rand_int(CRATESPAWNTIMERANDOM))
    }

    pub(crate) fn set_enabled(&mut self, weapons: &[WeaponKind]) {
        self.enabled = WeaponKind::IMPLEMENTED_SPECIALS
            .into_iter()
            .filter(|weapon| weapons.contains(weapon))
            .collect();
    }

    pub(crate) fn enabled(&self) -> &[WeaponKind] {
        &self.enabled
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = CrateSnapshot> + '_ {
        self.boxes.iter().map(|item| item.view)
    }

    pub(crate) fn advance(&mut self, maze: &Maze, tanks: &mut [Tank], rng: &mut impl GameRng) {
        self.timer -= 1.0;
        if self.timer <= 0.0 {
            self.timer = Self::base_delay(rng)
                + CRATESPAWNMAZESIZESCALE / self.reachable.len().max(1) as f64;
            self.try_spawn(maze, tanks, rng);
        }
        self.boxes.retain_mut(|item| {
            if let Some(tank) = tanks.iter_mut().find(|tank| {
                !self.enabled.is_empty()
                    && tank.is_alive()
                    && tank.weapon() == WeaponKind::Bullet
                    && tank.equipment() != Some(crate::EquipmentKind::ElToro)
                    && item.touches(tank)
            }) {
                let choice = rng.rand_int(self.enabled.len() as u32) as usize;
                tank.set_weapon(self.enabled[choice]);
                return false;
            }
            item.animate(maze.scale());
            true
        });
    }

    pub(crate) fn try_spawn(&mut self, maze: &Maze, tanks: &[Tank], rng: &mut impl GameRng) {
        if self.boxes.len() >= MAX_CRATES || self.enabled.is_empty() {
            return;
        }
        let occupied: Vec<_> = tanks
            .iter()
            .filter(|tank| tank.is_alive())
            .filter_map(|tank| maze.cell_at(tank.pose().position))
            .collect();
        let candidates: Vec<_> = self
            .reachable
            .iter()
            .copied()
            .filter(|&cell| {
                !self.boxes.iter().any(|item| item.cell == cell)
                    && occupied
                        .iter()
                        .all(|tank| cell.x.abs_diff(tank.x) + cell.y.abs_diff(tank.y) > 1)
            })
            .collect();
        if !candidates.is_empty() {
            let cell = candidates[rng.rand_int(candidates.len() as u32) as usize];
            self.boxes.push(CratePickup::new(cell, maze, rng));
        }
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
        let mut tanks = [tank];
        let mut system = CrateSystem::new(&maze, &tanks, &mut rng);
        assert!((350.0..550.0).contains(&system.timer));
        system.timer = 2.0;
        system.advance(&maze, &mut tanks, &mut rng);
        assert!(system.boxes.is_empty());
        system.advance(&maze, &mut tanks, &mut rng);
        assert!((600.0..800.0).contains(&system.timer));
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
    fn box_overshoots_and_lands_then_only_an_unarmed_tank_can_collect() {
        let (maze, tank) = corridor();
        let mut rng = SplitMix64::new(5);
        let scale = maze.scale();
        let mut tanks = [tank];
        let mut system = CrateSystem::new(&maze, &tanks, &mut rng);
        system.set_enabled(&[WeaponKind::Mine, WeaponKind::Homing, WeaponKind::Homing]);
        assert_eq!(system.enabled(), &[WeaponKind::Homing, WeaponKind::Mine]);
        system.set_enabled(&[WeaponKind::Homing]);
        tanks[0].set_weapon(WeaponKind::Frag);
        system
            .boxes
            .push(CratePickup::new(Cell::new(0, 0), &maze, &mut rng));
        let mut overshot = false;
        for _ in 0..50 {
            system.advance(&maze, &mut tanks, &mut rng);
            overshot |= system.boxes[0].view.scale > scale * 1.5 / 100.0;
        }
        let item = system.views().next().unwrap();
        assert!(overshot && item.landed);
        assert_eq!(item.scale, scale * 1.5 / 100.0);
        assert_eq!(CRATE_HALF_SIZE, 10.0);
        assert_eq!(tanks[0].weapon(), WeaponKind::Frag);
        tanks[0].set_weapon(WeaponKind::Bullet);
        system.advance(&maze, &mut tanks, &mut rng);
        assert!(system.boxes.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Homing);
    }
}
