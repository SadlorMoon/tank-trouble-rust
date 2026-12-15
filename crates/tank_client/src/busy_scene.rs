//! T6.0 High-Load 8-Tank Combat Benchmark Harness (`BusyBenchHarness`).
//!
//! Drives an authentic `tank_core::Battle` with 8 named tanks across 4 teams in an open loop
//! maze, cycling all heavy 4399 weapons and equipment (ordinary bullet volleys, Gatling spin
//! streams, Frag bomb mid-air 40-fragment detonations, Homing missiles with locked-on smoke,
//! RC missiles with 90° radar cones, visible/armed Mines, dashed Laser aimers & bouncing Laser
//! beams, charging & wall-piercing Death Rays, multi-phase Shields with hex impact ripples,
//! and El Toro snort charges).
//!
//! Sustains 8 alive fighting tanks + 25～45 active projectiles/mines + active clouds, sparks,
//! lasers, death rays, and shields on **every single frame** across 5+ minutes (7500+ ticks).

use tank_core::bullet::{BULLET_LIFETIME, BULLET_MUZZLE_OFFSET, BULLET_SPEED, BULLET_SUBSTEPS};
use tank_core::{
    Battle, BattleSettings, Cell, CrateSettings, EquipmentKind, EquipmentSnapshot, GameRng, Hit,
    MazeOptions, Point, ProjectileKind, RoundPhase, SplitMix64, TankInput, TankPose, ToroPhase,
    WeaponKind,
};

use crate::interpolate::Interpolator;
use crate::painter::{Painter, Viewport};
use crate::render::{RenderOptions, SceneRenderer};
use crate::{BusyFrameCounts, RawAssetPack};

pub const BUSY_TANK_NAMES: [&str; 8] = [
    "红队先锋",
    "莱卡猎犬",
    "雷霆加特林",
    "死光狙击",
    "护盾重装",
    "追踪导弹",
    "破片风暴",
    "蛮牛冲锋",
];

const BUSY_TEAMS: [u8; 8] = [0, 0, 1, 1, 2, 2, 3, 3];
const WARMUP_TICKS: usize = 48;
const MIN_FLYING_PROJECTILES: usize = 27;
const MAX_FLYING_PROJECTILES: usize = 40;
const TARGET_LOW_PROJECTILES: usize = 31;
const TARGET_HIGH_PROJECTILES: usize = 36;

pub struct BusyBenchHarness {
    battle: Battle,
    interpolator: Interpolator,
    renderer: SceneRenderer,
    ctrl_rng: SplitMix64,
    last_fire: [bool; 8],
    frag_flight_age: u32,
    rc_flight_age: u32,
    last_explosion_tick: u64,
    hits_buf: Vec<Hit>,
}

impl BusyBenchHarness {
    pub fn new(pack: Option<&RawAssetPack>) -> Self {
        let settings = BattleSettings {
            max_bullets: 8,
            use_smooth_collision: true,
        };
        let options = settings.with_crates(CrateSettings::new(4, 0.22));
        let maze_opts = MazeOptions {
            width: 10,
            height: 6,
            open_dead_ends: true,
        };
        let mut battle =
            Battle::new_configured_round(8, options, Some(maze_opts), 0x4399_2026, true, false)
                .expect("valid 8-tank benchmark arena");
        battle
            .set_custom_teams(&BUSY_TEAMS)
            .expect("valid 4-team assignment");

        // Initial signature loadouts across the 8 seats.
        assign_initial_loadouts(&mut battle);

        let interpolator = Interpolator::new(&battle);
        let mut renderer = SceneRenderer::new(pack);
        renderer.update_vfx(interpolator.current());

        let mut harness = Self {
            battle,
            interpolator,
            renderer,
            ctrl_rng: SplitMix64::new(0xB051_4399_7500),
            last_fire: [false; 8],
            frag_flight_age: 0,
            rc_flight_age: 0,
            last_explosion_tick: 0,
            hits_buf: Vec::with_capacity(8),
        };

        for _ in 0..WARMUP_TICKS {
            harness.step_25hz();
        }
        harness
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.renderer.set_skin_pack(pack);
    }

    pub fn tick(&self) -> u64 {
        self.battle.tick()
    }

    pub fn step_25hz(&mut self) {
        self.maintain_loadouts_before_step();
        let inputs = self.compute_tactical_inputs();
        for (slot, inp) in self.last_fire.iter_mut().zip(&inputs) {
            *slot = inp.fire;
        }

        // Capture pre-step tank positions so any killed tank emits explosion smoke & 8 debris pieces
        // at its true death site before immediate respawn.
        let mut pre_positions = [Point::new(0.0, 0.0); 8];
        for tank in self.battle.tanks().iter().take(8) {
            pre_positions[tank.id()] = tank.pose().position;
        }

        self.hits_buf.clear();
        let _ = self.battle.step_into(&inputs, &mut self.hits_buf);
        self.interpolator.advance(&self.battle);

        let unit = self.battle.maze().scale() / 50.0;
        let cur_tick = self.battle.tick();
        let mut respawned_mask = 0u16;
        for tank in self.battle.tanks().iter().take(8) {
            if !tank.is_alive() {
                respawned_mask |= 1u16 << tank.id();
                if cur_tick.saturating_sub(self.last_explosion_tick) >= 20 {
                    self.last_explosion_tick = cur_tick;
                    self.renderer.vfx_mut().notify_tank_destroyed(
                        tank.id(),
                        pre_positions[tank.id()],
                        unit,
                    );
                }
            }
        }

        self.sustain_arena_density(respawned_mask);
        self.renderer.update_vfx(self.interpolator.current());
    }

    pub fn render_frame(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        alpha: f32,
    ) -> BusyFrameCounts {
        let frame = self.interpolator.frame_f32(alpha);
        let opts = RenderOptions {
            player_names: &BUSY_TANK_NAMES,
            show_nameplates: true,
            show_probes: false,
            laika_status: None,
            laika_1v1_appearance: false,
            use_skin: true,
            max_bullets: 8,
            seat_extras: None,
            team_chat: None,
            portraits: None,
            // The busy bench measures the worst case, so the optional trails are on.
            bullet_trails: true,
            replay: false,
        };
        self.renderer.render(painter, viewport, frame, &opts)
    }
}

