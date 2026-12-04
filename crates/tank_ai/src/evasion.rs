use tank_core::bullet::{BULLET_SPEED, BULLET_SUBSTEPS};
use tank_core::equipment::{ELTORORUNTIME, ELTOROSPEED};
use tank_core::math::{direction_from_angle_deg, squared_distance_to_line};
use tank_core::special::{
    FRAGHITCHECKINTERVALS, FRAGSPEED, GATLINGHITCHECKINTERVALS, GATLINGSPEED,
};
use tank_core::tank::{FORWARD_SPEED, REVERSE_SPEED};
use tank_core::{
    Cell, EquipmentSnapshot, Maze, MineSnapshot, Point, ProjectileKind, RenderSnapshot, TankInput,
    TankSnapshot, ToroPhase, WallHitQuery,
};

use crate::motion::{clear, delta, distance, dot, offset, Motion, MANEUVERS};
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
    walls: &(impl WallHitQuery + ?Sized),
    navigation: &mut Navigation,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    start: Cell,
) -> Option<Dodge> {
    let bullets = snapshot
        .bullets()
        .iter()
        .rev()
        .map(|p| (p.position, p.velocity));
    let check = |navigation: &mut Navigation, shots, time, scale, speed, substeps, bounce| {
        dodge_flights(
            maze, walls, navigation, tank, start, shots, time, scale, speed, substeps, bounce,
        )
    };
    if let Some(dodge) = check(
        navigation,
        bullets.collect::<Vec<_>>(),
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
            if p.kind != ProjectileKind::FragBomb {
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
    let shots = |kind| {
        snapshot
            .projectiles()
            .iter()
            .rev()
            .filter(move |p| p.kind == kind && p.opacity == 1.0)
            .map(|p| (p.position, p.velocity))
            .collect::<Vec<_>>()
    };
    if let Some(dodge) = check(
        navigation,
        shots(ProjectileKind::Fragment),
        50.0,
        3.0,
        FRAGSPEED + 4.0,
        FRAGHITCHECKINTERVALS,
        false,
    )
    .or_else(|| {
        check(
            navigation,
            shots(ProjectileKind::Gatling),
            75.0,
            3.0,
            GATLINGSPEED,
            GATLINGHITCHECKINTERVALS,
            true,
        )
    }) {
        return Some(dodge);
    }
    let mut closest = 2.0;
    let mut dodge = None;
    for aimer in snapshot
        .aimers()
        .iter()
        .filter(|a| a.owner != tank.id && !crate::same_team(snapshot, a.owner, tank.id))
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
        let length = direction.x.hypot(direction.y);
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
    walls: &(impl WallHitQuery + ?Sized),
    navigation: &mut Navigation,
    tank: &TankSnapshot,
    start: Cell,
    shots: Vec<(Point, Point)>,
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

pub(crate) fn sampled_clear(
    walls: &(impl WallHitQuery + ?Sized),
    from: Point,
    to: Point,
) -> bool {
    let range = distance(from, to);
    let direction = delta(to, from);
    !(1..=range.ceil() as usize).any(|i| {
        let p = offset(from, direction, i as f64 / range);
        walls.hit_wall(p.x, p.y)
    })
}

fn first_bounce(
    walls: &(impl WallHitQuery + ?Sized),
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

pub(crate) fn advance_sample(
    walls: &(impl WallHitQuery + ?Sized),
    point: &mut Point,
    velocity: &mut Point,
) -> bool {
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

#[derive(Default)]
pub(crate) struct Threats {
    flights: Vec<FlightLine>,
    beams: Vec<(Point, Point)>,
    blasts: Vec<(Point, f64)>,
    mines: Vec<MineSnapshot>,
    shield: Option<(f64, usize)>,
}

impl Threats {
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

    pub(crate) fn observe(maze: &Maze, snapshot: &RenderSnapshot, tank: &TankSnapshot) -> Self {
        let mut threats = Self::default();
        let center = tank.pose.position;
        let reach = maze.scale() * (FORWARD_SPEED / 50.0 * DODGE_TICKS as f64 + 0.4);
        let mut trace = |position, velocity: Point, kind| {
            if velocity.x.hypot(velocity.y) > 0.0
                && distance(center, position)
                    <= reach + velocity.x.hypot(velocity.y) * DODGE_TICKS as f64
            {
                trace_threat(maze, position, velocity, kind, &mut threats.flights);
            }
        };
        for bullet in snapshot.bullets() {
            trace(bullet.position, bullet.velocity, None);
        }
        for projectile in snapshot.projectiles() {
            if projectile.kind == ProjectileKind::Fragment && projectile.opacity < 1.0 {
                continue;
            }
            if projectile.kind == ProjectileKind::RcMissile && projectile.owner == tank.id {
                continue;
            }
            if projectile.kind == ProjectileKind::FragBomb
                && distance(center, projectile.position) < (FRAG_RANGE + 0.5) * maze.scale()
            {
                threats
                    .blasts
                    .push((projectile.position, FRAG_RANGE * maze.scale()));
            }
            trace(
                projectile.position,
                projectile.velocity,
                Some(projectile.kind),
            );
        }
        threats
            .flights
            .retain(|line| squared_distance_to_line(line.from, line.to, center) <= reach * reach);
        for aimer in snapshot.aimers().iter().filter(|aimer| {
            aimer.owner != tank.id && !crate::same_team(snapshot, aimer.owner, tank.id)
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
                if squared_distance_to_line(from, to, center) <= reach * reach {
                    let nearest = closest_point_on_segment(from, to, center);
                    // 隔着实墙的激光瞄准线打不到本车，不能触发无意义规避导致双方隔墙互锁。
                    if clear(maze, nearest, center) {
                        threats.beams.push((from, to));
                    }
                }
            }
        }
        for mine in snapshot.mines() {
            if distance(center, mine.position) <= reach + FRAG_RANGE * maze.scale() {
                threats.mines.push(*mine);
            }
            if mine.armed && distance(center, mine.position) < FRAG_RANGE * maze.scale() {
                threats
                    .blasts
                    .push((mine.position, FRAG_RANGE * maze.scale()));
            }
        }
        for ray in snapshot
            .death_rays()
            .iter()
            .filter(|ray| ray.owner != tank.id)
        {
            if let Some(shooter) = snapshot.tanks().iter().find(|other| other.id == ray.owner) {
                let angle = direction_from_angle_deg(shooter.pose.angle_deg);
                if ray.points.is_empty() {
                    let end = offset(ray.origin, angle, maze.scale() * 10.0);
                    threats.beams.push((ray.origin, end));
                } else {
                    threats
                        .beams
                        .extend(ray.points.windows(2).filter_map(|pair| {
                            (squared_distance_to_line(pair[0], pair[1], center) <= reach * reach)
                                .then_some((pair[0], pair[1]))
                        }));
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
            if owner == tank.id || phase == ToroPhase::Ready {
                continue;
            }
            if let Some(other) = snapshot.tanks().iter().find(|other| other.id == owner) {
                let from = other.pose.position;
                let end = offset(
                    from,
                    direction_from_angle_deg(other.pose.angle_deg),
                    maze.scale() * f64::from(ELTORORUNTIME) * ELTOROSPEED / 50.0,
                );
                if squared_distance_to_line(from, end, center) <= reach * reach
                    && clear(maze, from, center)
                {
                    threats.beams.push((from, end));
                }
            }
        }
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
        self.beams
            .iter()
            .all(|&(from, to)| squared_distance_to_line(from, to, center) > radius * radius)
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
                    ) > radius * radius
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
                <= radius + velocity.x.hypot(velocity.y) * SELF_DODGE_TICKS as f64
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
        if threats.flights.is_empty()
            || threats
                .risk(maze, tank, motion, intended, 5, SELF_DODGE_TICKS)
                .danger
                == 0.0
        {
            return None;
        }
        threats.dodge_trajectories(maze, tank, motion, intended, previous)
    }

    pub(crate) fn nearby_blast(&self, maze: &Maze, center: Point) -> Option<Cell> {
        self.blasts
            .iter()
            .filter_map(|&(p, radius)| {
                (distance(p, center) < radius && clear(maze, p, center)).then_some(p)
            })
            .min_by(|&a, &b| distance(a, center).total_cmp(&distance(b, center)))
            .and_then(|p| maze.cell_at(p))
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
        if self.flights.is_empty() && self.beams.is_empty() && self.mines.is_empty() {
            return None;
        }
        let idle = TankInput::default();
        let standing = self.risk(maze, tank, motion, idle, 0, DODGE_TICKS);
        let driving = self.risk(maze, tank, motion, intended, 5, DODGE_TICKS);
        if standing.danger == 0.0 && driving.danger == 0.0 {
            return None;
        }
        let best = std::iter::once(idle)
            .chain(MANEUVERS)
            .chain(std::iter::once(intended))
            .flat_map(|input| {
                let turning = input.left || input.right;
                [(input, 5), (input, 9)]
                    .into_iter()
                    .take(if turning { 2 } else { 1 })
            })
            .map(|(input, steering)| {
                let risk = self.risk(maze, tank, motion, input, steering, DODGE_TICKS);
                let continuity = if previous == Some(input) { 0.012 } else { 0.0 };
                (input, risk.danger + risk.blocked - continuity)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(best.0)
    }

    fn risk(
        &self,
        maze: &Maze,
        tank: &TankSnapshot,
        motion: &Motion<'_>,
        input: TankInput,
        steering: usize,
        horizon: usize,
    ) -> Risk {
        let mut risk = Risk::default();
        let mut pose = tank.pose;
        let move_only = TankInput {
            left: false,
            right: false,
            ..input
        };
        let scale = maze.scale();
        let radius = scale * 0.28;
        let stationary = input == TankInput::default();
        let mut coast_blocked = false;
        let mut covered = self
            .shield
            .map(|(_, capacity)| (capacity, vec![false; self.flights.len()]));
        for tick in 0..horizon {
            let before = pose.position;
            if !stationary && !coast_blocked {
                let command = if tick < steering { input } else { move_only };
                let (next, blocked) = motion.step(pose, command);
                if blocked && tick < steering {
                    risk.blocked += 0.006;
                }
                coast_blocked = tick >= steering && next == pose;
                pose = next;
            }
            let start = tick as f64;
            let travel = delta(pose.position, before);
            let time_weight = 1.0 / (1.0 + start * 0.09);
            for (index, line) in self.flights.iter().enumerate() {
                let from = start.max(line.start);
                let to = (start + 1.0).min(line.end);
                if from > to {
                    continue;
                }
                let relative = |t: f64| {
                    let shell = offset(
                        line.from,
                        delta(line.to, line.from),
                        (t - line.start) / (line.end - line.start),
                    );
                    delta(shell, offset(before, travel, t - start))
                };
                let incoming = relative(from);
                let outgoing = relative(to);
                let closest = squared_distance_to_line(incoming, outgoing, Point::new(0.0, 0.0));
                if let Some((remaining, blocked)) = &mut covered {
                    if blocked[index] {
                        continue;
                    }
                    let shield_radius = self.shield.map_or(0.0, |(radius, _)| radius);
                    if *remaining > 0
                        && tick < 8
                        && closest < shield_radius * shield_radius
                        && dot(incoming, delta(outgoing, incoming)) < 0.0
                    {
                        *remaining -= 1;
                        blocked[index] = true;
                        continue;
                    }
                }
                if closest < radius * radius {
                    risk.danger += (1.0 - closest.sqrt() / radius) * time_weight;
                }
            }
            for mine in &self.mines {
                if mine.deadly_delay as usize > tick + 1 || (!mine.armed && tick >= 9) {
                    continue;
                }
                let distance = distance(mine.position, pose.position);
                let radius = if mine.armed {
                    FRAG_RANGE * scale
                } else {
                    mine.trigger_radius + scale * 0.31
                };
                if distance < radius && clear(maze, mine.position, pose.position) {
                    let severity = if mine.armed { 0.85 } else { 2.1 };
                    risk.danger += severity * (1.0 - distance / radius) * time_weight;
                }
            }
            if tick < 12 {
                for &(from, to) in &self.beams {
                    let closest = squared_distance_to_line(from, to, pose.position);
                    if closest < radius * radius {
                        risk.danger += 1.5 * (1.0 - closest.sqrt() / radius) * time_weight;
                    }
                }
            }
        }
        risk
    }
}

#[derive(Default)]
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
    candidates
        .into_iter()
        .map(|input| {
            let mut pose = tank.pose;
            let mut open_ticks = 0;
            for _ in 0..5 {
                let (next, blocked) = motion.step(pose, input);
                open_ticks += usize::from(!blocked);
                pose = next;
            }
            let scale = maze.scale();
            let best_step = offset(
                pose.position,
                tank_core::math::direction_from_angle_deg(pose.angle_deg),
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
