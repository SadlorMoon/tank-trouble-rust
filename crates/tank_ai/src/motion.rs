use std::cell::Cell;

use tank_core::det_math;
use tank_core::math::direction_from_angle_deg;
use tank_core::tank::{FORWARD_SPEED, REVERSE_SPEED, STEPS, TURN_SPEED_DEG};
use tank_core::{Maze, Point, TankInput, TankPose, TankSnapshot};

#[inline]
pub(crate) fn delta(to: Point, from: Point) -> Point {
    Point::new(to.x - from.x, to.y - from.y)
}

#[inline]
pub(crate) fn offset(from: Point, direction: Point, amount: f64) -> Point {
    Point::new(from.x + direction.x * amount, from.y + direction.y * amount)
}

#[inline]
pub(crate) fn heading(direction: Point) -> f64 {
    det_math::atan2(direction.x, -direction.y).to_degrees()
}

#[inline]
pub(crate) fn angle_error(wanted: f64, current: f64) -> f64 {
    (wanted - current + 180.0).rem_euclid(360.0) - 180.0
}

#[inline]
pub(crate) fn distance(a: Point, b: Point) -> f64 {
    det_math::hypot(a.x - b.x, a.y - b.y)
}

#[inline]
pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

#[inline]
pub(crate) fn cross(a: Point, b: Point) -> f64 {
    a.x * b.y - a.y * b.x
}

#[inline]
pub(crate) fn clear(maze: &Maze, from: Point, to: Point) -> bool {
    !maze.hit_wall(to.x, to.y) && maze.wall_entry_fraction(from, to).is_none()
}

pub(crate) fn turn_to(angle: f64, pose: TankPose) -> TankInput {
    let error = angle_error(angle, pose.angle_deg);
    TankInput {
        left: error < -TURN_SPEED_DEG / 2.0,
        right: error > TURN_SPEED_DEG / 2.0,
        ..TankInput::default()
    }
}

pub(crate) fn drive_to(point: Point, pose: TankPose, can_reverse: bool) -> TankInput {
    let mut angle = heading(delta(point, pose.position));
    let error = angle_error(angle, pose.angle_deg).abs();
    let reverse = can_reverse && error > 102.0;
    if reverse {
        angle += 180.0;
    }
    let mut input = turn_to(angle, pose);
    if angle_error(angle, pose.angle_deg).abs() <= 35.0 {
        input.forward = !reverse;
        input.backward = reverse;
    }
    input
}

const MAX_PROBES: usize = 24;
const LUT_HALF: isize = 45;
const LUT_LEN: usize = (LUT_HALF as usize) * 2 + 1;
const INVALID_BITS: u64 = u64::MAX;

#[derive(Clone, Copy)]
struct TrigEntry {
    angle_bits: u64,
    rel_sin: f64,
    rel_cos: f64,
    forward: Point,
}

impl TrigEntry {
    const EMPTY: Self = Self {
        angle_bits: INVALID_BITS,
        rel_sin: 0.0,
        rel_cos: 1.0,
        forward: Point::new(0.0, -1.0),
    };
}

/// Stack-allocated per-dodge angle trig cache for exact bit-identical `sin_cos` reuse
/// across the 17+ candidate maneuvers (discrete 2° substeps over ±90°).
pub(crate) struct AngleLut {
    origin_angle: f64,
    slots: [TrigEntry; LUT_LEN],
}

impl AngleLut {
    pub(crate) fn new(origin_angle: f64) -> Self {
        Self {
            origin_angle,
            slots: [TrigEntry::EMPTY; LUT_LEN],
        }
    }

    #[inline]
    fn get_or_compute(&mut self, angle_deg: f64) -> (f64, f64, Point) {
        let bits = angle_deg.to_bits();
        let idx = ((angle_deg - self.origin_angle) * 0.5).round() as isize + LUT_HALF;
        if (0..LUT_LEN as isize).contains(&idx) {
            let slot = &mut self.slots[idx as usize];
            if slot.angle_bits == bits {
                return (slot.rel_sin, slot.rel_cos, slot.forward);
            }
            let (rel_sin, rel_cos) = det_math::sin_cos((angle_deg - self.origin_angle).to_radians());
            let forward = direction_from_angle_deg(angle_deg);
            *slot = TrigEntry {
                angle_bits: bits,
                rel_sin,
                rel_cos,
                forward,
            };
            return (rel_sin, rel_cos, forward);
        }
        let (rel_sin, rel_cos) = det_math::sin_cos((angle_deg - self.origin_angle).to_radians());
        let forward = direction_from_angle_deg(angle_deg);
        (rel_sin, rel_cos, forward)
    }
}

