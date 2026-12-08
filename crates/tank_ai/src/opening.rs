use tank_core::bullet::{BULLET_LIFETIME, BULLET_MUZZLE_OFFSET, BULLET_SPEED};
use tank_core::tank::TURN_SPEED_DEG;
use tank_core::{
    Cell, GameRng, Maze, Point, ProjectileKind, RenderSnapshot, SplitMix64, TankInput, TankPose,
    TankSnapshot, WeaponKind,
};

use crate::evasion::{advance_sample, laika_dodge, sampled_clear, Dodge};
use crate::motion::{delta, distance, offset, ProbeWalls};
use crate::navigation::Navigation;
use crate::LaikaStatus;

const MAX_SHOT_PATH: usize = 7;
const AGGRESSIVENESS: f64 = 0.5;
const PURSUE_PRIORITY: f64 = 0.1;
const CRATE_RANGE: f64 = 10.0;
const NEAR_MISS_CELLS: f64 = 2.0;

pub(crate) struct Tactics {
    rng: SplitMix64,
    walls: ProbeWalls,
    period: u8,
    priority: f64,
    aggression: f64,
    goal: LaikaStatus,
    actions: Vec<Action>,
}

enum Goal<'a> {
    Shoot(&'a TankSnapshot),
    Drive { cell: Cell, for_crate: bool },
    Dodge(Dodge),
    Retreat(Vec<Cell>),
    Detonate,
}

#[derive(Clone, Copy)]
enum Action {
    Turn(f64),
    Fire(u8),
    DriveCell(Cell),
    DrivePoint(Point, bool),
}

