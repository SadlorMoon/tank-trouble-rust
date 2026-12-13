//! 原创坦克的输入、局部几何和固定步长移动。

use crate::equipment::{Equipment, EquipmentKind, ToroPhase};
use crate::math::{Aabb, Point};
use crate::maze::{Maze, WallHitQuery};
use crate::rng::GameRng;

use crate::weapon::WeaponKind;

pub const STEPS: usize = 5;
pub const FORWARD_SPEED: f64 = 4.0;
pub const REVERSE_SPEED: f64 = 2.5;
pub const TURN_SPEED_DEG: f64 = 10.0;
pub const CLASSIC_MOUSE_DEADZONE: f64 = 60.0;
pub const SMOOTH_ROUNDS: usize = 2;
pub const HULL_HALF_WIDTH: f64 = 30.5;
pub const HULL_HALF_HEIGHT: f64 = 40.5;
pub const TANK_SCALE_FACTOR: f64 = 0.55;

const TURN_STEP: f64 = TURN_SPEED_DEG / STEPS as f64;
const END_PROBE_EXPANSION: f64 = 1.1;
const SIDE_PROBE_EXPANSION: f64 = 1.4000000000000001;

#[derive(Clone, Debug, PartialEq)]
struct SkidRubble {
    position: Point,
    velocity: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkidParticle {
    alpha: f64,
    rubble: Option<SkidRubble>,
}

pub(crate) struct SkidEffects<'a> {
    pub(crate) rng: &'a mut dyn GameRng,
    pub(crate) particles: &'a mut Vec<SkidParticle>,
}

impl SkidEffects<'_> {
    fn record(&mut self, tank: &Tank, move_step: f64) {
        // AS1 uses the same RNG for skid particles and the random half-turn.
        for _ in 0..2 {
            self.rng.rand_int(20);
            for _ in 0..(6 + usize::from(move_step == 0.0)) {
                self.rng.rand_01();
            }
            self.particles.push(SkidParticle {
                alpha: 100.0,
                rubble: None,
            });
        }
        if self.rng.rand_01() <= 0.3 {
            return;
        }
        self.rng.rand_01(); // Rubble line width.
        let unit = tank.scale / 50.0;
        let speed = if move_step == 0.0 {
            if self.rng.rand_01() <= 0.5 {
                0.5 * unit
            } else {
                -0.5 * unit
            }
        } else {
            -move_step
        };
        let direction = tank.movement_direction(-90.0);
        let vx = speed * direction.x * 5.0 + (self.rng.rand_01() * 2.0 - 1.0) * unit;
        let vy = speed * direction.y * 5.0 + (self.rng.rand_01() * 2.0 - 1.0) * unit;
        let center = tank.pose.position;
        let x = center.x
            + vx * (self.rng.rand_01() * 3.0 + 1.0)
            + (self.rng.rand_01() * 2.0 - 1.0) * unit
            - vy * (self.rng.rand_01() - 0.5) * 4.0;
        let y = center.y
            + vy * (self.rng.rand_01() * 3.0 + 1.0)
            + (self.rng.rand_01() * 2.0 - 1.0) * unit
            + vx * (self.rng.rand_01() - 0.5) * 4.0;
        self.particles.push(SkidParticle {
            alpha: 100.0,
            rubble: Some(SkidRubble {
                position: Point::new(x, y),
                velocity: Point::new(vx, vy),
            }),
        });
    }
}

impl SkidParticle {
    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self { alpha, rubble } = self;
        w.write_f64(*alpha);
        w.write_bool(rubble.is_some());
        if let Some(SkidRubble { position, velocity }) = rubble {
            w.write_point(*position);
            w.write_point(*velocity);
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let alpha = r.read_f64()?;
        let rubble = if r.read_bool()? {
            Some(SkidRubble {
                position: r.read_point()?,
                velocity: r.read_point()?,
            })
        } else {
            None
        };
        Ok(Self { alpha, rubble })
    }

    pub(crate) fn advance(&mut self, walls: &impl WallHitQuery, rng: &mut impl GameRng) -> bool {
        if let Some(rubble) = &mut self.rubble {
            if rubble.velocity.x < 0.5 && rubble.velocity.y < 0.5 {
                self.alpha -= 15.0 - rng.rand_01() * 10.0;
            }
            rubble.velocity.x *= 0.85;
            rubble.velocity.y *= 0.85;
            rubble.position = rubble.position.offset(rubble.velocity, 1.0);
            if walls.hit_wall(rubble.position.x, rubble.position.y) {
                rubble.velocity = Point::new(0.0, 0.0);
            }
        } else {
            self.alpha -= 4.0 - rng.rand_01() * 2.0;
        }
        self.alpha > 0.0
    }
}

fn flash_rotation(angle: f64) -> f64 {
    let angle = angle % 360.0;
    if angle <= -180.0 {
        angle + 360.0
    } else if angle > 180.0 {
        angle - 360.0
    } else {
        angle
    }
}

const HULL: Aabb = Aabb::new(
    Point::new(-HULL_HALF_WIDTH, -HULL_HALF_HEIGHT),
    Point::new(HULL_HALF_WIDTH, HULL_HALF_HEIGHT),
);
const TORO_TURRET: Aabb = Aabb::new(Point::new(-35.8, -51.95), Point::new(35.8, 22.5));
const TORO_OUTLINE: &[(f64, f64)] = &[
    (-35.8, -51.95),
    (-18.0, -37.0),
    (18.0, -37.0),
    (35.8, -51.95),
    (33.0, -24.0),
    (22.5, -12.0),
    (22.5, 22.5),
    (-22.5, 22.5),
    (-22.5, -12.0),
    (-33.0, -24.0),
];
const REMOTE_CRADLE: Aabb = Aabb::new(Point::new(-22.5, -36.0), Point::new(22.5, 22.5));
const REMOTE_CRADLE_OUTLINE: &[(f64, f64)] = &[
    (-22.5, -24.0),
    (-15.0, -36.0),
    (15.0, -36.0),
    (22.5, -24.0),
    (22.5, 17.0),
    (13.5, 22.5),
    (-13.5, 22.5),
    (-22.5, 17.0),
];
const HIT_BOUNDARY_TOLERANCE: f64 = 1e-10;