/// Project the wall-probe motion of public input. Wall smoothing is left to the
/// live simulation, and a blocked projection cannot authorize a moving shot.
pub(crate) struct Motion<'a> {
    maze: &'a Maze,
    origin: TankPose,
    probes: [Point; MAX_PROBES],
    probe_count: usize,
    max_probe_radius: f64,
    last_trig: Cell<TrigEntry>,
}

impl<'a> Motion<'a> {
    pub(crate) fn new(maze: &'a Maze, tank: &TankSnapshot) -> Self {
        let mut probes = [Point::new(0.0, 0.0); MAX_PROBES];
        let probe_count = tank.collision_points.len().min(MAX_PROBES);
        let mut max_r2 = 0.0_f64;
        for (dst, &point) in probes[..probe_count]
            .iter_mut()
            .zip(tank.collision_points.iter())
        {
            let rel = delta(point, tank.pose.position);
            *dst = rel;
            max_r2 = max_r2.max(rel.x * rel.x + rel.y * rel.y);
        }
        // Strictly conservative bounding half-extent covering every rotated probe.
        let max_probe_radius = max_r2.sqrt() + 1e-6;
        let origin_forward = direction_from_angle_deg(tank.pose.angle_deg);
        Self {
            maze,
            origin: tank.pose,
            probes,
            probe_count,
            max_probe_radius,
            last_trig: Cell::new(TrigEntry {
                angle_bits: tank.pose.angle_deg.to_bits(),
                rel_sin: 0.0,
                rel_cos: 1.0,
                forward: origin_forward,
            }),
        }
    }

    #[inline]
    fn trig_single(&self, angle_deg: f64) -> (f64, f64, Point) {
        let bits = angle_deg.to_bits();
        let cached = self.last_trig.get();
        if cached.angle_bits == bits {
            return (cached.rel_sin, cached.rel_cos, cached.forward);
        }
        let (rel_sin, rel_cos) =
            det_math::sin_cos((angle_deg - self.origin.angle_deg).to_radians());
        let forward = direction_from_angle_deg(angle_deg);
        self.last_trig.set(TrigEntry {
            angle_bits: bits,
            rel_sin,
            rel_cos,
            forward,
        });
        (rel_sin, rel_cos, forward)
    }

    #[inline]
    fn probes_clear_at(&self, pos: Point, sin: f64, cos: f64) -> bool {
        for p in &self.probes[..self.probe_count] {
            let wx = pos.x + p.x * cos - p.y * sin;
            let wy = pos.y + p.x * sin + p.y * cos;
            if self.maze.hit_wall(wx, wy) {
                return false;
            }
        }
        true
    }

    fn fits_zero_width(&self, from: TankPose, to: TankPose, to_sin: f64, to_cos: f64) -> bool {
        let (from_sin, from_cos) =
            det_math::sin_cos((from.angle_deg - self.origin.angle_deg).to_radians());
        for p in &self.probes[..self.probe_count] {
            let start = Point::new(
                from.position.x + p.x * from_cos - p.y * from_sin,
                from.position.y + p.x * from_sin + p.y * from_cos,
            );
            let end = Point::new(
                to.position.x + p.x * to_cos - p.y * to_sin,
                to.position.y + p.x * to_sin + p.y * to_cos,
            );
            if !clear(self.maze, start, end) {
                return false;
            }
        }
        true
    }

    #[inline]
    pub(crate) fn fits(&self, from: TankPose, to: TankPose) -> bool {
        if self.maze.cell_at(to.position).is_none() {
            return false;
        }
        if self.maze.wall_thickness() != 0.0 {
            if self
                .maze
                .is_box_clear_logical(to.position, self.max_probe_radius)
            {
                return true;
            }
            let (sin, cos, _) = self.trig_single(to.angle_deg);
            self.probes_clear_at(to.position, sin, cos)
        } else {
            let (sin, cos, _) = self.trig_single(to.angle_deg);
            self.fits_zero_width(from, to, sin, cos)
        }
    }