fn assign_initial_loadouts(battle: &mut Battle) {
    // 0: 红队先锋 -> Laser + Shield (aimer + laser beams)
    battle.debug_set_weapon(0, WeaponKind::Laser);
    battle.set_equipment(0, Some(EquipmentKind::Shield));
    // 1: 莱卡猎犬 -> Bullet volley + Shield
    battle.debug_set_weapon(1, WeaponKind::Bullet);
    battle.set_equipment(1, Some(EquipmentKind::Shield));
    // 2: 雷霆加特林 -> Gatling + Shield
    battle.debug_set_weapon(2, WeaponKind::Gatling);
    battle.set_equipment(2, Some(EquipmentKind::Shield));
    // 3: 死光狙击 -> DeathRay + Shield
    battle.debug_set_weapon(3, WeaponKind::DeathRay);
    battle.set_equipment(3, Some(EquipmentKind::Shield));
    // 4: 护盾重装 -> RcMissile + Shield
    battle.debug_set_weapon(4, WeaponKind::RcMissile);
    battle.set_equipment(4, Some(EquipmentKind::Shield));
    // 5: 追踪导弹 -> Homing
    battle.debug_set_weapon(5, WeaponKind::Homing);
    // 6: 破片风暴 -> Frag / Mine
    battle.debug_set_weapon(6, WeaponKind::Frag);
    // 7: 蛮牛冲锋 -> Bullet + ElToro
    battle.debug_set_weapon(7, WeaponKind::Bullet);
    battle.set_equipment(7, Some(EquipmentKind::ElToro));
}

impl BusyBenchHarness {
    fn maintain_loadouts_before_step(&mut self) {
        let snap = self.interpolator.current().clone();
        let tick = self.battle.tick();

        // Keep multi-phase Shield domes active on 4 frontline tanks (0, 2, 3, 4).
        for &shield_id in &[0usize, 2, 3, 4] {
            let has_shield = snap.equipment().iter().any(|eq| {
                matches!(
                    *eq,
                    EquipmentSnapshot::Shield {
                        owner,
                        impacts_left,
                        ..
                    } if owner == shield_id && impacts_left > 0
                )
            });
            if !has_shield {
                self.battle
                    .set_equipment(shield_id, Some(EquipmentKind::Shield));
            }
        }

        // Keep Slot 7 equipped with El Toro (ordinary cannon + El Toro horns).
        let has_toro = snap.equipment().iter().any(|eq| {
            matches!(
                *eq,
                EquipmentSnapshot::ElToro {
                    owner: 7,
                    impacts_left,
                    ..
                } if impacts_left > 0
            )
        });
        if !has_toro {
            self.battle.debug_set_weapon(7, WeaponKind::Bullet);
            self.battle.set_equipment(7, Some(EquipmentKind::ElToro));
        }

        // Keep at least 1 active DeathRay beam firing at all times (with 17-tick overlap covering
        // the 15-tick warmup across primary Slot 3 and backup Slot 4 so wall-pierce chips stay active).
        let death_ray_expiring = snap.death_rays().is_empty()
            || snap
                .death_rays()
                .iter()
                .all(|r| r.warmup_left == 0 && r.active_left <= 17);
        if death_ray_expiring {
            let slot3_busy = snap.death_rays().iter().any(|r| r.owner == 3);
            let target_ray_slot = if !slot3_busy { 3 } else { 4 };
            if self.battle.tanks()[target_ray_slot].weapon() != WeaponKind::DeathRay {
                self.battle
                    .debug_set_weapon(target_ray_slot, WeaponKind::DeathRay);
                self.last_fire[target_ray_slot] = false;
            }
        }

        // Keep active Laser beams AND a dashed Laser aimer alive via Slots 0 & 1!
        let oldest_laser_low = snap.lasers().is_empty() || tick.is_multiple_of(4);
        if oldest_laser_low {
            let laser_slot = if tick % 8 < 4 { 0 } else { 1 };
            if self.battle.tanks()[laser_slot].weapon() != WeaponKind::Laser {
                self.battle.debug_set_weapon(laser_slot, WeaponKind::Laser);
                self.last_fire[laser_slot] = false;
            }
        }
        // Keep the alternate slot holding Laser unfired for 3 ticks so `aimers()` is visible too!
        let aimer_slot = if tick % 8 < 4 { 1 } else { 0 };
        if snap.aimers().is_empty()
            && self.battle.tanks()[aimer_slot].weapon() == WeaponKind::Bullet
            && tick.is_multiple_of(3)
        {
            self.battle.debug_set_weapon(aimer_slot, WeaponKind::Laser);
        }

        // Slot 2: Gatling continuous spin & spread stream.
        if self.battle.tanks()[2].weapon() != WeaponKind::Gatling
            && self.battle.gatling_state(2).is_none()
        {
            self.battle.debug_set_weapon(2, WeaponKind::Gatling);
            self.last_fire[2] = false;
        }

        // Slot 5: Homing missile continuous flight & locked-on target-colored exhaust.
        let has_homing = snap
            .projectiles()
            .iter()
            .any(|p| p.owner == 5 && p.kind == ProjectileKind::Homing);
        if !has_homing && self.battle.tanks()[5].weapon() != WeaponKind::Homing {
            self.battle.debug_set_weapon(5, WeaponKind::Homing);
            self.last_fire[5] = false;
        }

        // Slot 4: RC Missile periodic 60-tick guided flights (with 90° radar waves), alternating with Bullet volleys.
        let has_rc = snap
            .projectiles()
            .iter()
            .any(|p| p.owner == 4 && p.kind == ProjectileKind::RcMissile);
        if has_rc {
            self.rc_flight_age += 1;
            let target_id = ((tick as usize / 20) % 7 + 1) % 8;
            let target_pos = snap.tanks()[target_id].pose.position;
            self.battle.set_remote_aim(4, Some(target_pos));
            if self.rc_flight_age > 64 {
                self.battle.set_remote_aim(4, None);
                self.battle.debug_set_weapon(4, WeaponKind::Bullet);
                self.rc_flight_age = 0;
            }
        } else {
            self.rc_flight_age = 0;
            if tick.is_multiple_of(36) {
                self.battle.debug_set_weapon(4, WeaponKind::RcMissile);
                self.last_fire[4] = false;
            }
        }

        // Slot 6: Visible Mine laying + Frag Bomb mid-air detonation cycle.
        let visible_mines = snap.mines().iter().filter(|m| m.opacity > 0.0).count();
        let has_frag_bomb = snap
            .projectiles()
            .iter()
            .any(|p| p.owner == 6 && p.kind == ProjectileKind::FragBomb);
        if has_frag_bomb {
            self.frag_flight_age += 1;
        } else {
            self.frag_flight_age = 0;
            if visible_mines < 2 {
                if self.battle.tanks()[6].weapon() != WeaponKind::Mine
                    || snap.tanks()[6].mines_left == 0
                {
                    self.battle.debug_set_weapon(6, WeaponKind::Mine);
                    self.last_fire[6] = false;
                }
            } else if tick.is_multiple_of(22) && self.battle.tanks()[6].weapon() != WeaponKind::Frag {
                self.battle.debug_set_weapon(6, WeaponKind::Frag);
                self.last_fire[6] = false;
            }
        }

        // Periodically drop crates so crate spawn puffs & landing dust play throughout the 5m run.
        if snap.crates().len() < 3 && tick.is_multiple_of(40) {
            self.battle.debug_spawn_crate();
        }
    }

