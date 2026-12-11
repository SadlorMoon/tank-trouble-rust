//! Deterministic tank controls driven by visible terrain and render snapshots.

#![forbid(unsafe_code)]

mod evasion;
mod motion;
mod navigation;
mod opening;
mod specials;
mod trajectory;

use std::sync::Arc;

use tank_core::bullet::MAX_LIVE_BULLETS;
use tank_core::special::{GATLINGBULLETS, GATLING_FIRE_INTERVAL};
use tank_core::tank::{FORWARD_SPEED, TURN_SPEED_DEG};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentSnapshot, Maze, Point, ProjectileKind, RenderSnapshot,
    SplitMix64, TankId, TankInput, TankPose, TankSnapshot, WeaponKind,
};

pub use evasion::WorldThreats;
use evasion::{recover, RememberedMine, Threats};
use motion::{angle_error, clear, delta, distance, dot, drive_to, heading, offset, turn_to, Motion, ProbeWalls};
use navigation::Navigation;
use opening::Tactics;
use trajectory::{ready_to_detonate, FireControl, Target, GATLING_FIRST_SHOT};

// The original route excludes its starting cell and must have fewer than seven nodes.
const SHOOT_PATH_NODES: usize = 7;
const GATLING_TRIGGER_TICKS: u32 = 75;
const ROUND_START_PAUSE: u64 = 15;
const RETREAT_RETRY_TICKS: u64 = 64;
const REPOSITION_AFTER: u64 = 64;
const TIMED_GOAL_LIMIT: u64 = 360;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaikaStatus {
    #[default]
    Idle,
    Pursuing,
    Collecting,
    Retreating,
    Dodging,
    Recovering,
    Aiming,
    Firing,
}

/// One controller per tank. Supply the maze and the snapshot immediately before
/// submitting the returned input to the next simulation tick.
pub struct LaikaBot {
    id: TankId,
    max_bullets: usize,
    opening_seed: Option<u64>,
    round: Option<RoundMemory>,
}

impl LaikaBot {
    pub fn new(id: TankId, settings: BattleSettings) -> Self {
        Self {
            id,
            max_bullets: settings.max_bullets.min(MAX_LIVE_BULLETS),
            opening_seed: None,
            round: None,
        }
    }

    /// Use the original 15 idle frames when this bot is installed at round start.
    pub fn with_round_start_pause(self) -> Self {
        self.with_round_start_seed(0)
    }

    /// Enable Laika's timed goals with a reproducible AI seed, independent of
    /// the world RNG. Each slot and each round use a distinct stream.
    pub fn with_round_start_seed(mut self, seed: u64) -> Self {
        self.opening_seed = Some(seed);
        self
    }

    /// Forget the trigger sequence when the sandbox forcibly replaces the loadout.
    pub fn reset_loadout(&mut self) {
        if let Some(round) = &mut self.round {
            round.loadout_reset = true;
        }
    }

    pub fn status(&self) -> LaikaStatus {
        self.round
            .as_ref()
            .map_or(LaikaStatus::Idle, |round| round.status)
    }

    /// Context-accurate live Chinese thought describing the exact branch executed this tick.
    pub fn thought(&self) -> &'static str {
        self.round
            .as_ref()
            .map_or("待命观察", |round| round.thought)
    }

    /// Returns how many previously observed mines this bot currently remembers in round memory.
    pub fn known_mines_count(&self) -> usize {
        self.round.as_ref().map_or(0, |r| r.known_mines.len())
    }

    /// Repeated calls with the same frame return the same input. A new round
    /// clears route, motion history, and trigger state automatically.
    pub fn input(&mut self, maze: &Maze, snapshot: &RenderSnapshot) -> TankInput {
        self.input_opt_world(maze, snapshot, None)
    }

    /// Bit-identical to [`LaikaBot::input`], reusing pre-traced trajectories from [`WorldThreats`].
    pub fn input_with_world(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        world: &WorldThreats,
    ) -> TankInput {
        self.input_opt_world(maze, snapshot, Some(world))
    }

    /// Convenience wrapper over [`LaikaBot::input`] using a [`Battle`] directly.
    pub fn decide(&mut self, battle: &Battle) -> TankInput {
        let snapshot = battle.snapshot().visible_for(Some(self.id));
        self.input(battle.maze(), &snapshot)
    }

    /// Bit-identical to [`LaikaBot::decide`], reusing shared per-tick [`WorldThreats`].
    pub fn decide_with_threats(&mut self, battle: &Battle, threats: &WorldThreats) -> TankInput {
        let snapshot = battle.snapshot().visible_for(Some(self.id));
        self.input_with_world(battle.maze(), &snapshot, threats)
    }

    /// Bit-identical to [`LaikaBot::input`], reusing shared per-tick [`WorldThreats`].
    pub fn decide_snapshot_with_threats(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        threats: &WorldThreats,
    ) -> TankInput {
        self.input_with_world(maze, snapshot, threats)
    }

    fn input_opt_world(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        world: Option<&WorldThreats>,
    ) -> TankInput {
        let number = snapshot.round_number();
        if self.round.as_ref().map_or(true, |round| {
            round.number != number
                || !round.navigation.matches(maze)
                || round.last_tick.map_or(false, |tick| tick > snapshot.tick())
        }) {
            let delay = if self.opening_seed.is_some() {
                ROUND_START_PAUSE
            } else {
                0
            };
            self.round = Some(RoundMemory::new(
                maze,
                number,
                snapshot.tick().saturating_add(delay),
                self.opening_seed.map(|seed| {
                    SplitMix64::new(
                        seed.wrapping_add(self.id as u64)
                            .wrapping_add(number.saturating_sub(1).wrapping_mul(3)),
                    )
                }),
            ));
        }
        let round = self.round.as_mut().expect("round memory initialized");
        if round.last_tick == Some(snapshot.tick()) {
            return round.last_input;
        }
        let consecutive =
            round.last_tick.and_then(|tick| tick.checked_add(1)) == Some(snapshot.tick());
        let input = match snapshot
            .tanks()
            .iter()
            .find(|tank| tank.id == self.id && tank.alive)
            .filter(|_| !snapshot.frozen() && snapshot.tick() >= round.start_at)
        {
            Some(tank) => round.decide(maze, snapshot, tank, self.max_bullets, consecutive, world),
            None => {
                round.status = LaikaStatus::Idle;
                round.thought = if snapshot.frozen() {
                    "回合结算中"
                } else if snapshot.tick() < round.start_at {
                    "开局观察"
                } else {
                    "待命观察"
                };
                TankInput::default()
            }
        };
        round.observed = snapshot
            .tanks()
            .iter()
            .filter(|tank| tank.alive)
            .map(|tank| (tank.id, tank.pose))
            .collect();
        round.last_tick = Some(snapshot.tick());
        round.last_input = input;
        input
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    Idle,
    Pursue(TankId, Cell),
    Collect(Cell),
    Retreat,
    EscapeBlast(Cell),
}

