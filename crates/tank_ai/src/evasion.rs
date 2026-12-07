use std::cmp::Ordering;

use tank_core::bullet::{BULLET_SPEED, BULLET_SUBSTEPS};
use tank_core::equipment::{ELTORORUNTIME, ELTOROSPEED};
use tank_core::math::{direction_from_angle_deg, squared_distance_to_line};
use tank_core::special::{
    FRAGHITCHECKINTERVALS, FRAGSPEED, GATLINGHITCHECKINTERVALS, GATLINGSPEED,
};
use tank_core::tank::{FORWARD_SPEED, REVERSE_SPEED};
use tank_core::{
    Cell, EquipmentSnapshot, Maze, MineSnapshot, Point, ProjectileKind, RenderSnapshot, TankId,
    TankInput, TankPose, TankSnapshot, ToroPhase, WallHitQuery,
};

use crate::motion::{clear, delta, distance, dot, offset, AngleLut, Motion, ProbeWalls, MANEUVERS};
use crate::navigation::Navigation;
use crate::trajectory::{trace_threat, FlightLine, DODGE_TICKS, FRAG_RANGE};

#[derive(Clone, Copy)]
pub(crate) enum Dodge {
    Flight {
        source: Cell,
        closest: Point,
        velocity: Point,
        time: f64,
        gap: f64,
        max_time: f64,
        max_gap: f64,
    },
    Frag(Cell),
    Laser(Cell),
}

