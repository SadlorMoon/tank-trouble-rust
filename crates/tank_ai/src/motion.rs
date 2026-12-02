use tank_core::math::direction_from_angle_deg;
use tank_core::tank::{FORWARD_SPEED, REVERSE_SPEED, STEPS, TURN_SPEED_DEG};
use tank_core::{Maze, Point, TankInput, TankPose, TankSnapshot, WallHitQuery};

pub(crate) fn delta(to: Point, from: Point) -> Point {
    Point::new(to.x - from.x, to.y - from.y)
}

pub(crate) fn offset(from: Point, direction: Point, amount: f64) -> Point {
    Point::new(from.x + direction.x * amount, from.y + direction.y * amount)
}

pub(crate) fn heading(direction: Point) -> f64 {
    direction.x.atan2(-direction.y).to_degrees()
}

pub(crate) fn angle_error(wanted: f64, current: f64) -> f64 {
    (wanted - current + 180.0).rem_euclid(360.0) - 180.0
}

pub(crate) fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

pub(crate) fn cross(a: Point, b: Point) -> f64 {
    a.x * b.y - a.y * b.x
}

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

/// Project the wall-probe motion of public input. Wall smoothing is left to the
/// live simulation, and a blocked projection cannot authorize a moving shot.
pub(crate) struct Motion<'a> {
    maze: &'a Maze,
    walls: &'a ProbeWalls,
    origin: TankPose,
    probes: Vec<Point>,
}

impl<'a> Motion<'a> {
    pub(crate) fn new(maze: &'a Maze, walls: &'a ProbeWalls, tank: &TankSnapshot) -> Self {
        Self {
            maze,
            walls,
            origin: tank.pose,
            probes: tank
                .collision_points
                .iter()
                .map(|&point| delta(point, tank.pose.position))
                .collect(),
        }
    }

    fn probes_at(&self, pose: TankPose) -> impl Iterator<Item = Point> + '_ {
        let (sin, cos) = (pose.angle_deg - self.origin.angle_deg)
            .to_radians()
            .sin_cos();
        self.probes.iter().map(move |p| {
            Point::new(
                pose.position.x + p.x * cos - p.y * sin,
                pose.position.y + p.x * sin + p.y * cos,
            )
        })
    }

    pub(crate) fn fits(&self, from: TankPose, to: TankPose) -> bool {
        self.maze.cell_at(to.position).is_some()
            && if self.maze.wall_thickness() == 0.0 {
                self.probes_at(from)
                    .zip(self.probes_at(to))
                    .all(|(start, end)| clear(self.maze, start, end))
            } else {
                self.probes_at(to).all(|p| !self.walls.hit_wall(p.x, p.y))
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
                let position = offset(
                    pose.position,
                    direction_from_angle_deg(pose.angle_deg),
                    move_step,
                );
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
}

/// A short list of the visible square-capped walls overlapping each grid cell.
pub(crate) struct ProbeWalls {
    scale: f64,
    width: usize,
    height: usize,
    cells: Vec<Vec<WallBounds>>,
}

#[derive(Clone, Copy)]
struct WallBounds {
    min: Point,
    max: Point,
}

impl ProbeWalls {
    pub(crate) fn new(maze: &Maze) -> Self {
        Self::from_maze(maze, false)
    }

    pub(crate) fn drawn(maze: &Maze) -> Self {
        Self::from_maze(maze, maze.wall_thickness() != 0.0)
    }

    fn from_maze(maze: &Maze, round_down: bool) -> Self {
        let (width, height) = maze.dimensions();
        let (width, height) = (width as usize, height as usize);
        let mut walls = Self {
            scale: maze.scale(),
            width,
            height,
            cells: vec![Vec::new(); width * height],
        };
        let cap = maze.wall_thickness() / 2.0;
        let diagonal = Point::new(1.0, 1.0);
        let coordinates = |p: Point| {
            if round_down {
                Point::new(p.x.floor(), p.y.floor())
            } else {
                p
            }
        };
        for wall in maze.wall_segments() {
            let bounds = WallBounds {
                min: offset(coordinates(wall.start()), diagonal, -cap),
                max: offset(coordinates(wall.end()), diagonal, cap),
            };
            let (left, top) = walls.bucket(bounds.min.x, bounds.min.y);
            let (right, bottom) = walls.bucket(bounds.max.x, bounds.max.y);
            for y in top..=bottom {
                for x in left..=right {
                    walls.cells[y * width + x].push(bounds);
                }
            }
        }
        walls
    }

    fn bucket(&self, x: f64, y: f64) -> (usize, usize) {
        (
            ((x / self.scale) as usize).min(self.width - 1),
            ((y / self.scale) as usize).min(self.height - 1),
        )
    }
}

impl WallHitQuery for ProbeWalls {
    fn hit_wall(&self, x: f64, y: f64) -> bool {
        let (col, row) = self.bucket(x, y);
        self.cells[row * self.width + col]
            .iter()
            .any(|wall| x >= wall.min.x && x <= wall.max.x && y >= wall.min.y && y <= wall.max.y)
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