    fn compute_tactical_inputs(&mut self) -> [TankInput; 8] {
        let snap = self.interpolator.current();
        let maze = self.battle.maze();
        let scale = maze.scale();
        let tick = snap.tick();
        let live_flying = snap.bullets().len() + snap.projectiles().len();
        let visible_mines = snap.mines().iter().filter(|m| m.opacity > 0.0).count();

        std::array::from_fn(|id| {
            let Some(tank) = snap.tanks().get(id) else {
                return TankInput::default();
            };
            if !tank.alive {
                return TankInput::default();
            }

            // Pick a dynamic enemy target from another team to aim/drive toward.
            let my_team = BUSY_TEAMS[id];
            let mut best_target = tank.pose.position;
            let mut best_dist = f64::INFINITY;
            for other in snap.tanks() {
                if other.alive && BUSY_TEAMS[other.id] != my_team {
                    let dx = other.pose.position.x - tank.pose.position.x;
                    let dy = other.pose.position.y - tank.pose.position.y;
                    let d2 = dx * dx + dy * dy;
                    if d2 < best_dist {
                        best_dist = d2;
                        best_target = other.pose.position;
                    }
                }
            }

            // Smooth corridor navigation: check wall ahead & pick clear heading toward target / open neighbor cell.
            let desired_angle = choose_corridor_heading(maze, tank.pose, best_target, id, tick);
            let diff = shortest_angle_diff(tank.pose.angle_deg, desired_angle);
            let left = diff < -6.0;
            let right = diff > 6.0;

            let rad = tank.pose.angle_deg.to_radians();
            let fwd_probe = Point::new(
                tank.pose.position.x + rad.sin() * scale * 0.42,
                tank.pose.position.y - rad.cos() * scale * 0.42,
            );
            let front_blocked = maze.hit_wall(fwd_probe.x, fwd_probe.y);
            let forward = !front_blocked && diff.abs() < 75.0;
            let backward = front_blocked;

            // Weapon-specific trigger logic respecting `last_fire` edge detection and projectile budget.
            let can_pull = !self.last_fire[id];
            let want_bullets = live_flying < TARGET_HIGH_PROJECTILES;
            let urgent_bullets = live_flying < TARGET_LOW_PROJECTILES;

            let is_toro_ready = snap.equipment().iter().any(|eq| {
                matches!(
                    *eq,
                    EquipmentSnapshot::ElToro {
                        owner,
                        phase: ToroPhase::Ready,
                        ..
                    } if owner == id
                )
            });

            let fire = if is_toro_ready {
                can_pull && !front_blocked && (tick + id as u64).is_multiple_of(9)
            } else {
                match tank.weapon {
                    WeaponKind::DeathRay => {
                        let own_ray_active = snap.death_rays().iter().any(|r| r.owner == id);
                        let need_ray = snap.death_rays().is_empty()
                            || snap
                                .death_rays()
                                .iter()
                                .all(|r| r.warmup_left == 0 && r.active_left <= 6);
                        can_pull && !own_ray_active && need_ray
                    }
                    WeaponKind::Laser => {
                        let laser_due = snap.lasers().is_empty()
                            || (id == (if tick % 8 < 4 { 0 } else { 1 }) && tick.is_multiple_of(4));
                        can_pull && laser_due
                    }
                    WeaponKind::Gatling => {
                        if self.battle.gatling_state(id).is_some() {
                            live_flying <= MAX_FLYING_PROJECTILES
                        } else {
                            can_pull && want_bullets
                        }
                    }
                    WeaponKind::Homing => {
                        let active = snap
                            .projectiles()
                            .iter()
                            .any(|p| p.owner == id && p.kind == ProjectileKind::Homing);
                        can_pull && !active
                    }
                    WeaponKind::RcMissile => {
                        let active = snap
                            .projectiles()
                            .iter()
                            .any(|p| p.owner == id && p.kind == ProjectileKind::RcMissile);
                        can_pull && !active
                    }
                    WeaponKind::Mine => can_pull && visible_mines < 3,
                    WeaponKind::Frag => {
                        let bomb_out = snap
                            .projectiles()
                            .iter()
                            .any(|p| p.owner == id && p.kind == ProjectileKind::FragBomb);
                        if bomb_out {
                            can_pull && self.frag_flight_age >= 9
                        } else {
                            can_pull
                        }
                    }
                    WeaponKind::Bullet => {
                        can_pull
                            && (urgent_bullets
                                || (want_bullets && !(tick + id as u64).is_multiple_of(3)))
                    }
                }
            };

            TankInput {
                forward,
                backward,
                left,
                right,
                fire,
            }
        })
    }