const REAR: [Point; 5] = [
    Point::new(-30.5, 40.5),
    Point::new(-15.25, 40.5),
    Point::new(0.0, 40.5),
    Point::new(15.25, 40.5),
    Point::new(30.5, 40.5),
];
const RIGHT: [Point; 5] = [
    Point::new(30.5, -27.0),
    Point::new(30.5, -13.5),
    Point::new(30.5, 0.0),
    Point::new(30.5, 13.5),
    Point::new(30.5, 27.0),
];
const LEFT: [Point; 5] = [
    Point::new(-30.5, -27.0),
    Point::new(-30.5, -13.5),
    Point::new(-30.5, 0.0),
    Point::new(-30.5, 13.5),
    Point::new(-30.5, 27.0),
];

/// 默认武器的 21 个未缩放局部探针，依次为前、后、右、左。
pub const COLLISION_SAMPLES: [Point; 21] = {
    let (front, _) = WeaponKind::Bullet.front_samples();
    [
        front[0], front[1], front[2], front[3], front[4], front[5], REAR[0], REAR[1], REAR[2],
        REAR[3], REAR[4], RIGHT[0], RIGHT[1], RIGHT[2], RIGHT[3], RIGHT[4], LEFT[0], LEFT[1],
        LEFT[2], LEFT[3], LEFT[4],
    ]
};

/// 一个 tick 的玩家输入。鼠标或其他设备可在核心外转换为同一组动作。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TankInput {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub fire: bool,
}

/// 位置使用迷宫局部坐标，角度使用 0° 朝上、顺时针增加的约定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankPose {
    pub position: Point,
    pub angle_deg: f64,
}

impl TankPose {
    pub const fn new(position: Point, angle_deg: f64) -> Self {
        Self {
            position,
            angle_deg,
        }
    }

    fn translated(self, delta: Point, fraction: f64) -> Self {
        Self::new(self.position.offset(delta, fraction), self.angle_deg)
    }
}

pub const MAX_COLLISION_POINTS: usize = 23;

/// 栈内联的坦克碰撞探针数组，零堆分配且兼容 `&[Point]` 切片用法。
#[derive(Clone, Copy)]
pub struct CollisionPoints {
    data: [Point; MAX_COLLISION_POINTS],
    len: u8,
}

impl CollisionPoints {
    #[inline]
    pub const fn new() -> Self {
        Self {
            data: [Point::new(0.0, 0.0); MAX_COLLISION_POINTS],
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, point: Point) {
        let idx = usize::from(self.len);
        self.data[idx] = point;
        self.len += 1;
    }

    #[inline]
    pub fn as_slice(&self) -> &[Point] {
        &self.data[..usize::from(self.len)]
    }
}

impl Default for CollisionPoints {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Deref for CollisionPoints {
    type Target = [Point];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl AsRef<[Point]> for CollisionPoints {
    #[inline]
    fn as_ref(&self) -> &[Point] {
        self.as_slice()
    }
}

impl<'a> IntoIterator for &'a CollisionPoints {
    type Item = &'a Point;
    type IntoIter = std::slice::Iter<'a, Point>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

impl std::fmt::Debug for CollisionPoints {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}

impl PartialEq for CollisionPoints {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl PartialEq<Vec<Point>> for CollisionPoints {
    #[inline]
    fn eq(&self, other: &Vec<Point>) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl PartialEq<[Point]> for CollisionPoints {
    #[inline]
    fn eq(&self, other: &[Point]) -> bool {
        self.as_slice() == other
    }
}

const TANK_BOUND_LOCAL_RADIUS: f64 = 75.0;
const HULL_BOUND_LOCAL_RADIUS: f64 = 55.0;

#[inline]
fn right_from_angle_deg(angle_deg: f64) -> Point {
    let (sin, cos) = crate::det_math::sin_cos(angle_deg.to_radians());
    Point::new(cos, sin)
}

#[derive(Clone, Copy)]
struct TankTransform {
    pose: TankPose,
    scale: f64,
    right: Point,
}

impl TankTransform {
    #[inline]
    fn new(pose: TankPose, scale: f64) -> Self {
        Self {
            pose,
            scale,
            right: right_from_angle_deg(pose.angle_deg),
        }
    }

    #[inline]
    const fn with_right(pose: TankPose, scale: f64, right: Point) -> Self {
        Self { pose, scale, right }
    }

    #[inline]
    fn forward(self) -> Point {
        Point::new(self.right.y, -self.right.x)
    }

    #[inline]
    fn to_world(self, local: Point) -> Point {
        // 本地 Y 向下，世界位置为 center + local.x * right - local.y * forward。
        self.pose
            .position
            .offset(self.right, local.x * self.scale)
            .offset(self.forward(), -local.y * self.scale)
    }

    #[inline]
    fn local_vector(self, world: Point) -> Point {
        Point::new(
            (world.x * self.right.x + world.y * self.right.y) / self.scale,
            (world.y * self.right.x - world.x * self.right.y) / self.scale,
        )
    }

