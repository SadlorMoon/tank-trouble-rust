use tank_core::bullet::{
    BULLET_DEADLY_DELAY, BULLET_LIFETIME, BULLET_MUZZLE_OFFSET, BULLET_SPEED, BULLET_SUBSTEPS,
};
use tank_core::math::{direction_from_angle_deg, squared_distance_to_line};
use tank_core::special::{
    ProjectileKind, ProjectileSnapshot, FRAGDEADLY, FRAGHITCHECKINTERVALS, FRAGLIFETIME, FRAGSPEED,
    GATLINGDEADLY, GATLINGHITCHECKINTERVALS, GATLINGLIFETIME, GATLINGSPEED, GATLINGSPINSPEED,
    GATLING_FIRE_INTERVAL, GATLING_SPREAD_DEG, HOMINGDEADLY, HOMINGHITCHECKINTERVALS, HOMINGSPEED,
    HOMINGSTARTUPTIME, LASERDEADLY, LASERHITCHECKINTERVALS, LASERLIFETIME, LASERSPEED,
    REMOTEHITCHECKINTERVALS,
};
use tank_core::{Maze, Point, TankId, TankPose, TankSnapshot, WeaponKind};

use crate::motion::{clear, delta, distance, offset, Motion, ProbeWalls};

pub(crate) const DODGE_TICKS: usize = 28;
pub(crate) const FRAG_RANGE: f64 = 3.0;
const LEAD_TICKS: usize = 24;
pub(crate) const GATLING_FIRST_SHOT: u32 = GATLINGSPINSPEED + GATLING_FIRE_INTERVAL - 1;

pub(crate) struct Target<'a> {
    pub tank: &'a TankSnapshot,
    pub velocity: Point,
}

impl Target<'_> {
    fn positions(&self, maze: &Maze, walls: &ProbeWalls) -> [Point; LEAD_TICKS + 1] {
        let mut pose = self.tank.pose;
        let mut travel = self.velocity;
        let mut positions = [pose.position; LEAD_TICKS + 1];
        if travel.x == 0.0 && travel.y == 0.0 {
            return positions;
        }
        let motion = Motion::new(maze, walls, self.tank);
        for next in &mut positions[1..] {
            if travel.x != 0.0 || travel.y != 0.0 {
                let candidate = TankPose::new(offset(pose.position, travel, 1.0), pose.angle_deg);
                if motion.fits(pose, candidate) {
                    pose = candidate;
                } else {
                    travel = Point::new(0.0, 0.0);
                }
            }
            *next = pose.position;
        }
        positions
    }
}

#[derive(Clone, Copy)]
struct LaunchSpec {
    speed: f64,
    substeps: usize,
    ticks: u32,
    grace_steps: usize,
}

impl LaunchSpec {
    fn for_weapon(weapon: WeaponKind) -> Option<Self> {
        let (speed, substeps, ticks, grace_steps) = match weapon {
            WeaponKind::Bullet => (
                BULLET_SPEED,
                BULLET_SUBSTEPS,
                BULLET_LIFETIME / 3,
                BULLET_DEADLY_DELAY as usize * BULLET_SUBSTEPS,
            ),
            WeaponKind::Laser => (
                LASERSPEED,
                LASERHITCHECKINTERVALS,
                LASERLIFETIME,
                LASERDEADLY as usize - 1,
            ),
            WeaponKind::Frag => (
                FRAGSPEED,
                FRAGHITCHECKINTERVALS,
                FRAGLIFETIME / 3,
                FRAGDEADLY as usize * FRAGHITCHECKINTERVALS,
            ),
            WeaponKind::Gatling => (
                GATLINGSPEED,
                GATLINGHITCHECKINTERVALS,
                GATLINGLIFETIME / 3,
                GATLINGDEADLY as usize * GATLINGHITCHECKINTERVALS,
            ),
            WeaponKind::Homing => (
                HOMINGSPEED,
                HOMINGHITCHECKINTERVALS,
                HOMINGSTARTUPTIME,
                HOMINGDEADLY as usize * HOMINGHITCHECKINTERVALS,
            ),
            WeaponKind::RcMissile | WeaponKind::DeathRay | WeaponKind::Mine => return None,
        };
        Some(Self {
            speed,
            substeps,
            ticks,
            grace_steps,
        })
    }
}

/// Future substeps over the visible maze. A long wall query skips the clear
/// substeps. Near contact, the two axis probes use the live bounce rule.
struct Flight {
    position: Point,
    step: Point,
    clear_steps: usize,
}