    /// Ensures all 8 tanks stay alive in `RoundPhase::Playing`, flying projectiles stay cleanly
    /// inside `MIN_FLYING_PROJECTILES..=MAX_FLYING_PROJECTILES`, visible mines & beams never go
    /// empty, and cloaked mines never accumulate unboundedly over 7500+ ticks.
    fn sustain_arena_density(&mut self, respawned_mask: u16) {
        let cloaked_mines = self
            .interpolator
            .current()
            .mines()
            .iter()
            .filter(|m| m.opacity <= 0.0)
            .count();
        let visible_mines = self
            .interpolator
            .current()
            .mines()
            .iter()
            .filter(|m| m.opacity > 0.0)
            .count();
        let cur_bullets = self.battle.bullets().len();
        let cur_proj = self.interpolator.current().projectiles().len();
        let total_flying = cur_bullets + cur_proj;
        let rays_empty = self.interpolator.current().death_rays().is_empty();

        let need_state_patch = respawned_mask != 0
            || self.battle.phase() != RoundPhase::Playing
            || !(MIN_FLYING_PROJECTILES..=MAX_FLYING_PROJECTILES).contains(&total_flying)
            || cloaked_mines > 3
            || rays_empty;

        if need_state_patch {
            let safe_spawns = pick_safe_respawn_poses(&self.battle, respawned_mask, &mut self.ctrl_rng);
            let raw = self.battle.to_state_bytes();
            if let Some(patched) = patch_ttst_state(
                &raw,
                &self.hits_buf,
                respawned_mask,
                &safe_spawns,
                self.battle.maze().scale(),
                &mut self.ctrl_rng,
            ) {
                if let Ok(rebuilt) = Battle::from_state_bytes(&patched) {
                    self.battle = rebuilt;
                }
            }

            // Re-arm any freshly revived tanks immediately with rich weapons/shields
            // (preserving any active DeathRay owner seeded during state patching).
            let active_ray_owners: u16 = self
                .battle
                .snapshot()
                .death_rays()
                .iter()
                .fold(0u16, |acc, r| acc | (1u16 << r.owner));
            for id in 0..8 {
                if (respawned_mask & (1u16 << id)) != 0 {
                    self.interpolator.snap_tank(id);
                    self.last_fire[id] = false;
                    if (active_ray_owners & (1u16 << id)) != 0 {
                        self.battle.set_equipment(id, Some(EquipmentKind::Shield));
                        continue;
                    }
                    match id {
                        0 => {
                            self.battle.debug_set_weapon(0, WeaponKind::Laser);
                            self.battle.set_equipment(0, Some(EquipmentKind::Shield));
                        }
                        1 => {
                            self.battle.debug_set_weapon(1, WeaponKind::Bullet);
                            self.battle.set_equipment(1, Some(EquipmentKind::Shield));
                        }
                        2 => {
                            self.battle.debug_set_weapon(2, WeaponKind::Gatling);
                            self.battle.set_equipment(2, Some(EquipmentKind::Shield));
                        }
                        3 => {
                            self.battle.debug_set_weapon(3, WeaponKind::DeathRay);
                            self.battle.set_equipment(3, Some(EquipmentKind::Shield));
                        }
                        4 => {
                            self.battle.debug_set_weapon(4, WeaponKind::Bullet);
                            self.battle.set_equipment(4, Some(EquipmentKind::Shield));
                        }
                        5 => {
                            self.battle.debug_set_weapon(5, WeaponKind::Homing);
                        }
                        6 => {
                            self.battle.debug_set_weapon(
                                6,
                                if visible_mines == 0 {
                                    WeaponKind::Mine
                                } else {
                                    WeaponKind::Frag
                                },
                            );
                        }
                        _ => {
                            self.battle.debug_set_weapon(7, WeaponKind::Bullet);
                            self.battle.set_equipment(7, Some(EquipmentKind::ElToro));
                        }
                    }
                }
            }
            self.interpolator.refresh_sandbox(&self.battle);
        }
    }
}

fn choose_corridor_heading(
    maze: &tank_core::Maze,
    pose: TankPose,
    target: Point,
    tank_id: usize,
    tick: u64,
) -> f64 {
    if let Some(cell) = maze.cell_at(pose.position) {
        let (gw, gh) = maze.dimensions();
        let neighbors = [
            (0i32, -1i32, 0.0_f64),
            (1, 0, 90.0),
            (0, 1, 180.0),
            (-1, 0, 270.0),
        ];
        let mut best_angle = None;
        let mut best_score = f64::NEG_INFINITY;
        for (dx, dy, dir_deg) in neighbors {
            let nx = cell.x as i32 + dx;
            let ny = cell.y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= gw as i32 || ny >= gh as i32 {
                continue;
            }
            let next_cell = Cell::new(nx as u32, ny as u32);
            if !maze.has_passage(cell, next_cell) {
                continue;
            }
            let Some(center) = maze.cell_center(next_cell) else {
                continue;
            };
            let to_target = -((target.x - center.x).hypot(target.y - center.y));
            let forward_bonus = -shortest_angle_diff(pose.angle_deg, dir_deg).abs() * 0.45;
            let patrol_wave =
                ((tick as f64 * 0.07 + tank_id as f64 * 1.7 + dir_deg * 0.03).sin()) * 22.0;
            let score = to_target * 0.35 + forward_bonus + patrol_wave;
            if score > best_score {
                best_score = score;
                best_angle = Some(
                    (center.x - pose.position.x)
                        .atan2(-(center.y - pose.position.y))
                        .to_degrees()
                        .rem_euclid(360.0),
                );
            }
        }
        if let Some(angle) = best_angle {
            return angle;
        }
    }
    (target.x - pose.position.x)
        .atan2(-(target.y - pose.position.y))
        .to_degrees()
        .rem_euclid(360.0)
}

