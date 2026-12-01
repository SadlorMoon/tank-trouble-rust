//! 特殊武器的逻辑状态与表现数据。

use crate::bullet::{advance_bouncing, clear_muzzle, first_tank_hit};
use crate::math::direction_from_angle_deg;
use crate::{GameRng, Hit, Maze, Point, Tank, TankId, WeaponKind};

pub const LASERSPEED: f64 = 70.0;
pub const LASERLIFETIME: u32 = 8;
pub const LASERHITCHECKINTERVALS: usize = 70;
pub const LASERDEADLY: u32 = 7;
pub const AIMERLENGTH: f64 = 200.0;
pub const AIMERHITCHECKINTERVALS: usize = 100;
pub const FRAGSPEED: f64 = 4.5;
pub const FRAGLIFETIME: u32 = 250;
pub const FRAGHITCHECKINTERVALS: usize = 7;
pub const FRAGFRAGMENTS: usize = 40;
pub const FRAGDEADLY: u32 = 0;
pub const GATLINGSPINSPEED: u32 = 10;
pub const GATLINGBULLETS: u32 = 20;
pub const GATLINGSPEED: f64 = 5.5;
pub const GATLINGLIFETIME: u32 = 125;
pub const GATLINGHITCHECKINTERVALS: usize = 7;
pub const GATLINGDEADLY: u32 = 2;
pub const GATLING_FIRE_INTERVAL: u32 = 3;
pub const GATLING_SPINDOWN: u32 = 35;
pub const GATLING_SPREAD_DEG: f64 = 11.0;
pub const HOMINGSPEED: f64 = 4.5;
pub const HOMINGLIFETIME: u32 = 250;
pub const HOMINGHITCHECKINTERVALS: usize = 5;
pub const HOMINGSTARTUPTIME: u32 = 50;
pub const HOMINGDEADLY: u32 = 0;
pub const HOMING_ACCELERATION: f64 = 0.12;
pub const FRAGMENT_FADE_TICKS: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    FragBomb,
    Fragment,
    Gatling,
    Homing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSnapshot {
    pub kind: ProjectileKind,
    pub owner: TankId,
    pub position: Point,
    pub velocity: Point,
    pub angle_deg: f64,
    pub opacity: f64,
    pub homing_active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaserSnapshot {
    pub owner: TankId,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AimerSnapshot {
    pub owner: TankId,
    pub points: Vec<Point>,
    /// 有反射时为折点在 points 内的索引。
    pub reflection: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FlightMode {
    Frag {
        detonate: bool,
    },
    Fragment {
        fade: Option<u32>,
        rotation: f64,
        spin: f64,
    },
    Gatling,
    Homing {
        blind_ticks: u32,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Flight {
    owner: TankId,
    position: Point,
    step: Point,
    ticks_left: u32,
    deadly: u32,
    mode: FlightMode,
}

impl FlightMode {
    fn substeps(self) -> usize {
        match self {
            Self::Frag { .. } | Self::Fragment { .. } => FRAGHITCHECKINTERVALS,
            Self::Gatling => GATLINGHITCHECKINTERVALS,
            Self::Homing { .. } => HOMINGHITCHECKINTERVALS,
        }
    }

    fn launch_spec(self) -> (f64, u32, u32) {
        match self {
            Self::Frag { .. } => (FRAGSPEED, FRAGLIFETIME, FRAGDEADLY),
            Self::Gatling => (GATLINGSPEED, GATLINGLIFETIME, GATLINGDEADLY),
            Self::Homing { .. } => (HOMINGSPEED, HOMINGLIFETIME, HOMINGDEADLY),
            Self::Fragment { .. } => unreachable!("破片由爆炸产生"),
        }
    }
}

impl Flight {
    fn fire(tank: &Tank, maze: &Maze, heading: Point, mode: FlightMode) -> Option<Self> {
        let (speed, ticks_left, deadly) = mode.launch_spec();
        let step = (speed * (maze.scale() / 50.0)) / mode.substeps() as f64;
        Some(Self {
            owner: tank.id(),
            position: clear_muzzle(tank, maze)?,
            step: Point::new(0.0, 0.0).offset(heading, step),
            ticks_left,
            deadly,
            mode,
        })
    }

    fn is_live(&self) -> bool {
        !matches!(self.mode, FlightMode::Fragment { fade: Some(_), .. })
    }

    fn view(&self) -> ProjectileSnapshot {
        let angle = self.step.y.atan2(self.step.x).to_degrees() + 90.0;
        let (kind, angle_deg, opacity) = match self.mode {
            FlightMode::Frag { .. } => (ProjectileKind::FragBomb, angle, 1.0),
            FlightMode::Fragment { fade, rotation, .. } => (
                ProjectileKind::Fragment,
                rotation,
                f64::from(fade.unwrap_or(FRAGMENT_FADE_TICKS)) / f64::from(FRAGMENT_FADE_TICKS),
            ),
            FlightMode::Gatling => (ProjectileKind::Gatling, angle, 1.0),
            FlightMode::Homing { .. } => (ProjectileKind::Homing, angle, 1.0),
        };
        ProjectileSnapshot {
            kind,
            owner: self.owner,
            position: self.position,
            velocity: Point::new(0.0, 0.0).offset(self.step, self.mode.substeps() as f64),
            angle_deg,
            opacity,
            homing_active: matches!(self.mode, FlightMode::Homing { blind_ticks: 0 }),
        }
    }

    fn advance(&mut self, maze: &Maze, tanks: &mut [Tank], hits: &mut Vec<Hit>) -> bool {
        if matches!(self.mode, FlightMode::Fragment { .. }) {
            return self.advance_fragment(maze, tanks, hits);
        }
        if let FlightMode::Frag { detonate } = self.mode {
            if detonate || !tanks[self.owner].is_alive() {
                return false;
            }
        }
        let target = if matches!(self.mode, FlightMode::Homing { blind_ticks: 0 }) {
            homing_target(maze, tanks, self.owner, self.position)
        } else {
            None
        };
        for _ in 0..self.mode.substeps() {
            if let Some(victim) = advance_bouncing(
                maze,
                tanks,
                &mut self.position,
                &mut self.step,
                self.deadly == 0,
                (self.ticks_left == self.mode.launch_spec().1).then_some(self.owner),
            ) {
                register_hit(tanks, hits, self.owner, victim);
                return false;
            }
            if let Some(target) = target {
                self.steer(target, maze.scale());
            }
        }
        if let FlightMode::Homing { blind_ticks } = &mut self.mode {
            *blind_ticks = blind_ticks.saturating_sub(1);
        }
        self.deadly = self.deadly.saturating_sub(1);
        self.ticks_left -= 1;
        self.ticks_left != 0
    }

    fn steer(&mut self, target: Point, scale: f64) {
        let amount = HOMING_ACCELERATION / HOMINGHITCHECKINTERVALS as f64;
        self.step.x += if target.x < self.position.x {
            -amount
        } else {
            amount
        };
        self.step.y += if target.y < self.position.y {
            -amount
        } else {
            amount
        };
        let length = self.step.x.hypot(self.step.y);
        let max = HOMINGSPEED * (scale / 50.0) / HOMINGHITCHECKINTERVALS as f64;
        if length > max {
            self.step.x *= max / length;
            self.step.y *= max / length;
        }
    }

    fn advance_fragment(&mut self, maze: &Maze, tanks: &mut [Tank], hits: &mut Vec<Hit>) -> bool {
        let FlightMode::Fragment {
            fade,
            rotation,
            spin,
        } = &mut self.mode
        else {
            unreachable!();
        };
        if let Some(left) = fade {
            *left -= 1;
            return *left > 0;
        }
        for _ in 0..FRAGHITCHECKINTERVALS {
            let wall = maze.first_wall_entry(self.position, self.step);
            if let Some((time, victim)) = first_tank_hit(tanks, self.position, self.step) {
                if wall.map_or(true, |entry| time < entry.time) {
                    register_hit(tanks, hits, self.owner, victim);
                    return false;
                }
            }
            if let Some(entry) = wall {
                self.position = self.position.offset(self.step, entry.time);
                *fade = Some(FRAGMENT_FADE_TICKS);
                break;
            }
            self.position = self.position.offset(self.step, 1.0);
        }
        *rotation = (*rotation + *spin).rem_euclid(360.0);
        true
    }

    fn fragments<'a>(
        &'a self,
        scale: f64,
        rng: &'a mut impl GameRng,
    ) -> impl Iterator<Item = Self> + 'a {
        let unit = (scale / 50.0) / FRAGHITCHECKINTERVALS as f64;
        (0..FRAGFRAGMENTS).map(move |_| {
            let rotation = f64::from(rng.rand_int(360));
            let spin =
                f64::from(25 + rng.rand_int(25)) * if rng.rand_01() <= 0.5 { -1.0 } else { 1.0 };
            let direction = direction_from_angle_deg(f64::from(rng.rand_int(360)));
            let x_speed = FRAGSPEED - rng.rand_01() * FRAGSPEED + 4.0;
            let y_speed = FRAGSPEED - rng.rand_01() * FRAGSPEED + 4.0;
            Self {
                owner: self.owner,
                position: self.position,
                step: Point::new(direction.x * x_speed * unit, direction.y * y_speed * unit),
                ticks_left: 0,
                deadly: 0,
                mode: FlightMode::Fragment {
                    fade: None,
                    rotation,
                    spin,
                },
            }
        })
    }
}

fn register_hit(tanks: &mut [Tank], hits: &mut Vec<Hit>, owner: TankId, victim: TankId) {
    tanks[victim].alive = false;
    hits.push(Hit { owner, victim });
}

fn homing_target(maze: &Maze, tanks: &[Tank], owner: TankId, position: Point) -> Option<Point> {
    let cell = maze.cell_at(position)?;
    let distances = maze.distances_from(cell)?;
    let (_, _, tank_id, target) = tanks
        .iter()
        .filter(|tank| tank.is_alive())
        .filter_map(|tank| {
            let target = maze.cell_at(tank.pose().position)?;
            let distance = distances.distance_to(target)?;
            Some((distance, tank.id() == owner, tank.id(), target))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)))?;
    if cell == target {
        return Some(tanks[tank_id].pose().position);
    }
    maze.next_toward(cell, target)
        .and_then(|next| maze.cell_center(next))
}

#[derive(Clone, Debug, PartialEq)]
struct Laser {
    owner: TankId,
    position: Point,
    step: Point,
    active_ticks: u32,
    deadly: u32,
    points: Vec<Point>,
}

impl Laser {
    fn fire(tank: &Tank, maze: &Maze) -> Option<Self> {
        let position = clear_muzzle(tank, maze)?;
        let step = LASERSPEED * (maze.scale() / 50.0) / LASERHITCHECKINTERVALS as f64;
        Some(Self {
            owner: tank.id(),
            position,
            step: Point::new(0.0, 0.0).offset(tank.forward(), step),
            active_ticks: LASERLIFETIME,
            deadly: LASERDEADLY,
            points: vec![position],
        })
    }

    fn advance(&mut self, maze: &Maze, tanks: &mut [Tank], hits: &mut Vec<Hit>) -> bool {
        if self.active_ticks == 0 {
            self.points
                .drain(..LASERHITCHECKINTERVALS.min(self.points.len()));
            return self.points.len() > 1;
        }
        self.active_ticks -= 1;
        for _ in 0..LASERHITCHECKINTERVALS {
            self.deadly = self.deadly.saturating_sub(1);
            let hit = advance_bouncing(
                maze,
                tanks,
                &mut self.position,
                &mut self.step,
                self.deadly == 0,
                None,
            );
            self.points.push(self.position);
            if let Some(victim) = hit {
                register_hit(tanks, hits, self.owner, victim);
                self.active_ticks = 0;
                break;
            }
        }
        if self.active_ticks == 0 {
            tanks[self.owner].set_weapon(WeaponKind::Bullet);
        }
        true
    }
}

pub(crate) fn aimer(tank: &Tank, maze: &Maze) -> Option<AimerSnapshot> {
    let start = clear_muzzle(tank, maze)?;
    let length = AIMERLENGTH * (maze.scale() / 50.0);
    let stride = length / AIMERHITCHECKINTERVALS as f64;
    let mut direction = tank.forward();
    let mut point = start;
    let mut points = vec![start];
    let mut reflection = None;
    for _ in 0..AIMERHITCHECKINTERVALS {
        let delta = Point::new(direction.x * stride, direction.y * stride);
        if let Some(entry) = maze.first_wall_entry(point, delta) {
            let contact = point.offset(delta, entry.time);
            points.push(contact);
            if reflection.is_some() {
                point = contact;
                break;
            }
            reflection = Some(points.len() - 1);
            if entry.x {
                direction.x = -direction.x;
            }
            if entry.y {
                direction.y = -direction.y;
            }
            let remaining = (stride * (1.0 - entry.time)).max(1e-9);
            let after = contact.offset(direction, 1e-9);
            let travel = Point::new(direction.x * remaining, direction.y * remaining);
            if let Some(second) = maze.first_wall_entry(after, travel) {
                point = after.offset(travel, second.time);
                break;
            }
            point = contact.offset(direction, remaining);
        } else {
            point = point.offset(delta, 1.0);
        }
    }
    if points.last() != Some(&point) {
        points.push(point);
    }
    Some(AimerSnapshot {
        owner: tank.id(),
        points,
        reflection,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct Gatling {
    warmup: u32,
    counter: u32,
    remaining: u32,
    cooldown: Option<u32>,
}

impl Gatling {
    fn new() -> Self {
        Self {
            warmup: 0,
            counter: 0,
            remaining: GATLINGBULLETS,
            cooldown: None,
        }
    }

    fn advance(
        &mut self,
        tank: &Tank,
        maze: &Maze,
        held: bool,
        rng: &mut impl GameRng,
    ) -> (bool, Option<Flight>) {
        if !held || self.cooldown.is_some() {
            let left = self.cooldown.get_or_insert(self.warmup + GATLING_SPINDOWN);
            *left -= 1;
            return (*left > 0, None);
        }
        self.warmup = (self.warmup + 1).min(GATLINGSPINSPEED);
        if self.warmup < GATLINGSPINSPEED {
            return (true, None);
        }
        self.counter = (self.counter + 1) % GATLING_FIRE_INTERVAL;
        if self.counter != 0 || self.remaining == 0 {
            return (true, None);
        }
        let angle = tank.pose().angle_deg + (rng.rand_01() - 0.5) * GATLING_SPREAD_DEG;
        self.remaining -= 1;
        (
            true,
            Flight::fire(
                tank,
                maze,
                direction_from_angle_deg(angle),
                FlightMode::Gatling,
            ),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpecialWeapons {
    flights: Vec<Flight>,
    lasers: Vec<Laser>,
    gatling: Vec<Option<Gatling>>,
}

impl SpecialWeapons {
    pub(crate) fn new(tank_count: usize) -> Self {
        Self {
            flights: Vec::new(),
            lasers: Vec::new(),
            gatling: vec![None; tank_count],
        }
    }

    pub(crate) fn projectiles(&self) -> impl Iterator<Item = ProjectileSnapshot> + '_ {
        self.flights.iter().map(Flight::view)
    }

    pub(crate) fn lasers(&self) -> impl Iterator<Item = LaserSnapshot> + '_ {
        self.lasers.iter().map(|beam| LaserSnapshot {
            owner: beam.owner,
            points: beam.points.clone(),
        })
    }

    pub(crate) fn aimer_ready(&self, tank: &Tank) -> bool {
        tank.is_alive()
            && tank.weapon() == WeaponKind::Laser
            && !self
                .lasers
                .iter()
                .any(|laser| laser.owner == tank.id() && laser.active_ticks > 0)
    }

    pub(crate) fn live_owners(&self) -> impl Iterator<Item = TankId> + '_ {
        self.flights
            .iter()
            .filter(|flight| flight.is_live())
            .map(|flight| flight.owner)
            .chain(
                self.lasers
                    .iter()
                    .filter(|laser| laser.active_ticks > 0)
                    .map(|laser| laser.owner),
            )
    }

    pub(crate) fn handle_trigger(
        &mut self,
        tank: &mut Tank,
        maze: &Maze,
        pulled: bool,
        held: bool,
        rng: &mut impl GameRng,
    ) {
        let id = tank.id();
        if !tank.is_alive() {
            self.gatling[id] = None;
            return;
        }
        if pulled {
            match tank.weapon() {
                WeaponKind::Laser if self.aimer_ready(tank) => {
                    self.lasers.extend(Laser::fire(tank, maze));
                }
                WeaponKind::Frag => {
                    if let Some(existing) = self.flights.iter_mut().find(|flight| {
                        flight.owner == id && matches!(flight.mode, FlightMode::Frag { .. })
                    }) {
                        existing.mode = FlightMode::Frag { detonate: true };
                    } else {
                        self.flights.extend(Flight::fire(
                            tank,
                            maze,
                            tank.forward(),
                            FlightMode::Frag { detonate: false },
                        ));
                    }
                }
                WeaponKind::Gatling => {
                    self.gatling[id].get_or_insert_with(Gatling::new);
                }
                WeaponKind::Homing
                    if !self.flights.iter().any(|flight| {
                        flight.owner == id && matches!(flight.mode, FlightMode::Homing { .. })
                    }) =>
                {
                    self.flights.extend(Flight::fire(
                        tank,
                        maze,
                        tank.forward(),
                        FlightMode::Homing {
                            blind_ticks: HOMINGSTARTUPTIME,
                        },
                    ));
                }
                _ => {}
            }
        }
        if let Some(controller) = &mut self.gatling[id] {
            let (active, shot) = controller.advance(tank, maze, held, rng);
            self.flights.extend(shot);
            if !active {
                self.gatling[id] = None;
                tank.set_weapon(WeaponKind::Bullet);
            }
        }
    }

    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        rng: &mut impl GameRng,
        hits: &mut Vec<Hit>,
    ) {
        self.lasers
            .retain_mut(|laser| laser.advance(maze, tanks, hits));
        let mut fragments = Vec::new();
        self.flights.retain_mut(|flight| {
            if flight.advance(maze, tanks, hits) {
                return true;
            }
            match flight.mode {
                FlightMode::Frag { .. } => {
                    fragments.extend(flight.fragments(maze.scale(), rng));
                    tanks[flight.owner].set_weapon(WeaponKind::Bullet);
                }
                FlightMode::Homing { .. } => tanks[flight.owner].set_weapon(WeaponKind::Bullet),
                _ => {}
            }
            false
        });
        self.flights.extend(fragments);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, SplitMix64, TankPose};

    fn corridor(width: u32) -> Maze {
        let edges: Vec<_> = (1..width)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        Maze::from_passages(width, 1, &edges).unwrap()
    }

    fn tank(maze: &Maze, id: TankId, cell: Cell, angle: f64, weapon: WeaponKind) -> Tank {
        let mut tank = Tank::new(
            id,
            TankPose::new(maze.cell_center(cell).unwrap(), angle),
            maze.scale(),
        );
        tank.set_weapon(weapon);
        tank
    }

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }

    #[test]
    fn laser_advances_seventy_substeps_and_retracts_after_eight_ticks() {
        assert_eq!(
            (
                LASERSPEED,
                LASERLIFETIME,
                LASERHITCHECKINTERVALS,
                LASERDEADLY
            ),
            (70.0, 8, 70, 7)
        );
        let maze = corridor(64);
        let mut tanks = [tank(&maze, 0, Cell::new(25, 0), 90.0, WeaponKind::Laser)];
        let mut beam = Laser::fire(&tanks[0], &maze).unwrap();
        let start = beam.position;
        let mut hits = Vec::new();
        for tick in 1..=8 {
            assert!(beam.advance(&maze, &mut tanks, &mut hits));
            assert_eq!(beam.points.len(), 1 + 70 * tick);
            close(
                beam.position.x - start.x,
                tick as f64 * 70.0 * (maze.scale() / 50.0),
            );
            assert_eq!(beam.deadly, 0);
        }
        assert!(hits.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
        for tick in 1..=8 {
            assert_eq!(beam.advance(&maze, &mut tanks, &mut hits), tick < 8);
        }
    }

    #[test]
    fn laser_has_a_substep_grace_period_then_hits_and_terminates() {
        let maze = corridor(64);
        let scale = maze.scale();
        let owner = tank(&maze, 0, Cell::new(25, 0), 90.0, WeaponKind::Laser);
        let mut beam = Laser::fire(&owner, &maze).unwrap();
        let start = beam.position;
        let target_position = start.offset(Point::new(1.0, 0.0), 0.14 * scale);
        let target = Tank::new(1, TankPose::new(target_position, 0.0), scale);
        let mut tanks = [owner, target];
        let mut hits = Vec::new();
        assert!(beam.advance(&maze, &mut tanks, &mut hits));
        assert_eq!(
            hits,
            [Hit {
                owner: 0,
                victim: 1
            }]
        );
        assert_eq!(beam.active_ticks, 0);
        assert_eq!(beam.points.len(), 8);
        assert!(!tanks[1].is_alive());
        assert!(!beam.advance(&maze, &mut tanks, &mut hits));
    }

    #[test]
    fn aimer_has_a_two_hundred_unit_budget_and_at_most_one_reflection() {
        assert_eq!((AIMERLENGTH, AIMERHITCHECKINTERVALS), (200.0, 100));
        let open = corridor(20);
        let long = tank(&open, 0, Cell::new(1, 0), 90.0, WeaponKind::Laser);
        let straight = aimer(&long, &open).unwrap();
        assert_eq!(straight.reflection, None);
        close(
            straight.points[1].x - straight.points[0].x,
            200.0 * (open.scale() / 50.0),
        );

        let box_maze = corridor(1);
        let short = tank(&box_maze, 0, Cell::new(0, 0), 90.0, WeaponKind::Laser);
        let reflected = aimer(&short, &box_maze).unwrap();
        assert_eq!(reflected.reflection, Some(1));
        assert_eq!(reflected.points.len(), 3);
        close(
            reflected.points[1].x,
            box_maze.scale() - box_maze.wall_thickness() / 2.0,
        );
        close(reflected.points[2].x, box_maze.wall_thickness() / 2.0);
    }

    #[test]
    fn frag_second_press_and_expiration_each_emit_exactly_forty_shards() {
        assert_eq!(
            (
                FRAGSPEED,
                FRAGLIFETIME,
                FRAGHITCHECKINTERVALS,
                FRAGFRAGMENTS,
                FRAGDEADLY
            ),
            (4.5, 250, 7, 40, 0)
        );
        let maze = corridor(64);
        for manual in [false, true] {
            let mut tanks = [tank(&maze, 0, Cell::new(26, 0), 90.0, WeaponKind::Frag)];
            let mut weapons = SpecialWeapons::new(1);
            let mut rng = SplitMix64::new(2);
            let mut hits = Vec::new();
            weapons.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng);
            assert_eq!(weapons.flights.len(), 1);
            close(
                weapons.flights[0].view().velocity.x,
                4.5 * (maze.scale() / 50.0),
            );
            weapons.advance(&maze, &mut tanks, &mut rng, &mut hits);
            weapons.handle_trigger(&mut tanks[0], &maze, false, true, &mut rng);
            weapons.advance(&maze, &mut tanks, &mut rng, &mut hits);
            assert_eq!(
                weapons.projectiles().next().unwrap().kind,
                ProjectileKind::FragBomb
            );
            if manual {
                weapons.handle_trigger(&mut tanks[0], &maze, false, false, &mut rng);
                weapons.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng);
            } else {
                weapons.flights[0].ticks_left = 1;
            }
            weapons.advance(&maze, &mut tanks, &mut rng, &mut hits);
            assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
            let views: Vec<_> = weapons.projectiles().collect();
            assert_eq!(views.len(), 40);
            assert!(views.iter().all(|view| {
                let speed = view.velocity.x.hypot(view.velocity.y) / (maze.scale() / 50.0);
                view.kind == ProjectileKind::Fragment
                    && view.owner == 0
                    && (4.0..=8.5).contains(&speed)
            }));
            assert!(views
                .windows(2)
                .any(|pair| pair[0].velocity != pair[1].velocity));
        }
    }

    #[test]
    fn fragments_stop_at_walls_and_fade_and_can_sweep_targets_between_samples() {
        assert_eq!(FRAGMENT_FADE_TICKS, 20);
        let maze = corridor(1);
        let edge = maze.wall_thickness() / 2.0;
        let mode = FlightMode::Fragment {
            fade: None,
            rotation: 0.0,
            spin: 25.0,
        };
        let mut fragment = Flight {
            owner: 0,
            position: Point::new(edge + 1.0, 100.0),
            step: Point::new(-3.0, 0.0),
            ticks_left: 0,
            deadly: 0,
            mode,
        };
        let mut hits = Vec::new();
        assert!(fragment.advance(&maze, &mut [], &mut hits));
        close(fragment.position.x, edge);
        assert!(!fragment.is_live());
        assert_eq!(fragment.view().opacity, 1.0);
        for tick in 1..=20 {
            assert_eq!(fragment.advance(&maze, &mut [], &mut hits), tick < 20);
            assert_eq!(fragment.position.x, edge);
            close(fragment.view().opacity, f64::from(20 - tick) / 20.0);
        }
        let scale = maze.scale();
        let mut target = [tank(&maze, 0, Cell::new(0, 0), 0.0, WeaponKind::Bullet)];
        fragment.mode = mode;
        fragment.position = Point::new(scale * 0.2, scale * 0.5);
        fragment.step = Point::new(scale * 0.6, 0.0);
        assert!(!fragment.advance(&maze, &mut target, &mut hits));
        assert_eq!(
            hits,
            [Hit {
                owner: 0,
                victim: 0
            }]
        );
    }

    #[test]
    fn gatling_spins_up_fires_twenty_spread_shots_and_spins_down() {
        assert_eq!(
            (
                GATLINGSPINSPEED,
                GATLINGBULLETS,
                GATLING_FIRE_INTERVAL,
                GATLING_SPREAD_DEG,
                GATLING_SPINDOWN
            ),
            (10, 20, 3, 11.0, 35)
        );
        assert_eq!(
            (
                GATLINGSPEED,
                GATLINGLIFETIME,
                GATLINGHITCHECKINTERVALS,
                GATLINGDEADLY
            ),
            (5.5, 125, 7, 2)
        );
        let maze = corridor(64);
        let owner = tank(&maze, 0, Cell::new(30, 0), 90.0, WeaponKind::Gatling);
        let mut gatling = Gatling::new();
        let mut rng = SplitMix64::new(43);
        let mut times = Vec::new();
        let mut spread = Vec::new();
        for tick in 1..=85 {
            let (active, shot) = gatling.advance(&owner, &maze, true, &mut rng);
            assert!(active);
            if let Some(shot) = shot {
                let view = shot.view();
                close(
                    view.velocity.x.hypot(view.velocity.y),
                    5.5 * (maze.scale() / 50.0),
                );
                assert_eq!(shot.ticks_left, 125);
                assert_eq!(shot.deadly, 2);
                assert!((84.5..=95.5).contains(&view.angle_deg));
                times.push(tick);
                spread.push(view.angle_deg);
            }
        }
        assert_eq!(times, (12..=69).step_by(3).collect::<Vec<_>>());
        assert!(spread.windows(2).any(|pair| pair[0] != pair[1]));
        for tick in 1..=45 {
            let (active, shot) = gatling.advance(&owner, &maze, tick != 1, &mut rng);
            assert_eq!(active, tick < 45);
            assert!(shot.is_none());
        }
    }

    #[test]
    fn gatling_cannot_hit_until_its_two_tick_delay_has_elapsed() {
        let maze = corridor(4);
        let mut tanks = [tank(&maze, 0, Cell::new(1, 0), 90.0, WeaponKind::Gatling)];
        let mut flight =
            Flight::fire(&tanks[0], &maze, tanks[0].forward(), FlightMode::Gatling).unwrap();
        flight.position = tanks[0].pose().position;
        flight.step = Point::new(0.0, 0.0);
        let mut hits = Vec::new();
        for deadly in [1, 0] {
            assert!(flight.advance(&maze, &mut tanks, &mut hits));
            assert_eq!(flight.deadly, deadly);
            assert!(hits.is_empty());
        }
        assert!(!flight.advance(&maze, &mut tanks, &mut hits));
        assert_eq!(
            hits,
            [Hit {
                owner: 0,
                victim: 0
            }]
        );
    }

    #[test]
    fn homing_stays_blind_for_fifty_ticks_then_steers_and_restores_the_slot() {
        assert_eq!(
            (
                HOMINGSPEED,
                HOMINGLIFETIME,
                HOMINGHITCHECKINTERVALS,
                HOMINGSTARTUPTIME,
                HOMINGDEADLY,
                HOMING_ACCELERATION
            ),
            (4.5, 250, 5, 50, 0, 0.12)
        );
        let maze = corridor(64);
        let mut tanks = [
            tank(&maze, 0, Cell::new(28, 0), 90.0, WeaponKind::Homing),
            tank(&maze, 1, Cell::new(37, 0), 90.0, WeaponKind::Bullet),
        ];
        let mut controller = SpecialWeapons::new(2);
        let mut rng = SplitMix64::new(9);
        let mut hits = Vec::new();
        controller.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng);
        let start = controller.flights[0].position;
        for tick in 1..=50 {
            controller.advance(&maze, &mut tanks, &mut rng, &mut hits);
            let view = controller.flights[0].view();
            close(
                view.position.x - start.x,
                f64::from(tick) * 4.5 * maze.scale() / 50.0,
            );
            close(view.position.y, start.y);
            assert_eq!(view.homing_active, tick == 50);
        }
        controller.advance(&maze, &mut tanks, &mut rng, &mut hits);
        let view = controller.flights[0].view();
        assert_ne!(view.velocity.y, 0.0);
        assert!(view.velocity.x.hypot(view.velocity.y) <= 4.5 * maze.scale() / 50.0 + 1e-12);
        controller.flights[0].ticks_left = 1;
        controller.advance(&maze, &mut tanks, &mut rng, &mut hits);
        assert!(controller.flights.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
    }

    #[test]
    fn homing_uses_open_routes_ignores_unreachable_tanks_and_can_target_its_owner() {
        let a = Cell::new(0, 0);
        let b = Cell::new(0, 1);
        let c = Cell::new(1, 1);
        let d = Cell::new(2, 1);
        let maze = Maze::from_passages(3, 2, &[(a, b), (b, c), (c, d)]).unwrap();
        let start = maze.cell_center(a).unwrap();
        let mut tanks = [
            tank(&maze, 0, d, 0.0, WeaponKind::Homing),
            tank(&maze, 1, Cell::new(1, 0), 0.0, WeaponKind::Bullet),
        ];
        assert_eq!(homing_target(&maze, &tanks, 0, start), maze.cell_center(b));
        tanks[0].alive = false;
        assert_eq!(homing_target(&maze, &tanks, 0, start), None);
        let maze = corridor(4);
        let mut tanks = [
            tank(&maze, 0, Cell::new(1, 0), 0.0, WeaponKind::Homing),
            tank(&maze, 1, Cell::new(3, 0), 0.0, WeaponKind::Bullet),
        ];
        let middle = maze.cell_center(Cell::new(2, 0)).unwrap();
        assert_eq!(
            homing_target(&maze, &tanks, 0, middle),
            maze.cell_center(Cell::new(3, 0))
        );
        tanks[1].alive = false;
        assert_eq!(
            homing_target(&maze, &tanks, 0, middle),
            maze.cell_center(Cell::new(1, 0))
        );
    }
}