impl Flight {
    fn new(position: Point, step: Point) -> Self {
        Self {
            position,
            step,
            clear_steps: 0,
        }
    }

    fn advance(&mut self, maze: &Maze, remaining: usize, bounce: bool) -> bool {
        let start = self.position;
        let next = offset(start, self.step, 1.0);
        if self.clear_steps > 0 {
            self.clear_steps -= 1;
            self.position = next;
            return false;
        }
        if clear(maze, start, next) {
            self.position = next;
            let lookahead = remaining.saturating_sub(1);
            let end = offset(next, self.step, lookahead as f64);
            self.clear_steps = maze
                .wall_entry_fraction(next, end)
                .map_or(lookahead, |entry| {
                    ((entry * lookahead as f64).floor() as usize).saturating_sub(1)
                });
            return false;
        }
        if !bounce {
            return true;
        }
        let x_inverted = Point::new(-self.step.x, self.step.y);
        let y_inverted = Point::new(self.step.x, -self.step.y);
        let x_blocked = !clear(maze, start, offset(start, x_inverted, 1.0));
        let y_blocked = !clear(maze, start, offset(start, y_inverted, 1.0));
        self.step = match (x_blocked, y_blocked) {
            (true, false) => y_inverted,
            (false, true) => x_inverted,
            _ => Point::new(-self.step.x, -self.step.y),
        };
        let reflected = offset(start, self.step, 1.0);
        if clear(maze, start, reflected) {
            self.position = reflected;
        }
        true
    }
}

#[derive(Clone, Copy)]
enum Shot {
    Miss,
    SelfHit,
    Enemy(f64),
}

pub(crate) struct FireControl<'a> {
    maze: &'a Maze,
    shooter: &'a TankSnapshot,
    targets: Vec<(&'a TankSnapshot, [Point; LEAD_TICKS + 1])>,
    spec: LaunchSpec,
    delay: u32,
}

