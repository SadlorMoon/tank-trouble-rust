//! Deterministic tank controls driven by visible terrain and render snapshots.

#![cfg_attr(not(feature = "perf-profile"), forbid(unsafe_code))]

mod evasion;
mod motion;
mod navigation;
mod opening;
pub mod profile;
mod specials;
mod trajectory;

use tank_core::bullet::MAX_LIVE_BULLETS;
use tank_core::special::{GATLINGBULLETS, GATLING_FIRE_INTERVAL, MINESPEED};
use tank_core::tank::{FORWARD_SPEED, TURN_SPEED_DEG};
use tank_core::{
    AirdropReward, BattleSettings, Cell, EquipmentSnapshot, Maze, Point, ProjectileKind,
    RenderSnapshot, SplitMix64, TankId, TankInput, TankPose, TankSnapshot, TeamPing, TeamPingKind,
    WeaponKind,
};

pub use evasion::WorldThreats;
use evasion::{recover, Threats};
use motion::{angle_error, delta, distance, drive_to, offset, turn_to, Motion};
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
const TEAM_PING_COOLDOWN_TICKS: u64 = 48;
const TEAM_PING_FRESH_TICKS: u64 = 60;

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

    /// Repeated calls with the same frame return the same input. A new round
    /// clears route, motion history, and trigger state automatically.
    pub fn input(&mut self, maze: &Maze, snapshot: &RenderSnapshot) -> TankInput {
        self.input_opt_world(maze, snapshot, None, &[])
    }

    /// 与 `input()` 决策 100% 逐位一致，但复用同帧 `WorldThreats` 中预追踪的全场弹道。
    pub fn input_with_world(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        world: &WorldThreats,
    ) -> TankInput {
        self.input_opt_world(maze, snapshot, Some(world), &[])
    }

    /// 团队协同入口：复用同帧 `WorldThreats` 并吸收同队可见的 `TeamPing` 战术信号。
    pub fn input_with_world_and_pings(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        world: Option<&WorldThreats>,
        team_pings: &[TeamPing],
    ) -> TankInput {
        self.input_opt_world(maze, snapshot, world, team_pings)
    }

    /// 返回本 tick `LaikaBot` 希望向同队广播的标准 `TeamPing`（无信号或非组队模式时返回 `None`）。
    pub fn pending_ping(&self) -> Option<TeamPing> {
        self.round.as_ref().and_then(|r| r.pending_ping)
    }

    fn input_opt_world(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        world: Option<&WorldThreats>,
        team_pings: &[TeamPing],
    ) -> TankInput {
        profile::mark_call();
        let number = snapshot.round_number();
        if self.round.as_ref().map_or(true, |round| {
            round.number != number
                || !round.navigation.matches(maze)
                || round.last_tick.map_or(false, |tick| tick > snapshot.tick())
        }) {
            let _scope = profile::init_round();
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
        round.pending_ping = None;
        let consecutive =
            round.last_tick.and_then(|tick| tick.checked_add(1)) == Some(snapshot.tick());
        let input = match snapshot
            .tanks()
            .iter()
            .find(|tank| tank.id == self.id && tank.alive)
            .filter(|_| !snapshot.frozen() && snapshot.tick() >= round.start_at)
        {
            Some(tank) => round.decide(
                maze,
                snapshot,
                tank,
                self.max_bullets,
                consecutive,
                world,
                team_pings,
            ),
            None => {
                round.status = LaikaStatus::Idle;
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
    EscapeStorm(Cell),
}

impl Goal {
    fn status(self) -> LaikaStatus {
        match self {
            Self::Idle => LaikaStatus::Idle,
            Self::Pursue(..) => LaikaStatus::Pursuing,
            Self::Collect(_) => LaikaStatus::Collecting,
            Self::Retreat | Self::EscapeStorm(_) => LaikaStatus::Retreating,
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
    last_tick: Option<u64>,
    last_input: TankInput,
    observed: Vec<(TankId, TankPose)>,
    status: LaikaStatus,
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
    pending_ping: Option<TeamPing>,
    last_ping_tick: Option<u64>,
    last_focus_target: Option<TankId>,
    last_crate_ping_cell: Option<Cell>,
}

impl RoundMemory {
    fn new(maze: &Maze, number: u64, start_at: u64, opening_rng: Option<SplitMix64>) -> Self {
        Self {
            number,
            start_at,
            tactics: opening_rng.map(Tactics::new),
            navigation: Navigation::new(maze),
            last_tick: None,
            last_input: TankInput::default(),
            observed: Vec::new(),
            status: LaikaStatus::Idle,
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
            pending_ping: None,
            last_ping_tick: None,
            last_focus_target: None,
            last_crate_ping_cell: None,
        }
    }

    fn can_emit_ping(&self, tick: u64) -> bool {
        self.last_ping_tick
            .map_or(true, |last| tick.saturating_sub(last) >= TEAM_PING_COOLDOWN_TICKS)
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
        team_pings: &[TeamPing],
    ) -> TankInput {
        let Some(start) = maze.cell_at(tank.pose.position) else {
            self.status = LaikaStatus::Idle;
            return TankInput::default();
        };
        let tick = snapshot.tick();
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
        let targets = {
            let _scope = profile::targets();
            self.targets(maze, snapshot, tank.id, consecutive)
        };
        let allies = self.allies(maze, snapshot, tank.id, consecutive);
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
                let mut threats = Threats::observe_opt_world(maze, snapshot, tank, world);
                threats.add_team_mine_warnings(maze, tank, team_pings);
                return specials::steer_remote(
                    maze,
                    snapshot,
                    tank,
                    &targets,
                    &allies,
                    &mut self.navigation,
                    self.last_input.fire,
                    !threats.safe_while_still(maze, tank, 9),
                );
            }
            return TankInput::default();
        }
        let toro = snapshot
            .equipment()
            .iter()
            .find_map(|equipment| match equipment {
                EquipmentSnapshot::ElToro { owner, phase, .. } if *owner == tank.id => Some(*phase),
                _ => None,
            });
        let storm_cell = storm_evacuate_cell(maze, snapshot, tank);
        let motion = Motion::new(maze, tank);
        self.check_progress(tank, maze.scale(), consecutive);
        if !consecutive {
            self.progress = None;
            self.reposition = None;
        }
        if storm_cell.is_none() {
            let _scope = profile::reposition();
            if let Some(input) =
                self.reposition_input(maze, snapshot, tank, &motion, &targets, start, world)
            {
                return input;
            }
        }
        let own_shield = snapshot.equipment().iter().any(|gear| matches!(gear,
            EquipmentSnapshot::Shield { owner, impacts_left, .. } if *owner == tank.id && *impacts_left > 0));
        let own_electro = snapshot.equipment().iter().any(|gear| matches!(gear,
            EquipmentSnapshot::ElectroShield { owner, charges_left, ticks_left, .. }
                if *owner == tank.id && *charges_left > 0 && *ticks_left > 0));
        let new_mechanics_active = storm_cell.is_some()
            || own_electro
            || !snapshot.airdrops().is_empty()
            || snapshot
                .tanks()
                .iter()
                .any(|other| other.alive && other.id != tank.id && other.invuln_ticks > 5);
        // A prolonged exchange needs a fresh shot and route search instead of
        // keeping the opening policy's decaying priorities for the entire duel.
        let mut observed_threats: Option<Threats> = None;
        if toro.is_none()
            && !own_shield
            && !new_mechanics_active
            && tick.saturating_sub(self.start_at) < TIMED_GOAL_LIMIT
        {
            let _scope = profile::timed_opening();
            if let Some(input) = self.timed_input(
                maze,
                snapshot,
                tank,
                &motion,
                &targets,
                &allies,
                start,
                max_bullets,
                loadout_reset,
                world,
                team_pings,
                &mut observed_threats,
            ) {
                return input;
            }
        }
        let threats = match observed_threats {
            Some(threats) => threats,
            None => {
                let _scope = profile::threats_observe();
                let mut t = Threats::observe_opt_world(maze, snapshot, tank, world);
                t.add_team_mine_warnings(maze, tank, team_pings);
                t
            }
        };
        let clear_mines =
            tank.weapon == WeaponKind::Mine && tick.saturating_sub(self.weapon_since) >= 72;
        let ammo_used = snapshot
            .bullets()
            .iter()
            .filter(|shot| shot.owner == tank.id)
            .count();
        let (goal, planned) = {
            let _scope = profile::goal_and_nav();
            let mut goal = self.choose_goal(
                maze,
                snapshot,
                tank,
                &targets,
                &allies,
                team_pings,
                &threats,
                start,
                (ammo_used, max_bullets),
                toro.is_some(),
                own_electro,
                storm_cell,
            );
            if clear_mines
                && matches!(goal, Goal::Pursue(..))
                && tick / 32 % 2 == tank.id as u64 % 2
            {
                goal = Goal::Retreat;
            }
            let planned = self.navigate(
                maze,
                snapshot,
                tank,
                &motion,
                &targets,
                start,
                goal,
                tick,
                own_electro,
            );
            (goal, planned)
        };
        let recovering = matches!(self.actions.last(), Some(Action::EscapeWall { .. }));
        let previous_dodge =
            (consecutive && self.status == LaikaStatus::Dodging).then_some(TankInput {
                fire: false,
                ..self.last_input
            });
        let evasive = {
            let _scope = profile::dodge();
            threats.dodge_trajectories(maze, tank, &motion, planned, previous_dodge)
        };
        self.status = if evasive.is_some() {
            LaikaStatus::Dodging
        } else if recovering {
            LaikaStatus::Recovering
        } else {
            goal.status()
        };
        let mut input = evasive.unwrap_or(planned);
        let dodging = self.status == LaikaStatus::Dodging;
        let escaping_storm = matches!(goal, Goal::EscapeStorm(_));
        let keep_moving = dodging || escaping_storm;
        let can_press = !self.last_input.fire && !loadout_reset;
        if toro.is_some()
            || matches!(
                tank.weapon,
                WeaponKind::RcMissile | WeaponKind::DeathRay | WeaponKind::Mine
            )
        {
            if can_press && !keep_moving && self.status != LaikaStatus::Recovering {
                let _scope = profile::specials();
                if let Some(action) = specials::attack(
                    maze,
                    snapshot,
                    tank,
                    &targets,
                    &allies,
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
                    if let Some(team) = tank.team {
                        if self.can_emit_ping(tick) {
                            if tank.weapon == WeaponKind::Mine && action.fire {
                                let (pose, _) = motion.step(tank.pose, action);
                                let forward =
                                    tank_core::math::direction_from_angle_deg(pose.angle_deg);
                                let landing = offset(
                                    pose.position,
                                    forward,
                                    -maze.scale() * MINESPEED / (50.0 * 0.25),
                                );
                                self.last_ping_tick = Some(tick);
                                self.pending_ping = Some(TeamPing {
                                    sender: tank.id,
                                    team,
                                    tick,
                                    kind: TeamPingKind::MineWarning,
                                    position: landing,
                                });
                            } else if tank.weapon == WeaponKind::DeathRay && action.fire {
                                self.last_ping_tick = Some(tick);
                                self.pending_ping = Some(TeamPing {
                                    sender: tank.id,
                                    team,
                                    tick,
                                    kind: TeamPingKind::HoldLine,
                                    position: tank.pose.position,
                                });
                            }
                        }
                    }
                    return action;
                }
            }
            self.maybe_emit_goal_ping(maze, tank, goal, tick, dodging);
            return input;
        }
        if self.shot_hold > 0 {
            self.shot_hold -= 1;
            if !keep_moving && self.status != LaikaStatus::Recovering {
                self.status = LaikaStatus::Firing;
                return TankInput {
                    fire: true,
                    ..TankInput::default()
                };
            }
            self.shot_hold = 0;
        }
        {
            let _scope = profile::fire_and_aim();
            let close_enough = targets
                .iter()
                .filter_map(|target| maze.cell_at(target.tank.pose.position))
                .any(|cell| {
                    self.navigation.distance(start, cell).map_or(false, |d| {
                        d <= (SHOOT_PATH_NODES - 1) as f64 * std::f64::consts::SQRT_2
                    }) && self.navigation.path_to(maze, start, cell).len() <= SHOOT_PATH_NODES
                });
            let holding = self.gatling_held > 0;
            let weapon_ready = match tank.weapon {
                WeaponKind::Bullet => ammo_used < max_bullets,
                WeaponKind::Laser => laser_ready,
                WeaponKind::Frag => !snapshot.projectiles().iter().any(|flight| {
                    flight.owner == tank.id && flight.kind == ProjectileKind::FragBomb
                }),
                WeaponKind::Homing => !snapshot.projectiles().iter().any(|flight| {
                    flight.owner == tank.id && flight.kind == ProjectileKind::Homing
                }),
                WeaponKind::Gatling => !self.gatling_stopped,
                _ => false,
            };
            if can_press && tank.weapon == WeaponKind::Frag && !weapon_ready {
                let (pose, blocked) = motion.step(tank.pose, input);
                if !blocked
                    && ready_to_detonate(maze, tank, pose, &targets, &allies, snapshot.projectiles())
                {
                    input.fire = true;
                }
            } else if holding && self.gatling_held < GATLING_TRIGGER_TICKS {
                let movement = if keep_moving { input } else { TankInput::default() };
                let (pose, blocked) = motion.step(tank.pose, movement);
                let held = self.gatling_held + 1;
                let due = gatling_shot_due(held);
                if !blocked
                    && (!due
                        || FireControl::new(maze, tank, &targets, &allies, self.gatling_held)
                            .map_or(false, |fire| fire.safe_gatling_heading(pose)))
                {
                    input = TankInput {
                        fire: true,
                        ..movement
                    };
                }
            } else if can_press && weapon_ready && close_enough {
                let (pose, blocked) = if keep_moving {
                    motion.step(tank.pose, input)
                } else {
                    (tank.pose, false)
                };
                // A crate can replace the weapon before this tick's pull is handled.
                let near_crate = tank.weapon == WeaponKind::Bullet
                    && snapshot
                        .crates()
                        .iter()
                        .any(|item| distance(item.position, pose.position) <= maze.scale() * 0.65);
                if !blocked && !near_crate {
                    if let Some(fire) =
                        FireControl::new(maze, tank, &targets, &allies, self.gatling_held)
                    {
                        let safe_shot = if tank.weapon == WeaponKind::Laser {
                            !keep_moving && fire.check_bullet_path(pose).is_some()
                        } else if keep_moving {
                            try_to_retaliate(&fire, pose)
                        } else {
                            fire.check_bullet_path(pose).is_some()
                        };
                        if safe_shot {
                            if !keep_moving {
                                input = TankInput::default();
                            }
                            input.fire = true;
                            if !keep_moving
                                && matches!(
                                    tank.weapon,
                                    WeaponKind::Bullet | WeaponKind::Laser | WeaponKind::Frag
                                )
                            {
                                self.shot_hold = 4;
                            }
                            self.aim = None;
                        } else if !keep_moving && !holding && self.status != LaikaStatus::Recovering {
                            if let Some(turn) = self.aim_at_shot(&fire, &motion, tank, tick) {
                                input = turn;
                                self.status = LaikaStatus::Aiming;
                            }
                        }
                    }
                }
            }
        }
        if laser_ready && self.status == LaikaStatus::Aiming {
            if let Some(team) = tank.team {
                if self.can_emit_ping(tick) {
                    self.last_ping_tick = Some(tick);
                    self.pending_ping = Some(TeamPing {
                        sender: tank.id,
                        team,
                        tick,
                        kind: TeamPingKind::HoldLine,
                        position: tank.pose.position,
                    });
                }
            }
        } else {
            self.maybe_emit_goal_ping(maze, tank, goal, tick, dodging);
        }
        self.track_gatling(tank.weapon, input);
        if input.fire && !dodging {
            self.status = LaikaStatus::Firing;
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
        allies: &[Target<'_>],
        start: Cell,
        max_bullets: usize,
        loadout_reset: bool,
        world: Option<&WorldThreats>,
        team_pings: &[TeamPing],
        observed_threats: &mut Option<Threats>,
    ) -> Option<TankInput> {
        let tactics = self.tactics.as_mut()?;
        if !matches!(
            tank.weapon,
            WeaponKind::Bullet | WeaponKind::Laser | WeaponKind::Frag | WeaponKind::Gatling
        ) || !allies.is_empty()
            || !team_pings.is_empty()
            || self.stuck_ticks >= 7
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
        if Threats::extended_hazards(snapshot) {
            let mut threats = Threats::observe_opt_world(maze, snapshot, tank, world);
            threats.add_team_mine_warnings(maze, tank, team_pings);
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
                    ready_to_detonate(maze, tank, pose, targets, allies, snapshot.projectiles())
                } else {
                    FireControl::new(maze, tank, targets, allies, self.gatling_held)
                        .map_or(false, |fire| fire.safe_to_launch(pose))
                };
            if !safe {
                tactics.clear();
                return None;
            }
        }
        self.status = status;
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
        let has_vulnerable = snapshot.tanks().iter().any(|tank| {
            tank.alive
                && tank.id != id
                && !same_team(snapshot, id, tank.id)
                && tank.invuln_ticks <= 5
        });
        snapshot
            .tanks()
            .iter()
            .filter(|tank| {
                tank.alive
                    && tank.id != id
                    && !same_team(snapshot, id, tank.id)
                    && (!has_vulnerable || tank.invuln_ticks <= 5)
            })
            .map(|tank| {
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
            })
            .collect()
    }

    fn allies<'a>(
        &self,
        maze: &Maze,
        snapshot: &'a RenderSnapshot,
        id: TankId,
        consecutive: bool,
    ) -> Vec<Target<'a>> {
        if snapshot.tanks().get(id).and_then(|t| t.team).is_none() {
            return Vec::new();
        }
        snapshot
            .tanks()
            .iter()
            .filter(|tank| tank.alive && tank.id != id && same_team(snapshot, id, tank.id))
            .map(|tank| {
                let velocity = self
                    .observed
                    .iter()
                    .find(|(oid, _)| *oid == tank.id)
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
            })
            .collect()
    }

    fn maybe_emit_goal_ping(
        &mut self,
        maze: &Maze,
        tank: &TankSnapshot,
        goal: Goal,
        tick: u64,
        dodging: bool,
    ) {
        let Some(team) = tank.team else {
            return;
        };
        if !self.can_emit_ping(tick) {
            return;
        }
        if dodging || matches!(goal, Goal::Retreat | Goal::EscapeBlast(_) | Goal::EscapeStorm(_)) {
            self.last_ping_tick = Some(tick);
            self.pending_ping = Some(TeamPing {
                sender: tank.id,
                team,
                tick,
                kind: TeamPingKind::Retreat,
                position: tank.pose.position,
            });
            return;
        }
        match goal {
            Goal::Pursue(target, cell) => {
                let changed = self.last_focus_target != Some(target);
                let refresh_due = self
                    .last_ping_tick
                    .map_or(true, |last| tick.saturating_sub(last) >= 75);
                if changed || refresh_due {
                    self.last_focus_target = Some(target);
                    self.last_ping_tick = Some(tick);
                    let position = maze.cell_center(cell).unwrap_or(tank.pose.position);
                    self.pending_ping = Some(TeamPing {
                        sender: tank.id,
                        team,
                        tick,
                        kind: TeamPingKind::Focus { target },
                        position,
                    });
                }
            }
            Goal::Collect(cell) => {
                let changed = self.last_crate_ping_cell != Some(cell);
                let refresh_due = self
                    .last_ping_tick
                    .map_or(true, |last| tick.saturating_sub(last) >= 75);
                if changed || refresh_due {
                    self.last_crate_ping_cell = Some(cell);
                    self.last_ping_tick = Some(tick);
                    let position = maze.cell_center(cell).unwrap_or(tank.pose.position);
                    self.pending_ping = Some(TeamPing {
                        sender: tank.id,
                        team,
                        tick,
                        kind: TeamPingKind::TakeCrate,
                        position,
                    });
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn choose_goal(
        &mut self,
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        targets: &[Target<'_>],
        allies: &[Target<'_>],
        team_pings: &[TeamPing],
        threats: &Threats,
        start: Cell,
        (ammo_used, max_bullets): (usize, usize),
        toro: bool,
        own_electro: bool,
        storm_cell: Option<Cell>,
    ) -> Goal {
        if let Some(source) = threats.nearby_blast(maze, tank.pose.position) {
            return Goal::EscapeBlast(source);
        }
        if let Some(center_cell) = storm_cell {
            return Goal::EscapeStorm(center_cell);
        }
        let my_team = tank.team;
        let now_tick = snapshot.tick();
        let prev_goal = self.goal;
        let nearest = targets
            .iter()
            .filter_map(|target| {
                let cell = maze.cell_at(target.tank.pose.position)?;
                let raw_dist = self.navigation.distance(start, cell)?;
                let mut score = raw_dist;
                if !allies.is_empty() {
                    // 团队分路包夹：仅统计更近队友与新鲜(<60t)且去重的队友 Focus 信号，
                    // 并为当前已锁定目标施加平滑滞回，避免因零星 ping 在双目标间抖动。
                    let mut ally_crowding = 0usize;
                    for ally in allies {
                        if let Some(acell) = maze.cell_at(ally.tank.pose.position) {
                            if let Some(adist) = self.navigation.distance(acell, cell) {
                                if adist + 0.35 < raw_dist
                                    || ((adist - raw_dist).abs() <= 0.35 && ally.tank.id < tank.id)
                                {
                                    ally_crowding += 1;
                                }
                            }
                        }
                    }
                    let mut ping_senders_mask = 0u32;
                    if let Some(tm) = my_team {
                        for ping in team_pings {
                            if ping.team == tm
                                && ping.sender != tank.id
                                && now_tick.saturating_sub(ping.tick) < TEAM_PING_FRESH_TICKS
                                && matches!(ping.kind, TeamPingKind::Focus { target: tid } if tid == target.tank.id)
                                && ping.sender < 32
                            {
                                ping_senders_mask |= 1u32 << ping.sender;
                            }
                        }
                    }
                    let ping_crowding = (ping_senders_mask.count_ones() as f64 * 0.85).min(1.7);
                    score += ally_crowding as f64 * 1.4 + ping_crowding;
                    if matches!(prev_goal, Goal::Pursue(prev_id, _) if prev_id == target.tank.id) {
                        score -= 1.15;
                    }
                }
                Some((target.tank.id, cell, raw_dist, score))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        if !snapshot.airdrops().is_empty() {
            let has_equipment = snapshot
                .equipment()
                .iter()
                .any(|eq| equipment_owner(eq) == tank.id);
            let best_airdrop = snapshot
                .airdrops()
                .iter()
                .filter(|drop| eligible_airdrop(drop.reward, tank, toro, has_equipment))
                .filter_map(|drop| {
                    let acell = maze.cell_at(drop.position).unwrap_or(drop.cell);
                    let raw_dist = self.navigation.distance(start, acell)?;
                    let mut score = raw_dist;
                    if !allies.is_empty() {
                        let claimed_by_ally = allies.iter().any(|ally| {
                            let ally_has_eq = snapshot
                                .equipment()
                                .iter()
                                .any(|eq| equipment_owner(eq) == ally.tank.id);
                            eligible_airdrop(drop.reward, ally.tank, false, ally_has_eq)
                                && maze.cell_at(ally.tank.pose.position).is_some_and(|al_cell| {
                                    self.navigation.distance(al_cell, acell).is_some_and(|ad| {
                                        ad + 0.25 < raw_dist
                                            || ((ad - raw_dist).abs() <= 0.25
                                                && ally.tank.id < tank.id)
                                    })
                                })
                        });
                        if claimed_by_ally {
                            score += 3.5;
                        }
                    }
                    Some((acell, raw_dist, score))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((acell, dist, score)) = best_airdrop {
                let cutoff = match nearest {
                    Some((_, _, range, _)) if ammo_used < max_bullets => (range + 5.0).min(14.0),
                    _ => 14.0,
                };
                if score <= cutoff && dist <= cutoff {
                    return Goal::Collect(acell);
                }
            }
        }
        let Some((id, cell, range, _)) = nearest else {
            return Goal::Idle;
        };
        if tank.weapon == WeaponKind::Bullet && !toro {
            let best_crate = snapshot
                .crates()
                .iter()
                .filter_map(|item| {
                    let ccell = maze.cell_at(item.position)?;
                    let raw_dist = self.navigation.distance(start, ccell)?;
                    let mut score = raw_dist;
                    if !allies.is_empty() {
                        let claimed_by_ally = allies.iter().any(|ally| {
                            ally.tank.weapon == WeaponKind::Bullet
                                && maze.cell_at(ally.tank.pose.position).is_some_and(|acell| {
                                    self.navigation.distance(acell, ccell).is_some_and(|ad| {
                                        ad + 0.25 < raw_dist
                                            || ((ad - raw_dist).abs() <= 0.25
                                                && ally.tank.id < tank.id)
                                    })
                                })
                        }) || (raw_dist > 1.5
                            && my_team.is_some_and(|tm| {
                                team_pings.iter().any(|p| {
                                    p.team == tm
                                        && p.sender != tank.id
                                        && now_tick.saturating_sub(p.tick) < TEAM_PING_FRESH_TICKS
                                        && matches!(p.kind, TeamPingKind::TakeCrate)
                                        && distance(p.position, item.position) < maze.scale() * 0.8
                                })
                            }));
                        if claimed_by_ally {
                            score += 3.5;
                        }
                        if prev_goal == Goal::Collect(ccell) {
                            score -= 0.75;
                        }
                    }
                    Some((ccell, raw_dist, score))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((cell, dist, score)) = best_crate {
                let cutoff = if ammo_used >= max_bullets {
                    10.0
                } else {
                    (range + 2.0).min(10.0)
                };
                if score <= cutoff && dist <= cutoff {
                    return Goal::Collect(cell);
                }
            }
            if !own_electro
                && max_bullets > 0
                && ammo_used >= max_bullets
                && range < 10.0
                && snapshot.tick() >= self.retry_retreat_at
            {
                return Goal::Retreat;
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
            return Goal::Retreat;
        }
        Goal::Pursue(id, cell)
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
        let threats = Threats::observe_opt_world(maze, snapshot, tank, world);
        let dodge = threats.dodge_trajectories(maze, tank, motion, planned, Some(self.last_input));
        self.status = if dodge.is_some() {
            LaikaStatus::Dodging
        } else {
            LaikaStatus::Recovering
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
        own_electro: bool,
    ) -> TankInput {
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
                Goal::Pursue(_, target) | Goal::Collect(target) | Goal::EscapeStorm(target) => {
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
            if let Goal::EscapeStorm(target) = goal {
                if start == target {
                    if let Some(storm) = snapshot.storm() {
                        self.actions.push(Action::Drive {
                            point: storm.center,
                            tolerance: maze.scale() * 0.13,
                            can_reverse: true,
                        });
                    }
                }
            }
            if let Goal::Pursue(id, target) = goal {
                if start == target {
                    if let Some(enemy) = targets.iter().find(|target| target.tank.id == id) {
                        self.actions.push(Action::Drive {
                            point: enemy.tank.pose.position,
                            tolerance: maze.scale() * 0.20,
                            can_reverse: true,
                        });
                    }
                } else if own_electro && path.len() <= 2 {
                    if let Some(enemy) = targets.iter().find(|target| target.tank.id == id) {
                        if motion::clear(maze, tank.pose.position, enemy.tank.pose.position) {
                            self.actions.push(Action::Drive {
                                point: enemy.tank.pose.position,
                                tolerance: maze.scale() * 0.15,
                                can_reverse: true,
                            });
                            return self.set_input_to_do_actions(tank.pose);
                        }
                    }
                }
            }
            if (!matches!(goal, Goal::Pursue(..)) && !matches!(goal, Goal::EscapeStorm(_)))
                || path.len() > 1
            {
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
        self.set_input_to_do_actions(tank.pose)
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

pub(crate) fn same_team(snapshot: &RenderSnapshot, a: TankId, b: TankId) -> bool {
    let ta = snapshot.tanks().get(a).and_then(|t| t.team);
    let tb = snapshot.tanks().get(b).and_then(|t| t.team);
    ta.is_some() && ta == tb
}

fn equipment_owner(eq: &EquipmentSnapshot) -> TankId {
    match *eq {
        EquipmentSnapshot::Shield { owner, .. }
        | EquipmentSnapshot::ElToro { owner, .. }
        | EquipmentSnapshot::ElectroShield { owner, .. } => owner,
    }
}

fn eligible_airdrop(
    reward: AirdropReward,
    tank: &TankSnapshot,
    toro: bool,
    has_equipment: bool,
) -> bool {
    match reward {
        AirdropReward::Weapon(_) => tank.weapon == WeaponKind::Bullet && !toro,
        AirdropReward::Equipment(_) => !has_equipment,
    }
}

fn storm_evacuate_cell(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
) -> Option<Cell> {
    let storm = snapshot.storm()?;
    if !storm.active && storm.ticks_until_start > 75 {
        return None;
    }
    if distance(tank.pose.position, storm.center) < storm.radius * 0.85 {
        return None;
    }
    let (w, h) = maze.dimensions();
    let scale = maze.scale();
    let cx = (storm.center.x / scale)
        .floor()
        .clamp(0.0, w.saturating_sub(1) as f64) as u32;
    let cy = (storm.center.y / scale)
        .floor()
        .clamp(0.0, h.saturating_sub(1) as f64) as u32;
    Some(maze.cell_at(storm.center).unwrap_or(Cell::new(cx, cy)))
}
