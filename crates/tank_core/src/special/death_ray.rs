use crate::bullet::muzzle;
use crate::config::MAX_TANKS;
use crate::math::{direction_from_angle_deg, squared_distance_to_line, Aabb};
use crate::{Hit, Maze, Point, Tank, TankId};

use super::register_hit;

pub const DEATHRAYWARMUPTIME: u32 = 15;
pub const DEATHRAYLIFETIME: u32 = 30;
pub const DEATHRAY_MIN_RADIUS: f64 = 650.0;

#[derive(Clone, Debug, PartialEq)]
pub struct DeathRaySnapshot {
    pub owner: TankId,
    pub origin: Point,
    pub warmup_left: u32,
    pub active_left: u32,
    pub charge_radius: f64,
    pub thickness: f64,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DeathRay {
    view: DeathRaySnapshot,
    heading: Point,
    bounds: Option<Aabb>,
}

impl DeathRay {
    pub(super) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            view,
            heading,
            bounds: _,
        } = self;
        w.write_u8(view.owner as u8);
        w.write_point(view.origin);
        w.write_u32(view.warmup_left);
        w.write_u32(view.active_left);
        w.write_f64(view.charge_radius);
        w.write_f64(view.thickness);
        w.write_u32(view.points.len() as u32);
        for &p in &view.points {
            w.write_point(p);
        }
        w.write_point(*heading);
    }

    pub(super) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let owner = usize::from(r.read_u8()?);
        let origin = r.read_point()?;
        let warmup_left = r.read_u32()?;
        let active_left = r.read_u32()?;
        let charge_radius = r.read_f64()?;
        let thickness = r.read_f64()?;
        let plen = r.read_len(4096)?;
        let mut points = Vec::with_capacity(plen);
        for _ in 0..plen {
            points.push(r.read_point()?);
        }
        let heading = r.read_point()?;
        let bounds = Self::compute_bounds(&points);
        Ok(Self {
            view: DeathRaySnapshot {
                owner,
                origin,
                warmup_left,
                active_left,
                charge_radius,
                thickness,
                points,
            },
            heading,
            bounds,
        })
    }

    fn compute_bounds(points: &[Point]) -> Option<Aabb> {
        let &first = points.first()?;
        let mut min = first;
        let mut max = first;
        for &p in &points[1..] {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        Some(Aabb::new(min, max))
    }

    pub(super) fn new(tank: &Tank, maze: &Maze) -> Self {
        Self {
            view: DeathRaySnapshot {
                owner: tank.id(),
                origin: muzzle(tank, maze.scale()),
                warmup_left: DEATHRAYWARMUPTIME,
                active_left: 0,
                charge_radius: 0.0,
                thickness: 0.0,
                points: Vec::new(),
            },
            heading: tank.forward(),
            bounds: None,
        }
    }

    pub(super) fn view(&self) -> &DeathRaySnapshot {
        &self.view
    }

    pub(super) fn from_sim(
        owner: TankId,
        origin: Point,
        angle_deg: f64,
        charging: bool,
        phase_tick: u32,
        maze: &Maze,
        tanks: &[Tank],
    ) -> Self {
        let unit = maze.scale() / 50.0;
        let norm_angle = if angle_deg.is_finite() {
            angle_deg.rem_euclid(360.0)
        } else {
            0.0
        };
        let heading = direction_from_angle_deg(norm_angle);
        if charging {
            let elapsed = phase_tick.min(DEATHRAYWARMUPTIME.saturating_sub(1));
            let warmup_left = DEATHRAYWARMUPTIME.saturating_sub(elapsed).max(1);
            Self {
                view: DeathRaySnapshot {
                    owner,
                    origin,
                    warmup_left,
                    active_left: 0,
                    charge_radius: 0.75 * unit * f64::from(elapsed),
                    thickness: 0.0,
                    points: Vec::new(),
                },
                heading,
                bounds: None,
            }
        } else {
            let elapsed = phase_tick.min(DEATHRAYLIFETIME);
            let active_left = DEATHRAYLIFETIME.saturating_sub(elapsed);
            let points = trace(maze, tanks, owner, origin, heading);
            let bounds = Self::compute_bounds(&points);
            let thickness = (f64::from(elapsed) * unit).min(5.0 * unit);
            let charge_radius =
                (0.75 * f64::from(DEATHRAYWARMUPTIME) * unit - 5.0 * f64::from(elapsed) * unit)
                    .max(0.0);
            Self {
                view: DeathRaySnapshot {
                    owner,
                    origin,
                    warmup_left: 0,
                    active_left,
                    charge_radius,
                    thickness,
                    points,
                },
                heading,
                bounds,
            }
        }
    }

    pub(super) fn advance(
        &mut self,
        maze: &Maze,
        tanks: &mut [Tank],
        hits: &mut Vec<Hit>,
        custom_teams: Option<&[u8; MAX_TANKS]>,
    ) -> bool {
        let ray = &mut self.view;
        if !tanks[ray.owner].is_alive() {
            return false;
        }
        let unit = maze.scale() / 50.0;
        if ray.warmup_left > 0 {
            ray.warmup_left -= 1;
            ray.charge_radius += 0.75 * unit;
            if ray.warmup_left > 0 {
                return true;
            }
            ray.points = trace(maze, tanks, ray.owner, ray.origin, self.heading);
            self.bounds = Self::compute_bounds(&ray.points);
            ray.active_left = DEATHRAYLIFETIME;
        }
        if ray.active_left == 0 {
            ray.thickness = (ray.thickness - 3.0 * unit).max(0.0);
            return ray.thickness > 0.0;
        }

        ray.active_left -= 1;
        // Flash checks the line already drawn on the clip, then redraws at the new width.
        let half_width = ray.thickness / 2.0;
        let radius_squared = half_width.powi(2);
        ray.charge_radius = (ray.charge_radius - 5.0 * unit).max(0.0);
        ray.thickness = (ray.thickness + unit).min(5.0 * unit);
        if radius_squared == 0.0 {
            return true;
        }
        let Some(bounds) = self.bounds else {
            return true;
        };
        for victim in 0..tanks.len() {
            if victim != ray.owner
                && !crate::battle::same_team(custom_teams, tanks.len(), ray.owner, victim)
                && tanks[victim].is_alive()
            {
                let tank = &tanks[victim];
                let pos = tank.pose().position;
                let tank_bound = tank.bound_radius() + half_width;
                if pos.x + tank_bound < bounds.min.x
                    || pos.x - tank_bound > bounds.max.x
                    || pos.y + tank_bound < bounds.min.y
                    || pos.y - tank_bound > bounds.max.y
                {
                    continue;
                }
                let tank_bound_sq = tank_bound * tank_bound;
                let probes = tank.death_ray_probes_inline();
                let hit = ray.points.windows(2).any(|pair| {
                    squared_distance_to_line(pair[0], pair[1], pos) <= tank_bound_sq
                        && probes.iter().any(|&point| {
                            squared_distance_to_line(pair[0], pair[1], point) <= radius_squared
                        })
                });
                if hit {
                    register_hit(tanks, hits, ray.owner, victim);
                }
            }
        }
        true
    }
}