    #[inline]
    fn to_local(self, world: Point) -> Point {
        self.local_vector(world.offset(self.pose.position, -1.0))
    }
}

/// 坦克 ID 是其在对战出生列表中的固定索引。
pub type TankId = usize;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TransientSkidStep(pub(crate) Option<f64>);

impl PartialEq for TransientSkidStep {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

// Pure per-tick rendering evidence, intentionally excluded from deterministic state/equality.
#[derive(Clone, Debug, Default)]
pub(crate) struct ToroVisuals {
    pub hits: Vec<(Point, Point)>, // (actual contact, outgoing substep velocity)
    pub wall_crash: bool,
}
impl PartialEq for ToroVisuals {
    fn eq(&self, _: &Self) -> bool { true }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tank {
    id: TankId,
    scale: f64,
    pose: TankPose,
    cached_right: Point,
    movement_origin: TankPose,
    weapon: WeaponKind,
    pub(crate) equipment: Equipment,
    pub(crate) mines_left: u32,
    pub(crate) missile_launched: bool,
    pub(crate) alive: bool,
    pub(crate) trigger_pressed: bool,
    pub(crate) toro_visuals: ToroVisuals,
    pub(crate) last_skid_step: TransientSkidStep,
}

impl Tank {
    pub(crate) fn new(id: TankId, mut pose: TankPose, scale: f64) -> Self {
        pose.angle_deg = pose.angle_deg.rem_euclid(360.0);
        let cached_right = right_from_angle_deg(pose.angle_deg);
        Self {
            id,
            scale,
            pose,
            cached_right,
            movement_origin: pose,
            weapon: WeaponKind::Bullet,
            equipment: Equipment::None,
            mines_left: 0,
            missile_launched: false,
            alive: true,
            trigger_pressed: false,
            toro_visuals: ToroVisuals::default(),
            last_skid_step: TransientSkidStep(None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_sim(
        id: TankId,
        pose: TankPose,
        scale: f64,
        alive: bool,
        weapon: WeaponKind,
        mines_left: u32,
        equipment: Equipment,
        missile_launched: bool,
        trigger_latched: bool,
    ) -> Self {
        let mut tank = Self::new(id, pose, scale);
        tank.alive = alive;
        tank.weapon = weapon;
        tank.mines_left = mines_left;
        tank.equipment = equipment;
        tank.missile_launched = missile_launched;
        tank.trigger_pressed = trigger_latched;
        tank
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            id,
            scale,
            pose,
            cached_right: _,
            movement_origin,
            weapon,
            equipment,
            mines_left,
            missile_launched,
            alive,
            trigger_pressed,
            toro_visuals: _,
            last_skid_step: _,
        } = self;
        w.write_u8(*id as u8);
        w.write_f64(*scale);
        w.write_pose(*pose);
        w.write_pose(*movement_origin);
        w.write_weapon(*weapon);
        equipment.encode_state(w);
        w.write_u32(*mines_left);
        w.write_bool(*missile_launched);
        w.write_bool(*alive);
        w.write_bool(*trigger_pressed);
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let id = usize::from(r.read_u8()?);
        let scale = r.read_f64()?;
        let pose = r.read_pose()?;
        let movement_origin = r.read_pose()?;
        let weapon = r.read_weapon()?;
        let equipment = Equipment::decode_state(r)?;
        let mines_left = r.read_u32()?;
        let missile_launched = r.read_bool()?;
        let alive = r.read_bool()?;
        let trigger_pressed = r.read_bool()?;
        Ok(Self {
            id,
            scale,
            pose,
            cached_right: right_from_angle_deg(pose.angle_deg),
            movement_origin,
            weapon,
            equipment,
            mines_left,
            missile_launched,
            alive,
            trigger_pressed,
            toro_visuals: ToroVisuals::default(),
            last_skid_step: TransientSkidStep(None),
        })
    }

    #[inline]
    fn sync_right(&mut self) {
        self.cached_right = right_from_angle_deg(self.pose.angle_deg);
    }

    #[inline]
    fn transform(&self) -> TankTransform {
        TankTransform::with_right(self.pose, self.tank_scale(), self.cached_right)
    }

    pub const fn id(&self) -> TankId {
        self.id
    }

    pub const fn pose(&self) -> TankPose {
        self.pose
    }

    pub const fn is_alive(&self) -> bool {
        self.alive
    }

    pub const fn weapon(&self) -> WeaponKind {
        self.weapon
    }

    pub const fn trigger_pressed(&self) -> bool {
        self.trigger_pressed
    }

    pub(crate) fn set_weapon(&mut self, weapon: WeaponKind) {
        self.weapon = weapon;
        self.missile_launched = false;
        self.mines_left = if weapon == WeaponKind::Mine {
            crate::special::MINENUMBER
        } else {
            0
        };
    }

    pub fn equipment(&self) -> Option<EquipmentKind> {
        self.equipment.kind()
    }

    pub(crate) fn equipment_locks_control(&self) -> bool {
        matches!(self.equipment, Equipment::ElToro(toro) if toro.phase != ToroPhase::Ready)
    }

    pub fn tank_scale(&self) -> f64 {
        TANK_SCALE_FACTOR * self.scale / 100.0
    }

    /// 将未缩放的坦克局部点转换为迷宫局部坐标。
    #[inline]
    pub fn local_to_global(&self, point: Point) -> Point {
        self.transform().to_world(point)
    }

    fn front_samples(&self) -> ([Point; 8], usize) {
        let (mut front, count) = self.weapon.front_samples();
        if self.equipment() == Some(EquipmentKind::ElToro) {
            let (_, half) = TORO_TURRET.center_and_half();
            let front_y = -half.y * 11.0 / 8.0;
            front[4] = Point::new(0.0, -HULL_HALF_HEIGHT);
            front[5] = Point::new(-half.x, front_y);
            front[6] = Point::new(half.x, front_y);
            (front, 7)
        } else if self.missile_launched {
            front[4] = Point::new(0.0, -HULL_HALF_HEIGHT);
            (front, 5)
        } else {
            (front, count)
        }
    }

    fn samples(&self) -> impl Iterator<Item = Point> {
        let (front, count) = self.front_samples();
        front
            .into_iter()
            .take(count)
            .chain(REAR)
            .chain(RIGHT)
            .chain(LEFT)
    }

    /// 返回当前武器的探针（栈内联零堆分配），依次为前、后、右、左。
    #[inline]
    pub fn collision_points_inline(&self) -> CollisionPoints {
        let transform = self.transform();
        let mut points = CollisionPoints::new();
        for point in self.samples() {
            points.push(transform.to_world(point));
        }
        points
    }

    /// 返回当前武器的探针，依次为前、后、右、左。
    pub fn collision_points(&self) -> Vec<Point> {
        self.collision_points_inline().as_slice().to_vec()
    }

    pub(crate) fn death_ray_probes_inline(&self) -> CollisionPoints {
        let transform = self.transform();
        let (front, count) = self.front_samples();
        let mut points = CollisionPoints::new();
        for point in front.into_iter().take(count).chain(LEFT).chain(REAR) {
            points.push(transform.to_world(point));
        }
        points
    }

    #[inline]
    pub(crate) fn hull_bound_radius(&self) -> f64 {
        HULL_BOUND_LOCAL_RADIUS * self.tank_scale()
    }

    #[inline]
    pub(crate) fn bound_radius(&self) -> f64 {
        TANK_BOUND_LOCAL_RADIUS * self.tank_scale()
    }

    #[inline]
    pub(crate) fn hull_contains(&self, point: Point) -> bool {
        let dx = point.x - self.pose.position.x;
        let dy = point.y - self.pose.position.y;
        let bound = self.hull_bound_radius();
        if dx * dx + dy * dy > bound * bound {
            return false;
        }
        let local = self.transform().to_local(point);
        HULL.padded(HIT_BOUNDARY_TOLERANCE).contains(local)
    }

    fn turret(&self) -> Aabb {
        if self.missile_launched {
            REMOTE_CRADLE
        } else if self.equipment() == Some(EquipmentKind::ElToro) {
            TORO_TURRET
        } else {
            self.weapon.turret()
        }
    }

    pub(crate) fn turret_outline(&self) -> &'static [(f64, f64)] {
        if self.missile_launched {
            REMOTE_CRADLE_OUTLINE
        } else if self.equipment() == Some(EquipmentKind::ElToro) {
            TORO_OUTLINE
        } else {
            self.weapon.turret_outline()
        }
    }

    fn hit_shapes(&self) -> [Aabb; 2] {
        [HULL, self.turret()]
    }

    pub(crate) fn hitbox_corners(&self) -> [[Point; 4]; 2] {
        let transform = self.transform();
        self.hit_shapes()
            .map(|shape| shape.corners().map(|point| transform.to_world(point)))
    }

    pub(crate) fn world_aabb(&self) -> Aabb {
        let transform = self.transform();
        let mut min = self.pose.position;
        let mut max = min;
        let profile = self.turret_outline().iter().map(|&(x, y)| Point::new(x, y));
        for point in HULL.corners().into_iter().chain(profile) {
            let p = transform.to_world(point);
            min = Point::new(min.x.min(p.x), min.y.min(p.y));
            max = Point::new(max.x.max(p.x), max.y.max(p.y));
        }
        Aabb::new(min, max)
    }

    pub fn samples_hit_wall(&self, walls: &(impl WallHitQuery + ?Sized)) -> bool {
        let transform = self.transform();
        self.samples().any(|point| {
            let world = transform.to_world(point);
            walls.hit_wall(world.x, world.y)
        })
    }

    /// 精确到边界的底盘矩形与当前炮塔轮廓的并集。
    #[inline]
    pub fn contains(&self, point: Point) -> bool {
        let dx = point.x - self.pose.position.x;
        let dy = point.y - self.pose.position.y;
        let bound = self.bound_radius();
        if dx * dx + dy * dy > bound * bound {
            return false;
        }
        let local = self.transform().to_local(point);
        HULL.padded(HIT_BOUNDARY_TOLERANCE).contains(local)
            || (self.turret().padded(HIT_BOUNDARY_TOLERANCE).contains(local)
                && self.turret_contains(local))
    }

    fn turret_contains(&self, p: Point) -> bool {
        outline_contains(self.turret_outline(), p)
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn first_hit(&self, from: Point, delta: Point) -> Option<f64> {
        let bound = self.bound_radius();
        let to = from.offset(delta, 1.0);
        let pos = self.pose.position;
        if pos.x + bound < from.x.min(to.x)
            || pos.x - bound > from.x.max(to.x)
            || pos.y + bound < from.y.min(to.y)
            || pos.y - bound > from.y.max(to.y)
        {
            return None;
        }
        first_hit_with_transform(self.transform(), self.turret_outline(), from, delta)
    }

    #[inline]
    pub(crate) fn forward(&self) -> Point {
        self.transform().forward()
    }

    pub(crate) fn weapon_rotation(&self) -> f64 {
        (self.pose.angle_deg + 180.0).rem_euclid(360.0) - 180.0
    }

    pub(crate) fn is_blocked(&self, maze: &Maze) -> bool {
        let scale = self.tank_scale();
        let transform = self.transform();
        self.samples_hit_wall(&maze.drawn_walls())
            || self.hit_shapes().iter().any(|shape| {
                let (center, half) = shape.center_and_half();
                maze.overlaps_rotated(
                    transform.to_world(center),
                    Point::new(half.x * scale, half.y * scale),
                    transform.right,
                )
            })
    }

    fn group_blocked(&self, walls: &impl WallHitQuery, points: &[Point], expansion: f64) -> bool {
        let transform = self.transform();
        points.iter().any(|point| {
            let p = transform.to_world(Point::new(point.x * expansion, point.y * expansion));
            walls.hit_wall(p.x, p.y)
        })
    }

    pub(crate) fn advance(
        &mut self,
        maze: &Maze,
        input: TankInput,
        smooth: bool,
        effects: &mut SkidEffects<'_>,
    ) {
        self.advance_at_speed(maze, input, smooth, FORWARD_SPEED, effects);
    }

    /// 原版 4399 经典鼠标控制（`settingsUseNewMouseControl == false`，`GameTank.swf` 默认模式）：
    /// 每帧直接瞬转车体对准鼠标世界坐标 `target`，距离 > 60 像素即前进，撞墙时仅执行前后与拐角平滑纠偏，
    /// 且不做 10° 角度量化吸附。
    pub(crate) fn advance_classic_mouse(
        &mut self,
        maze: &Maze,
        input: TankInput,
        target: Point,
        smooth: bool,
        effects: &mut SkidEffects<'_>,
    ) -> bool {
        self.movement_origin = self.pose;
        let dx = target.x - self.pose.position.x;
        let dy = target.y - self.pose.position.y;
        let delta_len = crate::det_math::hypot(dx, dy);
        // 原版 gameTank.as:477-494：dx==0 && dy==0 时 aimAngle = +pi/2 => _rotation = 180.0°。
        let aim_deg = if dx == 0.0 && dy == 0.0 {
            180.0
        } else {
            crate::det_math::atan2(dy, dx).to_degrees() + 90.0
        };
        // 原版 gameTank.as:505-511：经典鼠标模式下仅由距离 > 60 决定前进，不叠加键盘前后键。
        let mut mouse_input = input;
        mouse_input.left = false;
        mouse_input.right = false;
        mouse_input.forward = delta_len > CLASSIC_MOUSE_DEADZONE;
        mouse_input.backward = false;
        self.advance_motion_inner(
            maze,
            mouse_input,
            smooth,
            FORWARD_SPEED,
            effects,
            Some(aim_deg),
        )
    }

    pub(crate) fn advance_at_speed(
        &mut self,
        maze: &Maze,
        input: TankInput,
        smooth: bool,
        forward_speed: f64,
        effects: &mut SkidEffects<'_>,
    ) -> bool {
        self.movement_origin = self.pose;
        self.advance_motion_inner(maze, input, smooth, forward_speed, effects, None)
    }

    pub(crate) fn advance_charge(
        &mut self,
        maze: &Maze,
        smooth: bool,
        forward_speed: f64,
        effects: &mut SkidEffects<'_>,
    ) -> bool {
        // 每 tick 刷新本步起点，避免冲锋中途碰墙时闪现回弹回冲锋起点。
        self.movement_origin = self.pose;
        self.advance_motion_inner(
            maze,
            TankInput {
                forward: true,
                ..TankInput::default()
            },
            smooth,
            forward_speed,
            effects,
            None,
        )
    }

    fn advance_motion_inner(
        &mut self,
        maze: &Maze,
        input: TankInput,
        smooth: bool,
        forward_speed: f64,
        effects: &mut SkidEffects<'_>,
        classic_mouse_deg: Option<f64>,
    ) -> bool {
        let walls = maze.drawn_walls();
        let unit = self.scale / 50.0;
        let forward = forward_speed * unit / STEPS as f64;
        let reverse = REVERSE_SPEED * unit / STEPS as f64;
        let move_step = f64::from(u8::from(input.forward)) * forward
            - f64::from(u8::from(input.backward)) * reverse;
        let classic_mouse = classic_mouse_deg.is_some();
        let turn_step = if classic_mouse {
            0.0
        } else {
            f64::from(i8::from(input.right) - i8::from(input.left)) * TURN_STEP
        };
        if let Some(aim_deg) = classic_mouse_deg {
            self.pose.angle_deg = flash_rotation(aim_deg);
        } else {
            self.pose.angle_deg = flash_rotation(self.pose.angle_deg);
        }
        self.sync_right();
        for _ in 0..STEPS {
            self.turn(turn_step);
            self.pose = self
                .pose
                .translated(self.movement_direction(-90.0), move_step);
        }

        let mut bumped = false;
        if self.samples_hit_wall(&walls) {
            // 还原位置；原版经典鼠标模式在初次碰墙时不回滚角度（GameTank.swf L313-325）。
            self.pose.position = self.movement_origin.position;
            let orig_rot = flash_rotation(self.movement_origin.angle_deg);
            let orig_right = right_from_angle_deg(orig_rot);
            if !classic_mouse {
                self.pose.angle_deg = orig_rot;
                self.cached_right = orig_right;
            }
            let (front, count) = self.front_samples();
            let leading: &[Point] = if move_step > 0.0 {
                &front[..count]
            } else if move_step < 0.0 {
                &REAR
            } else {
                &[]
            };
            let mut old_position = self.pose.position;
            let mut old_rotation = orig_rot;
            let mut old_right = orig_right;
            for _ in 0..STEPS {
                if !classic_mouse {
                    old_rotation = self.pose.angle_deg;
                    old_right = self.cached_right;
                    self.turn(turn_step);
                    if self.samples_hit_wall(&walls) {
                        self.pose.angle_deg = old_rotation;
                        self.cached_right = old_right;
                        bumped = true;
                    }
                } else if self.samples_hit_wall(&walls) {
                    if !smooth {
                        self.pose.angle_deg = old_rotation;
                        self.cached_right = old_right;
                    }
                    bumped = true;
                }

                old_position = self.pose.position;
                self.pose = self
                    .pose
                    .translated(self.movement_direction(-90.0), move_step);
                if self.group_blocked(&walls, leading, 1.0) {
                    self.pose.position = old_position;
                    bumped = true;
                }
            }
            self.movement_origin = TankPose::new(old_position, old_rotation);

            if smooth && bumped {
                for _ in 0..SMOOTH_ROUNDS {
                    if classic_mouse {
                        self.clear_ends(&walls, forward, reverse);
                    } else if self.pose.angle_deg == old_rotation {
                        self.clear_sides(&walls, move_step, reverse, effects.rng);
                        self.clear_ends(&walls, forward, reverse);
                        if self.samples_hit_wall(&walls) {
                            self.pose.angle_deg = old_rotation;
                            self.cached_right = old_right;
                            if self.samples_hit_wall(&walls) {
                                self.pose.position = old_position;
                            }
                        }
                    }
                    self.prevent_corner_stick(&walls, reverse);
                }
                effects.record(self, move_step);
                self.last_skid_step = TransientSkidStep(Some(move_step));
            }
        }

        if !bumped && !classic_mouse {
            let offset = (360.0 + self.pose.angle_deg) % TURN_SPEED_DEG;
            if offset != 0.0 {
                let correction = if offset < TURN_SPEED_DEG / 2.0 {
                    -offset
                } else {
                    TURN_SPEED_DEG - offset
                };
                let prev_right = self.cached_right;
                self.turn(correction);
                if self.samples_hit_wall(&walls) {
                    self.pose.angle_deg = flash_rotation(self.pose.angle_deg - correction);
                    self.cached_right = prev_right;
                }
            }
        }
        self.pose.angle_deg = self.pose.angle_deg.rem_euclid(360.0);
        self.sync_right();
        !bumped
    }

    fn turn(&mut self, delta: f64) {
        if delta != 0.0 {
            self.pose.angle_deg = flash_rotation(self.pose.angle_deg + delta);
            self.sync_right();
        }
    }

    fn movement_direction(&self, offset: f64) -> Point {
        let angle = (self.pose.angle_deg + offset) * std::f64::consts::PI / 180.0;
        Point::new(crate::det_math::cos(angle), crate::det_math::sin(angle))
    }

    fn prevent_corner_stick(&mut self, walls: &impl WallHitQuery, reverse: f64) {
        if self.group_blocked(walls, &LEFT, 1.0)
            && !self.group_blocked(walls, &RIGHT, END_PROBE_EXPANSION)
        {
            self.pose = self.pose.translated(self.movement_direction(0.0), reverse);
        } else if self.group_blocked(walls, &RIGHT, 1.0)
            && !self.group_blocked(walls, &LEFT, END_PROBE_EXPANSION)
        {
            self.pose = self
                .pose
                .translated(self.movement_direction(-180.0), reverse);
        }
    }

    fn clear_sides(
        &mut self,
        walls: &impl WallHitQuery,
        move_step: f64,
        reverse: f64,
        rng: &mut dyn GameRng,
    ) {
        let side = if self.group_blocked(walls, &LEFT, SIDE_PROBE_EXPANSION) {
            1.0
        } else if self.group_blocked(walls, &RIGHT, SIDE_PROBE_EXPANSION) {
            -1.0
        } else {
            self.turn(if rng.rand_01() <= 0.5 {
                TURN_STEP / 2.0
            } else {
                -TURN_STEP / 2.0
            });
            return;
        };
        if move_step == 0.0 {
            let direction = self.movement_direction(if side > 0.0 { 0.0 } else { -180.0 });
            self.pose = self.pose.translated(direction, reverse);
        }
        let direction = if move_step < 0.0 { -side } else { side };
        self.turn(direction * TURN_STEP);
    }

    fn clear_ends(&mut self, walls: &impl WallHitQuery, forward: f64, reverse: f64) {
        let (front, count) = self.front_samples();
        let front_hit = self.group_blocked(walls, &front[..count], END_PROBE_EXPANSION);
        let rear_hit = self.group_blocked(walls, &REAR, END_PROBE_EXPANSION);
        self.pose = match (front_hit, rear_hit) {
            (true, false) => self
                .pose
                .translated(self.movement_direction(-90.0), -reverse),
            (false, true) => self
                .pose
                .translated(self.movement_direction(-90.0), forward),
            (true, true) => {
                let left = self.group_blocked(walls, &LEFT, SIDE_PROBE_EXPANSION);
                let direction = self.movement_direction(if left { 0.0 } else { -180.0 });
                self.pose.translated(direction, reverse)
            }
            (false, false) => self.pose,
        };
    }
}

// 求飞行线段与轮廓边的交点参数。近共线时以轮廓端点投影处理切边。
fn segment_crossing(from: Point, delta: Point, a: Point, b: Point) -> Option<f64> {
    let cross = |p: Point, q: Point| p.x * q.y - p.y * q.x;
    let edge = b.offset(a, -1.0);
    let toward = a.offset(from, -1.0);
    let determinant = cross(delta, edge);
    let range = -HIT_BOUNDARY_TOLERANCE..=1.0 + HIT_BOUNDARY_TOLERANCE;
    if determinant.abs() > HIT_BOUNDARY_TOLERANCE {
        let time = cross(toward, edge) / determinant;
        let side = cross(toward, delta) / determinant;
        return (range.contains(&time) && range.contains(&side)).then_some(time.clamp(0.0, 1.0));
    }
    let length = delta.x * delta.x + delta.y * delta.y;
    if length == 0.0 || cross(toward, delta).abs() > HIT_BOUNDARY_TOLERANCE {
        return None;
    }
    [toward, b.offset(from, -1.0)]
        .into_iter()
        .map(|p| (p.x * delta.x + p.y * delta.y) / length)
        .filter(|time| range.contains(time))
        .map(|time| time.clamp(0.0, 1.0))
        .min_by(f64::total_cmp)
}

fn outline_edges(contour: &'static [(f64, f64)]) -> impl Iterator<Item = (Point, Point)> {
    contour
        .iter()
        .zip(contour.iter().cycle().skip(1))
        .map(|(&(ax, ay), &(bx, by))| (Point::new(ax, ay), Point::new(bx, by)))
}

fn outline_aabb(contour: &'static [(f64, f64)]) -> Aabb {
    let (mut min_x, mut min_y) = contour[0];
    let (mut max_x, mut max_y) = contour[0];
    for &(x, y) in &contour[1..] {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    Aabb::new(Point::new(min_x, min_y), Point::new(max_x, max_y))
}

fn outline_contains(contour: &'static [(f64, f64)], p: Point) -> bool {
    let mut inside = false;
    for (a, b) in outline_edges(contour) {
        if crate::math::squared_distance_to_line(a, b, p) <= HIT_BOUNDARY_TOLERANCE.powi(2) {
            return true;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// 实体与快照共用的按姿态命中查询：直接复用当前有效炮塔/装备轮廓（含已发射空弹架与蛮牛侧角）。
pub(crate) fn first_hit_with_outline(
    pose: TankPose,
    tank_scale: f64,
    turret_outline: &'static [(f64, f64)],
    from: Point,
    delta: Point,
) -> Option<f64> {
    first_hit_with_transform(
        TankTransform::new(pose, tank_scale),
        turret_outline,
        from,
        delta,
    )
}

fn first_hit_with_transform(
    transform: TankTransform,
    turret_outline: &'static [(f64, f64)],
    from: Point,
    delta: Point,
) -> Option<f64> {
    let local = transform.to_local(from);
    let delta = transform.local_vector(delta);
    let hull_hit = HULL
        .padded(HIT_BOUNDARY_TOLERANCE)
        .segment_entry(local, delta)
        .map(|entry| entry.time.max(0.0));
    let turret_hit = outline_aabb(turret_outline)
        .padded(HIT_BOUNDARY_TOLERANCE)
        .segment_entry(local, delta)
        .and_then(|_| {
            if outline_contains(turret_outline, local) {
                return Some(0.0);
            }
            outline_edges(turret_outline)
                .filter_map(|(a, b)| segment_crossing(local, delta, a, b))
                .min_by(f64::total_cmp)
        });
    hull_hit
        .into_iter()
        .chain(turret_hit)
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(tank: &mut Tank, maze: &Maze, input: TankInput, smooth: bool) -> bool {
        let mut effects = SkidEffects {
            rng: &mut crate::rng::SplitMix64::new(0),
            particles: &mut Vec::new(),
        };
        tank.advance_at_speed(maze, input, smooth, FORWARD_SPEED, &mut effects)
    }

    fn close(value: f64, expected: f64) {
        assert!((value - expected).abs() < 1e-8, "{value} != {expected}");
    }

    #[test]
    fn tank_geometry_uses_unscaled_points_and_precise_world_extents() {
        let tank = Tank::new(0, TankPose::new(Point::new(200.0, 100.0), 90.0), 100.0);
        let point = tank.local_to_global(Point::new(30.5, -40.5));
        close(point.x, 222.275);
        close(point.y, 116.775);
        assert_eq!(COLLISION_SAMPLES.len(), 21);
        assert_eq!(
            tank.collision_points(),
            COLLISION_SAMPLES.map(|p| tank.local_to_global(p))
        );
        assert!(tank.contains(tank.local_to_global(Point::new(8.0, -55.0))));
        assert!(!tank.contains(tank.local_to_global(Point::new(22.5, -55.0))));
        assert_eq!(COLLISION_SAMPLES[4], Point::new(-7.5, -77.5 * 11.0 / 16.0));
    }

    #[test]
    fn weapon_switch_changes_front_points_and_turret_dimensions() {
        let mut tank = Tank::new(0, TankPose::new(Point::new(50.0, 50.0), 0.0), 50.0);
        let widths_and_heights = [
            (WeaponKind::Laser, 47.9, 87.5, 8),
            (WeaponKind::Frag, 45.0, 80.0, 6),
            (WeaponKind::Gatling, 45.0, 89.95, 6),
            (WeaponKind::Homing, 45.0, 88.05, 6),
            (WeaponKind::RcMissile, 45.0, 99.0, 6),
            (WeaponKind::DeathRay, 45.0, 77.75, 6),
            (WeaponKind::Mine, 57.3, 50.2, 6),
        ];
        for (weapon, width, height, count) in widths_and_heights {
            tank.set_weapon(weapon);
            let [min, max] = weapon.turret_bounds();
            close(max.x - min.x, width);
            close(max.y - min.y, height);
            let points = tank.collision_points();
            assert_eq!(points.len(), count + 15);
            assert_eq!(points[count], tank.local_to_global(REAR[0]));
            if weapon == WeaponKind::Laser {
                assert_eq!(
                    points[6],
                    tank.local_to_global(Point::new(0.0, -87.5 * 11.5 / 16.0))
                );
                assert_eq!(
                    points[7],
                    tank.local_to_global(Point::new(0.0, -87.5 * 9.0 / 16.0))
                );
                assert_eq!(
                    points[1],
                    tank.local_to_global(Point::new(-61.0 / 2.7, -48.6))
                );
            }
        }
    }

    #[test]
    fn five_substeps_accumulate_exact_speed_and_opposed_inputs() {
        assert_eq!((STEPS, SMOOTH_ROUNDS), (5, 2));
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let s = maze.scale();
        let start = Point::new(s / 2.0, s / 2.0);
        let mut tank = Tank::new(0, TankPose::new(start, 0.0), s);
        for (input, expected) in [
            (
                TankInput {
                    forward: true,
                    ..TankInput::default()
                },
                4.0,
            ),
            (
                TankInput {
                    backward: true,
                    ..TankInput::default()
                },
                1.5,
            ),
            (
                TankInput {
                    forward: true,
                    backward: true,
                    left: true,
                    right: true,
                    fire: false,
                },
                3.0,
            ),
        ] {
            drive(&mut tank, &maze, input, true);
            close(tank.pose().position.y, start.y - expected * (s / 50.0));
            close(tank.pose().angle_deg, 0.0);
        }
        drive(
            &mut tank,
            &maze,
            TankInput {
                forward: true,
                right: true,
                ..TankInput::default()
            },
            true,
        );
        let expected_x = (1..=5)
            .map(|step| (f64::from(step) * 2.0).to_radians().sin() * 4.0 * (s / 50.0) / 5.0)
            .sum::<f64>();
        close(tank.pose().position.x, start.x + expected_x);
        close(tank.pose().angle_deg, 10.0);
    }

    #[test]
    fn full_step_only_checks_probes_at_the_final_pose() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let start = Point::new(edge + 0.20 * scale, 0.5 * scale);
        let mut tank = Tank::new(0, TankPose::new(start, 90.0), scale);
        let forward = TankInput {
            forward: true,
            ..TankInput::default()
        };
        assert!(tank.samples_hit_wall(&maze));
        assert!(drive(&mut tank, &maze, forward, false));
        close(tank.pose().position.x, start.x + 0.08 * scale);

        let start = Point::new(edge + 0.377 * scale, 0.5 * scale);
        let mut tank = Tank::new(0, TankPose::new(start, 270.0), scale);
        assert!(drive(&mut tank, &maze, forward, false));
        close(tank.pose().position.x, edge + 0.297 * scale);
        assert!(tank.is_blocked(&maze));
        assert!(!tank.samples_hit_wall(&maze));
    }

    #[test]
    fn fallback_translation_checks_only_the_leading_probes() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        for (angle, start_y, backward, distance) in [
            (180.0, edge + 0.10 * scale, false, 0.08 * scale),
            (0.0, edge + 0.20 * scale, true, 0.05 * scale),
        ] {
            let start = Point::new(scale / 2.0, start_y);
            let mut tank = Tank::new(0, TankPose::new(start, angle), scale);
            let input = TankInput {
                forward: !backward,
                backward,
                ..TankInput::default()
            };
            assert!(!drive(&mut tank, &maze, input, false));
            close(tank.pose().position.y, start.y + distance);
            assert!(tank.samples_hit_wall(&maze));
        }
    }

    #[test]
    fn clear_tanks_snap_to_ten_degree_angles_when_the_probes_allow_it() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let center = Point::new(scale / 2.0, scale / 2.0);
        for (angle, expected) in [(4.9, 0.0), (5.0, 10.0), (356.0, 0.0)] {
            let mut tank = Tank::new(0, TankPose::new(center, angle), scale);
            drive(&mut tank, &maze, TankInput::default(), false);
            close(tank.pose().angle_deg, expected);
        }

        let edge = maze.wall_thickness() / 2.0;
        let start = Point::new(center.x, edge + 0.295 * scale);
        let mut tank = Tank::new(0, TankPose::new(start, 14.0), scale);
        assert!(!tank.samples_hit_wall(&maze));
        drive(&mut tank, &maze, TankInput::default(), true);
        close(tank.pose().angle_deg, 14.0);
    }

    #[test]
    fn two_rounds_clear_the_front_without_crossing_the_wall() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let start = Point::new(scale / 2.0, edge + scale * 0.295);
        let mut hard = Tank::new(0, TankPose::new(start, 0.0), scale);
        let mut smooth = hard.clone();
        let input = TankInput {
            forward: true,
            ..TankInput::default()
        };
        drive(&mut hard, &maze, input, false);
        drive(&mut smooth, &maze, input, true);
        assert_eq!(hard.pose().position, start);
        assert!(smooth.pose().position.y > hard.pose().position.y);
        assert!(!smooth.samples_hit_wall(&maze));
    }

    #[test]
    fn corner_push_checks_clearance_on_the_opposite_side() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let reverse = REVERSE_SPEED * scale / 50.0 / STEPS as f64;
        let left_x = edge + 0.165 * scale;
        for (x, direction) in [(left_x, 1.0), (scale - left_x, -1.0)] {
            let start = Point::new(x, scale / 2.0);
            let mut tank = Tank::new(0, TankPose::new(start, 0.0), scale);
            tank.prevent_corner_stick(&maze, reverse);
            close(tank.pose().position.x, x + direction * reverse);
            assert!(!tank.samples_hit_wall(&maze));
        }

        let start = TankPose::new(Point::new(edge + 0.22 * scale, edge + 0.235 * scale), 315.0);
        let mut tank = Tank::new(0, start, scale);
        assert!(tank.group_blocked(&maze, &LEFT, 1.0));
        assert!(!tank.group_blocked(&maze, &RIGHT, 1.0));
        assert!(tank.group_blocked(&maze, &RIGHT, END_PROBE_EXPANSION));
        tank.prevent_corner_stick(&maze, reverse);
        assert_eq!(tank.pose(), start);
    }

    #[test]
    fn classic_mouse_aims_360_instantly_and_drives_only_beyond_60px() {
        let maze = Maze::from_passages(
            3,
            3,
            &[
                (crate::maze::Cell::new(0, 1), crate::maze::Cell::new(1, 1)),
                (crate::maze::Cell::new(1, 1), crate::maze::Cell::new(2, 1)),
                (crate::maze::Cell::new(1, 0), crate::maze::Cell::new(1, 1)),
                (crate::maze::Cell::new(1, 1), crate::maze::Cell::new(1, 2)),
            ],
        )
        .unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(crate::maze::Cell::new(1, 1)).unwrap();
        let mut tank = Tank::new(0, TankPose::new(center, 0.0), scale);
        let mut rng = crate::rng::SplitMix64::new(0);
        let mut particles = Vec::new();
        let mut effects = SkidEffects {
            rng: &mut rng,
            particles: &mut particles,
        };

        // 1. Inside 60px deadzone: instant continuous aim (e.g. ~127 deg) without translating!
        let close_target = Point::new(center.x + 24.0, center.y + 18.0);
        tank.advance_classic_mouse(&maze, TankInput::default(), close_target, true, &mut effects);
        let expected_deg = (18.0_f64.atan2(24.0).to_degrees() + 90.0).rem_euclid(360.0);
        close(tank.pose().angle_deg, expected_deg);
        close(tank.pose().position.x, center.x);
        close(tank.pose().position.y, center.y);

        // 2. Beyond 60px: instant 180-deg flip + immediate forward motion on the very same tick!
        let far_target = Point::new(center.x - 100.0, center.y);
        tank.advance_classic_mouse(&maze, TankInput::default(), far_target, true, &mut effects);
        close(tank.pose().angle_deg, 270.0);
        assert!(
            tank.pose().position.x < center.x - 1.0,
            "expected immediate forward motion toward cursor: {:?}",
            tank.pose().position
        );
    }

    #[test]
    fn classic_mouse_smooth_wall_spin_clears_wall_without_tunneling() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let start = Point::new(scale - edge - 0.24 * scale, scale / 2.0);
        let mut tank = Tank::new(0, TankPose::new(start, 0.0), scale);
        let mut rng = crate::rng::SplitMix64::new(0);
        let mut particles = Vec::new();

        // Point barrel directly into the right wall; smooth collision should keep aim and push left
        let wall_target = Point::new(start.x + 40.0, start.y);
        for _ in 0..8 {
            let mut effects = SkidEffects {
                rng: &mut rng,
                particles: &mut particles,
            };
            tank.advance_classic_mouse(&maze, TankInput::default(), wall_target, true, &mut effects);
        }
        close(tank.pose().angle_deg, 90.0);
        assert!(tank.pose().position.x < start.x);
        assert!(tank.pose().position.x > 0.0 && tank.pose().position.x < scale);
        assert!(!tank.samples_hit_wall(&maze));
    }
}

#[cfg(test)]
#[path = "sdk_facts.rs"]
mod sdk_facts;