impl Goal {
    fn status(self) -> LaikaStatus {
        match self {
            Self::Idle => LaikaStatus::Idle,
            Self::Pursue(..) => LaikaStatus::Pursuing,
            Self::Collect(_) => LaikaStatus::Collecting,
            Self::Retreat => LaikaStatus::Retreating,
            Self::EscapeBlast(_) => LaikaStatus::Dodging,
        }
    }
}

enum Action {
    Drive {
        point: Point,
        tolerance: f64,
        can_reverse: bool,
    },
    EscapeWall {
        input: TankInput,
        ticks: u8,
    },
}

struct Aim {
    angle: f64,
    until: u64,
}

struct RoundMemory {
    number: u64,
    start_at: u64,
    tactics: Option<Tactics>,
    navigation: Navigation,
    walls: Arc<ProbeWalls>,
    last_tick: Option<u64>,
    last_input: TankInput,
    observed: Vec<(TankId, TankPose)>,
    status: LaikaStatus,
    thought: &'static str,
    goal: Goal,
    actions: Vec<Action>,
    route_until: u64,
    retry_retreat_at: u64,
    stuck_ticks: u8,
    progress: Option<(Point, u64)>,
    reposition: Option<(Point, u64)>,
    recovery_attempt: bool,
    aim: Option<Aim>,
    next_scan: u64,
    weapon: WeaponKind,
    weapon_since: u64,
    loadout_reset: bool,
    shot_hold: u8,
    gatling_held: u32,
    gatling_stopped: bool,
    known_mines: Vec<RememberedMine>,
}

impl RoundMemory {
    fn new(maze: &Maze, number: u64, start_at: u64, opening_rng: Option<SplitMix64>) -> Self {
        Self {
            number,
            start_at,
            tactics: opening_rng.map(|rng| Tactics::new(maze, rng)),
            navigation: Navigation::new(maze),
            walls: Arc::new(ProbeWalls::new(maze)),
            last_tick: None,
            last_input: TankInput::default(),
            observed: Vec::new(),
            status: LaikaStatus::Idle,
            thought: "待命观察",
            goal: Goal::Idle,
            actions: Vec::new(),
            route_until: 0,
            retry_retreat_at: 0,
            stuck_ticks: 0,
            progress: None,
            reposition: None,
            recovery_attempt: false,
            aim: None,
            next_scan: 0,
            weapon: WeaponKind::Bullet,
            weapon_since: 0,
            loadout_reset: false,
            shot_hold: 0,
            gatling_held: 0,
            gatling_stopped: false,
            known_mines: Vec::new(),
        }
    }