fn shortest_angle_diff(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 180.0).rem_euclid(360.0) - 180.0
}

fn pick_safe_respawn_poses(
    battle: &Battle,
    respawned_mask: u16,
    rng: &mut SplitMix64,
) -> [TankPose; 8] {
    let maze = battle.maze();
    let (gw, gh) = maze.dimensions();
    let mut occupied: Vec<Point> = battle
        .tanks()
        .iter()
        .filter(|t| t.is_alive())
        .map(|t| t.pose().position)
        .collect();
    let bullet_pts: Vec<Point> = battle.bullets().iter().map(|b| b.position()).collect();

    std::array::from_fn(|id| {
        if (respawned_mask & (1u16 << id)) == 0 {
            return battle
                .tanks()
                .get(id)
                .map_or(TankPose::new(Point::new(0.0, 0.0), 0.0), |t| t.pose());
        }
        let mut best_pos = maze
            .cell_center(Cell::new(0, 0))
            .unwrap_or(Point::new(32.0, 32.0));
        let mut best_clearance = -1.0_f64;
        for y in 0..gh {
            for x in 0..gw {
                let Some(center) = maze.cell_center(Cell::new(x, y)) else {
                    continue;
                };
                let tank_dist = occupied
                    .iter()
                    .map(|p| (p.x - center.x).hypot(p.y - center.y))
                    .fold(f64::INFINITY, f64::min);
                let shot_dist = bullet_pts
                    .iter()
                    .map(|p| (p.x - center.x).hypot(p.y - center.y))
                    .fold(f64::INFINITY, f64::min);
                let score = tank_dist.min(maze.scale() * 3.0) * 2.0
                    + shot_dist.min(maze.scale() * 2.0)
                    + rng.rand_01() * 4.0;
                if score > best_clearance {
                    best_clearance = score;
                    best_pos = center;
                }
            }
        }
        occupied.push(best_pos);
        let angle = f64::from(rng.rand_int(36)) * 10.0;
        TankPose::new(best_pos, angle)
    })
}

