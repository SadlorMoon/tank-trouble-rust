use tank_core::equipment::{ELTORORUNTIME, ELTOROSPEED};
use tank_core::math::{direction_from_angle_deg, squared_distance_to_line};
use tank_core::tank::{FORWARD_SPEED, REVERSE_SPEED};
use tank_core::{
    Cell, EquipmentSnapshot, Maze, Point, ProjectileKind, RenderSnapshot, TankInput, TankSnapshot,
    ToroPhase,
};

use crate::motion::{clear, delta, distance, offset, Motion, MANEUVERS};
use crate::trajectory::{trace_threat, FlightLine, DODGE_TICKS, FRAG_RANGE};

#[derive(Default)]
pub(crate) struct Threats {
    flights: Vec<FlightLine>,
    beams: Vec<(Point, Point)>,
    blasts: Vec<(Point, f64)>,
}

impl Threats {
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
        for aimer in snapshot
            .aimers()
            .iter()
            .filter(|aimer| aimer.owner != tank.id)
        {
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
                    threats.beams.push((from, to));
                }
            }
        }
        for mine in snapshot.mines() {
            let radius = if mine.armed {
                FRAG_RANGE * maze.scale()
            } else {
                maze.scale() * 0.7
            };
            if mine.deadly_delay <= 4 && distance(center, mine.position) < radius {
                threats.blasts.push((mine.position, radius));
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
        if self.flights.is_empty() && self.beams.is_empty() {
            return None;
        }
        let idle = TankInput::default();
        let standing = self.risk(maze, tank, motion, idle, 0);
        let driving = self.risk(maze, tank, motion, intended, 5);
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
                let risk = self.risk(maze, tank, motion, input, steering);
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
        for tick in 0..DODGE_TICKS {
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
            for line in &self.flights {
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
                let closest =
                    squared_distance_to_line(relative(from), relative(to), Point::new(0.0, 0.0));
                if closest < radius * radius {
                    risk.danger += (1.0 - closest.sqrt() / radius) * time_weight;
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