    /// Fair zero-cheat memory of mines observed on-screen before they cloak.
    fn update_known_mines(&mut self, snapshot: &RenderSnapshot, scale: f64) {
        let tick = snapshot.tick();
        // Prune mines that visibly detonated into fragments nearby or expired.
        self.known_mines.retain(|mem| {
            let detonated = snapshot.projectiles().iter().any(|p| {
                p.kind == ProjectileKind::Fragment
                    && distance(p.position, mem.position) < scale * 0.85
            });
            !detonated && tick.saturating_sub(mem.last_seen_tick) < 2500
        });
        for mine in snapshot.mines() {
            if let Some(existing) = self
                .known_mines
                .iter_mut()
                .find(|m| distance(m.position, mine.position) < scale * 0.35)
            {
                existing.position = mine.position;
                existing.trigger_radius = mine.trigger_radius;
                existing.last_seen_tick = tick;
            } else {
                if self.known_mines.len() >= 16 {
                    self.known_mines.remove(0);
                }
                self.known_mines.push(RememberedMine {
                    owner: mine.owner,
                    position: mine.position,
                    trigger_radius: mine.trigger_radius,
                    last_seen_tick: tick,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decide(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        max_bullets: usize,
        consecutive: bool,
        world: Option<&WorldThreats>,
    ) -> TankInput {
        let Some(start) = maze.cell_at(tank.pose.position) else {
            self.status = LaikaStatus::Idle;
            self.thought = "待命观察";
            return TankInput::default();
        };
        let tick = snapshot.tick();
        self.update_known_mines(snapshot, maze.scale());
        let loadout_reset = std::mem::take(&mut self.loadout_reset);
        if self.weapon != tank.weapon || !consecutive || loadout_reset {
            self.weapon = tank.weapon;
            self.weapon_since = tick;
            self.shot_hold = 0;
            self.gatling_held = 0;
            self.gatling_stopped = false;
            self.next_scan = tick;
            self.aim = None;
        }
        if loadout_reset || !consecutive {
            if let Some(tactics) = &mut self.tactics {
                tactics.clear();
            }
        }
        let targets = self.targets(maze, snapshot, tank.id, consecutive);
        let vulnerable_allies = self.vulnerable_allies(maze, snapshot, tank.id, consecutive);
        // A stored aimer can be absent because its muzzle is obstructed.
        // Only a launched beam should keep the laser carrier still.
        let laser_ready = tank.weapon == WeaponKind::Laser
            && snapshot.aimers().iter().any(|aimer| aimer.owner == tank.id);
        let laser_active = !laser_ready
            && tank.weapon == WeaponKind::Laser
            && snapshot.lasers().iter().any(|laser| laser.owner == tank.id);
        if tank.control_locked || laser_active {
            self.stuck_ticks = 0;
            self.progress = None;
            self.reposition = None;
            self.shot_hold = 0;
            self.status = LaikaStatus::Idle;
            if tank.weapon == WeaponKind::RcMissile {
                self.status = LaikaStatus::Aiming;
                self.thought = "操控遥控导弹";
                let threats =
                    Threats::observe_opt_world(maze, snapshot, tank, world, &self.known_mines);
                return specials::steer_remote(
                    maze,
                    snapshot,
                    tank,
                    &targets,
                    &mut self.navigation,
                    self.last_input.fire,
                    !threats.safe_while_still(maze, tank, 9),
                );
            }
            self.thought = if laser_active {
                "激光发射中!"
            } else if tank.weapon == WeaponKind::DeathRay {
                "死光蓄力扫射!"
            } else if snapshot.equipment().iter().any(|eq| {
                matches!(
                    eq,
                    EquipmentSnapshot::ElToro { owner, phase, .. }
                        if *owner == tank.id && *phase != tank_core::ToroPhase::Ready
                )
            }) {
                "蛮牛冲锋中!"
            } else {
                "待命观察"
            };
            return TankInput::default();
        }
        let toro = snapshot
            .equipment()
            .iter()
            .find_map(|equipment| match equipment {
                EquipmentSnapshot::ElToro { owner, phase, .. } if *owner == tank.id => Some(*phase),
                _ => None,
            });
        let walls = Arc::clone(&self.walls);
        let motion = Motion::new(maze, &walls, tank);
        self.check_progress(tank, maze.scale(), consecutive);
        if !consecutive {
            self.progress = None;
            self.reposition = None;
        }
        if let Some(input) =
            self.reposition_input(maze, snapshot, tank, &motion, &targets, start, world)
        {
            return input;
        }
        let own_shield = snapshot.equipment().iter().any(|gear| matches!(gear,
            EquipmentSnapshot::Shield { owner, impacts_left, .. } if *owner == tank.id && *impacts_left > 0));
        // A prolonged exchange needs a fresh shot and route search instead of
        // keeping the opening policy's decaying priorities for the entire duel.
        let mut observed_threats: Option<Threats> = None;
        if toro.is_none() && !own_shield && tick.saturating_sub(self.start_at) < TIMED_GOAL_LIMIT {
            if let Some(input) = self.timed_input(
                maze,
                snapshot,
                tank,
                &motion,
                &targets,
                &vulnerable_allies,
                start,
                max_bullets,
                loadout_reset,
                world,
                &mut observed_threats,
            ) {
                return input;
            }
        }
        let threats = observed_threats.unwrap_or_else(|| {
            Threats::observe_opt_world(maze, snapshot, tank, world, &self.known_mines)
        });
        let clear_mines =
            tank.weapon == WeaponKind::Mine && tick.saturating_sub(self.weapon_since) >= 72;
        let ammo_used = snapshot
            .bullets()
            .iter()
            .filter(|shot| shot.owner == tank.id)
            .count();
        let (mut goal, goal_thought) = self.choose_goal(
            maze,
            snapshot,
            tank,
            &targets,
            &threats,
            start,
            (ammo_used, max_bullets),
            toro.is_some(),
            own_shield,
        );
        if clear_mines && matches!(goal, Goal::Pursue(..)) && tick / 32 % 2 == tank.id as u64 % 2 {
            goal = Goal::Retreat;
        }
        let (planned, yielded_ally) =
            self.navigate(maze, snapshot, tank, &motion, &targets, start, goal, tick);
        let recovering = matches!(self.actions.last(), Some(Action::EscapeWall { .. }));
        let previous_dodge =
            (consecutive && self.status == LaikaStatus::Dodging).then_some(TankInput {
                fire: false,
                ..self.last_input
            });
        let evasive = threats.dodge_trajectories(maze, tank, &motion, planned, previous_dodge);
        self.status = if evasive.is_some() {
            LaikaStatus::Dodging
        } else if recovering {
            LaikaStatus::Recovering
        } else {
            goal.status()
        };
        self.thought = if evasive.is_some() {
            threats
                .primary_dodge_reason(tank.pose.position, maze.scale())
                .thought()
        } else if recovering {
            "调整车位脱困"
        } else if yielded_ally {
            "礼让队友先行"
        } else {
            goal_thought
        };
        let mut input = evasive.unwrap_or(planned);
        let dodging = self.status == LaikaStatus::Dodging;
        let can_press = !self.last_input.fire && !loadout_reset;
        if toro.is_some()
            || matches!(
                tank.weapon,
                WeaponKind::RcMissile | WeaponKind::DeathRay | WeaponKind::Mine
            )
        {
            if can_press && !dodging && self.status != LaikaStatus::Recovering {
                if let Some(action) = specials::attack(
                    maze,
                    snapshot,
                    tank,
                    &targets,
                    &motion,
                    &threats,
                    toro,
                    input,
                    clear_mines,
                ) {
                    self.status = if action.fire {
                        LaikaStatus::Firing
                    } else {
                        LaikaStatus::Aiming
                    };
                    self.thought = match (toro.is_some(), tank.weapon, action.fire) {
                        (true, _, true) => "蛮牛蓄力冲锋!",
                        (true, _, false) => "蛮牛瞄准冲锋",
                        (false, WeaponKind::Mine, _) => "布设地雷陷阱",
                        (false, WeaponKind::DeathRay, true) => "死光发射蓄力!",
                        (false, WeaponKind::DeathRay, false) => "死光瞄准目标",
                        (false, WeaponKind::RcMissile, true) => "发射遥控导弹!",
                        (false, WeaponKind::RcMissile, false) => "准备发射遥控弹",
                        (_, _, true) => "锁定开火!",
                        (_, _, false) => "瞄准锁敌",
                    };
                    return action;
                }
            }
            return input;
        }
        if self.shot_hold > 0 {
            self.shot_hold -= 1;
            if !dodging && self.status != LaikaStatus::Recovering {
                self.status = LaikaStatus::Firing;
                self.thought = fire_thought(tank.weapon);
                return TankInput {
                    fire: true,
                    ..TankInput::default()
                };
            }
            self.shot_hold = 0;
        }
        let shot_nodes = if tank.weapon == WeaponKind::Homing {
            SHOOT_PATH_NODES + 3
        } else {
            SHOOT_PATH_NODES
        };
        let close_enough = targets
            .iter()
            .filter_map(|target| maze.cell_at(target.tank.pose.position))
            .any(|cell| {
                self.navigation.distance(start, cell).map_or(false, |d| {
                    d <= (shot_nodes - 1) as f64 * std::f64::consts::SQRT_2
                }) && self.navigation.path_to(maze, start, cell).len() <= shot_nodes
            });
        let holding = self.gatling_held > 0;
        let weapon_ready = match tank.weapon {
            WeaponKind::Bullet => ammo_used < max_bullets,
            WeaponKind::Laser => laser_ready,
            WeaponKind::Frag => !snapshot
                .projectiles()
                .iter()
                .any(|flight| flight.owner == tank.id && flight.kind == ProjectileKind::FragBomb),
            WeaponKind::Homing => !snapshot
                .projectiles()
                .iter()
                .any(|flight| flight.owner == tank.id && flight.kind == ProjectileKind::Homing),
            WeaponKind::Gatling => !self.gatling_stopped,
            _ => false,
        };
        if can_press && tank.weapon == WeaponKind::Frag && !weapon_ready {
            let (pose, blocked) = motion.step(tank.pose, input);
            if !blocked
                && ready_to_detonate(
                    maze,
                    tank,
                    pose,
                    &targets,
                    &vulnerable_allies,
                    snapshot.projectiles(),
                )
            {
                input.fire = true;
                self.thought = "引爆破片炸弹!";
            }
        } else if holding && self.gatling_held < GATLING_TRIGGER_TICKS {
            let mut movement = if dodging { input } else { TankInput::default() };
            // While firing Gatling, track the nearest visible target with turret turns when safe.
            if !dodging {
                if let Some(target_pos) = targets
                    .iter()
                    .filter(|t| clear(maze, tank.pose.position, t.tank.pose.position))
                    .min_by(|a, b| {
                        distance(tank.pose.position, a.tank.pose.position)
                            .total_cmp(&distance(tank.pose.position, b.tank.pose.position))
                    })
                    .map(|t| offset(t.tank.pose.position, t.velocity, 3.0))
                {
                    let desired = heading(delta(target_pos, tank.pose.position));
                    let turn = turn_to(desired, tank.pose);
                    if turn != TankInput::default() {
                        let (next_pose, blocked_turn) = motion.step(tank.pose, turn);
                        if !blocked_turn
                            && FireControl::new(
                                maze,
                                &walls,
                                tank,
                                &targets,
                                &vulnerable_allies,
                                self.gatling_held,
                            )
                            .map_or(false, |fire| fire.safe_gatling_heading(next_pose))
                        {
                            movement = turn;
                        }
                    }
                }
            }
            let (pose, blocked) = motion.step(tank.pose, movement);
            let held = self.gatling_held + 1;
            let due = gatling_shot_due(held);
            if !blocked
                && (!due
                    || FireControl::new(
                        maze,
                        &walls,
                        tank,
                        &targets,
                        &vulnerable_allies,
                        self.gatling_held,
                    )
                    .map_or(false, |fire| fire.safe_gatling_heading(pose)))
            {
                input = TankInput {
                    fire: true,
                    ..movement
                };
            }
        } else if can_press && weapon_ready && close_enough {
            let (pose, blocked) = if dodging {
                motion.step(tank.pose, input)
            } else {
                (tank.pose, false)
            };
            // A crate can replace the weapon before this tick's pull is handled.
            let near_crate = snapshot
                .crates()
                .iter()
                .enumerate()
                .any(|(idx, item)| {
                    snapshot.can_collect_crate(tank.id, idx)
                        && snapshot.crate_equipment(idx) != Some(tank_core::EquipmentKind::Shield)
                        && distance(item.position, pose.position) <= maze.scale() * 0.65
                });
            if !blocked && !near_crate {
                if let Some(fire) = FireControl::new(
                    maze,
                    &walls,
                    tank,
                    &targets,
                    &vulnerable_allies,
                    self.gatling_held,
                ) {
                    let safe_shot = if tank.weapon == WeaponKind::Laser {
                        !dodging && fire.check_bullet_path(pose).is_some()
                    } else if dodging {
                        try_to_retaliate(&fire, pose)
                    } else {
                        fire.check_bullet_path(pose).is_some()
                    };
                    if safe_shot {
                        if !dodging {
                            input = TankInput::default();
                        }
                        input.fire = true;
                        if !dodging
                            && matches!(
                                tank.weapon,
                                WeaponKind::Bullet | WeaponKind::Laser | WeaponKind::Frag
                            )
                        {
                            self.shot_hold = 4;
                        }
                        self.aim = None;
                    } else if !dodging && !holding && self.status != LaikaStatus::Recovering {
                        if let Some(turn) = self.aim_at_shot(&fire, &motion, tank, tick) {
                            input = turn;
                            self.status = LaikaStatus::Aiming;
                            self.thought = aim_thought(tank.weapon);
                        }
                    }
                }
            }
        }
        self.track_gatling(tank.weapon, input);
        if input.fire && !dodging {
            self.status = LaikaStatus::Firing;
            if tank.weapon == WeaponKind::Gatling {
                self.thought = "加特林扫射跟踪!";
            } else if self.thought != "引爆破片炸弹!" {
                self.thought = fire_thought(tank.weapon);
            }
        }
        input
    }

    #[allow(clippy::too_many_arguments)]
    fn timed_input(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        targets: &[Target<'_>],
        vulnerable_allies: &[Target<'_>],
        start: Cell,
        max_bullets: usize,
        loadout_reset: bool,
        world: Option<&WorldThreats>,
        observed_threats: &mut Option<Threats>,
    ) -> Option<TankInput> {
        let tactics = self.tactics.as_mut()?;
        if !matches!(
            tank.weapon,
            WeaponKind::Bullet | WeaponKind::Laser | WeaponKind::Frag | WeaponKind::Gatling
        ) || self.stuck_ticks >= 7
            || matches!(self.actions.last(), Some(Action::EscapeWall { .. }))
            || loadout_reset
        {
            tactics.clear();
            return None;
        }
        let (mut input, mut status) = tactics.input(
            maze,
            &mut self.navigation,
            snapshot,
            tank,
            start,
            max_bullets,
            self.gatling_held == 0 && !self.gatling_stopped,
        );
        let previous = (self.status == LaikaStatus::Dodging).then_some(TankInput {
            fire: false,
            ..self.last_input
        });
        if Threats::extended_hazards(snapshot) || !self.known_mines.is_empty() {
            let threats =
                Threats::observe_opt_world(maze, snapshot, tank, world, &self.known_mines);
            if threats
                .dodge_trajectories(maze, tank, motion, input, previous)
                .is_some()
                || threats.nearby_blast(maze, tank.pose.position).is_some()
            {
                *observed_threats = Some(threats);
                tactics.clear();
                return None;
            }
        }
        if let Some(dodge) = Threats::dodge_own_fire(maze, snapshot, tank, motion, input, previous)
        {
            // Keep a spinning barrel active when the safer movement also leaves
            // the next round safe. A new pull still needs the normal shot check.
            input = TankInput {
                fire: input.fire && self.gatling_held > 0,
                ..dodge
            };
            status = LaikaStatus::Dodging;
        }
        let pulling = input.fire && !self.last_input.fire;
        if pulling && tank.weapon == WeaponKind::Laser {
            input = TankInput {
                fire: true,
                ..TankInput::default()
            };
        }
        let gatling_due = tank.weapon == WeaponKind::Gatling
            && input.fire
            && gatling_shot_due(self.gatling_held + 1);
        if pulling || gatling_due {
            let (pose, blocked) = motion.step(tank.pose, input);
            let detonate = tank.weapon == WeaponKind::Frag
                && snapshot
                    .projectiles()
                    .iter()
                    .any(|p| p.owner == tank.id && p.kind == ProjectileKind::FragBomb);
            let safe = !blocked
                && if detonate {
                    ready_to_detonate(
                        maze,
                        tank,
                        pose,
                        targets,
                        vulnerable_allies,
                        snapshot.projectiles(),
                    )
                } else {
                    FireControl::new(
                        maze,
                        &self.walls,
                        tank,
                        targets,
                        vulnerable_allies,
                        self.gatling_held,
                    )
                    .map_or(false, |fire| fire.safe_to_launch(pose))
                };
            if !safe {
                tactics.clear();
                return None;
            }
        }
        self.status = status;
        self.thought = match status {
            LaikaStatus::Idle => "待命观察",
            LaikaStatus::Pursuing => "追击敌方",
            LaikaStatus::Collecting => "抢夺道具箱",
            LaikaStatus::Retreating => "弹尽战术撤退",
            LaikaStatus::Dodging => {
                if !snapshot.aimers().is_empty() {
                    "闪避激光瞄准"
                } else if snapshot
                    .projectiles()
                    .iter()
                    .any(|p| p.kind == ProjectileKind::FragBomb)
                {
                    "远离破片爆区"
                } else {
                    "闪避来袭弹幕"
                }
            }
            LaikaStatus::Recovering => "调整车位脱困",
            LaikaStatus::Aiming => aim_thought(tank.weapon),
            LaikaStatus::Firing => fire_thought(tank.weapon),
        };
        self.track_gatling(tank.weapon, input);
        Some(input)
    }

    fn track_gatling(&mut self, weapon: WeaponKind, input: TankInput) {
        if weapon == WeaponKind::Gatling {
            if input.fire {
                if self.gatling_held > 0 || !self.last_input.fire {
                    self.gatling_held += 1;
                }
            } else if self.gatling_held > 0 {
                self.gatling_stopped = true;
                self.gatling_held = 0;
            }
        }
    }

    fn targets<'a>(
        &self,
        maze: &Maze,
        snapshot: &'a RenderSnapshot,
        id: TankId,
        consecutive: bool,
    ) -> Vec<Target<'a>> {
        snapshot
            .tanks()
            .iter()
            .filter(|tank| tank.alive && tank.id != id && !snapshot.is_ally(id, tank.id))
            .map(|tank| self.make_target(maze, tank, consecutive))
            .collect()
    }

    /// Alive teammates who can be hurt by our fire (friendly-fire enabled team modes like 2v2 / 2v2v2).
    fn vulnerable_allies<'a>(
        &self,
        maze: &Maze,
        snapshot: &'a RenderSnapshot,
        id: TankId,
        consecutive: bool,
    ) -> Vec<Target<'a>> {
        snapshot
            .tanks()
            .iter()
            .filter(|tank| {
                tank.alive
                    && snapshot.is_ally(id, tank.id)
                    && !snapshot.is_friendly_fire_immune(id, tank.id)
            })
            .map(|tank| self.make_target(maze, tank, consecutive))
            .collect()
    }

    fn make_target<'a>(
        &self,
        maze: &Maze,
        tank: &'a TankSnapshot,
        consecutive: bool,
    ) -> Target<'a> {
        let velocity = self
            .observed
            .iter()
            .find(|(id, _)| *id == tank.id)
            .filter(|_| consecutive)
            .map_or(Point::new(0.0, 0.0), |(_, previous)| {
                let displacement = delta(tank.pose.position, previous.position);
                if tank_core::det_math::hypot(displacement.x, displacement.y)
                    <= 1.05 * FORWARD_SPEED * maze.scale() / 50.0
                {
                    displacement
                } else {
                    Point::new(0.0, 0.0)
                }
            });
        Target { tank, velocity }
    }

    #[allow(clippy::too_many_arguments)]
    fn choose_goal(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        targets: &[Target<'_>],
        threats: &Threats,
        start: Cell,
        (ammo_used, max_bullets): (usize, usize),
        toro: bool,
        own_shield: bool,
    ) -> (Goal, &'static str) {
        if let Some((source, reason)) = threats.nearby_blast(maze, tank.pose.position) {
            return (Goal::EscapeBlast(source), reason.thought());
        }
        // After launching a Homing missile, pull back behind cover instead of driving
        // forward into our own missile's activation lock-on zone.
        if let Some((own_homing_cell, chasing_me)) = snapshot.projectiles().iter().find_map(|p| {
            (p.owner == tank.id && p.kind == ProjectileKind::Homing)
                .then(|| {
                    maze.cell_at(p.position)
                        .map(|c| (c, p.homing_target == Some(tank.id)))
                })
                .flatten()
        }) {
            let safe_gap = if chasing_me { 6.0 } else { 4.5 };
            if self
                .navigation
                .distance(start, own_homing_cell)
                .is_some_and(|d| d < safe_gap)
            {
                return (
                    Goal::EscapeBlast(own_homing_cell),
                    if chasing_me {
                        "绕角甩开追踪弹"
                    } else {
                        "追踪已发·拉扯掩体"
                    },
                );
            }
        }
        let allies: Vec<Cell> = snapshot
            .tanks()
            .iter()
            .filter(|other| other.alive && snapshot.is_ally(tank.id, other.id))
            .filter_map(|other| maze.cell_at(other.pose.position))
            .collect();
        let multi_target_team = !allies.is_empty() && targets.len() >= 2;
        let mut flank_split = false;
        let nearest = targets
            .iter()
            .filter_map(|target| {
                let cell = maze.cell_at(target.tank.pose.position)?;
                let my_dist = self.navigation.distance(start, cell)?;
                let mut eff_dist = my_dist;
                let mut split = false;
                if multi_target_team {
                    // Gently split targets across teammates to flank instead of jamming one corridor.
                    let ally_engaged = allies.iter().any(|&ally_cell| {
                        self.navigation
                            .distance(ally_cell, cell)
                            .is_some_and(|ad| ad + 0.5 < my_dist && ad < 4.5)
                    });
                    if ally_engaged {
                        eff_dist += 2.2;
                        split = true;
                    }
                }
                Some((target.tank.id, cell, my_dist, eff_dist, split))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        let Some((id, cell, range, _, chosen_was_engaged)) = nearest else {
            return (Goal::Idle, "待命观察");
        };
        if multi_target_team && !chosen_was_engaged {
            flank_split = true;
        }
        let mut yielded_crate = false;
        let best_crate = snapshot
            .crates()
            .iter()
            .enumerate()
            .filter(|&(idx, _)| snapshot.can_collect_crate(tank.id, idx))
            .filter_map(|(idx, item)| {
                let cell = maze.cell_at(item.position)?;
                let my_dist = self.navigation.distance(start, cell)?;
                // Coordinated crate claiming: yield to a closer eligible teammate.
                let claimed_by_ally = snapshot.tanks().iter().any(|ally| {
                    ally.alive
                        && snapshot.is_ally(tank.id, ally.id)
                        && snapshot.can_collect_crate(ally.id, idx)
                        && maze
                            .cell_at(ally.pose.position)
                            .and_then(|ac| self.navigation.distance(ac, cell))
                            .is_some_and(|ad| {
                                ad + 0.55 < my_dist
                                    || ((ad - my_dist).abs() <= 0.55 && ally.id < tank.id)
                            })
                });
                if claimed_by_ally {
                    yielded_crate = true;
                    return None;
                }
                Some((cell, my_dist, snapshot.crate_reward(idx)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((cell, distance, reward)) = best_crate {
            let cutoff = if tank.weapon == WeaponKind::Bullet && !toro {
                if ammo_used >= max_bullets {
                    10.0
                } else {
                    (range + 2.0).min(10.0)
                }
            } else {
                // Holding a special weapon: only detour briefly for a nearby Shield crate.
                range.min(4.0)
            };
            if distance <= cutoff {
                return (Goal::Collect(cell), crate_thought(reward));
            }
        }
        if tank.weapon == WeaponKind::Bullet && !toro {
            if max_bullets > 0
                && ammo_used >= max_bullets
                && range < 10.0
                && snapshot.tick() >= self.retry_retreat_at
            {
                return (Goal::Retreat, "弹尽战术撤退");
            }
        }
        if tank.weapon == WeaponKind::Frag
            && !snapshot
                .projectiles()
                .iter()
                .any(|shot| shot.owner == tank.id && shot.kind == ProjectileKind::FragBomb)
            && targets.iter().any(|target| {
                trajectory::blast_reaches(maze, target.tank.pose.position, tank.pose.position)
            })
        {
            return (Goal::Retreat, "拉距防破片误伤");
        }
        let pursue_thought = if yielded_crate {
            "让箱队友·转攻敌方"
        } else if toro {
            "蛮牛近身找机会"
        } else if own_shield {
            "持盾推进压制"
        } else if flank_split {
            "分路包抄侧翼"
        } else {
            "追击敌方"
        };
        (Goal::Pursue(id, cell), pursue_thought)
    }

    fn check_progress(&mut self, tank: &TankSnapshot, scale: f64, consecutive: bool) {
        let moved = self.last_input.forward || self.last_input.backward;
        let turned = self.last_input.left || self.last_input.right;
        let stalled = consecutive
            && self
                .observed
                .iter()
                .find(|(id, _)| *id == tank.id)
                .map_or(false, |(_, old)| {
                    let advance = distance(tank.pose.position, old.position);
                    if moved {
                        advance < scale * 0.018
                    } else {
                        turned
                            && advance < scale * 0.018
                            && angle_error(old.angle_deg, tank.pose.angle_deg).abs() < 1.0
                    }
                });
        self.stuck_ticks = if stalled {
            self.stuck_ticks.saturating_add(1)
        } else {
            0
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn reposition_input(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        targets: &[Target<'_>],
        start: Cell,
        world: Option<&WorldThreats>,
    ) -> Option<TankInput> {
        let tick = snapshot.tick();
        let position = tank.pose.position;
        let scale = maze.scale();
        if targets.is_empty() {
            return None;
        }
        let (anchor, since) = *self.progress.get_or_insert((position, tick));
        if distance(position, anchor) >= scale * 0.55 {
            self.progress = Some((position, tick));
        } else if self.reposition.is_none() && tick.saturating_sub(since) >= REPOSITION_AFTER {
            let center = maze.cell_center(start)?;
            let far = targets
                .iter()
                .filter_map(|target| {
                    let cell = maze.cell_at(target.tank.pose.position)?;
                    Some((self.navigation.distance(start, cell)?, cell))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let alternate = self.recovery_attempt;
            self.recovery_attempt = !alternate;
            let waypoint = far
                .and_then(|(_, cell)| {
                    self.navigation
                        .path_to(maze, start, cell)
                        .get(1)
                        .and_then(|&next| maze.cell_center(next))
                })
                .filter(|_| !alternate)
                .or_else(|| {
                    let sources: Vec<_> = far.iter().map(|(_, cell)| *cell).collect();
                    self.navigation
                        .escape(maze, start, &sources, 3)
                        .get(1)
                        .and_then(|&next| maze.cell_center(next))
                })
                .unwrap_or_else(|| {
                    let side =
                        tank_core::math::direction_from_angle_deg(tank.pose.angle_deg + 90.0);
                    offset(center, side, if alternate { -0.28 } else { 0.28 } * scale)
                });
            self.reposition = Some((waypoint, tick.saturating_add(23)));
            self.progress = Some((position, tick));
            self.actions.clear();
            self.aim = None;
            self.shot_hold = 0;
            if let Some(tactics) = &mut self.tactics {
                tactics.clear();
            }
        }
        let (waypoint, until) = self.reposition?;
        if tick >= until || distance(waypoint, position) < scale * 0.17 || self.stuck_ticks >= 7 {
            self.reposition = None;
            return None;
        }
        let center = maze.cell_center(start)?;
        let point = if motion::clear(maze, position, waypoint) {
            waypoint
        } else {
            center
        };
        let planned = drive_to(point, tank.pose, true);
        let threats = Threats::observe_opt_world(maze, snapshot, tank, world, &self.known_mines);
        let dodge = threats.dodge_trajectories(maze, tank, motion, planned, Some(self.last_input));
        self.status = if dodge.is_some() {
            LaikaStatus::Dodging
        } else {
            LaikaStatus::Recovering
        };
        self.thought = if dodge.is_some() {
            threats
                .primary_dodge_reason(tank.pose.position, maze.scale())
                .thought()
        } else {
            "脱困绕路调整"
        };
        let input = dodge.unwrap_or(planned);
        self.track_gatling(tank.weapon, input);
        Some(input)
    }

    #[allow(clippy::too_many_arguments)]
    fn navigate(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        targets: &[Target<'_>],
        start: Cell,
        goal: Goal,
        tick: u64,
    ) -> (TankInput, bool) {
        let recovering = matches!(self.actions.last(), Some(Action::EscapeWall { .. }));
        if self.stuck_ticks >= 7 {
            self.stuck_ticks = 0;
            self.aim = None;
            self.next_scan = tick.saturating_add(8);
            let center = maze
                .cell_center(start)
                .expect("current cell lies inside maze");
            let escape = recover(maze, tank, motion, center, self.recovery_attempt);
            self.recovery_attempt = !self.recovery_attempt;
            self.actions.clear();
            self.actions.push(Action::Drive {
                point: center,
                tolerance: maze.scale() * 0.12,
                can_reverse: true,
            });
            self.actions.push(Action::EscapeWall {
                input: escape,
                ticks: 5,
            });
            self.route_until = tick.saturating_add(19);
        } else if !recovering
            && (goal != self.goal || self.actions.is_empty() || tick >= self.route_until)
        {
            self.goal = goal;
            self.route_until = tick.saturating_add(32);
            let path = match goal {
                Goal::Pursue(_, target) | Goal::Collect(target) => {
                    self.navigation.path_to(maze, start, target)
                }
                Goal::Retreat => {
                    let cells: Vec<_> = targets
                        .iter()
                        .filter_map(|target| maze.cell_at(target.tank.pose.position))
                        .collect();
                    let escape = self.navigation.escape(maze, start, &cells, 5);
                    if escape.len() == 1 && tank.weapon == WeaponKind::Bullet {
                        // The current cell is a local maximum of the retreat field.
                        // Let pursuit take us out before trying to retreat again.
                        self.retry_retreat_at = tick.saturating_add(RETREAT_RETRY_TICKS);
                    }
                    escape
                }
                Goal::EscapeBlast(source) => self.navigation.escape(maze, start, &[source], 5),
                Goal::Idle => Vec::new(),
            };
            self.actions.clear();
            if let Goal::Pursue(id, target) = goal {
                if start == target {
                    if let Some(enemy) = targets.iter().find(|target| target.tank.id == id) {
                        self.actions.push(Action::Drive {
                            point: enemy.tank.pose.position,
                            tolerance: maze.scale() * 0.20,
                            can_reverse: true,
                        });
                    }
                }
            }
            if !matches!(goal, Goal::Pursue(..)) || path.len() > 1 {
                self.actions
                    .extend(path.into_iter().take(6).rev().filter_map(|cell| {
                        maze.cell_center(cell).map(|point| Action::Drive {
                            point,
                            tolerance: maze.scale() * 0.13,
                            can_reverse: true,
                        })
                    }));
            }
        }
        let mut planned = self.set_input_to_do_actions(tank.pose);
        // Anti-bodyblock lane yield: if a lower-ID teammate is directly in front of our bumper
        // while we push forward, briefly yield so teammates do not lock nose-to-nose in hallways.
        let mut yielded_ally = false;
        if planned.forward && !planned.backward {
            let scale = maze.scale();
            let fwd = tank_core::math::direction_from_angle_deg(tank.pose.angle_deg);
            let blocked_by_ally = snapshot.tanks().iter().any(|ally| {
                ally.id < tank.id
                    && ally.alive
                    && snapshot.is_ally(tank.id, ally.id)
                    && {
                        let rel = delta(ally.pose.position, tank.pose.position);
                        let d = distance(ally.pose.position, tank.pose.position);
                        d > 0.01 && d < scale * 0.78 && dot(fwd, rel) / d > 0.65
                    }
            });
            if blocked_by_ally {
                planned.forward = false;
                yielded_ally = true;
            }
        }
        (planned, yielded_ally)
    }

    fn set_input_to_do_actions(&mut self, pose: TankPose) -> TankInput {
        while let Some(action) = self.actions.last_mut() {
            match action {
                Action::Drive {
                    point,
                    tolerance,
                    can_reverse,
                } if distance(*point, pose.position) > *tolerance => {
                    return drive_to(*point, pose, *can_reverse);
                }
                Action::EscapeWall { input, ticks } if *ticks > 0 => {
                    *ticks -= 1;
                    return *input;
                }
                _ => {
                    self.actions.pop();
                }
            }
        }
        TankInput::default()
    }

    fn aim_at_shot(
        &mut self,
        fire: &FireControl<'_>,
        motion: &Motion<'_>,
        tank: &TankSnapshot,
        tick: u64,
    ) -> Option<TankInput> {
        if let Some(aim) = &self.aim {
            let turn = turn_to(aim.angle, tank.pose);
            if tick < aim.until && turn != TankInput::default() && !motion.step(tank.pose, turn).1 {
                return Some(turn);
            }
            self.aim = None;
        }
        if tick < self.next_scan {
            return None;
        }
        self.next_scan = tick.saturating_add(8);
        let mut best: Option<(f64, f64)> = None;
        for steps in 1..=18 {
            let turn_cost = f64::from(steps) * 1.3;
            if best.map_or(false, |(_, cost)| turn_cost >= cost) {
                break;
            }
            for side in [-1.0, 1.0] {
                let angle = tank.pose.angle_deg + side * f64::from(steps) * TURN_SPEED_DEG;
                if let Some(eta) = fire.check_bullet_path(TankPose::new(tank.pose.position, angle))
                {
                    let cost = eta + turn_cost;
                    if best.map_or(true, |(_, previous)| cost < previous) {
                        best = Some((angle, cost));
                    }
                }
            }
        }
        let (angle, _) = best?;
        let turn = turn_to(angle, tank.pose);
        if motion.step(tank.pose, turn).1 {
            return None;
        }
        self.aim = Some(Aim {
            angle,
            until: tick.saturating_add(20),
        });
        Some(turn)
    }
}

fn gatling_shot_due(held: u32) -> bool {
    (GATLING_FIRST_SHOT..GATLING_FIRST_SHOT + GATLINGBULLETS * GATLING_FIRE_INTERVAL)
        .contains(&held)
        && (held - GATLING_FIRST_SHOT) % GATLING_FIRE_INTERVAL == 0
}

fn try_to_retaliate(fire: &FireControl<'_>, pose: TankPose) -> bool {
    fire.check_bullet_path(pose)
        .map_or(false, |eta| eta <= 28.0)
}

const fn crate_thought(reward: Option<tank_core::CrateReward>) -> &'static str {
    use tank_core::{CrateReward, EquipmentKind};
    match reward {
        Some(CrateReward::Equipment(EquipmentKind::Shield)) => "去捡护盾箱",
        Some(CrateReward::Equipment(EquipmentKind::ElToro)) => "去捡蛮牛箱",
        Some(CrateReward::Weapon(WeaponKind::Laser)) => "去捡激光箱",
        Some(CrateReward::Weapon(WeaponKind::Frag)) => "去捡破片箱",
        Some(CrateReward::Weapon(WeaponKind::Gatling)) => "去捡加特林",
        Some(CrateReward::Weapon(WeaponKind::Homing)) => "去捡追踪弹",
        Some(CrateReward::Weapon(WeaponKind::RcMissile)) => "去捡遥控弹",
        Some(CrateReward::Weapon(WeaponKind::DeathRay)) => "去捡死光箱",
        Some(CrateReward::Weapon(WeaponKind::Mine)) => "去捡地雷箱",
        _ => "抢夺道具箱",
    }
}

const fn aim_thought(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Laser => "激光精准瞄准",
        WeaponKind::Frag => "破片预判瞄准",
        WeaponKind::Gatling => "加特林预热瞄准",
        WeaponKind::Homing => "寻找追踪弹道",
        WeaponKind::RcMissile => "准备发射遥控弹",
        WeaponKind::DeathRay => "死光瞄准蓄力",
        WeaponKind::Mine => "寻找布雷点",
        WeaponKind::Bullet => "瞄准反弹弹道",
    }
}

const fn fire_thought(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Laser => "发射反射激光!",
        WeaponKind::Frag => "发射破片炸弹!",
        WeaponKind::Gatling => "加特林扫射跟踪!",
        WeaponKind::Homing => "发射追踪导弹!",
        WeaponKind::RcMissile => "发射遥控导弹!",
        WeaponKind::DeathRay => "发射穿墙死光!",
        WeaponKind::Mine => "布设地雷陷阱",
        WeaponKind::Bullet => "锁定开火!",
    }
}