struct Arc {
    target: Option<Point>,
    angle_deg: f64,
    turn_deg: f64,
    samples: u32,
}

impl Arc {
    fn acquire(tanks: &[Tank], owner: TankId, origin: Point, step: Point, scale: f64) -> Self {
        let target = tanks
            .iter()
            .filter(|tank| tank.id() != owner && tank.is_alive())
            .map(|tank| tank.pose().position.offset(origin, -1.0))
            .filter(|delta| step.dot(*delta) > 0.0)
            // The source loop takes the later tank slot on an exact distance tie.
            .rev()
            .min_by(|a, b| a.dot(*a).total_cmp(&b.dot(*b)));
        let stride = scale / 16.0;
        let normal = Point::new(step.y / stride, -step.x / stride);
        let turn_deg = target.map_or(0.0, |delta| {
            let lateral = normal.dot(delta);
            if (lateral * stride).abs() <= 0.00001 {
                return 0.0;
            }
            let radius = (delta.dot(delta) / (2.0 * lateral))
                .abs()
                .max(DEATHRAY_MIN_RADIUS * scale / 50.0);
            (-lateral.signum() * stride / radius).to_degrees()
        });
        Self {
            target: target.map(|delta| origin.offset(delta, 1.0)),
            angle_deg: crate::det_math::atan2(step.y, step.x).to_degrees() + 90.0,
            turn_deg,
            samples: 0,
        }
    }
}