impl Tactics {
    pub(crate) fn new(maze: &Maze, rng: SplitMix64) -> Self {
        Self {
            rng,
            walls: ProbeWalls::drawn(maze),
            period: 0,
            priority: 0.0,
            aggression: AGGRESSIVENESS,
            goal: LaikaStatus::Idle,
            actions: Vec::new(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.period = 0;
        self.priority = 0.0;
        self.actions.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn input(
        &mut self,
        maze: &Maze,
        navigation: &mut Navigation,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        start: Cell,
        max_bullets: usize,
        gatling_ready: bool,
    ) -> (TankInput, LaikaStatus) {
        if self.period > 0 {
            self.period -= 1;
        } else {
            self.replan(
                maze,
                navigation,
                snapshot,
                tank,
                start,
                max_bullets,
                gatling_ready,
            );
        }
        let input = self.apply_action(maze, tank.pose);
        let status = if input.fire && self.goal == LaikaStatus::Aiming {
            LaikaStatus::Firing
        } else if self.actions.is_empty() && input == TankInput::default() {
            LaikaStatus::Idle
        } else {
            self.goal
        };
        (input, status)
    }

    #[allow(clippy::too_many_arguments)]
    fn replan(
        &mut self,
        maze: &Maze,
        navigation: &mut Navigation,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        start: Cell,
        max_bullets: usize,
        gatling_ready: bool,
    ) {
        let opponents = || {
            snapshot
                .tanks()
                .iter()
                .filter(|other| other.id != tank.id && other.alive && !is_ally(snapshot, tank.id, other.id))
        };
        let mut best = None;
        if self.actions.is_empty() && self.goal == LaikaStatus::Dodging {
            self.priority = 0.0;
        }
        let mut priority = self.priority * 0.9;
        let mut offer = |weight, goal, period| {
            if weight > priority {
                priority = weight;
                best = Some((goal, period));
            }
        };
        if max_bullets > 0 && opponents().next().is_some() {
            let ammo = if tank.weapon == WeaponKind::Bullet {
                max_bullets.saturating_sub(tank.live_bullets) as f64 / max_bullets as f64
            } else {
                0.75
            };
            let mut closest = CRATE_RANGE;
            let mut crate_cell = None;
            for (idx, item) in snapshot.crates().iter().enumerate().rev() {
                if !snapshot.can_collect_crate(tank.id, idx) {
                    continue;
                }
                let Some(cell) = maze.cell_at(item.position) else {
                    continue;
                };
                if let Some(range) = navigation.distance(start, cell).filter(|&d| d <= closest) {
                    // Coordinated crate claiming: yield to a closer eligible teammate.
                    let claimed_by_ally = snapshot.tanks().iter().any(|ally| {
                        ally.id != tank.id
                            && ally.alive
                            && is_ally(snapshot, tank.id, ally.id)
                            && snapshot.can_collect_crate(ally.id, idx)
                            && maze
                                .cell_at(ally.pose.position)
                                .and_then(|ac| navigation.distance(ac, cell))
                                .is_some_and(|ad| ad + 0.55 < range || ((ad - range).abs() <= 0.55 && ally.id < tank.id))
                    });
                    if claimed_by_ally {
                        continue;
                    }
                    closest = range;
                    crate_cell = Some(cell);
                }
            }
            if let Some(cell) = crate_cell {
                offer(
                    ammo * (CRATE_RANGE - closest) / CRATE_RANGE,
                    Goal::Drive {
                        cell,
                        for_crate: true,
                    },
                    10,
                );
            }
        }
        if let Some(dodge) = laika_dodge(maze, &self.walls, navigation, snapshot, tank, start) {
            offer(1.0, Goal::Dodge(dodge), 10);
        }

        let frag = snapshot
            .projectiles()
            .iter()
            .find(|p| p.owner == tank.id && p.kind == ProjectileKind::FragBomb);
        let can_shoot = match tank.weapon {
            WeaponKind::Bullet => tank.live_bullets < max_bullets,
            WeaponKind::Laser => true,
            WeaponKind::Frag => frag.is_none(),
            WeaponKind::Gatling => gatling_ready,
            _ => false,
        };
        if can_shoot {
            for target in opponents() {
                let Some(cell) = maze.cell_at(target.pose.position) else {
                    continue;
                };
                let nodes = navigation.opening_path(maze, start, cell).len();
                if (1..MAX_SHOT_PATH).contains(&nodes) {
                    let weight = if nodes <= 2 {
                        1.0
                    } else {
                        (MAX_SHOT_PATH - nodes) as f64 / MAX_SHOT_PATH as f64 * self.aggression
                    };
                    let period = if tank.weapon == WeaponKind::Gatling {
                        15
                    } else {
                        10
                    };
                    offer(weight, Goal::Shoot(target), period);
                }
            }
        } else if let Some(flight) = frag {
            if crate::trajectory::frag_owner_safe(maze, flight.position, tank, tank.pose)
                && opponents().any(|target| {
                    crate::trajectory::blast_reaches(maze, flight.position, target.pose.position)
                })
            {
                offer(1.0, Goal::Detonate, 1);
            }
        }
        if tank.weapon == WeaponKind::Bullet && max_bullets > 0 && tank.live_bullets == max_bullets
        {
            let sources: Vec<_> = opponents()
                .filter(|other| other.live_bullets < max_bullets)
                .filter_map(|other| maze.cell_at(other.pose.position))
                .collect();
            let range: f64 = sources
                .iter()
                .filter_map(|&cell| navigation.distance(start, cell))
                .sum();
            if range < 10.0 {
                offer(0.7 * (10.0 - range) / 10.0, Goal::Retreat(sources), 10);
            }
        }
        // The idle pursuit draw advances the stream even when another goal wins.
        let tanks = snapshot.tanks();
        if opponents().next().is_some() {
            let opponent = loop {
                let other = &tanks[self.rng.rand_int(tanks.len() as u32) as usize];
                if other.id != tank.id && other.alive && !is_ally(snapshot, tank.id, other.id) {
                    break other;
                }
            };
            if let Some(cell) = maze.cell_at(opponent.pose.position) {
                offer(
                    PURSUE_PRIORITY,
                    Goal::Drive {
                        cell,
                        for_crate: false,
                    },
                    10,
                );
            }
        }
        self.priority = priority;
        if let Some((goal, period)) = best {
            self.period = period;
            self.actions.clear();
            self.goal = match goal {
                Goal::Shoot(target) => {
                    let (angle, fire) = shot_angle(
                        maze,
                        &self.walls,
                        navigation,
                        snapshot,
                        tank,
                        target,
                        &mut self.rng,
                    );
                    if fire {
                        let delay = if tank.weapon == WeaponKind::Gatling {
                            75
                        } else {
                            5
                        };
                        self.actions.push(Action::Fire(delay));
                    }
                    self.actions.push(Action::Turn(angle));
                    let cost = if tank.weapon == WeaponKind::Gatling {
                        0.1
                    } else {
                        0.2
                    };
                    self.aggression = (self.aggression - cost).max(0.0);
                    LaikaStatus::Aiming
                }
                Goal::Drive { cell, for_crate } => {
                    let path = navigation.opening_path(maze, start, cell);
                    if for_crate {
                        if let Some(point) = maze.cell_center(cell) {
                            self.actions.push(Action::DrivePoint(point, true));
                        }
                    }
                    self.follow_path(maze, &path);
                    if for_crate {
                        LaikaStatus::Collecting
                    } else {
                        LaikaStatus::Pursuing
                    }
                }
                Goal::Dodge(dodge) => {
                    self.dodge(maze, navigation, tank.pose, start, dodge);
                    self.retaliate(maze, navigation, snapshot, tank, max_bullets);
                    LaikaStatus::Dodging
                }
                Goal::Retreat(sources) => {
                    self.follow_path(
                        maze,
                        &navigation.laika_escape(maze, start, &sources, 5, true),
                    );
                    LaikaStatus::Retreating
                }
                Goal::Detonate => {
                    self.actions.push(Action::Fire(1));
                    self.aggression = (self.aggression - 0.1).max(0.0);
                    LaikaStatus::Firing
                }
            };
        } else {
            // With no replacement, the expired goal keeps its existing stack.
            self.aggression = (self.aggression + AGGRESSIVENESS / 50.0).min(AGGRESSIVENESS);
        }
    }

    fn follow_path(&mut self, maze: &Maze, path: &[Cell]) {
        if let Some((&first, rest)) = path.split_first() {
            self.actions
                .extend(rest.iter().rev().copied().map(Action::DriveCell));
            if let Some(point) = maze.cell_center(first) {
                self.actions
                    .push(Action::DrivePoint(point, path.len() <= 2));
            }
        }
    }

    fn dodge(
        &mut self,
        maze: &Maze,
        navigation: &mut Navigation,
        pose: TankPose,
        start: Cell,
        dodge: Dodge,
    ) {
        match dodge {
            Dodge::Flight {
                source,
                closest,
                velocity,
                time,
                gap,
                max_time,
                max_gap,
            } => {
                let path = navigation.laika_escape(maze, start, &[source], 5, true);
                if (time < max_time / 3.0 && gap < max_gap / 5.0) || path.len() <= 1 {
                    let current = normalize(pose.angle_deg);
                    let mut angle = bearing(velocity, current);
                    if turn_error(angle, current).abs() > 90.0 {
                        angle = wrap(angle + 180.0);
                    }
                    self.actions.push(Action::Turn(round_turn(angle)));
                    if gap < maze.scale() / 4.0 {
                        let scale = maze.scale()
                            / (2.0 * tank_core::det_math::hypot(velocity.x, velocity.y));
                        let normal = Point::new(-velocity.y, velocity.x);
                        let a = offset(closest, normal, scale);
                        let b = offset(closest, normal, -scale);
                        let point = if distance(a, pose.position) < distance(b, pose.position) {
                            a
                        } else {
                            b
                        };
                        self.actions.push(Action::DrivePoint(point, true));
                    }
                } else {
                    self.follow_path(maze, &path);
                }
            }
            Dodge::Frag(source) => {
                let mut path = navigation.laika_escape(maze, start, &[source], 5, true);
                if path.len() <= 1 {
                    path = navigation.laika_escape(maze, start, &[source], 5, false);
                }
                self.follow_path(maze, &path);
            }
            Dodge::Laser(source) => {
                self.follow_path(
                    maze,
                    &navigation.laika_escape(maze, start, &[source], 2, true),
                );
            }
        }
    }

    fn retaliate(
        &mut self,
        maze: &Maze,
        navigation: &mut Navigation,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        max_bullets: usize,
    ) {
        if self.aggression < AGGRESSIVENESS / 2.0
            || tank.live_bullets >= max_bullets
            || !matches!(tank.weapon, WeaponKind::Bullet | WeaponKind::Laser)
        {
            return;
        }
        let shot = probe(
            maze,
            &self.walls,
            navigation,
            snapshot,
            tank,
            normalize(tank.pose.angle_deg),
        );
        if matches!(shot, Probe::Hit(_)) || matches!(shot, Probe::Miss(gap) if gap < maze.scale()) {
            self.actions.push(Action::Fire(1));
            self.aggression = (self.aggression - 0.2).max(0.0);
        }
    }

    fn apply_action(&mut self, maze: &Maze, pose: TankPose) -> TankInput {
        let angle = normalize(pose.angle_deg);
        if let Some(action) = self.actions.last_mut() {
            let done = match action {
                Action::Turn(target) => (*target - angle).abs() < TURN_SPEED_DEG,
                Action::Fire(delay) if *delay > 0 => {
                    *delay -= 1;
                    false
                }
                Action::Fire(_) => true,
                Action::DriveCell(cell) => maze
                    .cell_center(*cell)
                    .map_or(true, |p| within_box(pose.position, p, maze.scale() / 3.0)),
                Action::DrivePoint(point, _) => {
                    within_box(pose.position, *point, maze.scale() / 4.0)
                }
            };
            if done {
                self.actions.pop();
            }
        }
        // Laika checks only the old top. The next action starts immediately.
        match self.actions.last().copied() {
            Some(Action::Turn(target)) => turn(target, angle),
            Some(Action::Fire(_)) => TankInput {
                fire: true,
                ..TankInput::default()
            },
            Some(Action::DriveCell(cell)) => {
                let Some(here) = maze.cell_at(pose.position) else {
                    return TankInput::default();
                };
                let target = if here.x > cell.x {
                    -90.0
                } else if here.x < cell.x {
                    90.0
                } else if here.y > cell.y {
                    0.0
                } else if here.y < cell.y {
                    180.0
                } else {
                    angle
                };
                let mut input = turn(target, angle);
                input.forward = turn_error(target, angle).abs() <= 90.0;
                input
            }
            Some(Action::DrivePoint(point, can_reverse)) => {
                let mut target = round_turn(bearing(delta(point, pose.position), angle));
                let reverse = can_reverse && turn_error(target, angle).abs() > 90.0;
                if reverse {
                    target = wrap(target + 180.0);
                }
                let error = turn_error(target, angle).abs();
                let mut input = if error > TURN_SPEED_DEG {
                    turn(target, angle)
                } else {
                    TankInput::default()
                };
                input.forward = !reverse && error <= 45.0;
                input.backward = reverse && error <= 45.0;
                input
            }
            None => {
                self.period = 0;
                TankInput::default()
            }
        }
    }
}

fn within_box(position: Point, point: Point, tolerance: f64) -> bool {
    let displacement = delta(point, position);
    displacement.x.abs().max(displacement.y.abs()) <= tolerance
}

fn normalize(angle: f64) -> f64 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}

fn wrap(angle: f64) -> f64 {
    if angle > 180.0 {
        angle - 360.0
    } else if angle < -180.0 {
        angle + 360.0
    } else {
        angle
    }
}

fn round_turn(angle: f64) -> f64 {
    (angle / TURN_SPEED_DEG + 0.5).floor() * TURN_SPEED_DEG
}

fn bearing(direction: Point, current: f64) -> f64 {
    if direction.x != 0.0 {
        #[allow(clippy::approx_constant)]
        let slope = tank_core::det_math::atan(direction.y / direction.x) * 180.0 / 3.141593;
        slope + 90.0_f64.copysign(direction.x)
    } else if direction.y > 0.0 {
        180.0
    } else if direction.y < 0.0 {
        0.0
    } else {
        current
    }
}

fn turn_error(angle: f64, current: f64) -> f64 {
    wrap(angle - current)
}

fn turn(angle: f64, current: f64) -> TankInput {
    let error = turn_error(angle, current);
    TankInput {
        left: error < 0.0,
        right: error > 0.0,
        ..TankInput::default()
    }
}

fn is_ally(snapshot: &RenderSnapshot, a: usize, b: usize) -> bool {
    a != b && snapshot.team_of(a).is_some() && snapshot.team_of(a) == snapshot.team_of(b)
}

fn shot_angle(
    maze: &Maze,
    walls: &ProbeWalls,
    navigation: &mut Navigation,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    target: &TankSnapshot,
    rng: &mut SplitMix64,
) -> (f64, bool) {
    let current = normalize(tank.pose.angle_deg);
    let origin = tank.pose.position;
    if tank.weapon != WeaponKind::Gatling && sampled_clear(walls, origin, target.pose.position) {
        return (bearing(delta(target.pose.position, origin), current), true);
    }
    let mut selected = current;
    let mut angle = current;
    let mut earliest_hit = u32::MAX;
    let mut closest = f64::INFINITY;
    for step in 1..=3 {
        match probe(maze, walls, navigation, snapshot, tank, angle) {
            Probe::Hit(tick) if tick < earliest_hit => {
                earliest_hit = tick;
                closest = 0.0;
                selected = angle;
            }
            Probe::Miss(range) if earliest_hit == u32::MAX && range < closest => {
                closest = range;
                selected = angle;
            }
            _ => {}
        }
        let sign = if rng.rand_01() < 0.5 { 1.0 } else { -1.0 };
        angle = wrap(angle + sign * f64::from(step * step) * TURN_SPEED_DEG);
    }
    let near_miss_limit = maze.scale()
        * if tank.weapon == WeaponKind::Laser {
            1.0
        } else {
            NEAR_MISS_CELLS
        };
    let fire = earliest_hit != u32::MAX || closest < near_miss_limit;
    if !fire && selected == current {
        selected = wrap(current + 180.0);
    }
    (selected, fire)
}

enum Probe {
    Hit(u32),
    SelfHit,
    Miss(f64),
}

fn probe(
    maze: &Maze,
    walls: &ProbeWalls,
    navigation: &mut Navigation,
    snapshot: &RenderSnapshot,
    shooter: &TankSnapshot,
    angle: f64,
) -> Probe {
    let tanks = snapshot.tanks();
    // The opening heuristic uses one normal-bullet sample per tick for every
    // weapon. FireControl still tests the actual weapon before a shot.
    #[allow(clippy::approx_constant)]
    let radians = (angle - 90.0) * 3.141593 / 180.0;
    let (y, x) = tank_core::det_math::sin_cos(radians);
    let direction = Point::new(x, y);
    let scale = maze.scale();
    let mut point = offset(
        shooter.pose.position,
        direction,
        scale * BULLET_MUZZLE_OFFSET,
    );
    let mut velocity = offset(Point::new(0.0, 0.0), direction, BULLET_SPEED * scale / 50.0);
    let mut closest = f64::INFINITY;
    for tick in 0..(BULLET_LIFETIME + 2) / 3 {
        advance_sample(walls, &mut point, &mut velocity);
        for tank in tanks.iter().filter(|tank| tank.alive) {
            let displacement = delta(tank.pose.position, point);
            if tank_core::det_math::hypot(displacement.x, displacement.y) <= tank.tank_scale * 100.0
                && tank.hit_fraction_at(tank.pose, point, point).is_some()
            {
                return if tank.id == shooter.id || is_ally(snapshot, shooter.id, tank.id) {
                    Probe::SelfHit
                } else {
                    Probe::Hit(tick)
                };
            }
            let gap = displacement.x.abs() + displacement.y.abs();
            if tank.id != shooter.id
                && !is_ally(snapshot, shooter.id, tank.id)
                && gap < closest.min(NEAR_MISS_CELLS * scale)
            {
                if let (Some(from), Some(to)) =
                    (maze.cell_at(tank.pose.position), maze.cell_at(point))
                {
                    if navigation
                        .distance(from, to)
                        .map_or(false, |d| d <= NEAR_MISS_CELLS)
                    {
                        closest = gap;
                    }
                }
            }
        }
    }
    Probe::Miss(closest)
}