pub(crate) fn laika_dodge(
    maze: &Maze,
    walls: &ProbeWalls,
    navigation: &mut Navigation,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    start: Cell,
) -> Option<Dodge> {
    let bullets = snapshot
        .bullets()
        .iter()
        .rev()
        .filter(|p| !snapshot.is_friendly_fire_immune(p.owner, tank.id))
        .map(|p| (p.position, p.velocity));
    if let Some(dodge) = dodge_flights(
        maze,
        walls,
        navigation,
        tank,
        start,
        bullets,
        75.0,
        4.0,
        BULLET_SPEED,
        BULLET_SUBSTEPS,
        true,
    ) {
        return Some(dodge);
    }
    if let Some((cell, _)) = snapshot
        .projectiles()
        .iter()
        .rev()
        .filter_map(|p| {
            if p.kind != ProjectileKind::FragBomb
                || snapshot.is_friendly_fire_immune(p.owner, tank.id)
            {
                return None;
            }
            let cell = maze.cell_at(p.position)?;
            let range = navigation.distance(start, cell)?;
            (range < 5.0).then_some((cell, range))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        return Some(Dodge::Frag(cell));
    }
    let fragments = snapshot
        .projectiles()
        .iter()
        .rev()
        .filter(|p| {
            p.kind == ProjectileKind::Fragment
                && p.opacity == 1.0
                && !snapshot.is_friendly_fire_immune(p.owner, tank.id)
        })
        .map(|p| (p.position, p.velocity));
    if let Some(dodge) = dodge_flights(
        maze,
        walls,
        navigation,
        tank,
        start,
        fragments,
        50.0,
        3.0,
        FRAGSPEED + 4.0,
        FRAGHITCHECKINTERVALS,
        false,
    ) {
        return Some(dodge);
    }
    let gatling = snapshot
        .projectiles()
        .iter()
        .rev()
        .filter(|p| {
            p.kind == ProjectileKind::Gatling
                && p.opacity == 1.0
                && !snapshot.is_friendly_fire_immune(p.owner, tank.id)
        })
        .map(|p| (p.position, p.velocity));
    if let Some(dodge) = dodge_flights(
        maze,
        walls,
        navigation,
        tank,
        start,
        gatling,
        75.0,
        3.0,
        GATLINGSPEED,
        GATLINGHITCHECKINTERVALS,
        true,
    ) {
        return Some(dodge);
    }
    let mut closest = 2.0;
    let mut dodge = None;
    for aimer in snapshot
        .aimers()
        .iter()
        .filter(|a| a.owner != tank.id && !snapshot.is_friendly_fire_immune(a.owner, tank.id))
    {
        let Some(owner) = snapshot
            .tanks()
            .iter()
            .find(|owner| owner.id == aimer.owner && owner.alive)
        else {
            continue;
        };
        let Some(source) = maze.cell_at(owner.pose.position) else {
            continue;
        };
        let (Some(&first), Some(&end)) = (aimer.points.first(), aimer.points.last()) else {
            continue;
        };
        let path_hits_tank = aimer
            .points
            .windows(2)
            .any(|p| tank.hit_fraction_at(tank.pose, p[0], p[1]).is_some());
        if path_hits_tank {
            return Some(Dodge::Laser(source));
        }
        let Some(end_range) = maze
            .cell_at(end)
            .and_then(|cell| navigation.distance(start, cell))
            .filter(|&range| range <= closest)
        else {
            continue;
        };
        let segment = aimer
            .reflection
            .and_then(|i| aimer.points.get(i).copied())
            .unwrap_or(first);
        let direction = delta(end, segment);
        let length = tank_core::det_math::hypot(direction.x, direction.y);
        if length == 0.0 {
            continue;
        }
        let unit = offset(Point::new(0.0, 0.0), direction, 1.0 / length);
        let bounce = first_bounce(
            walls,
            end,
            offset(
                Point::new(0.0, 0.0),
                unit,
                maze.scale() * 2.0 / (50.0 * 7.0),
            ),
            7,
        );
        let range = if let Some((point, _, _)) = bounce {
            let dir = delta(point, end);
            let t = projection(tank.pose.position, end, dir);
            if !(0.0 < t && t < 1.0) {
                continue;
            }
            let Some(range) = maze
                .cell_at(offset(end, dir, t))
                .and_then(|cell| navigation.distance(start, cell))
            else {
                continue;
            };
            range
        } else {
            end_range
        };
        if range <= closest {
            closest = range;
            dodge = Some(Dodge::Laser(source));
        }
    }
    dodge
}

#[allow(clippy::too_many_arguments)]
fn dodge_flights(
    maze: &Maze,
    walls: &ProbeWalls,
    navigation: &mut Navigation,
    tank: &TankSnapshot,
    start: Cell,
    shots: impl Iterator<Item = (Point, Point)>,
    max_time: f64,
    gap_cells: f64,
    speed: f64,
    substeps: usize,
    bounce: bool,
) -> Option<Dodge> {
    let max_range = max_time * speed / 50.0;
    let max_gap = gap_cells * maze.scale();
    let mut best_gap = max_gap;
    let mut best = None;
    for (origin, velocity) in shots {
        let Some(source) = maze.cell_at(origin) else {
            continue;
        };
        if !navigation
            .distance(start, source)
            .map_or(false, |range| range <= max_range)
        {
            continue;
        }
        let mut consider = |point, velocity, earliest: f64, elapsed, from_next| {
            let time = projection(tank.pose.position, point, velocity);
            if !(earliest < time && time + elapsed < max_time) {
                return;
            }
            let closest = offset(point, velocity, time);
            let gap = distance(closest, tank.pose.position);
            let check_from = if from_next {
                offset(point, velocity, 1.0)
            } else {
                point
            };
            if gap < best_gap
                && sampled_clear(walls, closest, tank.pose.position)
                && sampled_clear(walls, closest, check_from)
            {
                best_gap = gap;
                best = Some(Dodge::Flight {
                    source,
                    closest,
                    velocity,
                    time: time + elapsed,
                    gap,
                    max_time,
                    max_gap,
                });
            }
        };
        consider(origin, velocity, -1.0, 0.0, true);
        if best_gap > maze.scale() / 4.0 && bounce {
            let step = offset(Point::new(0.0, 0.0), velocity, 1.0 / substeps as f64);
            if let Some((point, reflected, elapsed)) = first_bounce(walls, origin, step, substeps) {
                // The reflected ray starts one substep beyond the last clear point.
                let velocity = offset(Point::new(0.0, 0.0), reflected, substeps as f64);
                let time = projection(tank.pose.position, point, velocity);
                let closest = offset(point, velocity, time);
                let gap = distance(closest, tank.pose.position);
                if time > 0.0
                    && time + elapsed < max_time
                    && gap < best_gap
                    && sampled_clear(walls, closest, tank.pose.position)
                    && sampled_clear(walls, point, closest)
                {
                    best_gap = gap;
                    best = Some(Dodge::Flight {
                        source,
                        closest,
                        velocity,
                        time: time + elapsed,
                        gap,
                        max_time,
                        max_gap,
                    });
                }
            }
        }
    }
    best
}

fn projection(position: Point, origin: Point, velocity: Point) -> f64 {
    let relative = delta(position, origin);
    (relative.x * velocity.x + relative.y * velocity.y)
        / (velocity.x * velocity.x + velocity.y * velocity.y)
}

pub(crate) fn sampled_clear(walls: &ProbeWalls, from: Point, to: Point) -> bool {
    let range = distance(from, to);
    let direction = delta(to, from);
    !(1..=range.ceil() as usize).any(|i| {
        let p = offset(from, direction, i as f64 / range);
        walls.hit_wall(p.x, p.y)
    })
}

fn first_bounce(
    walls: &ProbeWalls,
    mut point: Point,
    mut step: Point,
    substeps: usize,
) -> Option<(Point, Point, f64)> {
    for i in 0..12 * substeps {
        let old = point;
        if advance_sample(walls, &mut point, &mut step) {
            return Some((point, delta(point, old), (i / substeps) as f64));
        }
    }
    None
}

pub(crate) fn advance_sample(walls: &ProbeWalls, point: &mut Point, velocity: &mut Point) -> bool {
    let next = offset(*point, *velocity, 1.0);
    if !walls.hit_wall(next.x, next.y) {
        *point = next;
        return false;
    }
    let x_blocked = walls.hit_wall(point.x - velocity.x, point.y + velocity.y);
    let y_blocked = walls.hit_wall(point.x + velocity.x, point.y - velocity.y);
    if !x_blocked || y_blocked {
        velocity.x = -velocity.x;
    }
    if x_blocked || !y_blocked {
        velocity.y = -velocity.y;
    }
    *point = offset(*point, *velocity, 1.0);
    true
}

const SELF_DODGE_TICKS: usize = 10;

#[derive(Clone, Copy)]
struct FlightEntry {
    line: FlightLine,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

#[derive(Clone, Copy)]
struct BeamEntry {
    from: Point,
    to: Point,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

#[derive(Clone)]
enum ShieldCovered {
    Small(u64),
    Large(Vec<bool>),
}

impl ShieldCovered {
    #[inline]
    fn new(len: usize) -> Self {
        if len <= 64 {
            Self::Small(0)
        } else {
            Self::Large(vec![false; len])
        }
    }

    #[inline]
    fn is_blocked(&self, index: usize) -> bool {
        match self {
            Self::Small(mask) => (*mask & (1u64 << index)) != 0,
            Self::Large(bits) => bits[index],
        }
    }

    #[inline]
    fn mark_blocked(&mut self, index: usize) {
        match self {
            Self::Small(mask) => *mask |= 1u64 << index,
            Self::Large(bits) => bits[index] = true,
        }
    }
}

#[derive(Clone)]
struct RiskState {
    pose: TankPose,
    risk: Risk,
    coast_blocked: bool,
    covered: Option<(usize, ShieldCovered)>,
}

#[derive(Clone, Copy)]
struct TracedSource {
    origin: Point,
    speed: f64,
    owner: TankId,
    skip_owner: Option<TankId>,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RememberedMine {
    pub owner: TankId,
    pub position: Point,
    pub trigger_radius: f64,
    pub last_seen_tick: u64,
}

/// Shared per-tick trajectory cache for all live projectiles.
/// Multiple `LaikaBot` instances read this cache and filter by their own reach,
/// guaranteeing bit-identical decisions to independent per-bot tracing.
#[derive(Default)]
pub struct WorldThreats {
    sources: Vec<TracedSource>,
    flights: Vec<FlightLine>,
}

impl WorldThreats {
    pub fn new() -> Self {
        Self::default()
    }

    /// Analyze all active projectiles in `snapshot` over `maze` once for the tick.
    pub fn analyze(maze: &Maze, snapshot: &RenderSnapshot) -> Self {
        let mut world = Self::default();
        world.update(maze, snapshot);
        world
    }

    /// Alias for [`WorldThreats::analyze`].
    pub fn from_snapshot(maze: &Maze, snapshot: &RenderSnapshot) -> Self {
        Self::analyze(maze, snapshot)
    }

    /// Reuse internal buffers and trace all live projectile flights for `snapshot`.
    pub fn update(&mut self, maze: &Maze, snapshot: &RenderSnapshot) {
        self.sources.clear();
        self.flights.clear();
        for bullet in snapshot.bullets() {
            let speed = tank_core::det_math::hypot(bullet.velocity.x, bullet.velocity.y);
            if speed <= 0.0 {
                continue;
            }
            let start = self.flights.len();
            trace_threat(
                maze,
                bullet.position,
                bullet.velocity,
                None,
                &mut self.flights,
            );
            let end = self.flights.len();
            if end > start {
                self.sources.push(TracedSource {
                    origin: bullet.position,
                    speed,
                    owner: bullet.owner,
                    skip_owner: None,
                    start,
                    end,
                });
            }
        }
        for projectile in snapshot.projectiles() {
            if projectile.kind == ProjectileKind::Fragment && projectile.opacity < 1.0 {
                continue;
            }
            let speed = tank_core::det_math::hypot(projectile.velocity.x, projectile.velocity.y);
            if speed <= 0.0 {
                continue;
            }
            let start = self.flights.len();
            trace_threat(
                maze,
                projectile.position,
                projectile.velocity,
                Some(projectile.kind),
                &mut self.flights,
            );
            let end = self.flights.len();
            if end > start {
                let skip_owner =
                    (projectile.kind == ProjectileKind::RcMissile).then_some(projectile.owner);
                self.sources.push(TracedSource {
                    origin: projectile.position,
                    speed,
                    owner: projectile.owner,
                    skip_owner,
                    start,
                    end,
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DodgeReason {
    Bullets,
    Laser,
    Beam,
    Mine,
    Homing,
    Blast,
}

impl DodgeReason {
    pub(crate) const fn thought(self) -> &'static str {
        match self {
            Self::Bullets => "闪避来袭弹幕",
            Self::Laser => "闪避激光瞄准",
            Self::Beam => "躲避死光/冲锋",
            Self::Mine => "绕开潜伏地雷",
            Self::Homing => "绕角甩开追踪弹",
            Self::Blast => "远离破片爆区",
        }
    }
}

#[derive(Default)]
pub(crate) struct Threats {
    flights: Vec<FlightLine>,
    flight_entries: Vec<FlightEntry>,
    beams: Vec<BeamEntry>,
    blasts: Vec<(Point, f64, DodgeReason)>,
    mines: Vec<MineSnapshot>,
    has_laser_beam: bool,
    has_heavy_beam: bool,
    shield: Option<(f64, usize)>,
    max_threat_tick: usize,
}

impl Threats {
    #[inline]
    fn push_beam(&mut self, from: Point, to: Point) {
        self.beams.push(BeamEntry {
            from,
            to,
            min_x: from.x.min(to.x),
            max_x: from.x.max(to.x),
            min_y: from.y.min(to.y),
            max_y: from.y.max(to.y),
        });
    }

    fn finalize(&mut self) {
        self.flight_entries.clear();
        self.flight_entries.reserve(self.flights.len());
        let mut max_tick = 0usize;
        for &line in &self.flights {
            self.flight_entries.push(FlightEntry {
                line,
                min_x: line.from.x.min(line.to.x),
                max_x: line.from.x.max(line.to.x),
                min_y: line.from.y.min(line.to.y),
                max_y: line.from.y.max(line.to.y),
            });
            if line.end >= 0.0 {
                max_tick = max_tick.max(line.end.floor() as usize + 1);
            }
        }
        if !self.beams.is_empty() {
            max_tick = max_tick.max(12);
        }
        if !self.mines.is_empty() {
            max_tick = usize::MAX;
        }
        self.max_threat_tick = max_tick;
    }

    pub(crate) fn extended_hazards(snapshot: &RenderSnapshot) -> bool {
        !snapshot.mines().is_empty()
            || !snapshot.death_rays().is_empty()
            || snapshot.equipment().iter().any(|equipment| {
                matches!(equipment,
                EquipmentSnapshot::ElToro { phase, .. } if *phase != ToroPhase::Ready)
            })
            || snapshot.projectiles().iter().any(|shot| {
                matches!(
                    shot.kind,
                    ProjectileKind::Homing | ProjectileKind::RcMissile
                )
            })
    }

    pub(crate) fn observe_opt_world(
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        world: Option<&WorldThreats>,
        remembered_mines: &[RememberedMine],
    ) -> Self {
        let mut threats = Self::default();
        let center = tank.pose.position;
        let reach = maze.scale() * (FORWARD_SPEED / 50.0 * DODGE_TICKS as f64 + 0.4);
        let reach_sq = reach * reach;
        if let Some(world) = world {
            for src in &world.sources {
                if src.skip_owner == Some(tank.id)
                    || snapshot.is_friendly_fire_immune(src.owner, tank.id)
                {
                    continue;
                }
                if distance(center, src.origin) <= reach + src.speed * DODGE_TICKS as f64 {
                    for &line in &world.flights[src.start..src.end] {
                        if squared_distance_to_line(line.from, line.to, center) <= reach_sq {
                            threats.flights.push(line);
                        }
                    }
                }
            }
            for projectile in snapshot.projectiles() {
                if snapshot.is_friendly_fire_immune(projectile.owner, tank.id) {
                    continue;
                }
                if projectile.kind == ProjectileKind::FragBomb
                    && distance(center, projectile.position) < (FRAG_RANGE + 0.5) * maze.scale()
                {
                    threats.blasts.push((
                        projectile.position,
                        FRAG_RANGE * maze.scale(),
                        DodgeReason::Blast,
                    ));
                }
                if projectile.kind == ProjectileKind::Homing
                    && (projectile.homing_target == Some(tank.id) || projectile.homing_active)
                    && distance(center, projectile.position) < 3.2 * maze.scale()
                {
                    threats.blasts.push((
                        projectile.position,
                        2.6 * maze.scale(),
                        DodgeReason::Homing,
                    ));
                }
            }
        } else {
            let mut trace = |position, velocity: Point, kind| {
                let speed = tank_core::det_math::hypot(velocity.x, velocity.y);
                if speed > 0.0 && distance(center, position) <= reach + speed * DODGE_TICKS as f64 {
                    trace_threat(maze, position, velocity, kind, &mut threats.flights);
                }
            };
            for bullet in snapshot.bullets() {
                if snapshot.is_friendly_fire_immune(bullet.owner, tank.id) {
                    continue;
                }
                trace(bullet.position, bullet.velocity, None);
            }
            for projectile in snapshot.projectiles() {
                if projectile.kind == ProjectileKind::Fragment && projectile.opacity < 1.0 {
                    continue;
                }
                if projectile.kind == ProjectileKind::RcMissile && projectile.owner == tank.id {
                    continue;
                }
                if snapshot.is_friendly_fire_immune(projectile.owner, tank.id) {
                    continue;
                }
                if projectile.kind == ProjectileKind::FragBomb
                    && distance(center, projectile.position) < (FRAG_RANGE + 0.5) * maze.scale()
                {
                    threats.blasts.push((
                        projectile.position,
                        FRAG_RANGE * maze.scale(),
                        DodgeReason::Blast,
                    ));
                }
                if projectile.kind == ProjectileKind::Homing
                    && (projectile.homing_target == Some(tank.id) || projectile.homing_active)
                    && distance(center, projectile.position) < 3.2 * maze.scale()
                {
                    threats.blasts.push((
                        projectile.position,
                        2.6 * maze.scale(),
                        DodgeReason::Homing,
                    ));
                }
                trace(
                    projectile.position,
                    projectile.velocity,
                    Some(projectile.kind),
                );
            }
            threats
                .flights
                .retain(|line| squared_distance_to_line(line.from, line.to, center) <= reach_sq);
        }
        for aimer in snapshot.aimers().iter().filter(|aimer| {
            aimer.owner != tank.id && !snapshot.is_friendly_fire_immune(aimer.owner, tank.id)
        }) {
            let (Some(&start), Some(&end)) = (aimer.points.first(), aimer.points.last()) else {
                continue;
            };
            let reflection = aimer.reflection.and_then(|i| aimer.points.get(i).copied());
            for (from, to) in reflection
                .map(|p| (p, end))
                .into_iter()
                .chain(std::iter::once((start, reflection.unwrap_or(end))))
            {
                if squared_distance_to_line(from, to, center) <= reach_sq {
                    let nearest = closest_point_on_segment(from, to, center);
                    // 隔着实墙的激光瞄准线打不到本车，不能触发无意义规避导致双方隔墙互锁。
                    if clear(maze, nearest, center) {
                        threats.push_beam(from, to);
                        threats.has_laser_beam = true;
                    }
                }
            }
        }
        for mine in snapshot.mines() {
            let friendly_mine = snapshot.is_friendly_fire_immune(mine.owner, tank.id);
            // Avoid stepping onto unarmed teammate mines (would trigger & waste them),
            // but once armed, teammate mine fragments are friendly-fire immune.
            if friendly_mine && mine.armed {
                continue;
            }
            if distance(center, mine.position) <= reach + FRAG_RANGE * maze.scale() {
                threats.mines.push(*mine);
            }
            if mine.armed
                && !friendly_mine
                && distance(center, mine.position) < FRAG_RANGE * maze.scale()
            {
                threats.blasts.push((
                    mine.position,
                    FRAG_RANGE * maze.scale(),
                    DodgeReason::Mine,
                ));
            }
        }
        // Fair zero-cheat memory of previously observed mines that have since cloaked.
        for mem in remembered_mines {
            let already_visible = snapshot
                .mines()
                .iter()
                .any(|m| distance(m.position, mem.position) < maze.scale() * 0.25);
            if already_visible {
                continue;
            }
            if distance(center, mem.position) <= reach + FRAG_RANGE * maze.scale() {
                threats.mines.push(MineSnapshot {
                    owner: mem.owner,
                    position: mem.position,
                    angle_deg: 0.0,
                    opacity: 0.0,
                    armed: false,
                    settled: true,
                    deadly_delay: 0,
                    detonation_left: None,
                    trigger_radius: mem.trigger_radius,
                });
            }
        }
        for ray in snapshot
            .death_rays()
            .iter()
            .filter(|ray| ray.owner != tank.id && !snapshot.is_friendly_fire_immune(ray.owner, tank.id))
        {
            if let Some(shooter) = snapshot.tanks().iter().find(|other| other.id == ray.owner) {
                let angle = direction_from_angle_deg(shooter.pose.angle_deg);
                if ray.points.is_empty() {
                    let end = offset(ray.origin, angle, maze.scale() * 10.0);
                    threats.push_beam(ray.origin, end);
                    threats.has_heavy_beam = true;
                } else {
                    for pair in ray.points.windows(2) {
                        if squared_distance_to_line(pair[0], pair[1], center) <= reach_sq {
                            threats.push_beam(pair[0], pair[1]);
                            threats.has_heavy_beam = true;
                        }
                    }
                }
            }
        }
        for equipment in snapshot.equipment() {
            if let EquipmentSnapshot::Shield {
                owner,
                radius,
                impacts_left,
                ..
            } = *equipment
            {
                if owner == tank.id && impacts_left > 0 {
                    // Only credit the circle if it covers the exposed turret and hull.
                    let hull = tank
                        .turret
                        .iter()
                        .chain(&tank.hull)
                        .map(|&p| distance(p, center))
                        .fold(0.0, f64::max);
                    if radius > hull + maze.scale() * 0.025 {
                        threats.shield = Some((radius, impacts_left));
                    }
                }
            }
            let EquipmentSnapshot::ElToro { owner, phase, .. } = *equipment else {
                continue;
            };
            if owner == tank.id
                || phase == ToroPhase::Ready
                || snapshot.is_friendly_fire_immune(owner, tank.id)
            {
                continue;
            }
            if let Some(other) = snapshot.tanks().iter().find(|other| other.id == owner) {
                let from = other.pose.position;
                let end = offset(
                    from,
                    direction_from_angle_deg(other.pose.angle_deg),
                    maze.scale() * f64::from(ELTORORUNTIME) * ELTOROSPEED / 50.0,
                );
                if squared_distance_to_line(from, end, center) <= reach_sq
                    && clear(maze, from, center)
                {
                    threats.push_beam(from, end);
                    threats.has_heavy_beam = true;
                }
            }
        }
        threats.finalize();
        threats
    }

    pub(crate) fn safe_while_still(
        &self,
        maze: &Maze,
        tank: &TankSnapshot,
        horizon: usize,
    ) -> bool {
        let center = tank.pose.position;
        let radius = maze.scale() * 0.31;
        let radius_sq = radius * radius;
        self.beams
            .iter()
            .all(|beam| squared_distance_to_line(beam.from, beam.to, center) > radius_sq)
            && self.flights.iter().all(|line| {
                let end = line.end.min(horizon as f64);
                end <= line.start
                    || squared_distance_to_line(
                        line.from,
                        offset(
                            line.from,
                            delta(line.to, line.from),
                            (end - line.start) / (line.end - line.start),
                        ),
                        center,
                    ) > radius_sq
            })
            && self.mines.iter().all(|mine| {
                !mine.armed || !super::trajectory::blast_reaches(maze, mine.position, center)
            })
    }

    pub(crate) fn dodge_own_fire(
        maze: &Maze,
        snapshot: &RenderSnapshot,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        intended: TankInput,
        previous: Option<TankInput>,
    ) -> Option<TankInput> {
        let mut threats = Self::default();
        let center = tank.pose.position;
        let radius = maze.scale() * (FORWARD_SPEED / 50.0 * SELF_DODGE_TICKS as f64 + 0.4);
        let mut trace = |position, velocity: Point, kind| {
            if distance(center, position)
                <= radius + tank_core::det_math::hypot(velocity.x, velocity.y) * SELF_DODGE_TICKS as f64
            {
                trace_threat(maze, position, velocity, kind, &mut threats.flights);
            }
        };
        for bullet in snapshot.bullets().iter().filter(|p| p.owner == tank.id) {
            trace(bullet.position, bullet.velocity, None);
        }
        for p in snapshot
            .projectiles()
            .iter()
            .filter(|p| p.owner == tank.id && p.opacity == 1.0)
        {
            trace(p.position, p.velocity, Some(p.kind));
        }
        if threats.flights.is_empty() {
            return None;
        }
        threats.finalize();
        let mut lut = AngleLut::new(tank.pose.angle_deg);
        if threats
            .risk(maze, tank, motion, &mut lut, intended, 5, SELF_DODGE_TICKS)
            .danger
            == 0.0
        {
            return None;
        }
        threats.dodge_trajectories_with_lut(maze, tank, motion, &mut lut, intended, previous)
    }

    pub(crate) fn nearby_blast(&self, maze: &Maze, center: Point) -> Option<(Cell, DodgeReason)> {
        self.blasts
            .iter()
            .filter_map(|&(p, radius, reason)| {
                (distance(p, center) < radius && clear(maze, p, center)).then_some((p, reason))
            })
            .min_by(|&(a, _), &(b, _)| distance(a, center).total_cmp(&distance(b, center)))
            .and_then(|(p, reason)| maze.cell_at(p).map(|c| (c, reason)))
    }

    pub(crate) fn primary_dodge_reason(&self, position: Point, scale: f64) -> DodgeReason {
        if self.has_heavy_beam {
            return DodgeReason::Beam;
        }
        if self.has_laser_beam {
            return DodgeReason::Laser;
        }
        let near_mine = self
            .mines
            .iter()
            .any(|m| distance(m.position, position) < (m.trigger_radius + scale * 1.1));
        if near_mine && self.flight_entries.is_empty() {
            return DodgeReason::Mine;
        }
        if self.flight_entries.is_empty() {
            if let Some(&(_, _, reason)) = self.blasts.first() {
                return reason;
            }
            if !self.mines.is_empty() {
                return DodgeReason::Mine;
            }
        }
        DodgeReason::Bullets
    }

    /// Compare the planned motion and several short steering and drive sequences.
    pub(crate) fn dodge_trajectories(
        &self,
        maze: &Maze,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        intended: TankInput,
        previous: Option<TankInput>,
    ) -> Option<TankInput> {
        if self.flight_entries.is_empty() && self.beams.is_empty() && self.mines.is_empty() {
            return None;
        }
        let mut lut = AngleLut::new(tank.pose.angle_deg);
        self.dodge_trajectories_with_lut(maze, tank, motion, &mut lut, intended, previous)
    }

    fn dodge_trajectories_with_lut(
        &self,
        maze: &Maze,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        lut: &mut AngleLut,
        intended: TankInput,
        previous: Option<TankInput>,
    ) -> Option<TankInput> {
        if self.flight_entries.is_empty() && self.beams.is_empty() && self.mines.is_empty() {
            return None;
        }
        let idle = TankInput::default();
        let standing = self.risk(maze, tank, motion, lut, idle, 0, DODGE_TICKS);
        let driving = self.risk(maze, tank, motion, lut, intended, 5, DODGE_TICKS);
        if standing.danger == 0.0 && driving.danger == 0.0 {
            return None;
        }

        let cont = |input: TankInput| if previous == Some(input) { 0.012 } else { 0.0 };
        let mut best_input = idle;
        let mut best_score = standing.danger + standing.blocked - cont(idle);

        let mut eval_input = |input: TankInput, precomputed_5: Option<Risk>| {
            let continuity = cont(input);
            let turning = input.left || input.right;
            if !turning {
                let risk = match precomputed_5 {
                    Some(r) => r,
                    None => {
                        let mut state = self.initial_state(tank);
                        if !self.advance_risk(
                            &mut state,
                            maze,
                            motion,
                            lut,
                            input,
                            5,
                            0,
                            DODGE_TICKS,
                            Some((best_score, continuity)),
                        ) {
                            return;
                        }
                        state.risk
                    }
                };
                let score = risk.danger + risk.blocked - continuity;
                if score.total_cmp(&best_score) == Ordering::Less {
                    best_score = score;
                    best_input = input;
                }
                return;
            }

            // Evaluate shared prefix [0..5) once, then branch for steering=5 and steering=9.
            let mut prefix = self.initial_state(tank);
            if !self.advance_risk(
                &mut prefix,
                maze,
                motion,
                lut,
                input,
                5,
                0,
                5.min(DODGE_TICKS),
                Some((best_score, continuity)),
            ) {
                return;
            }

            // Branch 1: steering = 5
            if let Some(r5) = precomputed_5 {
                let score = r5.danger + r5.blocked - continuity;
                if score.total_cmp(&best_score) == Ordering::Less {
                    best_score = score;
                    best_input = input;
                }
            } else {
                let mut state5 = prefix.clone();
                if self.advance_risk(
                    &mut state5,
                    maze,
                    motion,
                    lut,
                    input,
                    5,
                    5,
                    DODGE_TICKS,
                    Some((best_score, continuity)),
                ) {
                    let score = state5.risk.danger + state5.risk.blocked - continuity;
                    if score.total_cmp(&best_score) == Ordering::Less {
                        best_score = score;
                        best_input = input;
                    }
                }
            }

            // Branch 2: steering = 9 (uses potentially tighter best_score from Branch 1)
            let mut state9 = prefix;
            if self.advance_risk(
                &mut state9,
                maze,
                motion,
                lut,
                input,
                9,
                5,
                DODGE_TICKS,
                Some((best_score, continuity)),
            ) {
                let score = state9.risk.danger + state9.risk.blocked - continuity;
                if score.total_cmp(&best_score) == Ordering::Less {
                    best_score = score;
                    best_input = input;
                }
            }
        };

        for input in MANEUVERS {
            let pre5 = (input == intended).then_some(driving);
            eval_input(input, pre5);
        }
        eval_input(intended, Some(driving));

        Some(best_input)
    }

    #[inline]
    fn initial_state(&self, tank: &TankSnapshot) -> RiskState {
        RiskState {
            pose: tank.pose,
            risk: Risk::default(),
            coast_blocked: false,
            covered: self
                .shield
                .map(|(_, capacity)| (capacity, ShieldCovered::new(self.flight_entries.len()))),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn risk(
        &self,
        maze: &Maze,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        lut: &mut AngleLut,
        input: TankInput,
        steering: usize,
        horizon: usize,
    ) -> Risk {
        let mut state = self.initial_state(tank);
        self.advance_risk(
            &mut state, maze, motion, lut, input, steering, 0, horizon, None,
        );
        state.risk
    }

    /// Advances `state` across `[start_tick..end_tick)`.
    /// Returns `false` if pruned by `prune = Some((best_score, continuity))`.
    #[allow(clippy::too_many_arguments)]
    fn advance_risk(
        &self,
        state: &mut RiskState,
        maze: &Maze,
        motion: &Motion<'_>,
        lut: &mut AngleLut,
        input: TankInput,
        steering: usize,
        start_tick: usize,
        end_tick: usize,
        prune: Option<(f64, f64)>,
    ) -> bool {
        let move_only = TankInput {
            left: false,
            right: false,
            ..input
        };
        let scale = maze.scale();
        let radius = scale * 0.28;
        let radius_sq = radius * radius;
        let shield_radius = self.shield.map_or(0.0, |(r, _)| r);
        let shield_radius_sq = shield_radius * shield_radius;
        let flight_pad = radius.max(shield_radius);
        let stationary = input == TankInput::default();
        let stop_tick =
            end_tick.min(self.max_threat_tick.max(if stationary { 0 } else { steering }));

        for tick in start_tick..stop_tick {
            let before = state.pose.position;
            if !stationary && !state.coast_blocked {
                let command = if tick < steering { input } else { move_only };
                let (next, blocked) = motion.step_cached(state.pose, command, lut);
                if blocked && tick < steering {
                    state.risk.blocked += 0.006;
                }
                state.coast_blocked = tick >= steering && next == state.pose;
                state.pose = next;
            }
            if tick >= self.max_threat_tick {
                if let Some((best_score, continuity)) = prune {
                    if (state.risk.danger + state.risk.blocked - continuity).total_cmp(&best_score)
                        != Ordering::Less
                    {
                        return false;
                    }
                }
                continue;
            }
            let pos = state.pose.position;
            let pose_min_x = before.x.min(pos.x);
            let pose_max_x = before.x.max(pos.x);
            let pose_min_y = before.y.min(pos.y);
            let pose_max_y = before.y.max(pos.y);

            let start = tick as f64;
            let end_f = start + 1.0;
            let travel = delta(pos, before);
            let time_weight = 1.0 / (1.0 + start * 0.09);

            for (index, entry) in self.flight_entries.iter().enumerate() {
                let line = entry.line;
                let from = start.max(line.start);
                let to = end_f.min(line.end);
                if from > to {
                    continue;
                }
                if pose_max_x + flight_pad < entry.min_x
                    || pose_min_x - flight_pad > entry.max_x
                    || pose_max_y + flight_pad < entry.min_y
                    || pose_min_y - flight_pad > entry.max_y
                {
                    continue;
                }
                let line_delta = delta(line.to, line.from);
                let duration = line.end - line.start;
                let relative = |t: f64| {
                    let shell = offset(line.from, line_delta, (t - line.start) / duration);
                    delta(shell, offset(before, travel, t - start))
                };
                let incoming = relative(from);
                let outgoing = relative(to);
                let closest = squared_distance_to_line(incoming, outgoing, Point::new(0.0, 0.0));
                if entry.line.shield_blockable {
                    if let Some((remaining, blocked)) = &mut state.covered {
                        if blocked.is_blocked(index) {
                            continue;
                        }
                        if *remaining > 0
                            && tick < 8
                            && closest < shield_radius_sq
                            && dot(incoming, delta(outgoing, incoming)) < 0.0
                        {
                            *remaining -= 1;
                            blocked.mark_blocked(index);
                            continue;
                        }
                    }
                }
                if closest < radius_sq {
                    state.risk.danger += (1.0 - closest.sqrt() / radius) * time_weight;
                }
            }
            for mine in &self.mines {
                if mine.deadly_delay as usize > tick + 1 || (!mine.armed && tick >= 16) {
                    continue;
                }
                let mine_radius = if mine.armed {
                    FRAG_RANGE * scale
                } else {
                    mine.trigger_radius + scale * 0.31
                };
                let dx = mine.position.x - pos.x;
                let dy = mine.position.y - pos.y;
                if dx.abs() >= mine_radius || dy.abs() >= mine_radius {
                    continue;
                }
                let dist = tank_core::det_math::hypot(dx, dy);
                if dist < mine_radius && clear(maze, mine.position, pos) {
                    let severity = if mine.armed { 0.85 } else { 2.1 };
                    state.risk.danger += severity * (1.0 - dist / mine_radius) * time_weight;
                }
            }
            if tick < 12 {
                for beam in &self.beams {
                    if pos.x + radius < beam.min_x
                        || pos.x - radius > beam.max_x
                        || pos.y + radius < beam.min_y
                        || pos.y - radius > beam.max_y
                    {
                        continue;
                    }
                    let closest = squared_distance_to_line(beam.from, beam.to, pos);
                    if closest < radius_sq {
                        state.risk.danger += 1.5 * (1.0 - closest.sqrt() / radius) * time_weight;
                    }
                }
            }
            if let Some((best_score, continuity)) = prune {
                if (state.risk.danger + state.risk.blocked - continuity).total_cmp(&best_score)
                    != Ordering::Less
                {
                    return false;
                }
            }
        }
        true
    }
}

#[derive(Clone, Copy, Default)]
struct Risk {
    danger: f64,
    blocked: f64,
}

pub(crate) fn recover(
    maze: &Maze,
    tank: &TankSnapshot,
    motion: &Motion<'_>,
    center: Point,
    alternate: bool,
) -> TankInput {
    let mut candidates = MANEUVERS;
    if alternate {
        candidates.reverse();
    }
    let mut lut = AngleLut::new(tank.pose.angle_deg);
    let scale = maze.scale();
    candidates
        .into_iter()
        .map(|input| {
            let mut pose = tank.pose;
            let mut open_ticks = 0;
            for _ in 0..5 {
                let (next, blocked) = motion.step_cached(pose, input, &mut lut);
                open_ticks += usize::from(!blocked);
                pose = next;
            }
            let best_step = offset(
                pose.position,
                direction_from_angle_deg(pose.angle_deg),
                REVERSE_SPEED * scale / 50.0,
            );
            let score = (distance(tank.pose.position, center) - distance(pose.position, center))
                / scale
                + 0.035 * open_ticks as f64
                + 0.03 * f64::from(u8::from(clear(maze, pose.position, best_step)));
            (input, score)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(TankInput::default(), |(input, _)| input)
}

fn closest_point_on_segment(from: Point, to: Point, point: Point) -> Point {
    let seg = delta(to, from);
    let len_sq = seg.x * seg.x + seg.y * seg.y;
    if len_sq <= f64::EPSILON {
        return from;
    }
    let rel = delta(point, from);
    let t = ((rel.x * seg.x + rel.y * seg.y) / len_sq).clamp(0.0, 1.0);
    offset(from, seg, t)
}