fn trace(maze: &Maze, tanks: &[Tank], owner: TankId, origin: Point, heading: Point) -> Vec<Point> {
    let scale = maze.scale();
    let stride = scale / 16.0;
    let mut position = origin;
    let step = Point::new(0.0, 0.0).offset(heading, stride);
    let mut arc = Arc::acquire(tanks, owner, origin, step, scale);
    let mut points = vec![position];
    let (width, height) = maze.dimensions();
    // drawMaze fills each background tile out to the wall edge plus one pixel.
    let background = Aabb::new(
        Point::new(0.0, 0.0),
        Point::new(
            (f64::from(width) * scale).floor(),
            (f64::from(height) * scale).floor(),
        ),
    )
    .padded(maze.wall_thickness() / 2.0 + 1.0);
    let tip_bounds = background.padded(-3.0 * scale / 50.0);
    // Bound the trace even if a custom maze and target layout keep the ray inside in a loop.
    let budget = 64 * (u64::from(width) + u64::from(height));
    for _ in 0..budget {
        if !background.contains(position) {
            break;
        }
        let direction =
            direction_from_angle_deg(arc.angle_deg + f64::from(arc.samples) * arc.turn_deg);
        let delta = Point::new(0.0, 0.0).offset(direction, stride);
        let previous = position;
        position = position.offset(delta, 1.0);
        points.push(position);
        arc.samples += 1;
        if arc.target.map_or(false, |target| {
            delta.dot(target.offset(previous, -1.0)) <= 0.0
        }) {
            arc = Arc::acquire(tanks, owner, position, delta, scale);
        }
    }
    while let Some(&point) = points.last() {
        if points.len() == 1 || tip_bounds.contains(point) {
            break;
        }
        points.pop();
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TankPose;

    #[test]
    fn ray_samples_to_the_padded_background_boundary() {
        let maze = Maze::from_passages(16, 1, &[]).unwrap();
        let scale = maze.scale();
        let origin = Point::new((6.7 + 4.5 / 16.0) * scale, scale / 2.0);
        let points = trace(&maze, &[], 0, origin, Point::new(1.0, 0.0));
        assert_eq!(points.len(), 145);
        assert!((points.last().unwrap().x - (origin.x + 144.0 * scale / 16.0)).abs() < 1e-9);
    }

    #[test]
    fn ray_uses_signed_circular_steps_with_exact_radius_floor_and_reacquires_ahead() {
        let maze = Maze::from_passages(16, 8, &[]).unwrap();
        let scale = maze.scale();
        let start = Point::new(2.0 * scale, 4.0 * scale);
        let initial = Point::new(scale / 16.0, 0.0);
        let tank = |id, x, y| {
            Tank::new(
                id,
                TankPose::new(Point::new(x * scale, y * scale), 90.0),
                scale,
            )
        };
        let tanks = [tank(0, 1.0, 4.0), tank(1, 3.0, 3.75), tank(2, 9.0, 5.5)];
        let arc = Arc::acquire(&tanks, 0, start, initial, scale);
        let expected = -(scale / 16.0 / (650.0 * scale / 50.0)).to_degrees();
        assert!((arc.turn_deg - expected).abs() < 1e-12);
        assert_eq!(arc.target, Some(tanks[1].pose().position));
        let points = trace(&maze, &tanks, 0, start, Point::new(1.0, 0.0));
        for (i, pair) in points.windows(2).take(5).enumerate() {
            let d = pair[1].offset(pair[0], -1.0);
            assert!((d.x.hypot(d.y) - scale / 16.0).abs() < 1e-12);
            assert!((d.y.atan2(d.x).to_degrees() - expected * i as f64).abs() < 1e-10);
        }
        assert!(points.windows(3).any(|p| p[2].y - p[1].y > p[1].y - p[0].y));
        let mirror = [tank(0, 1.0, 4.0), tank(1, 3.0, 4.25)];
        assert!(
            (Arc::acquire(&mirror, 0, start, initial, scale).turn_deg + expected).abs() < 1e-12
        );
    }
}