    #[inline]
    fn fits_with_lut(&self, from: TankPose, to: TankPose, lut: &mut AngleLut) -> bool {
        if self.maze.cell_at(to.position).is_none() {
            return false;
        }
        if self.maze.wall_thickness() != 0.0 {
            if self
                .maze
                .is_box_clear_logical(to.position, self.max_probe_radius)
            {
                return true;
            }
            let (sin, cos, _) = lut.get_or_compute(to.angle_deg);
            self.probes_clear_at(to.position, sin, cos)
        } else {
            let (sin, cos, _) = lut.get_or_compute(to.angle_deg);
            self.fits_zero_width(from, to, sin, cos)
        }
    }

    pub(crate) fn step(&self, mut pose: TankPose, input: TankInput) -> (TankPose, bool) {
        let unit = self.maze.scale() / (50.0 * STEPS as f64);
        let move_step = (f64::from(u8::from(input.forward)) * FORWARD_SPEED
            - f64::from(u8::from(input.backward)) * REVERSE_SPEED)
            * unit;
        let turn_step =
            f64::from(i8::from(input.right) - i8::from(input.left)) * TURN_SPEED_DEG / STEPS as f64;
        let mut bumped = false;
        for _ in 0..STEPS {
            if turn_step != 0.0 {
                let turned = TankPose::new(pose.position, pose.angle_deg + turn_step);
                if self.fits(pose, turned) {
                    pose = turned;
                } else {
                    bumped = true;
                }
            }
            if move_step != 0.0 {
                let (_, _, forward) = self.trig_single(pose.angle_deg);
                let position = offset(pose.position, forward, move_step);
                let moved = TankPose::new(position, pose.angle_deg);
                if self.fits(pose, moved) {
                    pose = moved;
                } else {
                    bumped = true;
                }
            }
        }
        (pose, bumped)
    }

    pub(crate) fn step_cached(
        &self,
        mut pose: TankPose,
        input: TankInput,
        lut: &mut AngleLut,
    ) -> (TankPose, bool) {
        let unit = self.maze.scale() / (50.0 * STEPS as f64);
        let move_step = (f64::from(u8::from(input.forward)) * FORWARD_SPEED
            - f64::from(u8::from(input.backward)) * REVERSE_SPEED)
            * unit;
        let turn_step =
            f64::from(i8::from(input.right) - i8::from(input.left)) * TURN_SPEED_DEG / STEPS as f64;
        let mut bumped = false;
        if turn_step == 0.0 && move_step != 0.0 {
            let (sin, cos, forward) = lut.get_or_compute(pose.angle_deg);
            let nonzero_wall = self.maze.wall_thickness() != 0.0;
            for _ in 0..STEPS {
                let position = offset(pose.position, forward, move_step);
                let moved = TankPose::new(position, pose.angle_deg);
                let ok = if self.maze.cell_at(position).is_none() {
                    false
                } else if nonzero_wall {
                    self.maze
                        .is_box_clear_logical(position, self.max_probe_radius)
                        || self.probes_clear_at(position, sin, cos)
                } else {
                    self.fits_zero_width(pose, moved, sin, cos)
                };
                if ok {
                    pose = moved;
                } else {
                    bumped = true;
                }
            }
            return (pose, bumped);
        }
        for _ in 0..STEPS {
            if turn_step != 0.0 {
                let turned = TankPose::new(pose.position, pose.angle_deg + turn_step);
                if self.fits_with_lut(pose, turned, lut) {
                    pose = turned;
                } else {
                    bumped = true;
                }
            }
            if move_step != 0.0 {
                let (_, _, forward) = lut.get_or_compute(pose.angle_deg);
                let position = offset(pose.position, forward, move_step);
                let moved = TankPose::new(position, pose.angle_deg);
                if self.fits_with_lut(pose, moved, lut) {
                    pose = moved;
                } else {
                    bumped = true;
                }
            }
        }
        (pose, bumped)
    }
}

pub(crate) const MANEUVERS: [TankInput; 8] = [
    motion(true, false, false, false),
    motion(false, true, false, false),
    motion(true, false, true, false),
    motion(true, false, false, true),
    motion(false, true, true, false),
    motion(false, true, false, true),
    motion(false, false, true, false),
    motion(false, false, false, true),
];

const fn motion(forward: bool, backward: bool, left: bool, right: bool) -> TankInput {
    TankInput {
        forward,
        backward,
        left,
        right,
        fire: false,
    }
}