// --- Deterministic `TTST` v1 binary state surgeon using public `Battle::{to_state_bytes, from_state_bytes}` ---

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn slice(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.slice(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.slice(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }

    fn u64(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.slice(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(b))
    }

    fn f64(&mut self) -> Option<f64> {
        let b: [u8; 8] = self.slice(8)?.try_into().ok()?;
        Some(f64::from_le_bytes(b))
    }
}

fn patch_ttst_state(
    raw: &[u8],
    hits: &[Hit],
    respawned_mask: u16,
    safe_spawns: &[TankPose; 8],
    maze_scale: f64,
    rng: &mut SplitMix64,
) -> Option<Vec<u8>> {
    let mut c = Cursor::new(raw);
    if c.slice(4)? != b"TTST" || c.u8()? != 1 {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len() + 256);
    out.extend_from_slice(b"TTST");
    out.push(1);

    // Maze + BattleSettings + tick + round_number
    let mw = c.u32()?;
    let mh = c.u32()?;
    let maze_cells = (mw as usize).checked_mul(mh as usize)?;
    let maze_passages = c.slice(maze_cells)?;
    let settings_and_clocks = c.slice(5 + 8 + 8)?;
    out.extend_from_slice(&mw.to_le_bytes());
    out.extend_from_slice(&mh.to_le_bytes());
    out.extend_from_slice(maze_passages);
    out.extend_from_slice(settings_and_clocks);

    // Force `RoundPhase::Playing` (tag = 0u8, ticks_left = 0u16) so the benchmark never freezes!
    let _old_phase = c.slice(3)?;
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());

    let tank_count = usize::from(c.u8()?);
    out.push(tank_count as u8);

    let mut scores = Vec::with_capacity(tank_count);
    for _ in 0..tank_count {
        scores.push(c.u64()?);
    }
    for hit in hits {
        if hit.owner != hit.victim && hit.owner < scores.len() {
            scores[hit.owner] = scores[hit.owner].saturating_add(1);
        }
    }
    for &sc in &scores {
        out.extend_from_slice(&sc.to_le_bytes());
    }

    let has_fixed = c.u8()?;
    out.push(has_fixed);
    if has_fixed != 0 {
        out.extend_from_slice(c.slice(9)?);
    }
    out.extend_from_slice(c.slice(8)?); // rng state

    // Tanks: record alive poses for supplemental bullet injection if needed.
    let mut tank_poses = Vec::with_capacity(tank_count);
    for idx in 0..tank_count {
        let t_start = c.pos;
        let id = c.u8()?;
        let t_scale = c.f64()?;
        let px = c.f64()?;
        let py = c.f64()?;
        let pang = c.f64()?;
        let _mov_origin = c.slice(24)?;
        let _weapon = c.u8()?;
        skip_equipment(&mut c)?;
        let _mines_left = c.u32()?;
        let _missile_launched = c.u8()?;
        let alive = c.u8()?;
        let _trigger_pressed = c.u8()?;
        let t_end = c.pos;

        if alive == 0 || (idx < 8 && (respawned_mask & (1u16 << idx)) != 0) {
            let spawn = safe_spawns.get(idx).copied().unwrap_or(TankPose::new(
                Point::new(px, py),
                pang,
            ));
            tank_poses.push(spawn);
            out.push(id);
            out.extend_from_slice(&t_scale.to_le_bytes());
            write_pose(&mut out, spawn);
            write_pose(&mut out, spawn);
            out.push(0); // WeaponKind::Bullet
            out.push(0); // Equipment::None
            out.extend_from_slice(&0u32.to_le_bytes()); // mines_left
            out.push(0); // missile_launched
            out.push(1); // alive = true
            out.push(0); // trigger_pressed
        } else {
            tank_poses.push(TankPose::new(Point::new(px, py), pang));
            out.extend_from_slice(&raw[t_start..t_end]);
        }
    }

    // Bullets (41 bytes each)
    let b_len = c.u32()? as usize;
    let mut bullet_records: Vec<[u8; 41]> = Vec::with_capacity(b_len + 16);
    for _ in 0..b_len {
        let rec: [u8; 41] = c.slice(41)?.try_into().ok()?;
        bullet_records.push(rec);
    }

    // SkidParticles
    let skid_start = c.pos;
    let s_len = c.u32()? as usize;
    for _ in 0..s_len {
        let _alpha = c.slice(8)?;
        if c.u8()? != 0 {
            let _rubble = c.slice(32)?;
        }
    }
    let skid_end = c.pos;

    // CrateSystem
    let crates_start = c.pos;
    let _crate_header = c.slice(12 + 8 + 1)?;
    let r_len = c.u32()? as usize;
    let _reachable = c.slice(r_len.checked_mul(8)?)?;
    let boxes_len = c.u32()? as usize;
    let _boxes = c.slice(boxes_len.checked_mul(50)?)?;
    let pool_len = c.u32()? as usize;
    let _pool = c.slice(pool_len)?;
    let crates_end = c.pos;

    // SpecialWeapons: flights
    let sp_tanks = c.u8()?;
    let f_len = c.u32()? as usize;
    let mut flight_slices: Vec<(bool, &[u8])> = Vec::with_capacity(f_len);
    for _ in 0..f_len {
        let f_start = c.pos;
        let _head = c.slice(1 + 16 + 16 + 4 + 4)?;
        let mode_tag = c.u8()?;
        let is_fragment = matches!(mode_tag, 1 | 5);
        match mode_tag {
            0 => {
                let _ = c.u8()?;
            }
            1 | 5 => {
                if c.u8()? != 0 {
                    let _ = c.u32()?;
                }
                let _ = c.slice(16)?;
            }
            2 => {}
            3 => match c.u8()? {
                0 => {
                    let _ = c.u32()?;
                }
                1 => {
                    let _ = c.u8()?;
                }
                2 => {}
                _ => return None,
            },
            4 => {
                let _ = c.slice(9)?;
            }
            _ => return None,
        }
        flight_slices.push((is_fragment, &raw[f_start..c.pos]));
    }

    // Regulate `bullets + flights` into `MIN_FLYING_PROJECTILES..=MAX_FLYING_PROJECTILES`.
    // 1. If a 40-fragment explosion pushed total above `MAX_FLYING_PROJECTILES`, thin excess
    //    fragments symmetrically around the burst first, then oldest ordinary bullets if still high.
    if bullet_records.len() + flight_slices.len() > MAX_FLYING_PROJECTILES {
        let non_frags: Vec<&[u8]> = flight_slices
            .iter()
            .filter(|(is_frag, _)| !*is_frag)
            .map(|(_, s)| *s)
            .collect();
        let frags: Vec<&[u8]> = flight_slices
            .iter()
            .filter(|(is_frag, _)| *is_frag)
            .map(|(_, s)| *s)
            .collect();

        if bullet_records.len() + non_frags.len() > MAX_FLYING_PROJECTILES {
            let keep_bullets = MAX_FLYING_PROJECTILES.saturating_sub(non_frags.len());
            let drop_n = bullet_records.len().saturating_sub(keep_bullets);
            if drop_n > 0 {
                bullet_records.drain(0..drop_n);
            }
        }
        let frag_budget =
            MAX_FLYING_PROJECTILES.saturating_sub(bullet_records.len() + non_frags.len());
        let mut rebuilt_flights: Vec<(bool, &[u8])> =
            non_frags.into_iter().map(|s| (false, s)).collect();
        if frag_budget > 0 && !frags.is_empty() {
            if frags.len() <= frag_budget {
                rebuilt_flights.extend(frags.into_iter().map(|s| (true, s)));
            } else {
                for k in 0..frag_budget {
                    let idx = k * frags.len() / frag_budget;
                    rebuilt_flights.push((true, frags[idx]));
                }
            }
        }
        flight_slices = rebuilt_flights;
    }

    // 2. If total dropped below `MIN_FLYING_PROJECTILES`, inject real ordinary bullets from tank centers
    //    with `deadly_delay = 3` (never inside a wall or self-hitting) and distinct staggered lifetimes
    //    so `(owner, ticks_left + 1)` interpolation stays unique!
    if bullet_records.len() + flight_slices.len() < TARGET_LOW_PROJECTILES && !tank_poses.is_empty()
    {
        let needed = TARGET_LOW_PROJECTILES - (bullet_records.len() + flight_slices.len());
        let step_mag = BULLET_SPEED / (BULLET_SUBSTEPS as f64) * (maze_scale / 50.0);
        for k in 0..needed {
            let owner = (rng.rand_int(tank_poses.len() as u32) as usize) % tank_poses.len();
            let pose = tank_poses[owner];
            let spread = (f64::from(k as u32 % 5) - 2.0) * 14.0;
            let rad = (pose.angle_deg + spread).to_radians();
            let (sin, cos) = rad.sin_cos();
            let bx = pose.position.x;
            let by = pose.position.y;
            let sx = sin * step_mag;
            let sy = -cos * step_mag;

            // Pick a unique lifetime for this owner so `Interpolator` never collides on `(owner, ticks_left)`.
            let mut ticks_left = BULLET_LIFETIME.saturating_sub(2 + (k as u32) * 3);
            while bullet_records.iter().any(|rec| {
                usize::from(rec[0]) == owner
                    && u32::from_le_bytes([rec[33], rec[34], rec[35], rec[36]]) == ticks_left
            }) && ticks_left > 25
            {
                ticks_left -= 1;
            }
            bullet_records.push(encode_bullet_record(
                owner as u8,
                Point::new(bx, by),
                Point::new(sx, sy),
                ticks_left,
            ));
        }
    }

    // Write regulated Bullets + SkidParticles + Crates + Flights
    out.extend_from_slice(&(bullet_records.len() as u32).to_le_bytes());
    for rec in &bullet_records {
        out.extend_from_slice(rec);
    }
    out.extend_from_slice(&raw[skid_start..skid_end]);
    out.extend_from_slice(&raw[crates_start..crates_end]);
    out.push(sp_tanks);
    out.extend_from_slice(&(flight_slices.len() as u32).to_le_bytes());
    for (_, f_bytes) in &flight_slices {
        out.extend_from_slice(f_bytes);
    }

    // Lasers (copy verbatim)
    let lasers_start = c.pos;
    let l_len = c.u32()? as usize;
    for _ in 0..l_len {
        let _head = c.slice(1 + 16 + 16 + 4 + 4)?;
        let pts = c.u32()? as usize;
        let _pts_bytes = c.slice(pts.checked_mul(16)?)?;
    }
    out.extend_from_slice(&raw[lasers_start..c.pos]);

    // Gatling per-tank slots: clear slot if that tank respawned on this tick.
    for idx in 0..usize::from(sp_tanks) {
        let g_start = c.pos;
        let active = c.u8()?;
        if active != 0 {
            let _ = c.slice(12)?;
            if c.u8()? != 0 {
                let _ = c.u32()?;
            }
        }
        if idx < 8 && (respawned_mask & (1u16 << idx)) != 0 {
            out.push(0);
        } else {
            out.extend_from_slice(&raw[g_start..c.pos]);
        }
    }

    // DeathRays: copy verbatim, or seed 1 charging DeathRay on Slot 3 if empty after simultaneous kills.
    let rays_start = c.pos;
    let d_len = c.u32()? as usize;
    for _ in 0..d_len {
        let _head = c.slice(1 + 16 + 4 + 4 + 8 + 8)?;
        let pts = c.u32()? as usize;
        let _pts_bytes = c.slice(pts.checked_mul(16)?)?;
        let _heading = c.slice(16)?;
    }
    if d_len == 0 && !tank_poses.is_empty() {
        let owner = (0..tank_poses.len())
            .find(|&i| i >= 3 && (respawned_mask & (1u16 << i)) == 0)
            .or_else(|| (0..tank_poses.len()).find(|&i| (respawned_mask & (1u16 << i)) == 0))
            .unwrap_or(3.min(tank_poses.len() - 1));
        let pose = tank_poses[owner];
        let (sin, cos) = pose.angle_deg.to_radians().sin_cos();
        let muzzle_off = maze_scale * BULLET_MUZZLE_OFFSET;
        let ox = pose.position.x + sin * muzzle_off;
        let oy = pose.position.y - cos * muzzle_off;
        let charge_r = 0.75 * (maze_scale / 50.0);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.push(owner as u8);
        out.extend_from_slice(&ox.to_le_bytes());
        out.extend_from_slice(&oy.to_le_bytes());
        out.extend_from_slice(&14u32.to_le_bytes()); // warmup_left
        out.extend_from_slice(&0u32.to_le_bytes()); // active_left
        out.extend_from_slice(&charge_r.to_le_bytes()); // charge_radius
        out.extend_from_slice(&0.0_f64.to_le_bytes()); // thickness
        out.extend_from_slice(&0u32.to_le_bytes()); // points.len()
        out.extend_from_slice(&sin.to_le_bytes()); // heading.x
        out.extend_from_slice(&(-cos).to_le_bytes()); // heading.y
    } else {
        out.extend_from_slice(&raw[rays_start..c.pos]);
    }

    // Mines: prune excess invisible cloaked mines (`alpha == 0`) beyond 2 so mines never accumulate!
    let m_len = c.u32()? as usize;
    let mut kept_mines: Vec<&[u8]> = Vec::with_capacity(m_len);
    let mut cloaked_kept = 0usize;
    for _ in 0..m_len {
        let m_start = c.pos;
        let _head = c.slice(1 + 16 + 8 + 1 + 8 + 4 + 1)?;
        if c.u8()? != 0 {
            let _ = c.u32()?;
        }
        let _tail = c.slice(8 + 16)?;
        let alpha = c.u8()?;
        let slice = &raw[m_start..c.pos];
        if alpha == 0 {
            if cloaked_kept < 2 {
                cloaked_kept += 1;
                kept_mines.push(slice);
            }
        } else {
            kept_mines.push(slice);
        }
    }
    out.extend_from_slice(&(kept_mines.len() as u32).to_le_bytes());
    for m_bytes in &kept_mines {
        out.extend_from_slice(m_bytes);
    }

    // Remote aim per-tank slots: clear if tank respawned.
    for idx in 0..usize::from(sp_tanks) {
        let r_start = c.pos;
        if c.u8()? != 0 {
            let _ = c.slice(16)?;
        }
        if idx < 8 && (respawned_mask & (1u16 << idx)) != 0 {
            out.push(0);
        } else {
            out.extend_from_slice(&raw[r_start..c.pos]);
        }
    }

    // Remaining tail (`aimers`, `toro_trails`, `flags`, `custom_teams`) copied verbatim.
    out.extend_from_slice(&raw[c.pos..]);
    Some(out)
}

