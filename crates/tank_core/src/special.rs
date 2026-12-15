//! 特殊武器的逻辑状态与表现数据。

mod death_ray;
mod mine;

use crate::battle::{retain_existing, KillWeapon, SimEvent};
use crate::bullet::{bounce_step, hit_tanks_at, BULLET_MUZZLE_OFFSET};
use crate::config::MAX_TANKS;
use crate::equipment::{advance_toros, ToroTrail};
use crate::math::{as1_weapon_direction, direction_from_angle_deg};
use crate::maze::{Cell, DistanceField};
use crate::tank::SkidEffects;
use crate::{
    GameRng, Hit, Maze, Point, Tank, TankId, TankInput, TankPose, WallHitQuery, WeaponKind,
};

pub use self::death_ray::{
    DeathRaySnapshot, DEATHRAYLIFETIME, DEATHRAYWARMUPTIME, DEATHRAY_MIN_RADIUS,
};
pub use self::mine::{
    MINE_PROBE_RADIUS,
    MineSnapshot, MINEDEADLY, MINEDETONATETIME, MINEFRAGMENTS, MINEHITCHECKINTERVALS, MINENUMBER,
    MINESPEED,
};
use self::{death_ray::DeathRay, mine::Mine};

pub const LASERSPEED: f64 = 70.0;
pub const LASERLIFETIME: u32 = 8;
pub const LASERHITCHECKINTERVALS: usize = 70;
pub const LASERDEADLY: u32 = 7;
pub const AIMERLENGTH: f64 = 200.0;
pub const AIMERHITCHECKINTERVALS: usize = 100;
pub const AIMERACTIVE: u32 = 7;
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
pub const REMOTESPEED: f64 = 4.5;
pub const REMOTETURNSPEED: f64 = 15.0;
pub const REMOTELIFETIME: u32 = 250;
pub const REMOTEHITCHECKINTERVALS: usize = 5;
pub const REMOTEDEADLY: u32 = 0;
pub const REMOTESIGNALSIZE: f64 = 70.0;
const REMOTE_ACCELERATION: f64 = 0.35;
const REMOTE_SIGNAL_INTERVAL: u32 = 24;
pub const FRAGMENT_FADE_TICKS: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    FragBomb,
    Fragment,
    Gatling,
    Homing,
    RcMissile,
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
    pub homing_target: Option<TankId>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemoteSignalSnapshot {
    pub owner: TankId,
    pub source: Point,
    pub target: Point,
    pub phase: f64,
    pub diameter: f64,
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
        detonated: bool,
    },
    Fragment {
        fade: Option<u32>,
        rotation: f64,
        spin: f64,
    },
    Gatling,
    Homing(HomingPhase),
    Remote {
        angle_deg: f64,
        cancelled: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum HomingPhase {
    Blind(u32),
    Seeking(Option<TankId>),
    Ballistic,
}

#[derive(Clone, Copy, Debug, Default)]
struct TransientFlag(bool);

impl PartialEq for TransientFlag {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Flight {
    owner: TankId,
    position: Point,
    step: Point,
    ticks_left: u32,
    deadly: u32,
    mode: FlightMode,
    homing_cache: Option<(Cell, DistanceField)>,
    from_mine: TransientFlag,
}

impl Flight {
    fn kill_weapon(&self) -> KillWeapon {
        match self.mode {
            FlightMode::Frag { .. } => KillWeapon::Frag,
            FlightMode::Fragment { .. } => {
                if self.from_mine.0 {
                    KillWeapon::Mine
                } else {
                    KillWeapon::Frag
                }
            }
            FlightMode::Gatling => KillWeapon::Gatling,
            FlightMode::Homing(_) => KillWeapon::Homing,
            FlightMode::Remote { .. } => KillWeapon::RcMissile,
        }
    }
}

impl FlightMode {
    fn substeps(self) -> usize {
        match self {
            Self::Frag { .. } | Self::Fragment { .. } => FRAGHITCHECKINTERVALS,
            Self::Gatling => GATLINGHITCHECKINTERVALS,
            Self::Homing(_) => HOMINGHITCHECKINTERVALS,
            Self::Remote { .. } => REMOTEHITCHECKINTERVALS,
        }
    }

    fn launch_spec(self) -> (f64, u32, u32) {
        match self {
            Self::Frag { .. } => (FRAGSPEED, FRAGLIFETIME, FRAGDEADLY),
            Self::Gatling => (GATLINGSPEED, GATLINGLIFETIME, GATLINGDEADLY),
            Self::Homing(_) => (HOMINGSPEED, HOMINGLIFETIME, HOMINGDEADLY),
            Self::Remote { .. } => (REMOTESPEED, REMOTELIFETIME, REMOTEDEADLY),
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
            position: tank.pose().position.offset(
                as1_weapon_direction(tank.weapon_rotation()),
                maze.scale() * BULLET_MUZZLE_OFFSET,
            ),
            step: Point::new(0.0, 0.0).offset(heading, step),
            ticks_left,
            deadly,
            mode,
            homing_cache: None,
            from_mine: TransientFlag(false),
        })
    }

    fn view(&self) -> ProjectileSnapshot {
        let angle = crate::det_math::atan2(self.step.y, self.step.x).to_degrees() + 90.0;
        let (kind, angle_deg, opacity) = match self.mode {
            FlightMode::Frag { .. } => (ProjectileKind::FragBomb, 0.0, 1.0),
            FlightMode::Fragment { fade, rotation, .. } => (
                ProjectileKind::Fragment,
                rotation,
                f64::from(fade.unwrap_or(FRAGMENT_FADE_TICKS)) / f64::from(FRAGMENT_FADE_TICKS),
            ),
            FlightMode::Gatling => (ProjectileKind::Gatling, 0.0, 1.0),
            FlightMode::Homing(_) => (ProjectileKind::Homing, angle, 1.0),
            FlightMode::Remote { angle_deg, .. } => (ProjectileKind::RcMissile, angle_deg, 1.0),
        };
        ProjectileSnapshot {
            kind,
            owner: self.owner,
            position: self.position,
            velocity: Point::new(0.0, 0.0).offset(self.step, self.mode.substeps() as f64),
            angle_deg,
            opacity,
            homing_active: matches!(self.mode, FlightMode::Homing(HomingPhase::Seeking(_))),
            homing_target: match self.mode {
                FlightMode::Homing(HomingPhase::Seeking(target)) => target,
                _ => None,
            },
        }
    }

    #[cfg(test)]
    fn advance(&mut self, maze: &Maze, tanks: &mut [Tank], hits: &mut Vec<Hit>) -> bool {
        self.advance_with_teams(maze, tanks, hits, None)
    }

    fn advance_with_teams(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
        if matches!(self.mode, FlightMode::Fragment { .. }) {
            return self.advance_fragment(maze, tanks, hits, custom_teams);
        }
        if let FlightMode::Frag { detonated } = self.mode {
            if detonated || !tanks[self.owner].is_alive() {
                return false;
            }
        }
        if matches!(self.mode, FlightMode::Remote { .. }) {
            return self.advance_remote(maze, tanks, hits, custom_teams);
        }
        if matches!(self.mode, FlightMode::Homing(HomingPhase::Seeking(_))) {
            if let Some((target_id, target)) = homing_target_cached(
                maze,
                tanks,
                self.owner,
                self.position,
                custom_teams,
                &mut self.homing_cache,
            ) {
                self.mode = FlightMode::Homing(HomingPhase::Seeking(Some(target_id)));
                self.advance_wall_steps(maze, Some(target));
            } else {
                // 失去目标的这一帧跳过移动，之后按原速度弹道飞行。
                self.mode = FlightMode::Homing(HomingPhase::Ballistic);
            }
        } else {
            self.advance_wall_steps(maze, None);
        }
        if self.deadly == 0
            && hit_tanks_at(tanks, hits, self.owner, self.position, custom_teams, |_| true)
        {
            return false;
        }
        if let FlightMode::Homing(HomingPhase::Blind(left)) = self.mode {
            self.mode = FlightMode::Homing(if left == 1 {
                HomingPhase::Seeking(None)
            } else {
                HomingPhase::Blind(left - 1)
            });
        }
        self.deadly = self.deadly.saturating_sub(1);
        self.ticks_left -= 1;
        self.ticks_left != 0
    }

    fn advance_wall_steps(&mut self, maze: &Maze, target: Option<Point>) {
        for _ in 0..self.mode.substeps() {
            bounce_step(maze, &mut self.position, &mut self.step);
            if let Some(target) = target {
                self.steer(target, maze.scale());
            }
        }
    }

    fn steer_remote(&mut self, input: TankInput, aim: Option<Point>) {
        let FlightMode::Remote { angle_deg, .. } = &mut self.mode else {
            return;
        };
        if let Some(aim) = aim {
            let delta = aim.offset(self.position, -1.0);
            *angle_deg = crate::det_math::atan2(delta.y, delta.x).to_degrees() + 90.0;
            if delta == Point::new(0.0, 0.0) {
                *angle_deg = 180.0;
            }
        } else {
            let turn = i8::from(input.right) - i8::from(input.left);
            *angle_deg += f64::from(turn) * REMOTETURNSPEED;
        }
        *angle_deg = angle_deg.rem_euclid(360.0);
    }

    fn advance_remote(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
        let FlightMode::Remote { angle_deg, .. } = &mut self.mode else {
            unreachable!();
        };
        // 原版 4399 rCMissile.as:15-189：
        // - 发射者阵亡仅停止接收转向输入，导弹继续按惯性/朝向飞行直至撞车或寿终；
        // - 仅与墙体反弹，不调用普通护盾 repulseBullet。
        let max = REMOTESPEED * maze.scale() / 50.0 / REMOTEHITCHECKINTERVALS as f64;
        self.step = self.step.offset(
            direction_from_angle_deg(*angle_deg),
            REMOTE_ACCELERATION * max,
        );
        let length = crate::det_math::hypot(self.step.x, self.step.y);
        if length > max {
            self.step = Point::new(0.0, 0.0).offset(self.step, max / length);
        }
        for _ in 0..REMOTEHITCHECKINTERVALS {
            if let Some((flip_x, flip_y)) = bounce_step(maze, &mut self.position, &mut self.step) {
                if flip_x && flip_y {
                    *angle_deg += 180.0;
                } else if flip_x {
                    *angle_deg = -*angle_deg;
                } else if flip_y {
                    *angle_deg = 180.0 - *angle_deg;
                }
            }
        }
        *angle_deg = angle_deg.rem_euclid(360.0);
        if self.deadly == 0
            && hit_tanks_at(tanks, hits, self.owner, self.position, custom_teams, |_| true)
        {
            return false;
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
        let length = crate::det_math::sqrt(self.step.dot(self.step));
        let unit = scale / 50.0;
        let max = HOMINGSPEED / HOMINGHITCHECKINTERVALS as f64 * unit;
        if length > max {
            self.step.x =
                self.step.x / length * HOMINGSPEED / HOMINGHITCHECKINTERVALS as f64 * unit;
            self.step.y =
                self.step.y / length * HOMINGSPEED / HOMINGHITCHECKINTERVALS as f64 * unit;
        }
    }

    fn advance_fragment(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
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
        let walls = maze.drawn_walls();
        for _ in 0..FRAGHITCHECKINTERVALS {
            let previous = self.position;
            self.position = previous.offset(self.step, 1.0);
            if walls.hit_wall(self.position.x, self.position.y)
                || (maze.wall_thickness() == 0.0
                    && walls.first_entry(previous, self.step).is_some())
            {
                *fade = Some(FRAGMENT_FADE_TICKS);
                break;
            }
        }
        *rotation = (*rotation + *spin).rem_euclid(360.0);
        !hit_tanks_at(tanks, hits, self.owner, self.position, custom_teams, |_| true)
    }

    fn fragments<'a>(
        owner: TankId,
        position: Point,
        scale: f64,
        count: usize,
        from_mine: bool,
        rng: &'a mut impl GameRng,
    ) -> impl Iterator<Item = Self> + 'a {
        let unit = (scale / 50.0) / FRAGHITCHECKINTERVALS as f64;
        (0..count).map(move |_| {
            let rotation = f64::from(rng.rand_int(360));
            let spin =
                f64::from(25 + rng.rand_int(25)) * if rng.rand_01() <= 0.5 { -1.0 } else { 1.0 };
            let direction = as1_weapon_direction(f64::from(rng.rand_int(360)));
            let x_speed = FRAGSPEED - rng.rand_01() * FRAGSPEED + 4.0;
            let y_speed = FRAGSPEED - rng.rand_01() * FRAGSPEED + 4.0;
            Self {
                owner,
                position,
                step: Point::new(direction.x * x_speed * unit, direction.y * y_speed * unit),
                ticks_left: 0,
                deadly: 0,
                homing_cache: None,
                from_mine: TransientFlag(from_mine),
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

fn homing_target_cached(
    maze: &Maze,
    tanks: &[Tank],
    owner: TankId,
    position: Point,
    custom_teams: Option<&[u8; MAX_TANKS]>,
    cache: &mut Option<(Cell, DistanceField)>,
) -> Option<(TankId, Point)> {
    let cell = maze.cell_at(position)?;
    let cache_hit = cache
        .as_ref()
        .is_some_and(|(cached_cell, _)| *cached_cell == cell);
    if !cache_hit {
        let distances = maze.homing_distances(cell)?;
        *cache = Some((cell, distances));
    }
    let (_, distances) = cache.as_ref()?;
    let (_, _, tank_id, target) = tanks
        .iter()
        .filter(|tank| {
            tank.is_alive() && !crate::battle::same_team(custom_teams, tanks.len(), owner, tank.id())
        })
        .filter_map(|tank| {
            let target = maze.cell_at(tank.pose().position)?;
            let distance = distances.distance_to(target)?;
            Some((distance, tank.id() == owner, tank.id(), target))
        })
        .filter(|&(distance, is_owner, _, _)| {
            distance < 1_000.0 || (distance == 1_000.0 && !is_owner)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)))?;
    if cell == target {
        return Some((tank_id, tanks[tank_id].pose().position));
    }
    maze.homing_next(cell, target, distances)
        .and_then(|next| maze.cell_center(next))
        .map(|point| (tank_id, point))
}

#[cfg(test)]
fn homing_target(
    maze: &Maze,
    tanks: &[Tank],
    owner: TankId,
    position: Point,
) -> Option<(TankId, Point)> {
    let mut cache = None;
    homing_target_cached(maze, tanks, owner, position, None, &mut cache)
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
    fn fire(tank: &Tank, maze: &Maze) -> Self {
        let scale = maze.scale();
        let direction = as1_weapon_direction(tank.weapon_rotation());
        let position = tank
            .pose()
            .position
            .offset(direction, scale * BULLET_MUZZLE_OFFSET);
        let step = LASERSPEED / LASERHITCHECKINTERVALS as f64 * (scale / 50.0);
        Self {
            owner: tank.id(),
            position,
            step: Point::new(0.0, 0.0).offset(direction, step),
            active_ticks: LASERLIFETIME,
            deadly: LASERDEADLY,
            points: Vec::new(),
        }
    }

    fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
        if self.active_ticks == 0 {
            self.points
                .drain(..LASERHITCHECKINTERVALS.min(self.points.len()));
            return !self.points.is_empty();
        }
        self.active_ticks -= 1;
        for _ in 0..LASERHITCHECKINTERVALS {
            self.deadly = self.deadly.saturating_sub(1);
            bounce_step(maze, &mut self.position, &mut self.step);
            self.points.push(self.position);
            if self.deadly == 0
                && hit_tanks_at(tanks, hits, self.owner, self.position, custom_teams, |_| true)
            {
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

#[derive(Clone, Debug, PartialEq)]
struct CachedAimerPath {
    start: Point,
    steps: Vec<(Point, Option<Point>)>,
}

fn trace_aimer_walls(tank: &Tank, maze: &Maze) -> CachedAimerPath {
    let scale = maze.scale();
    let direction = as1_weapon_direction(tank.weapon_rotation());
    let start = tank
        .pose()
        .position
        .offset(direction, scale * BULLET_MUZZLE_OFFSET);
    let stride = AIMERLENGTH / AIMERHITCHECKINTERVALS as f64 * (scale / 50.0);
    let mut step = Point::new(direction.x * stride, direction.y * stride);
    let mut point = start;
    let mut steps = Vec::with_capacity(AIMERHITCHECKINTERVALS);
    for _ in 0..AIMERHITCHECKINTERVALS {
        let prev = point;
        let bounced = bounce_step(maze, &mut point, &mut step).is_some();
        steps.push((point, bounced.then_some(prev)));
    }
    CachedAimerPath { start, steps }
}

fn build_aimer_snapshot(owner: TankId, path: &CachedAimerPath, tanks: &[Tank]) -> AimerSnapshot {
    let mut points = Vec::with_capacity(8);
    points.push(path.start);
    let mut reflection = None;
    let mut active = AIMERACTIVE;
    let mut last_point = path.start;
    for (j, &(point, bounced_at)) in path.steps.iter().enumerate() {
        if let Some(corner) = bounced_at {
            if points.last() != Some(&corner) {
                points.push(corner);
            }
            if reflection.is_none() {
                reflection = Some(points.len() - 1);
            }
        }
        last_point = point;
        active = active.saturating_sub(1);
        // 原版 4399 aimer.as:73-89：过 AIMERACTIVE 宽限后隔点检测所有活车，遇第一辆即截断。
        if active == 0 && j % 2 == 0 && tanks.iter().any(|t| t.is_alive() && t.contains(point)) {
            break;
        }
    }
    if points.last() != Some(&last_point) {
        points.push(last_point);
    }
    AimerSnapshot {
        owner,
        points,
        reflection,
    }
}

#[cfg(test)]
pub(crate) fn aimer(tank: &Tank, maze: &Maze, tanks: &[Tank]) -> Option<AimerSnapshot> {
    let path = trace_aimer_walls(tank, maze);
    Some(build_aimer_snapshot(tank.id(), &path, tanks))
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
        let angle =
            tank.weapon_rotation() + rng.rand_01() * GATLING_SPREAD_DEG - GATLING_SPREAD_DEG / 2.0;
        self.remaining -= 1;
        (
            true,
            Flight::fire(tank, maze, as1_weapon_direction(angle), FlightMode::Gatling),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpecialWeapons {
    tank_count: usize,
    flights: Vec<Flight>,
    lasers: Vec<Laser>,
    gatling: [Option<Gatling>; MAX_TANKS],
    death_rays: Vec<DeathRay>,
    mines: Vec<Mine>,
    remote_aim: [Option<Point>; MAX_TANKS],
    aimers: Vec<AimerSnapshot>,
    aimer_cache: [Option<(TankPose, CachedAimerPath)>; MAX_TANKS],
    pub(crate) toro_trails: Vec<ToroTrail>,
}

#[derive(Clone, Copy)]
pub(crate) struct SpecialFrame {
    flights: usize,
    lasers: usize,
    death_rays: usize,
    mines: usize,
}

impl SpecialWeapons {
    pub(crate) fn new(tank_count: usize) -> Self {
        Self {
            tank_count,
            flights: Vec::new(),
            lasers: Vec::new(),
            gatling: std::array::from_fn(|_| None),
            death_rays: Vec::new(),
            mines: Vec::new(),
            remote_aim: [None; MAX_TANKS],
            aimers: Vec::new(),
            aimer_cache: std::array::from_fn(|_| None),
            toro_trails: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_sim_projectile(
        &mut self,
        kind: ProjectileKind,
        owner: TankId,
        position: Point,
        velocity: Point,
        angle_deg: f64,
        homing_active: bool,
        homing_target: Option<TankId>,
        ticks_left_opt: Option<u32>,
        opacity: f64,
    ) {
        let (mode, ticks_left, deadly) = match kind {
            ProjectileKind::FragBomb => (
                FlightMode::Frag { detonated: false },
                ticks_left_opt.unwrap_or(FRAGLIFETIME).clamp(1, FRAGLIFETIME),
                FRAGDEADLY,
            ),
            ProjectileKind::Fragment => {
                let fade = if opacity.is_finite() && opacity < 1.0 {
                    Some(
                        (opacity.clamp(0.0, 1.0) * f64::from(FRAGMENT_FADE_TICKS))
                            .round()
                            .clamp(1.0, f64::from(FRAGMENT_FADE_TICKS)) as u32,
                    )
                } else {
                    None
                };
                (
                    FlightMode::Fragment {
                        fade,
                        rotation: angle_deg,
                        spin: 0.0,
                    },
                    ticks_left_opt.unwrap_or(0),
                    0,
                )
            }
            ProjectileKind::Gatling => {
                let rem = ticks_left_opt
                    .unwrap_or(GATLINGLIFETIME)
                    .clamp(1, GATLINGLIFETIME);
                let elapsed = GATLINGLIFETIME.saturating_sub(rem);
                (
                    FlightMode::Gatling,
                    rem,
                    GATLINGDEADLY.saturating_sub(elapsed),
                )
            }
            ProjectileKind::Homing => {
                let rem = ticks_left_opt
                    .unwrap_or(HOMINGLIFETIME)
                    .clamp(1, HOMINGLIFETIME);
                let phase = if homing_active {
                    HomingPhase::Seeking(homing_target)
                } else {
                    let elapsed = HOMINGLIFETIME.saturating_sub(rem);
                    let blind_left = if ticks_left_opt.is_some() {
                        HOMINGSTARTUPTIME.saturating_sub(elapsed).max(1)
                    } else {
                        HOMINGSTARTUPTIME / 2
                    };
                    HomingPhase::Blind(blind_left)
                };
                (FlightMode::Homing(phase), rem, HOMINGDEADLY)
            }
            ProjectileKind::RcMissile => (
                FlightMode::Remote {
                    angle_deg,
                    cancelled: false,
                },
                ticks_left_opt
                    .unwrap_or(REMOTELIFETIME)
                    .clamp(1, REMOTELIFETIME),
                REMOTEDEADLY,
            ),
        };
        let substeps = mode.substeps() as f64;
        self.flights.push(Flight {
            owner,
            position,
            step: Point::new(velocity.x / substeps, velocity.y / substeps),
            ticks_left,
            deadly,
            mode,
            homing_cache: None,
            from_mine: TransientFlag(false),
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_sim_mine(
        &mut self,
        owner: TankId,
        position: Point,
        angle_deg: f64,
        settled: bool,
        opacity: f64,
        deadly_delay: u32,
        armed: bool,
        detonation_left: Option<u32>,
        trigger_radius: f64,
        maze: &Maze,
    ) {
        if owner >= self.tank_count {
            return;
        }
        if let Some(mine) = Mine::from_sim(
            owner,
            position,
            angle_deg,
            settled,
            opacity,
            deadly_delay,
            armed,
            detonation_left,
            trigger_radius,
            maze,
        ) {
            self.mines.push(mine);
        }
    }

    pub(crate) fn add_sim_laser(&mut self, owner: TankId, points: Vec<Point>, scale: f64) {
        if owner >= self.tank_count || points.len() < 2 {
            return;
        }
        let tip = points[points.len() - 1];
        let prev = points[points.len() - 2];
        let dx = tip.x - prev.x;
        let dy = tip.y - prev.y;
        let len = crate::det_math::hypot(dx, dy);
        if !len.is_finite() || len <= 1e-12 {
            return;
        }
        let step_len = LASERSPEED * (scale / 50.0) / LASERHITCHECKINTERVALS as f64;
        let step = Point::new(dx / len * step_len, dy / len * step_len);
        let ticks_drawn = (points.len() / LASERHITCHECKINTERVALS) as u32;
        let active_ticks = LASERLIFETIME.saturating_sub(ticks_drawn);
        self.lasers.push(Laser {
            owner,
            position: tip,
            step,
            active_ticks,
            deadly: 0,
            points,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_sim_death_ray(
        &mut self,
        owner: TankId,
        origin: Point,
        angle_deg: f64,
        charging: bool,
        phase_tick: u32,
        maze: &Maze,
        tanks: &[Tank],
    ) {
        if owner >= self.tank_count {
            return;
        }
        self.death_rays.push(DeathRay::from_sim(
            owner, origin, angle_deg, charging, phase_tick, maze, tanks,
        ));
    }

    pub(crate) fn set_sim_gatling(
        &mut self,
        owner: TankId,
        active: bool,
        spinning: bool,
        warmup_left: u32,
        shots_left: u32,
    ) {
        if owner >= self.tank_count || !active {
            return;
        }
        if !spinning {
            self.gatling[owner] = Some(Gatling {
                warmup: GATLINGSPINSPEED,
                counter: 0,
                remaining: 0,
                cooldown: Some(GATLING_SPINDOWN / 2),
            });
        } else {
            self.gatling[owner] = Some(Gatling {
                warmup: GATLINGSPINSPEED.saturating_sub(warmup_left),
                counter: 0,
                remaining: shots_left.min(GATLINGBULLETS),
                cooldown: None,
            });
        }
    }

    /// Remaining life per visible projectile. Fragments have none: they fly until they
    /// reach a wall, then fade out harmlessly, so they report `None` rather than 0.
    pub(crate) fn projectile_ticks_left(&self) -> Vec<Option<u32>> {
        self.flights
            .iter()
            .filter(|flight| !matches!(flight.mode, FlightMode::Frag { detonated: true }))
            .map(|flight| match flight.mode {
                FlightMode::Fragment { .. } => None,
                _ => Some(flight.ticks_left),
            })
            .collect()
    }

    pub(crate) fn refresh_aimers_for_sim(&mut self, maze: &Maze, tanks: &[Tank]) {
        self.aimers.clear();
        for tank in tanks.iter().filter(|t| t.is_alive() && t.weapon() == WeaponKind::Laser) {
            let path = trace_aimer_walls(tank, maze);
            self.aimers.push(build_aimer_snapshot(tank.id(), &path, tanks));
        }
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            tank_count,
            flights,
            lasers,
            gatling,
            death_rays,
            mines,
            remote_aim,
            aimers,
            aimer_cache: _,
            toro_trails,
        } = self;
        w.write_u8(*tank_count as u8);
        w.write_u32(flights.len() as u32);
        for f in flights {
            let Flight {
                owner,
                position,
                step,
                ticks_left,
                deadly,
                mode,
                homing_cache: _,
                from_mine,
            } = f;
            w.write_u8(*owner as u8);
            w.write_point(*position);
            w.write_point(*step);
            w.write_u32(*ticks_left);
            w.write_u32(*deadly);
            match *mode {
                FlightMode::Frag { detonated } => {
                    w.write_u8(0);
                    w.write_bool(detonated);
                }
                FlightMode::Fragment {
                    fade,
                    rotation,
                    spin,
                } => {
                    w.write_u8(if from_mine.0 { 5 } else { 1 });
                    w.write_bool(fade.is_some());
                    if let Some(v) = fade {
                        w.write_u32(v);
                    }
                    w.write_f64(rotation);
                    w.write_f64(spin);
                }
                FlightMode::Gatling => w.write_u8(2),
                FlightMode::Homing(phase) => {
                    w.write_u8(3);
                    match phase {
                        HomingPhase::Blind(left) => {
                            w.write_u8(0);
                            w.write_u32(left);
                        }
                        HomingPhase::Seeking(target) => {
                            w.write_u8(1);
                            w.write_u8(target.map_or(255, |id| id as u8));
                        }
                        HomingPhase::Ballistic => w.write_u8(2),
                    }
                }
                FlightMode::Remote {
                    angle_deg,
                    cancelled,
                } => {
                    w.write_u8(4);
                    w.write_f64(angle_deg);
                    w.write_bool(cancelled);
                }
            }
        }
        w.write_u32(lasers.len() as u32);
        for beam in lasers {
            let Laser {
                owner,
                position,
                step,
                active_ticks,
                deadly,
                points,
            } = beam;
            w.write_u8(*owner as u8);
            w.write_point(*position);
            w.write_point(*step);
            w.write_u32(*active_ticks);
            w.write_u32(*deadly);
            w.write_u32(points.len() as u32);
            for &p in points {
                w.write_point(p);
            }
        }
        for slot in gatling.iter().take(*tank_count) {
            w.write_bool(slot.is_some());
            if let Some(Gatling {
                warmup,
                counter,
                remaining,
                cooldown,
            }) = slot
            {
                w.write_u32(*warmup);
                w.write_u32(*counter);
                w.write_u32(*remaining);
                w.write_bool(cooldown.is_some());
                if let Some(cd) = cooldown {
                    w.write_u32(*cd);
                }
            }
        }
        w.write_u32(death_rays.len() as u32);
        for ray in death_rays {
            ray.encode_state(w);
        }
        w.write_u32(mines.len() as u32);
        for mine in mines {
            mine.encode_state(w);
        }
        for aim in remote_aim.iter().take(*tank_count) {
            w.write_bool(aim.is_some());
            if let Some(p) = aim {
                w.write_point(*p);
            }
        }
        w.write_u32(aimers.len() as u32);
        for aimer in aimers {
            w.write_u8(aimer.owner as u8);
            w.write_u32(aimer.points.len() as u32);
            for &p in &aimer.points {
                w.write_point(p);
            }
            w.write_bool(aimer.reflection.is_some());
            if let Some(idx) = aimer.reflection {
                w.write_u32(idx as u32);
            }
        }
        w.write_u32(toro_trails.len() as u32);
        for trail in toro_trails {
            let ToroTrail {
                owner,
                corners,
                age,
            } = trail;
            w.write_u8(*owner as u8);
            for &c in corners {
                w.write_point(c);
            }
            w.write_u32(*age);
        }
    }

    pub(crate) fn decode_state(
        r: &mut crate::state_codec::BinReader<'_>,
        expected_tank_count: usize,
    ) -> Result<Self, String> {
        let tank_count = usize::from(r.read_u8()?);
        if tank_count == 0 || tank_count > MAX_TANKS || tank_count != expected_tank_count {
            return Err(format!("无效坦克数量: {tank_count}"));
        }
        let check_owner = |owner: usize| -> Result<(), String> {
            if owner >= tank_count {
                return Err(format!("无效实体归属坦克 ID: {owner}"));
            }
            Ok(())
        };
        let f_len = r.read_len(2048)?;
        let mut flights = Vec::with_capacity(f_len);
        for _ in 0..f_len {
            let owner = usize::from(r.read_u8()?);
            check_owner(owner)?;
            let position = r.read_point()?;
            let step = r.read_point()?;
            let ticks_left = r.read_u32()?;
            let deadly = r.read_u32()?;
            let (mode, from_mine) = match r.read_u8()? {
                0 => (
                    FlightMode::Frag {
                        detonated: r.read_bool()?,
                    },
                    false,
                ),
                tag @ (1 | 5) => {
                    let fade = if r.read_bool()? {
                        Some(r.read_u32()?)
                    } else {
                        None
                    };
                    let rotation = r.read_f64()?;
                    let spin = r.read_f64()?;
                    (
                        FlightMode::Fragment {
                            fade,
                            rotation,
                            spin,
                        },
                        tag == 5,
                    )
                }
                2 => (FlightMode::Gatling, false),
                3 => {
                    let hp = match r.read_u8()? {
                        0 => HomingPhase::Blind(r.read_u32()?),
                        1 => {
                            let tid = r.read_u8()?;
                            if tid != 255 {
                                check_owner(usize::from(tid))?;
                            }
                            HomingPhase::Seeking((tid != 255).then_some(usize::from(tid)))
                        }
                        2 => HomingPhase::Ballistic,
                        v => return Err(format!("未知追踪阶段: {v}")),
                    };
                    (FlightMode::Homing(hp), false)
                }
                4 => (
                    FlightMode::Remote {
                        angle_deg: r.read_f64()?,
                        cancelled: r.read_bool()?,
                    },
                    false,
                ),
                v => return Err(format!("未知飞行物类型: {v}")),
            };
            flights.push(Flight {
                owner,
                position,
                step,
                ticks_left,
                deadly,
                mode,
                homing_cache: None,
                from_mine: TransientFlag(from_mine),
            });
        }
        let l_len = r.read_len(64)?;
        let mut lasers = Vec::with_capacity(l_len);
        for _ in 0..l_len {
            let owner = usize::from(r.read_u8()?);
            check_owner(owner)?;
            let position = r.read_point()?;
            let step = r.read_point()?;
            let active_ticks = r.read_u32()?;
            let deadly = r.read_u32()?;
            let p_len = r.read_len(4096)?;
            let mut points = Vec::with_capacity(p_len);
            for _ in 0..p_len {
                points.push(r.read_point()?);
            }
            lasers.push(Laser {
                owner,
                position,
                step,
                active_ticks,
                deadly,
                points,
            });
        }
        let mut gatling: [Option<Gatling>; MAX_TANKS] = std::array::from_fn(|_| None);
        for slot in gatling.iter_mut().take(tank_count) {
            if r.read_bool()? {
                let warmup = r.read_u32()?;
                let counter = r.read_u32()?;
                let remaining = r.read_u32()?;
                let cooldown = if r.read_bool()? {
                    Some(r.read_u32()?)
                } else {
                    None
                };
                *slot = Some(Gatling {
                    warmup,
                    counter,
                    remaining,
                    cooldown,
                });
            }
        }
        let d_len = r.read_len(64)?;
        let mut death_rays = Vec::with_capacity(d_len);
        for _ in 0..d_len {
            let ray = DeathRay::decode_state(r)?;
            check_owner(ray.view().owner)?;
            death_rays.push(ray);
        }
        let m_len = r.read_len(256)?;
        let mut mines = Vec::with_capacity(m_len);
        for _ in 0..m_len {
            let mine = Mine::decode_state(r)?;
            check_owner(mine.view().owner)?;
            mines.push(mine);
        }
        let mut remote_aim = [None; MAX_TANKS];
        for slot in remote_aim.iter_mut().take(tank_count) {
            if r.read_bool()? {
                *slot = Some(r.read_point()?);
            }
        }
        let a_len = r.read_len(MAX_TANKS)?;
        let mut aimers = Vec::with_capacity(a_len);
        for _ in 0..a_len {
            let owner = usize::from(r.read_u8()?);
            check_owner(owner)?;
            let p_len = r.read_len(256)?;
            let mut points = Vec::with_capacity(p_len);
            for _ in 0..p_len {
                points.push(r.read_point()?);
            }
            let reflection = if r.read_bool()? {
                let idx = r.read_u32()? as usize;
                if idx >= points.len() {
                    return Err(format!("无效激光瞄准折点索引: {idx}"));
                }
                Some(idx)
            } else {
                None
            };
            aimers.push(AimerSnapshot {
                owner,
                points,
                reflection,
            });
        }
        let t_len = r.read_len(256)?;
        let mut toro_trails = Vec::with_capacity(t_len);
        for _ in 0..t_len {
            let owner = usize::from(r.read_u8()?);
            check_owner(owner)?;
            let corners = [
                r.read_point()?,
                r.read_point()?,
                r.read_point()?,
                r.read_point()?,
            ];
            let age = r.read_u32()?;
            toro_trails.push(ToroTrail {
                owner,
                corners,
                age,
            });
        }
        Ok(Self {
            tank_count,
            flights,
            lasers,
            gatling,
            death_rays,
            mines,
            remote_aim,
            aimers,
            aimer_cache: std::array::from_fn(|_| None),
            toro_trails,
        })
    }

    pub(crate) fn is_gatling_spinning(&self, id: TankId) -> bool {
        id < self.tank_count && self.gatling[id].is_some()
    }

    pub(crate) fn gatling_state(&self, id: TankId) -> Option<(u32, u32)> {
        if id >= self.tank_count {
            return None;
        }
        let g = self.gatling[id].as_ref()?;
        if g.cooldown.is_some() {
            return Some((0, 0));
        }
        let warmup_left = GATLINGSPINSPEED.saturating_sub(g.warmup);
        let fire_ticks_left = if g.remaining == 0 {
            0
        } else {
            warmup_left.saturating_sub(1)
                + (GATLING_FIRE_INTERVAL - g.counter)
                + (g.remaining - 1) * GATLING_FIRE_INTERVAL
        };
        Some((warmup_left, fire_ticks_left))
    }

    pub(crate) fn lasers_ref(&self) -> impl Iterator<Item = (TankId, &[Point])> + '_ {
        self.lasers
            .iter()
            .map(|beam| (beam.owner, beam.points.as_slice()))
    }

    pub(crate) fn frame_start(&self) -> SpecialFrame {
        SpecialFrame {
            flights: self.flights.len(),
            lasers: self.lasers.len(),
            death_rays: self.death_rays.len(),
            mines: self.mines.len(),
        }
    }

    pub(crate) fn projectiles(&self) -> impl Iterator<Item = ProjectileSnapshot> + '_ {
        self.flights
            .iter()
            .filter(|flight| !matches!(flight.mode, FlightMode::Frag { detonated: true }))
            .map(Flight::view)
    }

    pub(crate) fn lasers(&self) -> impl Iterator<Item = LaserSnapshot> + '_ {
        self.lasers.iter().map(|beam| LaserSnapshot {
            owner: beam.owner,
            points: beam.points.clone(),
        })
    }

    pub(crate) fn death_rays(&self) -> impl Iterator<Item = &DeathRaySnapshot> + '_ {
        self.death_rays.iter().map(DeathRay::view)
    }

    pub(crate) fn mines(&self) -> impl Iterator<Item = MineSnapshot> + '_ {
        self.mines.iter().copied().map(Mine::view)
    }

    pub(crate) fn remote_signals<'a>(
        &'a self,
        tanks: &'a [Tank],
        scale: f64,
    ) -> impl Iterator<Item = RemoteSignalSnapshot> + 'a {
        self.flights
            .iter()
            .filter(|flight| {
                matches!(flight.mode, FlightMode::Remote { .. }) && tanks[flight.owner].is_alive()
            })
            .map(move |flight| RemoteSignalSnapshot {
                owner: flight.owner,
                source: tanks[flight.owner].pose().position,
                target: flight.position,
                phase: f64::from((REMOTELIFETIME - flight.ticks_left) % REMOTE_SIGNAL_INTERVAL)
                    / f64::from(REMOTE_SIGNAL_INTERVAL),
                diameter: REMOTESIGNALSIZE * scale / 50.0,
            })
    }

    pub(crate) fn remote_aim(&self, id: TankId) -> Option<Point> {
        self.remote_aim.get(id).copied().flatten()
    }
    pub(crate) fn set_remote_aim(&mut self, id: TankId, aim: Option<Point>) -> bool {
        if id >= self.tank_count || aim.is_some_and(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return false;
        }
        self.remote_aim[id] = aim;
        true
    }

    pub(crate) fn steer_remotes(
        &mut self,
        tanks: &[Tank],
        inputs: &[TankInput],
        frame: SpecialFrame,
    ) {
        for flight in &mut self.flights[..frame.flights] {
            if tanks[flight.owner].is_alive() {
                flight.steer_remote(inputs[flight.owner], self.remote_aim[flight.owner]);
            }
        }
    }

    pub(crate) fn locks_control(&self, tank: &Tank) -> bool {
        let id = tank.id();
        match tank.weapon() {
            WeaponKind::Laser => self
                .lasers
                .iter()
                .any(|beam| beam.owner == id && beam.active_ticks > 0),
            WeaponKind::RcMissile => self.flights.iter().any(|flight| {
                flight.owner == id && matches!(flight.mode, FlightMode::Remote { .. })
            }),
            WeaponKind::DeathRay => self.death_rays.iter().any(|ray| ray.view().owner == id),
            _ => false,
        }
    }

    pub(crate) fn debug_cancel_weapon(&mut self, id: TankId) {
        self.aimers.retain(|aimer| aimer.owner != id);
        if let Some(slot) = self.aimer_cache.get_mut(id) {
            *slot = None;
        }
        self.lasers
            .retain(|beam| beam.owner != id || beam.active_ticks == 0);
        if let Some(slot) = self.gatling.get_mut(id) {
            *slot = None;
        }
        if let Some(slot) = self.remote_aim.get_mut(id) {
            *slot = None;
        }
        self.flights.retain(|flight| {
            !(flight.owner == id && matches!(flight.mode, FlightMode::Remote { .. }))
        });
        self.death_rays.retain(|ray| ray.view().owner != id);
    }

    pub(crate) fn advance_equipment(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        smooth: bool,
        hits: &mut Vec<Hit>,
        effects: &mut SkidEffects<'_>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) {
        advance_toros(
            maze,
            tanks,
            smooth,
            &mut self.toro_trails,
            hits,
            effects,
            custom_teams,
        );
    }

    fn aimer_ready(&self, tank: &Tank) -> bool {
        tank.is_alive() && tank.weapon() == WeaponKind::Laser && !self.locks_control(tank)
    }

    pub(crate) fn sample_aimers(&mut self, maze: &Maze, tanks: &[Tank]) {
        self.aimers.clear();
        for tank in tanks {
            let id = tank.id();
            if !self.aimer_ready(tank) {
                self.aimer_cache[id] = None;
                continue;
            }
            let pose = tank.pose();
            let cached_hit = self.aimer_cache[id]
                .as_ref()
                .is_some_and(|(cached_pose, _)| pose_bits_eq(*cached_pose, pose));
            if !cached_hit {
                self.aimer_cache[id] = Some((pose, trace_aimer_walls(tank, maze)));
            }
            if let Some((_, path)) = &self.aimer_cache[id] {
                self.aimers.push(build_aimer_snapshot(id, path, tanks));
            }
        }
    }

    pub(crate) fn aiming_lines<'a>(
        &'a self,
        tanks: &'a [Tank],
    ) -> impl Iterator<Item = &'a AimerSnapshot> + 'a {
        self.aimers
            .iter()
            .filter(|aimer| self.aimer_ready(&tanks[aimer.owner]))
    }

    pub(crate) fn live_owners(&self) -> impl Iterator<Item = TankId> + '_ {
        // 停在墙内的破片仍有 clip，淡出结束时才从快照计数移除。
        self.flights
            .iter()
            .map(|flight| flight.owner)
            .chain(self.lasers.iter().map(|laser| laser.owner))
            .chain(self.death_rays().map(|ray| ray.owner))
            .chain(self.mines().map(|mine| mine.owner))
    }

    pub(crate) fn handle_trigger(
        &mut self,
        tank: &mut Tank,
        maze: &Maze,
        pulled: bool,
        held: bool,
        rng: &mut impl GameRng,
        events: &mut Vec<SimEvent>,
    ) {
        let id = tank.id();
        let gatling_existed = self.gatling[id].is_some();
        if !tank.is_alive() {
            self.gatling[id] = None;
            return;
        }
        if tank.equipment() == Some(crate::EquipmentKind::ElToro) {
            if pulled && tank.equipment.trigger() {
                events.push(SimEvent::ToroChargeStart {
                    owner: id,
                    position: tank.pose().position,
                });
            }
            return;
        }
        if pulled {
            match tank.weapon() {
                WeaponKind::Laser if self.aimer_ready(tank) => {
                    let laser = Laser::fire(tank, maze);
                    events.push(SimEvent::WeaponFired {
                        owner: id,
                        weapon: WeaponKind::Laser,
                        position: laser.position,
                        angle_deg: tank.pose().angle_deg,
                    });
                    self.lasers.push(laser);
                }
                WeaponKind::Frag => {
                    if let Some(existing) = self.flights.iter_mut().find(|flight| {
                        flight.owner == id && matches!(flight.mode, FlightMode::Frag { .. })
                    }) {
                        existing.mode = FlightMode::Frag { detonated: true };
                        let origin = existing.position;
                        events.push(SimEvent::Detonated {
                            owner: id,
                            weapon: KillWeapon::Frag,
                            position: origin,
                        });
                        self.flights.extend(Flight::fragments(
                            id,
                            origin,
                            maze.scale(),
                            FRAGFRAGMENTS,
                            false,
                            rng,
                        ));
                        tank.set_weapon(WeaponKind::Bullet);
                    } else if let Some(frag) = Flight::fire(
                        tank,
                        maze,
                        as1_weapon_direction(tank.weapon_rotation()),
                        FlightMode::Frag { detonated: false },
                    ) {
                        events.push(SimEvent::WeaponFired {
                            owner: id,
                            weapon: WeaponKind::Frag,
                            position: frag.position,
                            angle_deg: tank.pose().angle_deg,
                        });
                        self.flights.push(frag);
                    }
                }
                WeaponKind::Gatling => {
                    self.gatling[id].get_or_insert_with(Gatling::new);
                }
                WeaponKind::Homing
                    if !self.flights.iter().any(|flight| {
                        flight.owner == id && matches!(flight.mode, FlightMode::Homing(_))
                    }) =>
                {
                    let missile = Flight::fire(
                        tank,
                        maze,
                        as1_weapon_direction(tank.weapon_rotation()),
                        FlightMode::Homing(HomingPhase::Blind(HOMINGSTARTUPTIME)),
                    );
                    tank.missile_launched = missile.is_some();
                    if let Some(missile) = missile {
                        events.push(SimEvent::WeaponFired {
                            owner: id,
                            weapon: WeaponKind::Homing,
                            position: missile.position,
                            angle_deg: tank.pose().angle_deg,
                        });
                        self.flights.push(missile);
                    }
                }
                WeaponKind::RcMissile
                    if !self.flights.iter().any(|flight| {
                        flight.owner == id && matches!(flight.mode, FlightMode::Remote { .. })
                    }) =>
                {
                    let missile = Flight::fire(
                        tank,
                        maze,
                        as1_weapon_direction(tank.weapon_rotation()),
                        FlightMode::Remote {
                            angle_deg: tank.pose().angle_deg,
                            cancelled: false,
                        },
                    );
                    tank.missile_launched = missile.is_some();
                    if let Some(missile) = missile {
                        events.push(SimEvent::WeaponFired {
                            owner: id,
                            weapon: WeaponKind::RcMissile,
                            position: missile.position,
                            angle_deg: tank.pose().angle_deg,
                        });
                        self.flights.push(missile);
                    }
                }
                WeaponKind::DeathRay if !self.locks_control(tank) => {
                    let ray = DeathRay::new(tank, maze);
                    events.push(SimEvent::WeaponFired {
                        owner: id,
                        weapon: WeaponKind::DeathRay,
                        position: ray.view().origin,
                        angle_deg: tank.pose().angle_deg,
                    });
                    self.death_rays.push(ray);
                }
                WeaponKind::Mine if tank.mines_left > 0 => {
                    let mine = Mine::new(tank, maze);
                    let view = mine.view();
                    events.push(SimEvent::WeaponFired {
                        owner: id,
                        weapon: WeaponKind::Mine,
                        position: view.position,
                        angle_deg: view.angle_deg,
                    });
                    self.mines.push(mine);
                    tank.mines_left -= 1;
                    if tank.mines_left == 0 {
                        tank.set_weapon(WeaponKind::Bullet);
                    }
                }
                _ => {}
            }
        }
        if let Some(controller) = self.gatling[id].as_mut().filter(|_| gatling_existed) {
            let (active, shot) = controller.advance(tank, maze, held, rng);
            if let Some(flight) = shot {
                let angle_deg =
                    (crate::det_math::atan2(flight.step.y, flight.step.x).to_degrees() + 90.0)
                        .rem_euclid(360.0);
                events.push(SimEvent::WeaponFired {
                    owner: id,
                    weapon: WeaponKind::Gatling,
                    position: flight.position,
                    angle_deg,
                });
                self.flights.push(flight);
            }
            if !active {
                self.gatling[id] = None;
                tank.set_weapon(WeaponKind::Bullet);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        rng: &mut impl GameRng,
        hits: &mut Vec<Hit>,
        frame: SpecialFrame,
    ) {
        let mut events = Vec::new();
        self.advance_with_teams(maze, tanks, rng, hits, &mut events, frame, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance_with_teams(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        rng: &mut impl GameRng,
        hits: &mut Vec<Hit>,
        events: &mut Vec<SimEvent>,
        frame: SpecialFrame,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) {
        let before_lasers = hits.len();
        retain_existing(&mut self.lasers, frame.lasers, |laser| {
            laser.advance(maze, tanks, hits, custom_teams)
        });
        for &hit in &hits[before_lasers..] {
            events.push(SimEvent::Kill {
                owner: hit.owner,
                victim: hit.victim,
                weapon: KillWeapon::Laser,
            });
        }
        let before_rays = hits.len();
        retain_existing(&mut self.death_rays, frame.death_rays, |ray| {
            if ray.advance(maze, tanks, hits, custom_teams) {
                return true;
            }
            tanks[ray.view().owner].set_weapon(WeaponKind::Bullet);
            false
        });
        for &hit in &hits[before_rays..] {
            events.push(SimEvent::Kill {
                owner: hit.owner,
                victim: hit.victim,
                weapon: KillWeapon::DeathRay,
            });
        }
        let mut fragments = Vec::new();
        retain_existing(&mut self.flights, frame.flights, |flight| {
            let before_flight = hits.len();
            let weapon = flight.kill_weapon();
            let keep = flight.advance_with_teams(maze, tanks, hits, custom_teams);
            for &hit in &hits[before_flight..] {
                events.push(SimEvent::Kill {
                    owner: hit.owner,
                    victim: hit.victim,
                    weapon,
                });
            }
            if keep {
                return true;
            }
            match flight.mode {
                FlightMode::Frag { detonated: false } => {
                    events.push(SimEvent::Detonated {
                        owner: flight.owner,
                        weapon: KillWeapon::Frag,
                        position: flight.position,
                    });
                    fragments.extend(Flight::fragments(
                        flight.owner,
                        flight.position,
                        maze.scale(),
                        FRAGFRAGMENTS,
                        false,
                        rng,
                    ));
                    tanks[flight.owner].set_weapon(WeaponKind::Bullet);
                }
                FlightMode::Homing(_) | FlightMode::Remote { .. } => {
                    tanks[flight.owner].set_weapon(WeaponKind::Bullet);
                }
                _ => {}
            }
            false
        });
        retain_existing(&mut self.mines, frame.mines, |mine| {
            let before = mine.view();
            let keep = mine.advance(maze, tanks);
            let after = mine.view();
            if !before.settled && after.settled {
                events.push(SimEvent::MineSettled {
                    owner: after.owner,
                    position: after.position,
                });
            }
            if !before.armed && after.armed {
                events.push(SimEvent::MineArmed {
                    owner: after.owner,
                    position: after.position,
                });
            }
            if keep {
                return true;
            }
            events.push(SimEvent::Detonated {
                owner: after.owner,
                weapon: KillWeapon::Mine,
                position: after.position,
            });
            fragments.extend(Flight::fragments(
                after.owner,
                after.position,
                maze.scale(),
                MINEFRAGMENTS,
                true,
                rng,
            ));
            false
        });
        self.flights.extend(fragments);
        self.death_rays.retain(|ray| {
            let tank = &mut tanks[ray.view().owner];
            if tank.is_alive() {
                return true;
            }
            tank.set_weapon(WeaponKind::Bullet);
            false
        });
    }
}

fn pose_bits_eq(a: TankPose, b: TankPose) -> bool {
    a.position.x.to_bits() == b.position.x.to_bits()
        && a.position.y.to_bits() == b.position.y.to_bits()
        && a.angle_deg.to_bits() == b.angle_deg.to_bits()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, SplitMix64, TankPose};

    #[test]
    fn special_rounds_pass_the_shield_without_consuming_an_impact() {
        use crate::equipment::Equipment;
        use crate::{EquipmentKind, EquipmentSnapshot};

        let maze = corridor(12);
        let mut tanks = [tank(&maze, 0, Cell::new(3, 0), 90.0, WeaponKind::Bullet)];
        let scale = maze.scale();
        tanks[0].equipment = Equipment::new(Some(EquipmentKind::Shield));
        for _ in 0..35 {
            tanks[0].equipment.advance_shield(true);
        }
        let center = tanks[0].pose().position;
        let position = center.offset(Point::new(1.0, 0.0), scale * 0.72);
        let mut hits = Vec::new();
        for mode in [
            FlightMode::Gatling,
            FlightMode::Fragment {
                fade: None,
                rotation: 0.0,
                spin: 0.0,
            },
        ] {
            let mut flight = Flight {
                owner: 1,
                position,
                step: Point::new(-scale * 0.012, 0.0),
                ticks_left: 80,
                deadly: 0,
                mode,
                homing_cache: None,
                from_mine: TransientFlag(false),
            };
            assert!(flight.advance(&maze, &mut tanks, &mut hits));
            assert!(flight.step.x < 0.0);
            assert!(hits.is_empty());
            assert!(matches!(
                tanks[0].equipment.view(&tanks[0], scale),
                Some(EquipmentSnapshot::Shield {
                    impacts_left: 2,
                    ..
                })
            ));
        }
    }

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
        let mut beam = Laser::fire(&tanks[0], &maze);
        let start = beam.position;
        let mut hits = Vec::new();
        for tick in 1..=8 {
            assert!(beam.advance(&maze, &mut tanks, &mut hits, None));
            assert_eq!(beam.points.len(), 70 * tick);
            close(
                beam.position.x - start.x,
                tick as f64 * 70.0 * (maze.scale() / 50.0),
            );
            assert_eq!(beam.deadly, 0);
        }
        assert!(hits.is_empty());
        assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
        for tick in 1..=8 {
            assert_eq!(beam.advance(&maze, &mut tanks, &mut hits, None), tick < 8);
        }
    }

    #[test]
    fn laser_has_a_substep_grace_period_then_hits_and_terminates() {
        let maze = corridor(64);
        let scale = maze.scale();
        let owner = tank(&maze, 0, Cell::new(25, 0), 90.0, WeaponKind::Laser);
        let mut beam = Laser::fire(&owner, &maze);
        let start = beam.position;
        let target_position = start.offset(Point::new(1.0, 0.0), 0.14 * scale);
        let target = Tank::new(1, TankPose::new(target_position, 0.0), scale);
        let mut tanks = [owner, target];
        let mut hits = Vec::new();
        assert!(beam.advance(&maze, &mut tanks, &mut hits, None));
        assert_eq!(
            hits,
            [Hit {
                owner: 0,
                victim: 1
            }]
        );
        assert_eq!(beam.active_ticks, 0);
        assert_eq!(beam.points.len(), 7);
        assert!(!tanks[1].is_alive());
        assert!(!beam.advance(&maze, &mut tanks, &mut hits, None));
    }

    #[test]
    fn aimer_supports_multi_wall_reflections_and_stops_at_first_live_tank() {
        assert_eq!(
            (AIMERLENGTH, AIMERHITCHECKINTERVALS, AIMERACTIVE),
            (200.0, 100, 7)
        );
        let open = corridor(20);
        let long = tank(&open, 0, Cell::new(1, 0), 90.0, WeaponKind::Laser);
        let straight = aimer(&long, &open, std::slice::from_ref(&long)).unwrap();
        assert_eq!(straight.reflection, None);
        close(
            straight.points[1].x - straight.points[0].x,
            200.0 * (open.scale() / 50.0),
        );

        // 1x1 封闭格中 200 单位预算应连续反射多面墙（不再停在第二面墙）
        let box_maze = corridor(1);
        let short = tank(&box_maze, 0, Cell::new(0, 0), 90.0, WeaponKind::Laser);
        let reflected = aimer(&short, &box_maze, &[]).unwrap();
        assert_eq!(reflected.reflection, Some(1));
        assert!(
            reflected.points.len() >= 4,
            "aimer must bounce multiple times within 200-unit budget, got {} points",
            reflected.points.len()
        );

        // 激光瞄准线在越过 AIMERACTIVE 宽限后，遇到第一辆活车立即截断
        let shooter = tank(&open, 0, Cell::new(1, 0), 90.0, WeaponKind::Laser);
        let target = tank(&open, 1, Cell::new(3, 0), 270.0, WeaponKind::Bullet);
        let clipped = aimer(&shooter, &open, &[shooter.clone(), target.clone()]).unwrap();
        let end = *clipped.points.last().unwrap();
        assert!(
            target.contains(end),
            "aimer must stop on first live tank, got end={end:?}, target={:?}",
            target.pose().position
        );
        assert!(
            end.x < straight.points[1].x,
            "tank-clipped aimer must be shorter than unobstructed straight aimer"
        );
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
            let mut events = Vec::new();
            weapons.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng, &mut events);
            assert_eq!(weapons.flights.len(), 1);
            close(
                weapons.flights[0].view().velocity.x,
                4.5 * (maze.scale() / 50.0),
            );
            weapons.advance(
                &maze,
                &mut tanks,
                &mut rng,
                &mut hits,
                weapons.frame_start(),
            );
            weapons.handle_trigger(&mut tanks[0], &maze, false, true, &mut rng, &mut events);
            weapons.advance(
                &maze,
                &mut tanks,
                &mut rng,
                &mut hits,
                weapons.frame_start(),
            );
            assert_eq!(
                weapons.projectiles().next().unwrap().kind,
                ProjectileKind::FragBomb
            );
            let frame = weapons.frame_start();
            let origin = weapons.flights[0].position;
            if manual {
                weapons.handle_trigger(&mut tanks[0], &maze, false, false, &mut rng, &mut events);
                weapons.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng, &mut events);
            } else {
                weapons.flights[0].ticks_left = 1;
            }
            weapons.advance(&maze, &mut tanks, &mut rng, &mut hits, frame);
            assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
            let views: Vec<_> = weapons.projectiles().collect();
            assert_eq!(views.len(), 40);
            if manual {
                assert!(views.iter().all(|view| view.position == origin));
            }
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
    fn fragments_stop_at_the_wall_sample_and_check_all_tanks_at_the_final_point() {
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
            homing_cache: None,
            from_mine: TransientFlag(false),
        };
        let mut hits = Vec::new();
        assert!(fragment.advance(&maze, &mut [], &mut hits));
        close(fragment.position.x, edge - 2.0);
        close(fragment.view().velocity.x, -21.0);
        close(fragment.view().angle_deg, 25.0);
        assert!(matches!(
            fragment.mode,
            FlightMode::Fragment { fade: Some(20), .. }
        ));
        assert_eq!(fragment.view().opacity, 1.0);
        for tick in 1..=20 {
            assert_eq!(fragment.advance(&maze, &mut [], &mut hits), tick < 20);
            assert_eq!(fragment.position.x, edge - 2.0);
            close(fragment.view().opacity, f64::from(20 - tick) / 20.0);
        }
        let scale = maze.scale();
        let mut targets =
            [0, 1].map(|id| tank(&maze, id, Cell::new(0, 0), 0.0, WeaponKind::Bullet));
        fragment.mode = mode;
        fragment.position = Point::new(scale * 0.2, scale * 0.5);
        fragment.step = Point::new(scale * 0.09, 0.0);
        assert!(fragment.advance(&maze, &mut targets, &mut hits));
        assert!(hits.is_empty());

        fragment.mode = mode;
        fragment.position = Point::new(scale * 0.2, scale * 0.5);
        fragment.step = Point::new(scale * 0.3 / 7.0, 0.0);
        assert!(!fragment.advance(&maze, &mut targets, &mut hits));
        assert_eq!(
            hits,
            [
                Hit {
                    owner: 0,
                    victim: 0
                },
                Hit {
                    owner: 0,
                    victim: 1
                }
            ]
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
                assert_eq!(view.angle_deg, 0.0);
                let heading = view.velocity.y.atan2(view.velocity.x).to_degrees() + 90.0;
                assert!((84.5..=95.5).contains(&heading));
                times.push(tick);
                spread.push(heading);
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
    fn gatling_round_uses_all_125_motion_frames_and_a_blocked_muzzle_still_launches() {
        let maze = corridor(8);
        let wall_edge = maze.wall_thickness() / 2.0;
        let scale = maze.scale();
        let pose = TankPose::new(Point::new(wall_edge + scale * 0.28, scale / 2.0), 270.0);
        let owner = Tank::new(0, pose, scale);
        let mut shot = Flight::fire(
            &owner,
            &maze,
            as1_weapon_direction(owner.weapon_rotation()),
            FlightMode::Gatling,
        )
        .unwrap();
        assert!(maze
            .drawn_walls()
            .hit_wall(shot.position.x, shot.position.y));
        let mut hits = Vec::new();
        for tick in 1..=125 {
            assert_eq!(shot.advance(&maze, &mut [], &mut hits), tick < 125);
            assert_eq!(shot.ticks_left, 125 - tick);
            if tick == 1 {
                assert!(shot.step.x > 0.0);
            }
        }
        assert!(hits.is_empty());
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
        let mut events = Vec::new();
        controller.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng, &mut events);
        let start = controller.flights[0].position;
        for tick in 1..=50 {
            controller.advance(
                &maze,
                &mut tanks,
                &mut rng,
                &mut hits,
                controller.frame_start(),
            );
            let view = controller.flights[0].view();
            close(
                view.position.x - start.x,
                f64::from(tick) * 4.5 * maze.scale() / 50.0,
            );
            close(view.position.y, start.y);
            assert_eq!(view.homing_active, tick == 50);
        }
        controller.advance(
            &maze,
            &mut tanks,
            &mut rng,
            &mut hits,
            controller.frame_start(),
        );
        let view = controller.flights[0].view();
        assert_ne!(view.velocity.y, 0.0);
        assert!(view.velocity.x.hypot(view.velocity.y) <= 4.5 * maze.scale() / 50.0 + 1e-12);
        controller.flights[0].ticks_left = 1;
        controller.advance(
            &maze,
            &mut tanks,
            &mut rng,
            &mut hits,
            controller.frame_start(),
        );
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
        assert_eq!(
            homing_target(&maze, &tanks, 0, start).map(|(_, p)| p),
            maze.cell_center(b)
        );
        tanks[0].alive = false;
        assert_eq!(homing_target(&maze, &tanks, 0, start), None);
        let maze = corridor(4);
        let mut tanks = [
            tank(&maze, 0, Cell::new(1, 0), 0.0, WeaponKind::Homing),
            tank(&maze, 1, Cell::new(3, 0), 0.0, WeaponKind::Bullet),
        ];
        let middle = maze.cell_center(Cell::new(2, 0)).unwrap();
        assert_eq!(
            homing_target(&maze, &tanks, 0, middle).map(|(_, p)| p),
            maze.cell_center(Cell::new(3, 0))
        );
        tanks[1].alive = false;
        assert_eq!(
            homing_target(&maze, &tanks, 0, middle).map(|(_, p)| p),
            maze.cell_center(Cell::new(1, 0))
        );
    }

    #[test]
    fn homing_prioritizes_last_equal_enemy_and_coasts_after_losing_targets() {
        let maze = corridor(7);
        let mut tanks = [
            tank(&maze, 0, Cell::new(0, 0), 90.0, WeaponKind::Homing),
            tank(&maze, 1, Cell::new(2, 0), 90.0, WeaponKind::Bullet),
            tank(&maze, 2, Cell::new(4, 0), 90.0, WeaponKind::Bullet),
        ];
        let middle = maze.cell_center(Cell::new(3, 0)).unwrap();
        assert_eq!(
            homing_target(&maze, &tanks, 0, middle),
            maze.cell_center(Cell::new(4, 0)).map(|p| (2, p))
        );
        let mut missile = Flight {
            owner: 0,
            position: middle,
            step: Point::new(0.1, 0.0),
            ticks_left: 10,
            deadly: 0,
            mode: FlightMode::Homing(HomingPhase::Seeking(None)),
            homing_cache: None,
            from_mine: TransientFlag(false),
        };
        tanks.iter_mut().for_each(|tank| tank.alive = false);
        let mut hits = Vec::new();
        assert!(missile.advance(&maze, &mut tanks, &mut hits));
        assert_eq!(missile.position, middle);
        assert!(!missile.view().homing_active);
        tanks[2].alive = true;
        assert!(missile.advance(&maze, &mut tanks, &mut hits));
        close(missile.position.x, middle.x + 0.5);
        assert_eq!(missile.step, Point::new(0.1, 0.0));
        assert!(!missile.view().homing_active);
    }

    #[test]
    fn homing_can_bounce_and_hit_its_owner_during_blind_flight() {
        let maze = corridor(4);
        let wall_edge = maze.wall_thickness() / 2.0;
        let scale = maze.scale();
        let pose = TankPose::new(Point::new(wall_edge + scale * 0.28, scale / 2.0), 270.0);
        let mut tanks = [Tank::new(0, pose, scale)];
        tanks[0].set_weapon(WeaponKind::Homing);
        let mut weapons = SpecialWeapons::new(1);
        let mut rng = SplitMix64::new(0);
        let mut events = Vec::new();
        weapons.handle_trigger(&mut tanks[0], &maze, true, true, &mut rng, &mut events);
        let mut hits = Vec::new();
        let frame = weapons.frame_start();
        weapons.advance(&maze, &mut tanks, &mut rng, &mut hits, frame);
        assert!(weapons.flights.is_empty());
        assert_eq!(
            hits,
            [Hit {
                owner: 0,
                victim: 0
            }]
        );
        assert_eq!(tanks[0].weapon(), WeaponKind::Bullet);
    }

    #[test]
    fn laser_aimer_cache_matches_uncached_across_idle_turn_and_dynamic_target() {
        let maze = corridor(6);
        let center = maze.cell_center(Cell::new(1, 0)).unwrap();
        let mut shooter = Tank::new(0, TankPose::new(center, 90.0), maze.scale());
        shooter.set_weapon(WeaponKind::Laser);
        let mut special = SpecialWeapons::new(2);

        // 静止复用墙体缓存
        special.sample_aimers(&maze, std::slice::from_ref(&shooter));
        let expected_idle = aimer(&shooter, &maze, std::slice::from_ref(&shooter));
        assert_eq!(special.aimers.first().cloned(), expected_idle);
        special.sample_aimers(&maze, std::slice::from_ref(&shooter));
        assert_eq!(special.aimers.first().cloned(), expected_idle);

        // 持有者静止不动但敌车驶入瞄准线时，实时截断且不返回过时长度
        let target = tank(&maze, 1, Cell::new(3, 0), 270.0, WeaponKind::Bullet);
        let pair = [shooter.clone(), target.clone()];
        special.sample_aimers(&maze, &pair);
        let expected_clipped = aimer(&shooter, &maze, &pair);
        assert_eq!(special.aimers.first().cloned(), expected_clipped);
        assert!(
            special.aimers[0].points.last().unwrap().x < expected_idle.unwrap().points.last().unwrap().x
        );

        // 转向后自动刷新墙体缓存
        let mut turned = Tank::new(0, TankPose::new(center, 35.0), maze.scale());
        turned.set_weapon(WeaponKind::Laser);
        special.sample_aimers(&maze, std::slice::from_ref(&turned));
        assert_eq!(
            special.aimers.first().cloned(),
            aimer(&turned, &maze, std::slice::from_ref(&turned))
        );
    }

    #[test]
    fn homing_distance_field_cache_matches_uncached_across_cell_transitions() {
        let maze = corridor(5);
        let t0 = Tank::new(
            0,
            TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
            maze.scale(),
        );
        let t1 = Tank::new(
            1,
            TankPose::new(maze.cell_center(Cell::new(4, 0)).unwrap(), 270.0),
            maze.scale(),
        );
        let tanks = [t0, t1];
        let mut cache = None;
        for col in 0..4 {
            let center = maze.cell_center(Cell::new(col, 0)).unwrap();
            for dx in [-2.0, 0.0, 2.0] {
                let pos = Point::new(center.x + dx, center.y);
                let cached = homing_target_cached(&maze, &tanks, 0, pos, None, &mut cache);
                let fresh = homing_target(&maze, &tanks, 0, pos);
                assert_eq!(cached, fresh);
            }
        }
        assert!(cache.is_some());
    }
}