impl<'a> FireControl<'a> {
    pub(crate) fn new(
        maze: &'a Maze,
        walls: &ProbeWalls,
        shooter: &'a TankSnapshot,
        targets: &[Target<'a>],
        gatling_held: u32,
    ) -> Option<Self> {
        let spec = LaunchSpec::for_weapon(shooter.weapon)?;
        let delay = if shooter.weapon == WeaponKind::Gatling {
            (GATLING_FIRST_SHOT - 1).saturating_sub(gatling_held)
        } else {
            0
        };
        Some(Self {
            maze,
            shooter,
            spec,
            delay,
            targets: targets
                .iter()
                .map(|target| (target.tank, target.positions(maze, walls)))
                .collect(),
        })
    }

    pub(crate) fn check_bullet_path(&self, pose: TankPose) -> Option<f64> {
        let Shot::Enemy(eta) = self.trace(pose, 0.0) else {
            return None;
        };
        if self.shooter.weapon == WeaponKind::Gatling && !self.safe_gatling_heading(pose) {
            return None;
        }
        Some(eta)
    }

    pub(crate) fn safe_gatling_heading(&self, pose: TankPose) -> bool {
        [-0.5, -0.25, 0.0, 0.25, 0.5]
            .into_iter()
            .all(|factor| !matches!(self.trace(pose, factor * GATLING_SPREAD_DEG), Shot::SelfHit))
    }

    fn trace(&self, pose: TankPose, spread: f64) -> Shot {
        let scale = self.maze.scale();
        let barrel = direction_from_angle_deg(pose.angle_deg);
        let start = offset(pose.position, barrel, scale * BULLET_MUZZLE_OFFSET);
        if !clear(self.maze, pose.position, start) {
            return Shot::Miss;
        }
        let heading = direction_from_angle_deg(pose.angle_deg + spread);
        let units = scale / 50.0 * self.spec.speed / self.spec.substeps as f64;
        let mut flight = Flight::new(start, Point::new(heading.x * units, heading.y * units));
        let steps = self.spec.ticks as usize * self.spec.substeps;
        let mut bounced = false;
        let mut enemy = None;
        for step in 0..steps {
            // A miss against a moving target can leave the shot in play. Rule out
            // a quick return to this pose even after a predicted enemy contact.
            if enemy.is_some() && step >= self.spec.substeps * 18 {
                break;
            }
            let from = flight.position;
            bounced |= flight.advance(self.maze, steps - step, true);
            if step < self.spec.grace_steps {
                continue;
            }
            let to = flight.position;
            let own_hit = if bounced
                || step >= self.spec.substeps
                || self.shooter.weapon == WeaponKind::Laser
            {
                hit_fraction(self.shooter, pose, from, to)
            } else {
                None
            };
            if enemy.is_some() {
                if own_hit.is_some() {
                    return Shot::SelfHit;
                }
                continue;
            }
            let tick = self.delay as usize + step / self.spec.substeps + 1;
            let mut first = own_hit.map(|time| (time, self.shooter.id));
            for (tank, positions) in &self.targets {
                let target = TankPose::new(positions[tick.min(LEAD_TICKS)], tank.pose.angle_deg);
                if let Some(time) = hit_fraction(tank, target, from, to) {
                    if first.map_or(true, |hit| (time, tank.id) < hit) {
                        first = Some((time, tank.id));
                    }
                }
            }
            if let Some((time, victim)) = first {
                if victim == self.shooter.id {
                    return Shot::SelfHit;
                }
                let contact = offset(from, delta(to, from), time);
                if self.shooter.weapon == WeaponKind::Frag {
                    return if blast_reaches(self.maze, contact, pose.position) {
                        Shot::SelfHit
                    } else {
                        Shot::Enemy(tick as f64)
                    };
                }
                enemy =
                    Some(f64::from(self.delay) + (step as f64 + time) / self.spec.substeps as f64);
            }
        }
        if self.shooter.weapon == WeaponKind::Homing && enemy.is_none() {
            let at_startup = flight.position;
            let own_range = distance(at_startup, pose.position);
            if self.targets.iter().any(|(_, positions)| {
                let target = positions[LEAD_TICKS];
                distance(at_startup, target) + scale * 0.5 < own_range
                    && clear(self.maze, at_startup, target)
            }) {
                enemy = Some(f64::from(HOMINGSTARTUPTIME));
            }
        }
        enemy.map_or(Shot::Miss, Shot::Enemy)
    }
}

fn hit_fraction(tank: &TankSnapshot, pose: TankPose, from: Point, to: Point) -> Option<f64> {
    let radius = tank.tank_scale * 75.0;
    if squared_distance_to_line(from, to, pose.position) > radius * radius {
        return None;
    }
    tank.hit_fraction_at(pose, from, to)
}

pub(crate) fn blast_reaches(maze: &Maze, origin: Point, position: Point) -> bool {
    distance(origin, position) < maze.scale() * FRAG_RANGE && clear(maze, origin, position)
}

#[derive(Clone, Copy)]
pub(crate) struct FlightLine {
    pub from: Point,
    pub to: Point,
    pub start: f64,
    pub end: f64,
}

pub(crate) fn trace_threat(
    maze: &Maze,
    origin: Point,
    velocity: Point,
    kind: Option<ProjectileKind>,
    lines: &mut Vec<FlightLine>,
) {
    let substeps = match kind {
        None => BULLET_SUBSTEPS,
        Some(ProjectileKind::FragBomb | ProjectileKind::Fragment) => FRAGHITCHECKINTERVALS,
        Some(ProjectileKind::Gatling) => GATLINGHITCHECKINTERVALS,
        Some(ProjectileKind::Homing) => HOMINGHITCHECKINTERVALS,
        Some(ProjectileKind::RcMissile) => REMOTEHITCHECKINTERVALS,
    };
    let reflects = kind != Some(ProjectileKind::Fragment);
    let divisor = substeps as f64;
    let steps = DODGE_TICKS * substeps;
    let mut flight = Flight::new(
        origin,
        Point::new(velocity.x / divisor, velocity.y / divisor),
    );
    let mut line_start = origin;
    let mut time_start = 0.0;
    let mut bounced = false;
    for step in 0..steps {
        let before = flight.position;
        if flight.advance(maze, steps - step, reflects) {
            let time = step as f64 / divisor;
            if time > time_start {
                lines.push(FlightLine {
                    from: line_start,
                    to: before,
                    start: time_start,
                    end: time,
                });
            }
            if bounced || !reflects {
                return;
            }
            time_start = time;
            line_start = before;
            bounced = true;
        }
    }
    lines.push(FlightLine {
        from: line_start,
        to: flight.position,
        start: time_start,
        end: DODGE_TICKS as f64,
    });
}

pub(crate) fn ready_to_detonate(
    maze: &Maze,
    owner: TankId,
    position: Point,
    targets: &[Target<'_>],
    projectiles: &[ProjectileSnapshot],
) -> bool {
    projectiles.iter().any(|flight| {
        flight.owner == owner
            && flight.kind == ProjectileKind::FragBomb
            && !blast_reaches(maze, flight.position, position)
            && targets
                .iter()
                .any(|target| blast_reaches(maze, flight.position, target.tank.pose.position))
    })
}