fn skip_equipment(c: &mut Cursor<'_>) -> Option<()> {
    match c.u8()? {
        0 => Some(()),
        1 => {
            let _ = c.slice(1 + 4 + 4)?;
            if c.u8()? != 0 {
                let _ = c.slice(32)?;
            }
            if c.u8()? != 0 {
                let _ = c.slice(32)?;
            }
            Some(())
        }
        2 => {
            let _ = c.slice(8 * 3 + 4)?;
            for _ in 0..2 {
                if c.u8()? != 0 {
                    let _ = c.slice(20)?;
                }
            }
            Some(())
        }
        _ => None,
    }
}

fn write_pose(out: &mut Vec<u8>, pose: TankPose) {
    out.extend_from_slice(&pose.position.x.to_le_bytes());
    out.extend_from_slice(&pose.position.y.to_le_bytes());
    out.extend_from_slice(&pose.angle_deg.to_le_bytes());
}

fn encode_bullet_record(owner: u8, pos: Point, step: Point, ticks_left: u32) -> [u8; 41] {
    let mut rec = [0u8; 41];
    rec[0] = owner;
    rec[1..9].copy_from_slice(&pos.x.to_le_bytes());
    rec[9..17].copy_from_slice(&pos.y.to_le_bytes());
    rec[17..25].copy_from_slice(&step.x.to_le_bytes());
    rec[25..33].copy_from_slice(&step.y.to_le_bytes());
    rec[33..37].copy_from_slice(&ticks_left.to_le_bytes());
    rec[37..41].copy_from_slice(&3u32.to_le_bytes());
    rec
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::painter::{
        Affine2d, BitmapRgba, GradientStop, LayerKey, PathCmd, Rgba, SpriteId, StrokeStyle,
        TextStyle,
    };

    #[derive(Default)]
    struct CountingPainter {
        sprites: HashSet<SpriteId>,
        layers: std::collections::HashMap<u8, LayerKey>,
        draw_calls: usize,
    }

    impl Painter for CountingPainter {
        fn size_px(&self) -> (u32, u32) {
            (1384, 960)
        }
        fn clear(&mut self, _color: Rgba) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn set_transform(&mut self, _xf: Affine2d) {}
        fn clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
        fn fill_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _color: Rgba) {
            self.draw_calls += 1;
        }
        fn stroke_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
            self.draw_calls += 1;
        }
        fn fill_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
        ) {
            self.draw_calls += 1;
        }
        fn stroke_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
            self.draw_calls += 1;
        }
        fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _color: Rgba) {
            self.draw_calls += 1;
        }
        fn fill_circle_linear_gradient(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _stops: &[GradientStop],
        ) {
            self.draw_calls += 1;
        }
        fn stroke_circle(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
            self.draw_calls += 1;
        }
        fn stroke_line(
            &mut self,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
            self.draw_calls += 1;
        }
        fn stroke_polyline(
            &mut self,
            _points: &[(f32, f32)],
            _closed: bool,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
            self.draw_calls += 1;
        }
        fn fill_polygon(&mut self, _points: &[(f32, f32)], _color: Rgba) {
            self.draw_calls += 1;
        }
        fn fill_path(&mut self, _cmds: &[PathCmd], _color: Rgba) {
            self.draw_calls += 1;
        }
        fn stroke_path(&mut self, _cmds: &[PathCmd], _color: Rgba, _stroke: StrokeStyle) {
            self.draw_calls += 1;
        }
        fn register_sprite(&mut self, id: SpriteId, _bitmap: &BitmapRgba) {
            self.sprites.insert(id);
        }
        fn has_sprite(&self, id: SpriteId) -> bool {
            self.sprites.contains(&id)
        }
        fn draw_sprite(
            &mut self,
            _id: SpriteId,
            _dst_x: f32,
            _dst_y: f32,
            _dst_w: f32,
            _dst_h: f32,
            _alpha: f32,
        ) {
            self.draw_calls += 1;
        }
        fn draw_cached_layer(
            &mut self,
            key: LayerKey,
            _dst_x: f32,
            _dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            if self.layers.get(&key.slot) != Some(&key) {
                self.layers.insert(key.slot, key);
                build(self);
            }
            self.draw_calls += 1;
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.8
        }
        fn draw_text(&mut self, _text: &str, _x: f32, _y: f32, _style: TextStyle) {
            self.draw_calls += 1;
        }
    }

    #[test]
    fn five_minute_7500_tick_soak_sustains_eight_tanks_and_25_to_45_projectiles_every_frame() {
        let mut harness = BusyBenchHarness::new(None);
        let mut painter = CountingPainter::default();
        let vp = Viewport::from_backing_pixels(1384, 960);

        let initial = harness.render_frame(&mut painter, vp, 0.5);
        assert_eq!(initial.tanks, 8);
        assert!(
            (25..=45).contains(&initial.projectiles),
            "initial projectiles out of 25..=45: {}",
            initial.projectiles
        );
        assert!(initial.clouds > 0);
        assert!(initial.death_rays >= 1);

        let mut saw_laser = initial.lasers > 0;
        let mut saw_mine = initial.mines > 0;
        let mut spark_active_steps = usize::from(initial.sparks > 0);

        for step in 1..=7500 {
            harness.step_25hz();
            let snap = harness.interpolator.current();
            let alive = snap.tanks().iter().filter(|t| t.alive).count();
            let flying = snap.bullets().len() + snap.projectiles().len();
            assert_eq!(alive, 8, "step {step}: expected 8 alive tanks, got {alive}");
            assert!(
                (25..=45).contains(&flying),
                "step {step}: flying projectiles {flying} left 25..=45 band"
            );
            assert!(
                harness.renderer.vfx().cloud_count() > 0,
                "step {step}: smoke clouds went empty"
            );
            if harness.renderer.vfx().spark_count() > 0 {
                spark_active_steps += 1;
            }
            assert!(
                !snap.death_rays().is_empty(),
                "step {step}: death ray went empty"
            );

            // Sample full `render_frame` periodically across the 5-minute run.
            if step % 125 == 0 {
                let counts = harness.render_frame(&mut painter, vp, 0.35);
                assert_eq!(counts.tanks, 8);
                assert!((25..=45).contains(&counts.projectiles));
                assert!(counts.clouds > 0 && counts.death_rays >= 1);
                saw_laser |= counts.lasers > 0;
                saw_mine |= counts.mines > 0;
            }
        }
        assert!(
            spark_active_steps >= 6000,
            "expected authentic 4399 dot/arc particles on >= 80% of 7500 steps, got {spark_active_steps}"
        );
        assert!(saw_laser && saw_mine);
    }
}
