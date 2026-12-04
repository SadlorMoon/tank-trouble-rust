use std::collections::HashMap;
use tank_core::battle::{FROZEN_TICKS, RESET_TICKS};
use tank_core::equipment::ELTOROCHARGETIME;
use tank_core::special::{FRAGFRAGMENTS, MINEDETONATETIME, MINEFRAGMENTS};
use tank_core::{
    EquipmentSnapshot, GameRng, MineSnapshot, Point, ProjectileKind, RenderSnapshot, RoundPhase,
    SplitMix64, TankPose, ToroPhase, WeaponKind,
};
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point as SkPoint, RadialGradient, SpreadMode, Stroke,
    Transform,
};

use crate::interpolate::RenderFrame;

use super::{color, local, polyline, translated, Canvas, TankColors, WHITE};

const BLACK: u32 = 0;
const DUST: u32 = 0xAAAAAA;
const GRAY_STEP: u32 = 0x111111;
const TANK_SMOKE_CLOUDS: usize = 10;
const TANK_FRAGMENTS: usize = 8;
const FRAG_SMOKE_CLOUDS: usize = 10;
const BULLET_POOF_CLOUDS: usize = 20;
const GATLING_POOF_CLOUDS: usize = 10;
const MISSILE_IMPACT_CLOUDS: usize = 20;
const CRATE_DUST_CLOUDS: usize = 20;
const CRATE_PUFF_CLOUDS: usize = 10;
const MISSILE_SMOKE_CLOUDS: usize = 5;
const TORO_SNORTS: usize = 15;
const TORO_SNORT_TICKS: u32 = 5;
const AIMER_SEGMENTS: usize = 100;

#[derive(Clone, Copy)]
struct CloudStyle {
    diameter: f64,
    growth: f64,
    damping: f64,
    fade: (f64, f64),
    ground: bool,
    soft: bool,
    wall_damp: bool,
}

// 对齐 02_main_loop_and_maze.as:938-965：15*unit 深炭黑烟云，_xscale+=2, _alpha-=3-2*rand, vel*=0.93
const EXPLOSION: CloudStyle = CloudStyle {
    diameter: 16.0,
    growth: 0.032,
    damping: 0.93,
    fade: (3.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: false,
};
// 对齐 frag_bomb.as:55-83 & mine.as:47-75：破片/地雷起爆烟雾与坦克爆炸同为 15*unit 深灰黑大烟
const FRAG_SMOKE: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.03,
    damping: 0.93,
    fade: (3.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: false,
};
// 对齐 bullet.as:130-173 / homing_missile.as:356-403 / rc_missile.as:238-285：到期 Poof 渐隐烟雾
const POOF_SMOKE: CloudStyle = CloudStyle {
    diameter: 5.0,
    growth: 0.02,
    damping: 0.93,
    fade: (15.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: true,
};
// 对齐 gatling_bullet.as:106-149：加特林弹到期细烟雾
const GATLING_POOF_SMOKE: CloudStyle = CloudStyle {
    diameter: 2.2,
    ..POOF_SMOKE
};
const LANDING: CloudStyle = CloudStyle {
    diameter: 10.0,
    growth: 0.02,
    damping: 0.85,
    fade: (4.0, 2.0),
    ground: true,
    soft: false,
    wall_damp: false,
};
const PUFF: CloudStyle = CloudStyle {
    diameter: 15.0,
    fade: (8.0, 5.0),
    ..LANDING
};
const DEBRIS_SMOKE: CloudStyle = CloudStyle {
    diameter: 3.5,
    damping: 0.9,
    fade: (3.4, 1.4),
    soft: false,
    ..EXPLOSION
};
const EXHAUST: CloudStyle = CloudStyle {
    diameter: 5.2,
    growth: 0.036,
    damping: 0.96,
    fade: (2.1, 2.5),
    soft: false,
    ..EXPLOSION
};
const SNORT: CloudStyle = CloudStyle {
    diameter: 6.0,
    growth: 0.065,
    damping: 0.85,
    fade: (10.0, 10.0),
    ground: true,
    soft: true,
    wall_damp: false,
};
const TORO_EXHAUST: CloudStyle = CloudStyle {
    diameter: 7.0,
    damping: 0.83,
    fade: (8.2, 1.4),
    ..SNORT
};
const MUZZLE_SMOKE: CloudStyle = CloudStyle {
    fade: (9.0, 4.0),
    ..EXHAUST
};
// 对齐 02_main_loop_and_maze.as:1463-1498 & 1581-1616：追踪/遥控导弹发射瞬间 15 团 8*unit 灰烟
const MISSILE_LAUNCH_SMOKE: CloudStyle = CloudStyle {
    diameter: 8.0,
    growth: 0.02,
    damping: 0.90,
    fade: (4.0, 3.0),
    ground: false,
    soft: false,
    wall_damp: false,
};

struct Cloud {
    position: Point,
    velocity: Point,
    rgb: u32,
    team_target: Option<usize>,
    alpha: f64,
    radius: f64,
    growth: f64,
    style: CloudStyle,
}

impl Cloud {
    fn tick(&mut self, snapshot: &RenderSnapshot, grid: &VfxWallGrid, rng: &mut SplitMix64) -> bool {
        self.radius += self.growth;
        self.alpha -= self.style.fade.0 - rng.rand_01() * self.style.fade.1;
        self.velocity = scaled(self.velocity, self.style.damping);
        self.position = translated(self.position, self.velocity);
        if self.style.wall_damp && grid.hit_wall(snapshot, self.position) {
            self.velocity = scaled(self.velocity, 0.25);
        }
        self.alpha > 0.0
    }
}

struct Debris {
    owner: usize,
    track: bool,
    corners: [Point; 4],
    position: Point,
    velocity: Point,
    angle: f64,
    spin: f64,
    age: u32,
    alpha: f64,
    active: bool,
}

impl Debris {
    fn new(owner: usize, center: Point, unit: f64, rng: &mut SplitMix64) -> Self {
        let direction = rng.rand_01() * std::f64::consts::TAU;
        let speed = (1.0 + rng.rand_01() * 3.0) * unit / 1.5;
        let velocity = Point::new(direction.cos() * speed, direction.sin() * speed);
        // 对齐 02_main_loop_and_maze.as:992-1006：4 个随机顶点 [-5..4] 去中心化，初始 alpha=100
        let raw = [0; 4].map(|_| {
            Point::new(
                f64::from(rng.rand_int(10)) - 5.0,
                f64::from(rng.rand_int(10)) - 5.0,
            )
        });
        let cx = (raw[0].x + raw[1].x + raw[2].x + raw[3].x) / 4.0;
        let cy = (raw[0].y + raw[1].y + raw[2].y + raw[3].y) / 4.0;
        let corners = raw.map(|p| Point::new(p.x - cx, p.y - cy));
        Self {
            owner,
            track: rng.rand_01() > 0.4,
            corners,
            position: Point::new(
                center.x + velocity.x * f64::from(2 + rng.rand_int(5)),
                center.y + velocity.y * f64::from(2 + rng.rand_int(5)),
            ),
            velocity,
            angle: f64::from(rng.rand_int(360)),
            spin: signed(rng) * 60.0,
            age: 0,
            alpha: 100.0,
            active: true,
        }
    }

    fn tick(&mut self, snapshot: &RenderSnapshot, grid: &VfxWallGrid, unit: f64) {
        self.age += 1;
        if self.active {
            let next = translated(self.position, self.velocity);
            let next_angle = self.angle + self.spin * 0.97;
            // Sample the swept corners so small-scale fragments cannot jump through walls.
            let travel = self.velocity.x.hypot(self.velocity.y) / unit;
            let spin_travel = self.spin.to_radians().abs() * 7.0;
            let steps = (2.0 * (travel + spin_travel)).ceil().max(1.0) as u32;
            for step in 1..=steps {
                let fraction = f64::from(step) / f64::from(steps);
                let position = between(self.position, next, fraction);
                let angle = self.angle + (next_angle - self.angle) * fraction;
                if self
                    .corners
                    .iter()
                    .any(|point| grid.hit_wall(snapshot, local(position, angle, unit, point.x, point.y)))
                {
                    self.active = false;
                    break;
                }
            }
            if self.active {
                self.position = next;
                self.angle = next_angle;
            }
            self.velocity = scaled(self.velocity, 0.97);
            self.spin *= 0.97;
        }
        if !self.active || self.age >= 100 || magnitude(self.velocity) < 0.6 * unit {
            self.alpha -= 5.0;
        }
    }
}

/// 轻量墙段空间网格：避免云烟/碎片/死光每帧 O(N*W) 线性扫描所有迷宫墙段。
#[derive(Default)]
pub(super) struct VfxWallGrid {
    key: Option<(usize, usize, u64, u32, u32, u64)>,
    width: usize,
    height: usize,
    inv_scale: f64,
    half: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    offsets: Vec<u32>,
    indices: Vec<u32>,
}

impl VfxWallGrid {
    fn sync(&mut self, snapshot: &RenderSnapshot) {
        let walls = snapshot.wall_segments();
        let (w, h) = snapshot.dimensions();
        let key = (
            walls.as_ptr() as usize,
            walls.len(),
            snapshot.wall_thickness().to_bits(),
            w,
            h,
            snapshot.scale().to_bits(),
        );
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let width = (w as usize).max(1);
        let height = (h as usize).max(1);
        let scale = snapshot.scale().max(1.0);
        let inv_scale = 1.0 / scale;
        let half = snapshot.wall_thickness() / 2.0;
        self.width = width;
        self.height = height;
        self.inv_scale = inv_scale;
        self.half = half;

        let cell_count = width * height;
        self.offsets.clear();
        self.offsets.resize(cell_count + 1, 0);
        if walls.is_empty() {
            self.min_x = 1.0;
            self.max_x = -1.0;
            self.min_y = 1.0;
            self.max_y = -1.0;
            self.indices.clear();
            return;
        }

        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let max_cx = width as isize - 1;
        let max_cy = height as isize - 1;

        for wall in walls {
            let (s, e) = (wall.start(), wall.end());
            let wx0 = s.x - half;
            let wx1 = e.x + half;
            let wy0 = s.y - half;
            let wy1 = e.y + half;
            min_x = min_x.min(wx0);
            max_x = max_x.max(wx1);
            min_y = min_y.min(wy0);
            max_y = max_y.max(wy1);
            let cx0 = ((wx0 * inv_scale).floor() as isize).clamp(0, max_cx) as usize;
            let cx1 = ((wx1 * inv_scale).floor() as isize).clamp(0, max_cx) as usize;
            let cy0 = ((wy0 * inv_scale).floor() as isize).clamp(0, max_cy) as usize;
            let cy1 = ((wy1 * inv_scale).floor() as isize).clamp(0, max_cy) as usize;
            for cy in cy0..=cy1 {
                let row = cy * width;
                for cx in cx0..=cx1 {
                    self.offsets[row + cx + 1] += 1;
                }
            }
        }
        self.min_x = min_x;
        self.max_x = max_x;
        self.min_y = min_y;
        self.max_y = max_y;

        for i in 1..=cell_count {
            self.offsets[i] += self.offsets[i - 1];
        }
        let total = self.offsets[cell_count] as usize;
        self.indices.clear();
        self.indices.resize(total, 0);
        let mut cursor = self.offsets[..cell_count].to_vec();
        for (idx, wall) in walls.iter().enumerate() {
            let (s, e) = (wall.start(), wall.end());
            let cx0 = (((s.x - half) * inv_scale).floor() as isize).clamp(0, max_cx) as usize;
            let cx1 = (((e.x + half) * inv_scale).floor() as isize).clamp(0, max_cx) as usize;
            let cy0 = (((s.y - half) * inv_scale).floor() as isize).clamp(0, max_cy) as usize;
            let cy1 = (((e.y + half) * inv_scale).floor() as isize).clamp(0, max_cy) as usize;
            for cy in cy0..=cy1 {
                let row = cy * width;
                for cx in cx0..=cx1 {
                    let pos = &mut cursor[row + cx];
                    self.indices[*pos as usize] = idx as u32;
                    *pos += 1;
                }
            }
        }
    }

    fn hit_wall(&self, snapshot: &RenderSnapshot, point: Point) -> bool {
        if point.x < self.min_x
            || point.x > self.max_x
            || point.y < self.min_y
            || point.y > self.max_y
        {
            return false;
        }
        let cx = ((point.x * self.inv_scale).floor() as isize)
            .clamp(0, self.width as isize - 1) as usize;
        let cy = ((point.y * self.inv_scale).floor() as isize)
            .clamp(0, self.height as isize - 1) as usize;
        let cell = cy * self.width + cx;
        let start = self.offsets[cell] as usize;
        let end = self.offsets[cell + 1] as usize;
        let walls = snapshot.wall_segments();
        let half = self.half;
        for &idx in &self.indices[start..end] {
            let wall = walls[idx as usize];
            let (s, e) = (wall.start(), wall.end());
            if (s.x - half..=e.x + half).contains(&point.x)
                && (s.y - half..=e.y + half).contains(&point.y)
            {
                return true;
            }
        }
        false
    }

    fn for_each_wall_in_segment(
        &self,
        snapshot: &RenderSnapshot,
        a: Point,
        b: Point,
        scratch: &mut Vec<u32>,
        mut f: impl FnMut(tank_core::WallSegment),
    ) {
        let walls = snapshot.wall_segments();
        if walls.is_empty() || self.width == 0 || self.height == 0 {
            return;
        }
        let sx0 = a.x.min(b.x);
        let sx1 = a.x.max(b.x);
        let sy0 = a.y.min(b.y);
        let sy1 = a.y.max(b.y);
        if sx1 < self.min_x || sx0 > self.max_x || sy1 < self.min_y || sy0 > self.max_y {
            return;
        }
        let max_cx = self.width as isize - 1;
        let max_cy = self.height as isize - 1;
        let cx0 = ((sx0 * self.inv_scale).floor() as isize).clamp(0, max_cx) as usize;
        let cx1 = ((sx1 * self.inv_scale).floor() as isize).clamp(0, max_cx) as usize;
        let cy0 = ((sy0 * self.inv_scale).floor() as isize).clamp(0, max_cy) as usize;
        let cy1 = ((sy1 * self.inv_scale).floor() as isize).clamp(0, max_cy) as usize;
        if cx0 == cx1 && cy0 == cy1 {
            let cell = cy0 * self.width + cx0;
            let start = self.offsets[cell] as usize;
            let end = self.offsets[cell + 1] as usize;
            for &idx in &self.indices[start..end] {
                f(walls[idx as usize]);
            }
            return;
        }
        scratch.clear();
        for cy in cy0..=cy1 {
            let row = cy * self.width;
            for cx in cx0..=cx1 {
                let cell = row + cx;
                let start = self.offsets[cell] as usize;
                let end = self.offsets[cell + 1] as usize;
                scratch.extend_from_slice(&self.indices[start..end]);
            }
        }
        scratch.sort_unstable();
        scratch.dedup();
        for &idx in scratch.iter() {
            f(walls[idx as usize]);
        }
    }
}

const CLOUD_TEX_SIZE: u32 = 32;
const CLOUD_TEX_CENTER: f32 = 16.0;
const CLOUD_TEX_RADIUS: f32 = 15.0;
const CLOUD_1TO1_MAX_RADIUS: u16 = 64;
const CLOUD_1TO1_CACHE_CAP: usize = 512;

const SHIELD_TEX_CENTER: f32 = 32.0;
const SHIELD_TEX_RADIUS: f32 = 30.0;
const SHIELD_WAVE_OUTER_RATIO: f32 = 0.62;
const SHIELD_1TO1_MAX_RADIUS: u16 = 160;
const SHIELD_1TO1_CACHE_CAP: usize = 256;

fn quantize_radius(r: f32, max_r: u16) -> Option<u16> {
    let r = r.round();
    if r < 1.0 || r > f32::from(max_r) {
        return None;
    }
    let ri = r as u16;
    if ri <= 16 {
        Some(ri)
    } else {
        Some((ri + 1) & !1)
    }
}

fn bake_cloud_sprite_radius(soft: bool, rgb: u32, radius_px: u16) -> Option<Pixmap> {
    let r = f32::from(radius_px);
    let half = u32::from(radius_px) + 1;
    let size = half * 2;
    let c = half as f32;
    let mut pix = Pixmap::new(size, size)?;
    let center = SkPoint::from_xy(c, c);
    let path = PathBuilder::from_circle(c, c, r)?;
    let stops = if soft {
        gradient_stops(&[
            (0.0, rgb, 255),
            (0.26, rgb, 191),
            (0.71, rgb, 42),
            (1.0, rgb, 0),
        ])
    } else {
        gradient_stops(&[
            (0.0, rgb, 255),
            (0.68, rgb, 223),
            (0.92, rgb, 153),
            (1.0, rgb, 0),
        ])
    };
    let shader = RadialGradient::new(
        center,
        center,
        r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    Some(pix)
}

fn bake_shield_base_radius(tint: u32, radius_px: u16) -> Option<Pixmap> {
    let r = f32::from(radius_px);
    let half = u32::from(radius_px) + 1;
    let size = half * 2;
    let c = half as f32;
    let mut pix = Pixmap::new(size, size)?;
    let center = SkPoint::from_xy(c, c);
    let path = PathBuilder::from_circle(c, c, r)?;
    let stops = gradient_stops(&[
        (0.0, tint, 130),
        (0.88, tint, 130),
        (0.98, tint, 115),
        (1.0, tint, 0),
    ]);
    let shader = RadialGradient::new(
        center,
        center,
        r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    Some(pix)
}

fn bake_shield_wave_radius(phase_idx: u8, full_radius_px: u16) -> Option<Pixmap> {
    let full_r = f32::from(full_radius_px);
    let crop_r = (full_r * SHIELD_WAVE_OUTER_RATIO).ceil().max(2.0);
    let half = crop_r as u32 + 1;
    let size = half * 2;
    let c = half as f32;
    let mut pix = Pixmap::new(size, size)?;
    let center = SkPoint::from_xy(c, c);
    let path = PathBuilder::from_circle(c, c, crop_r)?;
    let phase = f64::from(phase_idx) / 30.0;
    let peak = (0.08 + 0.34 * phase) as f32;
    let inner = (peak - 0.14).max(0.0);
    let outer = (peak + 0.18).min(0.85);
    let stops = gradient_stops(&[
        (0.0, WHITE, 18),
        (inner, WHITE, 24),
        (peak, WHITE, 148),
        (outer, WHITE, 0),
        (1.0, WHITE, 0),
    ]);
    let shader = RadialGradient::new(
        center,
        center,
        full_r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    Some(pix)
}

fn bake_shield_base_sprite(tint: u32) -> Option<Pixmap> {
    bake_shield_base_radius(tint, SHIELD_TEX_RADIUS as u16)
}

fn bake_shield_wave_sprite(phase_idx: u8) -> Option<Pixmap> {
    bake_shield_wave_radius(phase_idx, SHIELD_TEX_RADIUS as u16)
}

fn bake_cloud_sprite(soft: bool, rgb: u32) -> Option<Pixmap> {
    let mut pix = Pixmap::new(CLOUD_TEX_SIZE, CLOUD_TEX_SIZE)?;
    let center = SkPoint::from_xy(CLOUD_TEX_CENTER, CLOUD_TEX_CENTER);
    let path = PathBuilder::from_circle(CLOUD_TEX_CENTER, CLOUD_TEX_CENTER, CLOUD_TEX_RADIUS)?;
    let stops = if soft {
        gradient_stops(&[
            (0.0, rgb, 255),
            (0.26, rgb, 191),
            (0.71, rgb, 42),
            (1.0, rgb, 0),
        ])
    } else {
        gradient_stops(&[
            (0.0, rgb, 255),
            (0.68, rgb, 223),
            (0.92, rgb, 153),
            (1.0, rgb, 0),
        ])
    };
    let shader = RadialGradient::new(
        center,
        center,
        CLOUD_TEX_RADIUS,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    Some(pix)
}

fn same_vfx_snapshot(a: &RenderSnapshot, b: &RenderSnapshot) -> bool {
    if a.round_number() != b.round_number()
        || a.tick() != b.tick()
        || a.phase() != b.phase()
        || a.dimensions() != b.dimensions()
        || a.scale().to_bits() != b.scale().to_bits()
        || !std::ptr::eq(a.wall_segments(), b.wall_segments())
        || a.tanks().len() != b.tanks().len()
        || a.bullets().len() != b.bullets().len()
        || a.projectiles().len() != b.projectiles().len()
        || a.crates().len() != b.crates().len()
        || a.mines().len() != b.mines().len()
        || a.lasers().len() != b.lasers().len()
        || a.death_rays().len() != b.death_rays().len()
        || a.equipment().len() != b.equipment().len()
    {
        return false;
    }
    if a.tanks().iter().zip(b.tanks()).any(|(x, y)| {
        x.id != y.id
            || x.alive != y.alive
            || x.weapon != y.weapon
            || x.pose != y.pose
            || x.score != y.score
    }) {
        return false;
    }
    a.bullets() == b.bullets()
        && a.projectiles() == b.projectiles()
        && a.crates() == b.crates()
        && a.mines() == b.mines()
        && a.lasers() == b.lasers()
        && a.death_rays() == b.death_rays()
        && a.equipment() == b.equipment()
}

struct Flash {
    position: Point,
    muzzle_angle: Option<f64>,
    radius: f64,
    age: u8,
    lifetime: u8,
}

#[derive(Clone, Copy)]
enum SparkColor {
    Team(usize),
    Charcoal,
    WallChip,
    Ember,
}

struct Spark {
    position: Point,
    velocity: Point,
    radius: f64,
    color: SparkColor,
    age: u8,
    lifetime: u8,
}

impl Spark {
    fn tick(&mut self) -> bool {
        self.age += 1;
        self.position = translated(self.position, self.velocity);
        self.velocity = scaled(self.velocity, 0.89);
        self.age < self.lifetime
    }
}

struct TrailSegment {
    from: Point,
    to: Point,
    owner: usize,
    life: u8,
    max_life: u8,
    width_scale: f32,
}

pub(super) struct Vfx {
    previous: Option<RenderSnapshot>,
    clouds: Vec<Cloud>,
    debris: Vec<Debris>,
    flashes: Vec<Flash>,
    sparks: Vec<Spark>,
    trails: Vec<TrailSegment>,
    mine_blink_started: Vec<Option<u64>>,
    last_shots: Vec<Option<(WeaponKind, u64)>>,
    rng: SplitMix64,
    shake: f64,
    offset: Point,
    wall_grid: VfxWallGrid,
    cloud_sprites: HashMap<(bool, u32), Pixmap>,
    cloud_1to1_sprites: HashMap<(bool, u32, u16), Pixmap>,
    shield_base_sprites: HashMap<u32, Pixmap>,
    shield_wave_sprites: [Option<Pixmap>; 30],
    shield_base_1to1: HashMap<(u32, u16), Pixmap>,
    shield_wave_1to1: HashMap<(u8, u16), Pixmap>,
}

impl Default for Vfx {
    fn default() -> Self {
        Self {
            previous: None,
            clouds: Vec::new(),
            debris: Vec::new(),
            flashes: Vec::new(),
            sparks: Vec::new(),
            trails: Vec::new(),
            mine_blink_started: Vec::new(),
            last_shots: Vec::new(),
            rng: SplitMix64::new(0x4399),
            shake: 0.0,
            offset: Point::new(0.0, 0.0),
            wall_grid: VfxWallGrid::default(),
            cloud_sprites: HashMap::new(),
            cloud_1to1_sprites: HashMap::new(),
            shield_base_sprites: HashMap::new(),
            shield_wave_sprites: std::array::from_fn(|_| None),
            shield_base_1to1: HashMap::new(),
            shield_wave_1to1: HashMap::new(),
        }
    }
}

impl Vfx {
    pub(super) fn wall_grid(&self) -> &VfxWallGrid {
        &self.wall_grid
    }

    pub(super) fn cloud_count(&self) -> usize {
        self.clouds.len()
    }

    pub(super) fn spark_count(&self) -> usize {
        self.sparks.len()
    }

    pub(super) fn update(&mut self, snapshot: &RenderSnapshot) {
        self.wall_grid.sync(snapshot);
        if self
            .previous
            .as_ref()
            .is_some_and(|prev| same_vfx_snapshot(prev, snapshot))
        {
            return;
        }
        let previous = self.previous.take();
        let Some(previous) = previous.filter(|old| {
            old.round_number() == snapshot.round_number() && old.tick() <= snapshot.tick()
        }) else {
            self.clouds.clear();
            self.debris.clear();
            self.flashes.clear();
            self.sparks.clear();
            self.trails.clear();
            self.mine_blink_started.clear();
            self.last_shots.clear();
            self.last_shots.resize(snapshot.tanks().len(), None);
            self.update_mine_timers(None, snapshot);
            self.shake = 0.0;
            self.offset = Point::new(0.0, 0.0);
            self.rng = SplitMix64::new(0x4399);
            self.previous = Some(snapshot.clone());
            return;
        };

        let unit = snapshot.scale() / 50.0;
        let active_ticks = effect_tick(snapshot).saturating_sub(effect_tick(&previous));
        self.update_mine_timers(Some(&previous), snapshot);
        self.last_shots.resize(snapshot.tanks().len(), None);
        for tank in snapshot.tanks() {
            let shot = &mut self.last_shots[tank.id];
            if !tank.alive || shot.is_some_and(|(weapon, _)| weapon != tank.weapon) {
                *shot = None;
            }
        }
        if !previous.frozen() {
            for _ in 0..active_ticks {
                if self.clouds.is_empty()
                    && self.debris.is_empty()
                    && self.flashes.is_empty()
                    && self.sparks.is_empty()
                {
                    break;
                }
                self.advance_particles(snapshot, unit);
            }
            let old_shake = self.shake;
            self.shake = (self.shake - 0.5 * active_ticks as f64).max(0.0);
            self.transitions(&previous, snapshot, unit);
            if active_ticks > 0 && !snapshot.frozen() {
                self.emit_continuous(&previous, snapshot, unit);
            }
            if active_ticks > 0 || self.shake != old_shake {
                let mut shake_rng = SplitMix64::new(effect_tick(snapshot) ^ 0xB9B3);
                self.offset = scaled(jitter(&mut shake_rng), self.shake / 2.0);
            }
        }
        if !previous.frozen() && active_ticks > 0 {
            for seg in &mut self.trails {
                seg.life = seg.life.saturating_sub(active_ticks.min(u64::from(u8::MAX)) as u8);
            }
            self.trails.retain(|seg| seg.life > 0);
            if !snapshot.frozen() {
                let step_ticks = active_ticks as f64;
                for bullet in snapshot.bullets() {
                    let max_step = magnitude(bullet.velocity) * step_ticks + 3.0 * unit;
                    let prev_pos = previous
                        .bullets()
                        .iter()
                        .filter(|old| old.owner == bullet.owner)
                        .map(|old| old.position)
                        .filter(|&p| distance(p, bullet.position) <= max_step)
                        .min_by(|&a, &b| {
                            distance(a, bullet.position).total_cmp(&distance(b, bullet.position))
                        });
                    if let Some(from) = prev_pos {
                        if !self.wall_grid.hit_wall(snapshot, between(from, bullet.position, 0.5)) {
                            self.trails.push(TrailSegment {
                                from,
                                to: bullet.position,
                                owner: bullet.owner,
                                life: 16,
                                max_life: 16,
                                width_scale: 1.15,
                            });
                        }
                    }
                }
                for proj in snapshot.projectiles() {
                    // 破片数量高达 40 且导弹自带原版浓烟，轨迹线仅对破片弹与加特林启用，避免海胆/穿烟杂乱感
                    let (life, width_scale) = match proj.kind {
                        ProjectileKind::FragBomb => (16_u8, 1.35_f32),
                        ProjectileKind::Gatling => (8_u8, 0.75_f32),
                        _ => continue,
                    };
                    let max_step = magnitude(proj.velocity) * step_ticks + 3.0 * unit;
                    let prev_pos = previous
                        .projectiles()
                        .iter()
                        .filter(|old| old.owner == proj.owner && old.kind == proj.kind)
                        .map(|old| old.position)
                        .filter(|&p| distance(p, proj.position) <= max_step)
                        .min_by(|&a, &b| {
                            distance(a, proj.position).total_cmp(&distance(b, proj.position))
                        });
                    if let Some(from) = prev_pos {
                        if !self.wall_grid.hit_wall(snapshot, between(from, proj.position, 0.5)) {
                            self.trails.push(TrailSegment {
                                from,
                                to: proj.position,
                                owner: proj.owner,
                                life,
                                max_life: life,
                                width_scale,
                            });
                        }
                    }
                }
            }
        }
        self.previous = Some(snapshot.clone());
    }

    fn update_mine_timers(&mut self, previous: Option<&RenderSnapshot>, snapshot: &RenderSnapshot) {
        let tick = effect_tick(snapshot);
        let previous_tick = previous.map_or(tick, effect_tick);
        let old_mines = previous.map_or(&[][..], RenderSnapshot::mines);
        // Once the warning light activates, match settled mines in creation order.
        let mut old = old_mines
            .iter()
            .zip(self.mine_blink_started.iter().copied());
        self.mine_blink_started = snapshot
            .mines()
            .iter()
            .map(|mine| {
                (mine.deadly_delay <= 1).then(|| {
                    let mut candidates = old.clone();
                    let matched = candidates.find(|(prior, _)| {
                        prior.owner == mine.owner
                            && prior.position == mine.position
                            && prior.angle_deg == mine.angle_deg
                            && prior.detonation_left.is_none_or(|left| {
                                mine.detonation_left.is_some_and(|new| new <= left)
                            })
                    });
                    if let Some((prior, started)) = matched {
                        old = candidates;
                        let delay = u64::from(prior.deadly_delay.saturating_sub(1));
                        return started.unwrap_or((previous_tick + delay).min(tick));
                    }
                    tick
                })
            })
            .collect();
    }

    pub(super) fn mine_active_ticks(&self, index: usize, snapshot: &RenderSnapshot) -> Option<u32> {
        let started = self.mine_blink_started[index]?;
        Some((effect_tick(snapshot).saturating_sub(started) % 20) as u32)
    }

    pub(super) fn shot_age(
        &self,
        snapshot: &RenderSnapshot,
        owner: usize,
        weapon: WeaponKind,
    ) -> Option<u64> {
        let (fired_weapon, tick) = self.last_shots[owner]?;
        (fired_weapon == weapon).then(|| effect_tick(snapshot).saturating_sub(tick))
    }

    pub(super) fn screen_offset(&self, scale: f32) -> (i32, i32) {
        let scale = f64::from(scale);
        (
            (self.offset.x * scale).round() as i32,
            (self.offset.y * scale).round() as i32,
        )
    }

    fn advance_particles(&mut self, snapshot: &RenderSnapshot, unit: f64) {
        let grid = &self.wall_grid;
        let rng = &mut self.rng;
        self.clouds
            .retain_mut(|cloud| cloud.tick(snapshot, grid, rng));
        self.sparks.retain_mut(Spark::tick);
        self.flashes.retain_mut(|flash| {
            flash.age += 1;
            flash.age < flash.lifetime
        });
        for fragment in &mut self.debris {
            // 对齐 02_main_loop_and_maze.as:1022-1035：spawnCounter % 3 != 0（每 3 帧中 2 帧）拖深炭黑烟尾
            if fragment.active && !(fragment.age + 1).is_multiple_of(3) {
                let velocity = scaled(jitter(rng), 0.5 * unit);
                let rgb = rng.rand_int(4) * GRAY_STEP;
                self.clouds.push(cloud(
                    fragment.position,
                    velocity,
                    unit,
                    rgb,
                    30.0,
                    DEBRIS_SMOKE,
                ));
            }
            fragment.tick(snapshot, grid, unit);
        }
        self.debris.retain(|fragment| fragment.alpha > 0.0);
    }

    fn transitions(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        for tank in snapshot.tanks().iter().filter(|tank| !tank.alive) {
            if previous
                .tanks()
                .iter()
                .any(|old| old.id == tank.id && old.alive)
            {
                self.burst(tank.pose.position, unit, TANK_SMOKE_CLOUDS, EXPLOSION);
                for _ in 0..TANK_FRAGMENTS {
                    self.debris.push(Debris::new(
                        tank.id,
                        tank.pose.position,
                        unit,
                        &mut self.rng,
                    ));
                }
                self.kick();
            }
        }
        for item in snapshot.crates() {
            let old = previous
                .crates()
                .iter()
                .find(|old| old.position == item.position && old.angle_deg == item.angle_deg);
            if old.is_none() {
                self.burst(item.position, unit, CRATE_PUFF_CLOUDS, PUFF);
            }
            if item.landed && old.is_none_or(|old| !old.landed) {
                self.burst(item.position, unit, CRATE_DUST_CLOUDS, LANDING);
            }
        }
        // 对齐 mine.as:168-195：地雷落地停稳瞬间喷出 NUMBEROFDUSTCLOUDS / 2 = 10 团地面灰尘
        for mine in snapshot.mines().iter().filter(|mine| mine.settled) {
            let was_settled = previous.mines().iter().any(|old| {
                old.owner == mine.owner
                    && old.angle_deg == mine.angle_deg
                    && distance(old.position, mine.position) <= 4.0 * unit
                    && old.settled
            });
            if !was_settled {
                self.burst(mine.position, unit, CRATE_DUST_CLOUDS / 2, LANDING);
            }
        }
        self.detonations(previous, snapshot, unit);
        self.muzzle_flashes(previous, snapshot, unit);
    }

    fn kick(&mut self) {
        self.shake = (self.shake + 7.0).min(8.0);
    }

    fn burst(&mut self, center: Point, unit: f64, count: usize, style: CloudStyle) {
        for _ in 0..count {
            let speed = if style.ground { unit } else { 2.15 * unit };
            let velocity = scaled(jitter(&mut self.rng), speed);
            let (position, rgb) = if style.ground {
                let drift = scaled(jitter(&mut self.rng), unit);
                let spread = Point::new(
                    velocity.x * (1.0 + 3.0 * self.rng.rand_01()),
                    velocity.y * (1.0 + 3.0 * self.rng.rand_01()),
                );
                (translated(translated(center, spread), drift), DUST)
            } else {
                let offset = Point::new(
                    velocity.x * f64::from(1 + self.rng.rand_int(6))
                        + unit * (f64::from(self.rng.rand_int(2)) - 1.0),
                    velocity.y * f64::from(1 + self.rng.rand_int(6))
                        + unit * (f64::from(self.rng.rand_int(2)) - 1.0),
                );
                (
                    translated(center, offset),
                    self.rng.rand_int(4) * GRAY_STEP,
                )
            };
            let mut cloud = cloud(
                position,
                velocity,
                unit,
                rgb,
                f64::from(48 + self.rng.rand_int(26)),
                style,
            );
            if style.soft {
                let size = 0.48 + self.rng.rand_01() * 0.73;
                cloud.radius *= size;
                cloud.growth *= size;
            }
            self.clouds.push(cloud);
        }
    }

    fn scatter(&mut self, center: Point, owner: usize, unit: f64, count: u8) {
        let rotation = self.rng.rand_01();
        for index in 0..count {
            let angle = std::f64::consts::TAU
                * (rotation + (f64::from(index) + self.rng.rand_01()) / f64::from(count));
            let heading = Point::new(angle.cos(), angle.sin());
            let speed = (2.1 + self.rng.rand_01() * 5.8) * unit;
            let reach = (2.0 + self.rng.rand_01() * 15.0) * unit;
            self.sparks.push(Spark {
                position: translated(center, scaled(heading, reach)),
                velocity: scaled(heading, speed),
                radius: (0.35 + 0.98 * self.rng.rand_01().powi(2)) * unit,
                color: if index.is_multiple_of(4) {
                    SparkColor::Charcoal
                } else if index.is_multiple_of(7) {
                    SparkColor::Ember
                } else {
                    SparkColor::Team(owner)
                },
                age: 0,
                lifetime: 9 + self.rng.rand_int(11) as u8,
            });
        }
    }

    fn detonations(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        let elapsed = snapshot.tick() - previous.tick();
        if elapsed == 0 {
            return;
        }

        // Bombs and mines append a batch at the exact detonation point. This also
        // observes a bomb that hits on its launch tick and never appears as a flight.
        let mut burst_points = Vec::new();
        for batch in snapshot
            .projectiles()
            .chunk_by(|a, b| a.owner == b.owner && a.kind == b.kind && a.position == b.position)
        {
            let shot = &batch[0];
            if shot.kind == ProjectileKind::Fragment
                && batch.len() >= FRAGFRAGMENTS.min(MINEFRAGMENTS)
                && !previous.projectiles().iter().any(|old| {
                    old.kind == shot.kind
                        && old.owner == shot.owner
                        && old.position == shot.position
                })
            {
                burst_points.push((shot.owner, shot.position));
                self.explosion_flash(shot.position, shot.owner, unit, FRAG_SMOKE_CLOUDS, 40);
            }
        }

        for old in previous.projectiles().iter().filter(|shot| {
            matches!(
                shot.kind,
                ProjectileKind::FragBomb | ProjectileKind::Homing | ProjectileKind::RcMissile
            )
        }) {
            if snapshot
                .projectiles()
                .iter()
                .any(|shot| shot.owner == old.owner && shot.kind == old.kind)
            {
                continue;
            }
            if old.kind != ProjectileKind::FragBomb {
                let killed_any = snapshot.tanks().iter().any(|tank| {
                    !tank.alive
                        && previous
                            .tanks()
                            .iter()
                            .any(|prev| prev.id == tank.id && prev.alive)
                });
                if killed_any {
                    self.explosion_flash(old.position, old.owner, unit, MISSILE_IMPACT_CLOUDS, 16);
                } else {
                    self.poof_smoke(
                        old.position,
                        old.velocity,
                        unit,
                        BULLET_POOF_CLOUDS,
                        0.5,
                        POOF_SMOKE,
                    );
                }
            } else if elapsed > 1 && !burst_points.iter().any(|&(owner, _)| owner == old.owner) {
                let fragments = |state: &RenderSnapshot| {
                    state
                        .projectiles()
                        .iter()
                        .filter(|shot| {
                            shot.kind == ProjectileKind::Fragment && shot.owner == old.owner
                        })
                        .count()
                };
                if fragments(snapshot) > fragments(previous) {
                    self.explosion_flash(old.position, old.owner, unit, FRAG_SMOKE_CLOUDS, 40);
                }
            }
        }
        if elapsed > 1 {
            for mine in previous.mines().iter().filter(|mine| {
                mine.detonation_left
                    .is_some_and(|left| u64::from(left) <= elapsed)
                    && !burst_points.contains(&(mine.owner, mine.position))
            }) {
                self.explosion_flash(mine.position, mine.owner, unit, FRAG_SMOKE_CLOUDS, 40);
            }
        }
        self.expired_bullet_poofs(previous, snapshot, unit);
    }

    fn poof_smoke(
        &mut self,
        center: Point,
        base_velocity: Point,
        unit: f64,
        count: usize,
        spread_scale: f64,
        style: CloudStyle,
    ) {
        for _ in 0..count {
            let velocity = Point::new(
                base_velocity.x + spread_scale * (self.rng.rand_01() * 8.0 - 4.0) * unit,
                base_velocity.y + spread_scale * (self.rng.rand_01() * 8.0 - 4.0) * unit,
            );
            let rgb = self.rng.rand_int(4) * GRAY_STEP;
            let alpha = f64::from(10 + self.rng.rand_int(20));
            self.clouds
                .push(cloud(center, velocity, unit, rgb, alpha, style));
        }
    }

    fn expired_bullet_poofs(
        &mut self,
        previous: &RenderSnapshot,
        snapshot: &RenderSnapshot,
        unit: f64,
    ) {
        let elapsed = snapshot.tick().saturating_sub(previous.tick()).max(1) as f64;
        let killed_positions: Vec<Point> = snapshot
            .tanks()
            .iter()
            .filter(|tank| {
                !tank.alive
                    && previous
                        .tanks()
                        .iter()
                        .any(|prev| prev.id == tank.id && prev.alive)
            })
            .map(|tank| tank.pose.position)
            .collect();
        let near_kill = |pos: Point| {
            killed_positions
                .iter()
                .any(|&dead| distance(pos, dead) <= 28.0 * unit)
        };
        let curr_bullets = snapshot.bullets();
        let mut used_bullets = vec![false; curr_bullets.len()];
        for old in previous.bullets() {
            let reach = magnitude(old.velocity) * elapsed + 4.0 * unit;
            let matched = curr_bullets.iter().enumerate().find_map(|(i, cur)| {
                (!used_bullets[i]
                    && cur.owner == old.owner
                    && distance(cur.position, old.position) <= reach)
                    .then_some(i)
            });
            if let Some(i) = matched {
                used_bullets[i] = true;
            } else if !near_kill(old.position) {
                self.poof_smoke(
                    old.position,
                    old.velocity,
                    unit,
                    BULLET_POOF_CLOUDS,
                    0.5,
                    POOF_SMOKE,
                );
            }
        }
        let curr_gatling: Vec<_> = snapshot
            .projectiles()
            .iter()
            .filter(|shot| shot.kind == ProjectileKind::Gatling)
            .collect();
        let mut used_gatling = vec![false; curr_gatling.len()];
        for old in previous
            .projectiles()
            .iter()
            .filter(|shot| shot.kind == ProjectileKind::Gatling)
        {
            let reach = magnitude(old.velocity) * elapsed + 4.0 * unit;
            let matched = curr_gatling.iter().enumerate().find_map(|(i, cur)| {
                (!used_gatling[i]
                    && cur.owner == old.owner
                    && distance(cur.position, old.position) <= reach)
                    .then_some(i)
            });
            if let Some(i) = matched {
                used_gatling[i] = true;
            } else if !near_kill(old.position) {
                self.poof_smoke(
                    old.position,
                    old.velocity,
                    unit,
                    GATLING_POOF_CLOUDS,
                    0.25,
                    GATLING_POOF_SMOKE,
                );
            }
        }
    }

    fn explosion_flash(
        &mut self,
        center: Point,
        owner: usize,
        unit: f64,
        clouds: usize,
        sparks: u8,
    ) {
        self.burst(center, unit, clouds, FRAG_SMOKE);
        self.scatter(center, owner, unit, sparks);
        self.flashes.push(Flash {
            position: center,
            muzzle_angle: None,
            radius: 5.2 * unit,
            age: 0,
            lifetime: 3,
        });
        self.kick();
    }

    fn muzzle_flashes(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        if previous.tick() == snapshot.tick() {
            return;
        }
        let old: Vec<_> = shots(previous).collect();
        let mut matched = vec![false; old.len()];
        let elapsed = snapshot.tick().saturating_sub(previous.tick()).max(1) as f64;
        for shot in shots(snapshot) {
            let candidate = old
                .iter()
                .enumerate()
                .filter(|&(index, prior)| {
                    if matched[index] || prior.owner != shot.owner || prior.kind != shot.kind {
                        return false;
                    }
                    let reach = magnitude(shot.velocity).max(magnitude(prior.velocity)) * elapsed;
                    distance(shot.position, prior.position) <= reach + 1e-6
                })
                .min_by(|(_, a), (_, b)| {
                    let prediction_error = |prior: &Shot| {
                        distance(
                            shot.position,
                            translated(prior.position, scaled(prior.velocity, elapsed)),
                        )
                    };
                    prediction_error(a).total_cmp(&prediction_error(b))
                });
            if let Some((index, _)) = candidate {
                matched[index] = true;
                continue;
            }
            let Some(owner) = snapshot.tanks().iter().find(|tank| tank.id == shot.owner) else {
                continue;
            };
            let pose = owner.pose;
            let muzzle = local(
                pose.position,
                pose.angle_deg,
                snapshot.scale(),
                0.0,
                -4.5 / 16.0,
            );
            // A missing match far from the muzzle is an old shot with ambiguous identity.
            if distance(shot.position, muzzle) <= (magnitude(shot.velocity) + 2.0 * unit) * elapsed
            {
                let weapon = match shot.kind {
                    None => Some(WeaponKind::Bullet),
                    Some(ProjectileKind::FragBomb) => Some(WeaponKind::Frag),
                    Some(ProjectileKind::Gatling) => Some(WeaponKind::Gatling),
                    _ => None,
                };
                if let Some(weapon) = weapon.filter(|&weapon| owner.weapon == weapon && owner.alive)
                {
                    self.last_shots[owner.id] = Some((weapon, effect_tick(snapshot)));
                }
                if matches!(
                    shot.kind,
                    Some(ProjectileKind::Homing | ProjectileKind::RcMissile)
                ) {
                    // 对齐 02_main_loop_and_maze.as:1463-1498 & 1581-1616：发射瞬间 3*5=15 团 8*unit 后喷烟云
                    let launch_origin =
                        local(pose.position, pose.angle_deg, snapshot.scale(), 0.0, -2.0 / 16.0);
                    let back = local(
                        Point::new(0.0, 0.0),
                        pose.angle_deg,
                        snapshot.scale(),
                        0.0,
                        0.1,
                    );
                    for _ in 0..(3 * MISSILE_SMOKE_CLOUDS) {
                        let k = self.rng.rand_01();
                        let velocity = Point::new(
                            (2.0 * self.rng.rand_01() - 1.0) * unit + back.x * k,
                            (2.0 * self.rng.rand_01() - 1.0) * unit + back.y * k,
                        );
                        let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
                        self.clouds.push(cloud(
                            launch_origin,
                            velocity,
                            unit,
                            rgb,
                            40.0,
                            MISSILE_LAUNCH_SMOKE,
                        ));
                    }
                }
                self.muzzle(muzzle, pose.angle_deg, unit);
            }
        }
        for laser in snapshot.lasers() {
            if previous
                .lasers()
                .iter()
                .all(|old| old.owner != laser.owner || old.points.is_empty())
            {
                if let Some(tank) = snapshot.tanks().iter().find(|tank| tank.id == laser.owner) {
                    if let Some(&muzzle) = laser.points.first() {
                        self.muzzle(muzzle, tank.pose.angle_deg, unit);
                    }
                }
            }
        }
    }

    fn muzzle(&mut self, center: Point, angle: f64, unit: f64) {
        self.flashes.push(Flash {
            position: center,
            muzzle_angle: Some(angle),
            radius: 3.8 * unit,
            age: 0,
            lifetime: 2,
        });
        let direction = local(Point::new(0.0, 0.0), angle, unit, 0.0, -1.5);
        for _ in 0..3 {
            let velocity = translated(direction, scaled(jitter(&mut self.rng), unit));
            self.clouds
                .push(cloud(center, velocity, unit, 0x666666, 25.0, MUZZLE_SMOKE));
        }
    }

    fn emit_continuous(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        for shot in snapshot
            .projectiles()
            .iter()
            .filter(|shot| matches!(shot.kind, ProjectileKind::Gatling | ProjectileKind::Homing))
        {
            let is_missile = shot.kind == ProjectileKind::Homing;
            let reach = if is_missile { 5.0 } else { 2.0 };
            let tail = local(shot.position, shot.angle_deg, unit, 0.0, reach);
            self.sparks.push(Spark {
                position: translated(tail, scaled(jitter(&mut self.rng), 0.75 * unit)),
                velocity: translated(
                    scaled(shot.velocity, -0.24),
                    scaled(jitter(&mut self.rng), 0.48 * unit),
                ),
                radius: if is_missile { 1.55 * unit } else { 0.9 * unit },
                color: if is_missile && snapshot.tick().is_multiple_of(2) {
                    SparkColor::Team(shot.owner)
                } else {
                    SparkColor::Ember
                },
                age: 0,
                lifetime: if is_missile { 7 } else { 4 },
            });
        }
        for shot in snapshot.projectiles().iter().filter(|shot| {
            matches!(
                shot.kind,
                ProjectileKind::Homing | ProjectileKind::RcMissile
            )
        }) {
            let backwards = local(Point::new(0.0, 0.0), shot.angle_deg, unit, 0.0, 8.0);
            for _ in 0..MISSILE_SMOKE_CLOUDS {
                let velocity = translated(
                    scaled(shot.velocity, -0.2),
                    scaled(jitter(&mut self.rng), 0.5 * unit),
                );
                let offset = translated(backwards, scaled(jitter(&mut self.rng), 2.5 * unit));
                // 严格对齐 homing_missile.as L274-L281：
                // 追踪弹锁定目标后 50% 尾气变为锁定目标坦克的颜色（targetColor），其余为浅灰。
                let target_tint = if shot.kind == ProjectileKind::Homing
                    && shot.homing_active
                    && self.rng.rand_01() > 0.5
                {
                    shot.homing_target
                } else {
                    None
                };
                let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
                let mut puff = cloud(
                    translated(shot.position, offset),
                    velocity,
                    unit,
                    rgb,
                    if target_tint.is_some() { 58.0 } else { 38.0 },
                    EXHAUST,
                );
                puff.team_target = target_tint;
                self.clouds.push(puff);
            }
        }
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            let toro = snapshot
                .equipment()
                .iter()
                .find_map(|equipment| match *equipment {
                    EquipmentSnapshot::ElToro {
                        owner,
                        phase,
                        horns,
                        ..
                    } if owner == tank.id => Some((phase, horns)),
                    _ => None,
                });
            match toro {
                Some((ToroPhase::Running { ticks_left }, _)) => {
                    self.toro_exhaust(tank.pose, unit, ticks_left);
                    continue;
                }
                // 对齐 eq_el_toro.as:211-214：蓄力前 5 帧每帧喷 ELTORONUMBEROFSNORTS = 15 团鼻息
                Some((ToroPhase::Charging { ticks_left }, horns))
                    if ticks_left > ELTOROCHARGETIME - TORO_SNORT_TICKS =>
                {
                    self.snort(
                        between(horns[0], horns[1], 0.5),
                        tank.pose.angle_deg,
                        unit,
                        TORO_SNORTS,
                    );
                }
                _ => {}
            }
            if let Some(old) = previous
                .tanks()
                .iter()
                .find(|old| old.alive && old.id == tank.id)
            {
                let motion = delta(tank.pose.position, old.pose.position);
                if magnitude(motion) > 0.05 * unit {
                    self.track_dust(tank.pose, motion, unit);
                }
            }
        }
        // 严格对齐 eq_el_toro.as L96-L147：蛮牛双角反弹普通弹时喷出 10 颗队色火花（lifetime=12）。
        for &prev_eq in previous.equipment() {
            let EquipmentSnapshot::ElToro {
                owner,
                horns,
                impacts_left: prev_left,
                ..
            } = prev_eq
            else {
                continue;
            };
            let curr_left = snapshot
                .equipment()
                .iter()
                .find_map(|eq| match *eq {
                    EquipmentSnapshot::ElToro {
                        owner: id,
                        impacts_left,
                        ..
                    } if id == owner => Some(impacts_left),
                    _ => None,
                })
                .unwrap_or(0);
            let hits_now = prev_left.saturating_sub(curr_left);
            if hits_now > 0 {
                let hit_pos = between(horns[0], horns[1], 0.5);
                for _ in 0..(10 * hits_now) {
                    let angle = self.rng.rand_01() * std::f64::consts::TAU;
                    let speed = (0.5 + self.rng.rand_01()) * 2.5 * unit;
                    let velocity = Point::new(angle.cos() * speed, angle.sin() * speed);
                    self.sparks.push(Spark {
                        position: translated(hit_pos, velocity),
                        velocity,
                        radius: (0.4 + 0.8 * self.rng.rand_01()) * unit,
                        color: SparkColor::Team(owner),
                        age: 0,
                        lifetime: 16,
                    });
                }
            }
        }
        // 严格对齐新反编译的 DefineSprite_271_shieldGraphic.as L57-L97：
        // 每次护盾受击（age == 0）在命中点爆发 50 颗队色半透明粒子。
        for &equipment in snapshot.equipment() {
            let EquipmentSnapshot::Shield {
                owner,
                center,
                impacts,
                ..
            } = equipment
            else {
                continue;
            };
            for impact in impacts.into_iter().flatten().filter(|hit| hit.age == 0) {
                let hit_pos = translated(center, impact.offset);
                for _ in 0..50 {
                    let angle = self.rng.rand_01() * std::f64::consts::TAU;
                    let speed = 3.0 * (0.5 + 2.0 * self.rng.rand_01()) * unit;
                    let velocity = Point::new(angle.cos() * speed, angle.sin() * speed);
                    self.sparks.push(Spark {
                        position: translated(hit_pos, velocity),
                        velocity,
                        radius: (0.45 + 0.9 * self.rng.rand_01()) * unit,
                        color: SparkColor::Team(owner),
                        age: 0,
                        lifetime: 18,
                    });
                }
            }
        }
        // 严格对齐 death_ray.as L271-L317：
        // 死光激活期间，在光束穿透墙段的每个交点处以 50% 概率喷出 0x4D4D4D 深灰石屑（寿命 12 帧）。
        let mut wall_scratch = Vec::new();
        for ray in snapshot
            .death_rays()
            .iter()
            .filter(|ray| ray.active_left > 0 && ray.points.len() >= 2)
        {
            for pair in ray.points.windows(2) {
                let rng = &mut self.rng;
                let sparks = &mut self.sparks;
                self.wall_grid
                    .for_each_wall_in_segment(snapshot, pair[0], pair[1], &mut wall_scratch, |wall| {
                        if let Some(hit) =
                            segment_intersection(pair[0], pair[1], wall.start(), wall.end())
                        {
                            if rng.rand_01() <= 0.5 {
                                let angle = rng.rand_01() * std::f64::consts::TAU;
                                let speed = (0.5 + 2.0 * rng.rand_01()) * unit;
                                let velocity = Point::new(angle.cos() * speed, angle.sin() * speed);
                                sparks.push(Spark {
                                    position: hit,
                                    velocity,
                                    radius: (0.45 + 0.85 * rng.rand_01()) * unit,
                                    color: SparkColor::WallChip,
                                    age: 0,
                                    lifetime: 14,
                                });
                            }
                        }
                    });
            }
        }
    }

    fn track_dust(&mut self, pose: TankPose, motion: Point, unit: f64) {
        let backward = scaled(motion, -3.0 * unit / magnitude(motion));
        for side in [-1.0, 1.0] {
            let position = local(pose.position, pose.angle_deg, unit, side * 6.0, 9.0);
            let velocity = translated(backward, scaled(jitter(&mut self.rng), unit));
            self.clouds
                .push(cloud(position, velocity, unit, DUST, 45.0, LANDING));
        }
        // 对齐 03_tank_physics_and_controls.as:275-322：移动时 70% 概率从履带踢出 0x4D4D4D 深灰碎石
        if self.rng.rand_01() > 0.3 {
            let velocity = translated(
                scaled(backward, 5.0 / 3.0),
                scaled(jitter(&mut self.rng), unit),
            );
            let side_jitter = (self.rng.rand_01() - 0.5) * 4.0;
            let position = Point::new(
                pose.position.x + velocity.x * (1.0 + 3.0 * self.rng.rand_01())
                    - velocity.y * side_jitter,
                pose.position.y + velocity.y * (1.0 + 3.0 * self.rng.rand_01())
                    + velocity.x * side_jitter,
            );
            self.sparks.push(Spark {
                position,
                velocity,
                radius: (0.5 + self.rng.rand_01()) * unit,
                color: SparkColor::WallChip,
                age: 0,
                lifetime: 10,
            });
        }
    }

    fn snort(&mut self, center: Point, angle: f64, unit: f64, count: usize) {
        for _ in 0..count {
            let side = if self.rng.rand_01() > 0.5 { 1.0 } else { -1.0 };
            let position = local(center, angle, unit, 3.125 * side, 3.125);
            let direction = local(
                Point::new(0.0, 0.0),
                angle - 0.9_f64.to_degrees() * side,
                unit,
                5.0 * side,
                0.0,
            );
            let velocity = translated(direction, scaled(jitter(&mut self.rng), unit));
            // 严格对齐 eq_el_toro.as:43：Math.round(random(4) + 6) * 0x111111 中灰鼻息，在浅灰地板上清晰可见
            let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
            self.clouds
                .push(cloud(position, velocity, unit, rgb, 52.0, SNORT));
        }
    }

    fn toro_exhaust(&mut self, pose: TankPose, unit: f64, ticks_left: u32) {
        let strong = ticks_left.is_multiple_of(3);
        let alpha = if strong { 66.0 } else { 30.0 };
        for side in [-1.0, 1.0] {
            let position = local(pose.position, pose.angle_deg, unit, 5.9 * side, 10.4);
            let velocity = local(Point::new(0.0, 0.0), pose.angle_deg, unit, side, 4.8);
            let velocity = translated(velocity, scaled(jitter(&mut self.rng), 0.7 * unit));
            self.clouds.push(cloud(
                position,
                velocity,
                unit,
                0x7898B5,
                alpha,
                TORO_EXHAUST,
            ));
            self.clouds.push(cloud(
                position,
                velocity,
                unit,
                WHITE,
                alpha,
                CloudStyle {
                    diameter: 3.6,
                    ..TORO_EXHAUST
                },
            ));
        }
    }

    pub(super) fn draw_trails(
        &self,
        canvas: &mut Canvas<'_>,
        snapshot: &RenderSnapshot,
        origin: Point,
        unit: f64,
        laika: bool,
        arena_mode: bool,
    ) {
        if self.trails.is_empty() {
            return;
        }
        for seg in &self.trails {
            let ratio = f32::from(seg.life) / f32::from(seg.max_life.max(1));
            let alpha = (130.0 * ratio * ratio) as u8;
            if alpha < 8 {
                continue;
            }
            let rgb = TankColors::for_tank(snapshot, seg.owner, laika, arena_mode).turret;
            let from = translated(seg.from, origin);
            let to = translated(seg.to, origin);
            if let Some(path) = polyline(&[from, to], false) {
                canvas.stroke(
                    &path,
                    rgb,
                    alpha,
                    &Stroke {
                        width: (seg.width_scale * unit as f32).max(1.0),
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_clouds(
        &mut self,
        canvas: &mut Canvas<'_>,
        snapshot: &RenderSnapshot,
        origin: Point,
        ground: bool,
        laika: bool,
        arena_mode: bool,
    ) {
        let clouds = &self.clouds;
        let sprites = &mut self.cloud_sprites;
        let sprites_1to1 = &mut self.cloud_1to1_sprites;
        let tf = canvas.transform;
        let axis_aligned_uniform =
            tf.kx == 0.0 && tf.ky == 0.0 && (tf.sx - tf.sy).abs() < 1e-4 && tf.sx > 0.0;
        for cloud in clouds.iter().filter(|cloud| cloud.style.ground == ground) {
            let alpha = opacity(cloud.alpha);
            if alpha <= 1 || cloud.radius <= 0.0 {
                continue;
            }
            let center = translated(cloud.position, origin);
            let rgb = cloud.team_target.map_or(cloud.rgb, |id| {
                TankColors::for_tank(snapshot, id, laika, arena_mode).turret
            });
            if axis_aligned_uniform {
                let screen_r = (cloud.radius as f32) * tf.sx;
                if let Some(r_bucket) = quantize_radius(screen_r, CLOUD_1TO1_MAX_RADIUS) {
                    let key1 = (cloud.style.soft, rgb, r_bucket);
                    if !sprites_1to1.contains_key(&key1) {
                        if sprites_1to1.len() >= CLOUD_1TO1_CACHE_CAP {
                            sprites_1to1.clear();
                        }
                        if let Some(baked) = bake_cloud_sprite_radius(key1.0, key1.1, key1.2) {
                            sprites_1to1.insert(key1, baked);
                        }
                    }
                    if let Some(sprite) = sprites_1to1.get(&key1) {
                        let half = (sprite.width() / 2) as f32;
                        let sx = (center.x as f32) * tf.sx + tf.tx - half;
                        let sy = (center.y as f32) * tf.sy + tf.ty - half;
                        let paint = PixmapPaint {
                            opacity: f32::from(alpha) / 255.0,
                            ..PixmapPaint::default()
                        };
                        canvas.scene.draw_pixmap(
                            sx.round() as i32,
                            sy.round() as i32,
                            sprite.as_ref(),
                            &paint,
                            Transform::identity(),
                            None,
                        );
                        continue;
                    }
                }
            }
            let key = (cloud.style.soft, rgb);
            if !sprites.contains_key(&key) {
                if let Some(baked) = bake_cloud_sprite(key.0, key.1) {
                    sprites.insert(key, baked);
                }
            }
            if let Some(sprite) = sprites.get(&key) {
                let scale = cloud.radius as f32 / CLOUD_TEX_RADIUS;
                let local_tf = Transform::from_row(
                    scale,
                    0.0,
                    0.0,
                    scale,
                    center.x as f32 - CLOUD_TEX_CENTER * scale,
                    center.y as f32 - CLOUD_TEX_CENTER * scale,
                );
                let draw_tf = tf.pre_concat(local_tf);
                let paint = PixmapPaint {
                    opacity: f32::from(alpha) / 255.0,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                };
                canvas
                    .scene
                    .draw_pixmap(0, 0, sprite.as_ref(), &paint, draw_tf, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_particles(
        &mut self,
        canvas: &mut Canvas<'_>,
        snapshot: &RenderSnapshot,
        origin: Point,
        unit: f64,
        laika: bool,
        arena_mode: bool,
    ) {
        self.draw_clouds(canvas, snapshot, origin, false, laika, arena_mode);
        for spark in &self.sparks {
            let center = translated(spark.position, origin);
            let life = 1.0 - f64::from(spark.age) / f64::from(spark.lifetime);
            let radius = spark.radius * (0.45 + life * 0.55);
            let (rgb, alpha) = match spark.color {
                SparkColor::Team(owner) => (
                    TankColors::for_tank(snapshot, owner, laika, arena_mode).turret,
                    118.0,
                ),
                SparkColor::Charcoal => (0x19181B, 118.0),
                SparkColor::WallChip => (0x4D4D4D, 235.0),
                SparkColor::Ember => (0xE7953A, 192.0),
            };
            let angle = spark.velocity.y.atan2(spark.velocity.x).to_degrees();
            let points = [(1.27, 0.0), (0.0, 0.85), (-1.04, 0.0), (0.0, -0.72)]
                .map(|(x, y)| local(center, angle, radius, x, y));
            let tail_alpha = (alpha * life * 0.22) as u8;
            if tail_alpha >= 4 {
                let tail = translated(center, scaled(spark.velocity, -0.56));
                if let Some(path) = polyline(&[tail, center], false) {
                    canvas.stroke(
                        &path,
                        rgb,
                        tail_alpha,
                        &Stroke {
                            width: radius as f32,
                            line_cap: LineCap::Butt,
                            ..Stroke::default()
                        },
                    );
                }
            }
            if let Some(path) = polyline(&points, true) {
                canvas.fill(&path, rgb, (alpha * life.sqrt()) as u8);
            }
        }
        for fragment in &self.debris {
            let center = translated(fragment.position, origin);
            let points = fragment
                .corners
                .map(|p| local(center, fragment.angle, unit, p.x, p.y));
            let rgb =
                TankColors::for_tank(snapshot, fragment.owner, laika, arena_mode).debris(fragment.track);
            if let Some(path) = polyline(&points, true) {
                let alpha = opacity(fragment.alpha);
                canvas.fill(&path, rgb, alpha);
                canvas.stroke(&path, BLACK, alpha, &beam_style((0.95 * unit).max(0.8)));
            }
        }
        for flash in &self.flashes {
            let Some(angle) = flash.muzzle_angle else {
                continue;
            };
            let progress = f64::from(flash.age) / f64::from(flash.lifetime);
            let radius = flash.radius * (1.0 + progress);
            let center = translated(flash.position, origin);
            let alpha = (255.0 * (1.0 - progress)) as u8;
            let points = [
                (0.0, -1.6),
                (0.24, -0.4),
                (0.66, 0.1),
                (0.19, 0.22),
                (0.0, 0.65),
                (-0.19, 0.22),
                (-0.66, 0.1),
                (-0.24, -0.4),
            ]
            .map(|(x, y)| local(center, angle, radius, x, y));
            if let Some(path) = polyline(&points, true) {
                canvas.fill(&path, 0xFFAE39, alpha);
            }
            canvas.circle(center, 0.35 * radius, WHITE, alpha);
        }
    }

    pub(super) fn draw_blast_flashes(&self, canvas: &mut Canvas<'_>, origin: Point) {
        for flash in self
            .flashes
            .iter()
            .filter(|flash| flash.muzzle_angle.is_none())
        {
            let progress = f64::from(flash.age) / f64::from(flash.lifetime);
            let radius = flash.radius * (1.0 + progress);
            let center = translated(flash.position, origin);
            let alpha = (255.0 * (1.0 - progress)) as u8;
            canvas.radial_disc(
                center,
                radius,
                &[
                    (0.0, WHITE, alpha),
                    (0.22, 0xFFEDCC, alpha),
                    (0.45, 0xFFBD79, alpha / 2),
                    (0.69, 0xEE6540, alpha / 5),
                    (1.0, 0xEE6540, 0),
                ],
            );
        }
    }
}

fn effect_tick(snapshot: &RenderSnapshot) -> u64 {
    let frozen_ticks = match snapshot.phase() {
        RoundPhase::Frozen { ticks_left } => 1 + FROZEN_TICKS - ticks_left,
        RoundPhase::Reset { ticks_left } => 1 + FROZEN_TICKS + RESET_TICKS - ticks_left,
        _ => 0,
    };
    snapshot.tick().saturating_sub(u64::from(frozen_ticks))
}

#[derive(Clone, Copy)]
struct Shot {
    owner: usize,
    kind: Option<ProjectileKind>,
    position: Point,
    velocity: Point,
}

fn shots(snapshot: &RenderSnapshot) -> impl Iterator<Item = Shot> + '_ {
    snapshot
        .bullets()
        .iter()
        .map(|shot| Shot {
            owner: shot.owner,
            kind: None,
            position: shot.position,
            velocity: shot.velocity,
        })
        .chain(
            snapshot
                .projectiles()
                .iter()
                .filter(|shot| shot.kind != ProjectileKind::Fragment)
                .map(|shot| Shot {
                    owner: shot.owner,
                    kind: Some(shot.kind),
                    position: shot.position,
                    velocity: shot.velocity,
                }),
        )
}

fn cloud(
    position: Point,
    velocity: Point,
    unit: f64,
    rgb: u32,
    alpha: f64,
    style: CloudStyle,
) -> Cloud {
    let radius = style.diameter * unit / 2.0;
    Cloud {
        position,
        velocity,
        rgb,
        team_target: None,
        alpha,
        radius,
        growth: radius * style.growth,
        style,
    }
}

fn opacity(percent: f64) -> u8 {
    (percent * 255.0 / 100.0).round() as u8
}

fn magnitude(point: Point) -> f64 {
    point.x.hypot(point.y)
}

fn segment_intersection(a1: Point, a2: Point, b1: Point, b2: Point) -> Option<Point> {
    let r = delta(a2, a1);
    let s = delta(b2, b1);
    let denom = r.x * s.y - r.y * s.x;
    if denom.abs() <= 1e-9 {
        return None;
    }
    let qp = delta(b1, a1);
    let t = (qp.x * s.y - qp.y * s.x) / denom;
    let u = (qp.x * r.y - qp.y * r.x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(translated(a1, scaled(r, t)))
    } else {
        None
    }
}

fn distance(a: Point, b: Point) -> f64 {
    magnitude(delta(a, b))
}

fn scaled(p: Point, factor: f64) -> Point {
    Point::new(p.x * factor, p.y * factor)
}

fn delta(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn between(from: Point, to: Point, fraction: f64) -> Point {
    translated(from, scaled(delta(to, from), fraction))
}

fn signed(rng: &mut SplitMix64) -> f64 {
    2.0 * rng.rand_01() - 1.0
}

fn jitter(rng: &mut SplitMix64) -> Point {
    Point::new(signed(rng), signed(rng))
}

fn beam_style(width: f64) -> Stroke {
    Stroke {
        width: width as f32,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn arc_path(center: Point, radius: f64, direction: f64, half_sweep: f64) -> Option<Path> {
    let points: [Point; 13] = std::array::from_fn(|index| {
        let angle = direction + half_sweep * (index as f64 / 6.0 - 1.0);
        translated(
            center,
            Point::new(radius * angle.cos(), radius * angle.sin()),
        )
    });
    polyline(&points, false)
}

fn aimer_path(
    first_override: Option<Point>,
    points: &[Point],
    origin: Point,
    unit: f64,
    rng: &mut impl GameRng,
) -> Option<Path> {
    if points.len() < 2 {
        return None;
    }
    let mut path = PathBuilder::new();
    let stride = 2.0 * unit;
    let mut remaining = 0.0;
    let mut lit = false;
    let mut run = 0;
    let mut segments = 0;
    for idx in 0..points.len() - 1 {
        let p0 = if idx == 0 {
            first_override.unwrap_or(points[0])
        } else {
            points[idx]
        };
        let p1 = points[idx + 1];
        let length = distance(p0, p1);
        let mut covered = 0.0;
        while covered + 1e-9 < length {
            if remaining <= 1e-9 {
                if segments == AIMER_SEGMENTS {
                    return path.finish();
                }
                segments += 1;
                remaining = stride;
                lit = rng.rand_01() > 0.69 && run < 2;
                run = if lit { run + 1 } else { 0 };
                if lit {
                    let start = translated(between(p0, p1, covered / length), origin);
                    path.move_to(start.x as f32, start.y as f32);
                }
            }
            let step = remaining.min(length - covered);
            covered += step;
            remaining -= step;
            let visible = (remaining + step - 0.48 * unit).clamp(0.0, step);
            if lit && visible > 1e-9 {
                let end = translated(
                    between(p0, p1, (covered - step + visible) / length),
                    origin,
                );
                path.line_to(end.x as f32, end.y as f32);
            }
        }
    }
    path.finish()
}

impl Canvas<'_> {
    fn radial_disc(&mut self, center: Point, radius: f64, stops: &[(f32, u32, u8)]) {
        let center = sk_point(center);
        let Some(path) = PathBuilder::from_circle(center.x, center.y, radius as f32) else {
            return;
        };
        if let Some(shader) = RadialGradient::new(
            center,
            center,
            radius as f32,
            gradient_stops(stops),
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.scene
                .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
        }
    }

    fn laser_stroke(&mut self, path: &Path, unit: f64, turret: u32, shadow_alpha: u8) {
        self.stroke(
            path,
            BLACK,
            shadow_alpha,
            &beam_style((3.2 * unit).max(2.6)),
        );
        self.stroke(path, turret, 255, &beam_style((2.2 * unit).max(1.8)));
    }

    pub(super) fn aimers(&mut self, frame: RenderFrame<'_>, origin: Point, laika: bool, arena_mode: bool) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        for mark in snapshot.aimers() {
            let first_override = mark
                .points
                .first()
                .zip(snapshot.tanks().get(mark.owner))
                .map(|(&start, tank)| {
                    let pose = frame.tank_pose(tank.id, tank.pose);
                    let offset = delta(start, tank.pose.position);
                    local(
                        pose.position,
                        pose.angle_deg - tank.pose.angle_deg,
                        1.0,
                        offset.x,
                        offset.y,
                    )
                });
            let mut rng =
                SplitMix64::new(effect_tick(snapshot) ^ (mark.owner as u64).rotate_left(32));
            if let Some(path) = aimer_path(first_override, &mark.points, origin, unit, &mut rng) {
                self.stroke(
                    &path,
                    BLACK,
                    92,
                    &Stroke {
                        width: (2.7 * unit).max(2.3) as f32,
                        line_cap: LineCap::Butt,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
                self.stroke(
                    &path,
                    TankColors::for_tank(snapshot, mark.owner, laika, arena_mode).turret,
                    255,
                    &Stroke {
                        width: (1.75 * unit).max(1.5) as f32,
                        line_cap: LineCap::Butt,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    pub(super) fn lasers(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool, arena_mode: bool) {
        let unit = snapshot.scale() / 50.0;
        for beam in snapshot.lasers() {
            let points: Vec<_> = beam.points.iter().map(|&p| translated(p, origin)).collect();
            if let Some(path) = polyline(&points, false) {
                self.laser_stroke(
                    &path,
                    unit,
                    TankColors::for_tank(snapshot, beam.owner, laika, arena_mode).turret,
                    76,
                );
            }
        }
    }

    pub(super) fn shields(
        &mut self,
        vfx: &mut Vfx,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
        arena_mode: bool,
    ) {
        for &equipment in frame.snapshot.equipment() {
            let EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                wave_phase,
                impacts,
            } = equipment
            else {
                continue;
            };
            if radius <= 0.0 {
                continue;
            }
            let center = frame
                .snapshot
                .tanks()
                .iter()
                .find(|tank| tank.id == owner)
                .map_or(center, |tank| frame.tank_pose(owner, tank.pose).position);
            let center = translated(center, origin);
            // 严格对齐 core_4399/06_weapons_and_equipment/eq_shield.as：
            // 两层 30% alpha 队色圆盘叠加（等效约 51% 透明红盘）+ 单条向外扩散的 80% 白色环形波，
            // 无原版不存在的四象限青色外框弧。
            let tint = TankColors::for_tank(frame.snapshot, owner, laika, arena_mode).turret;
            let strength = if impacts_left == 0 { 0.62 } else { 1.0 };
            let alpha = |value: u8| (f64::from(value) * strength).round() as u8;
            let unit = frame.snapshot.scale() / 50.0;
            self.draw_shield_hex_grid(
                center,
                radius,
                unit,
                tint,
                alpha(34),
                alpha(52),
                frame.snapshot.tick(),
                &impacts,
            );
            let ctf = self.transform;
            let axis_aligned_uniform =
                ctf.kx == 0.0 && ctf.ky == 0.0 && (ctf.sx - ctf.sy).abs() < 1e-4 && ctf.sx > 0.0;
            let phase_idx = (wave_phase % 30) as u8;
            let mut drew_1to1 = false;
            if axis_aligned_uniform {
                let screen_r = (radius as f32) * ctf.sx;
                if let Some(r_bucket) = quantize_radius(screen_r, SHIELD_1TO1_MAX_RADIUS) {
                    let sx_center = (center.x as f32) * ctf.sx + ctf.tx;
                    let sy_center = (center.y as f32) * ctf.sy + ctf.ty;
                    let base_key = (tint, r_bucket);
                    if !vfx.shield_base_1to1.contains_key(&base_key) {
                        if vfx.shield_base_1to1.len() >= SHIELD_1TO1_CACHE_CAP {
                            vfx.shield_base_1to1.clear();
                        }
                        if let Some(baked) = bake_shield_base_radius(tint, r_bucket) {
                            vfx.shield_base_1to1.insert(base_key, baked);
                        }
                    }
                    let wave_key = (phase_idx, r_bucket);
                    if !vfx.shield_wave_1to1.contains_key(&wave_key) {
                        if vfx.shield_wave_1to1.len() >= SHIELD_1TO1_CACHE_CAP {
                            vfx.shield_wave_1to1.clear();
                        }
                        if let Some(baked) = bake_shield_wave_radius(phase_idx, r_bucket) {
                            vfx.shield_wave_1to1.insert(wave_key, baked);
                        }
                    }
                    if let (Some(base_pix), Some(wave_pix)) = (
                        vfx.shield_base_1to1.get(&base_key),
                        vfx.shield_wave_1to1.get(&wave_key),
                    ) {
                        let paint = PixmapPaint {
                            opacity: strength as f32,
                            ..PixmapPaint::default()
                        };
                        let bh = (base_pix.width() / 2) as f32;
                        self.scene.draw_pixmap(
                            (sx_center - bh).round() as i32,
                            (sy_center - bh).round() as i32,
                            base_pix.as_ref(),
                            &paint,
                            Transform::identity(),
                            None,
                        );
                        let wh = (wave_pix.width() / 2) as f32;
                        self.scene.draw_pixmap(
                            (sx_center - wh).round() as i32,
                            (sy_center - wh).round() as i32,
                            wave_pix.as_ref(),
                            &paint,
                            Transform::identity(),
                            None,
                        );
                        drew_1to1 = true;
                    }
                }
            }
            if !drew_1to1 {
                let scale = radius as f32 / SHIELD_TEX_RADIUS;
                let local_tf = Transform::from_row(
                    scale,
                    0.0,
                    0.0,
                    scale,
                    center.x as f32 - SHIELD_TEX_CENTER * scale,
                    center.y as f32 - SHIELD_TEX_CENTER * scale,
                );
                let tf = ctf.pre_concat(local_tf);
                let paint = PixmapPaint {
                    opacity: strength as f32,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                };
                if !vfx.shield_base_sprites.contains_key(&tint) {
                    if let Some(baked) = bake_shield_base_sprite(tint) {
                        vfx.shield_base_sprites.insert(tint, baked);
                    }
                }
                if let Some(base_pix) = vfx.shield_base_sprites.get(&tint) {
                    self.scene
                        .draw_pixmap(0, 0, base_pix.as_ref(), &paint, tf, None);
                }
                let pi = phase_idx as usize;
                if vfx.shield_wave_sprites[pi].is_none() {
                    vfx.shield_wave_sprites[pi] = bake_shield_wave_sprite(phase_idx);
                }
                if let Some(wave_pix) = vfx.shield_wave_sprites[pi].as_ref() {
                    let wh = (wave_pix.width() / 2) as f32;
                    let w_tf = ctf.pre_concat(Transform::from_row(
                        scale,
                        0.0,
                        0.0,
                        scale,
                        center.x as f32 - wh * scale,
                        center.y as f32 - wh * scale,
                    ));
                    self.scene
                        .draw_pixmap(0, 0, wave_pix.as_ref(), &paint, w_tf, None);
                }
            }
            for impact in impacts
                .into_iter()
                .flatten()
                .filter(|impact| impact.age < 12)
            {
                let t = f64::from(impact.age) / 12.0;
                let angle = impact.offset.y.atan2(impact.offset.x);
                let wave_radius = radius * (0.80 - 0.26 * t);
                let light = (212.0 * (1.0 - t).powi(2)) as u8;
                if let Some(path) = arc_path(center, wave_radius, angle, 0.38 + 0.87 * t) {
                    self.stroke(&path, 0xFFF1DE, light / 4, &beam_style(radius * 0.12));
                    self.stroke(&path, WHITE, light / 2, &beam_style(radius * 0.064));
                    self.stroke(&path, WHITE, light, &beam_style(radius * 0.028));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shield_hex_grid(
        &mut self,
        center: Point,
        radius: f64,
        unit: f64,
        tint: u32,
        fill_alpha: u8,
        stroke_alpha: u8,
        tick: u64,
        impacts: &[Option<tank_core::ShieldImpact>; 2],
    ) {
        // 原版 eq_shield_graphic.as 在未受击时几乎不显网格，仅在受击涟漪传播时显现细密六边形震动。
        if !impacts.iter().flatten().any(|hit| hit.age < 12) {
            return;
        }
        let hex_size = 13.5 * unit;
        let row_step = hex_size * 0.85;
        if hex_size <= 1.0 || radius <= 2.0 {
            return;
        }
        let min_row = ((center.y - radius) / row_step).floor() as i64 - 1;
        let max_row = ((center.y + radius) / row_step).ceil() as i64 + 1;
        let min_col = ((center.x - radius) / hex_size).floor() as i64 - 1;
        let max_col = ((center.x + radius) / hex_size).ceil() as i64 + 1;
        let stroke = beam_style((0.9 * unit).max(0.75));
        let mut jitter_rng = SplitMix64::new(tick ^ 0x5E1E_D6E0);
        for row in min_row..=max_row {
            let row_offset = if row.rem_euclid(2) == 1 {
                hex_size * 0.25
            } else {
                -hex_size * 0.25
            };
            let hy = row as f64 * row_step;
            for col in min_col..=max_col {
                let hx = col as f64 * hex_size + row_offset;
                let dist = (hx - center.x).hypot(hy - center.y);
                if dist >= radius {
                    continue;
                }
                let edge_scale = ((radius - dist) / (hex_size * 0.55)).clamp(0.0, 1.0);
                let half = hex_size * 0.5 * edge_scale;
                if half < 1.0 {
                    continue;
                }
                let mut shake = 0.0_f64;
                for impact in impacts.iter().flatten().filter(|hit| hit.age < 12) {
                    let hit_pt = translated(center, impact.offset);
                    let wave_dist = (hx - hit_pt.x).hypot(hy - hit_pt.y);
                    let wave_front = f64::from(impact.age) * hex_size * 0.65;
                    if (wave_dist - wave_front).abs() < hex_size * 0.9 {
                        shake = shake.max(5.0 * (1.0 - f64::from(impact.age) / 12.0));
                    }
                }
                let jx = if shake > 0.0 {
                    shake * (jitter_rng.rand_01() - 0.5) * unit
                } else {
                    0.0
                };
                let jy = if shake > 0.0 {
                    shake * (jitter_rng.rand_01() - 0.5) * unit
                } else {
                    0.0
                };
                let pts: [Point; 6] = std::array::from_fn(|k| {
                    let a = f64::from(k as u32) / 6.0 * std::f64::consts::TAU;
                    Point::new(hx + jx + a.sin() * half, hy + jy + a.cos() * half)
                });
                if shake <= 0.0 {
                    continue;
                }
                let ripple = (shake / 5.0).clamp(0.0, 1.0);
                let fa = (f64::from(fill_alpha) * ripple).round() as u8;
                let sa = (f64::from(stroke_alpha) * ripple).round() as u8;
                if let Some(hex) = polyline(&pts, true) {
                    self.fill(&hex, tint, fa);
                    self.stroke(&hex, WHITE, sa, &stroke);
                }
            }
        }
    }

    pub(super) fn toro_highlight(
        &mut self,
        center: Point,
        angle: f64,
        unit: f64,
        phase: ToroPhase,
    ) {
        let ToroPhase::Charging { ticks_left } = phase else {
            return;
        };
        let alpha = 48 + ((f64::from(ticks_left) * 1.1).sin().abs() * 84.0) as u8;
        for side in [-1.0, 1.0] {
            self.radial_disc(
                local(center, angle, unit, side * 4.1, -12.2),
                1.6 * unit,
                &[
                    (0.0, WHITE, alpha),
                    (0.45, WHITE, alpha / 2),
                    (1.0, WHITE, 0),
                ],
            );
        }
    }

    pub(super) fn toro_trails(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool, arena_mode: bool) {
        let unit = snapshot.scale() / 50.0;
        for trail in snapshot.toro_trails().iter().rev() {
            let [a, b, c, d] = trail.corners;
            // 严格对齐 core_4399/06_weapons_and_equipment/eq_el_toro.as:6-24：
            // beginFill(myColor, 100), _alpha = 80 每帧 -= 20（80% -> 60% -> 40% -> 20%）的队色实心冲锋色带
            let alpha = (204.0 - f64::from(trail.age) * 51.0).max(0.0) as u8;
            if alpha == 0 {
                continue;
            }
            let rgb = TankColors::for_tank(snapshot, trail.owner, laika, arena_mode).energy;
            let quad = [a, b, c, d].map(|p| translated(p, origin));
            if let Some(path) = polyline(&quad, true) {
                self.fill(&path, rgb, alpha);
            }
            for (back, front) in [(quad[0], quad[1]), (quad[3], quad[2])] {
                if let Some(path) = polyline(&[back, front], false) {
                    self.stroke(&path, WHITE, alpha / 2, &beam_style(0.75 * unit));
                }
            }
        }
    }

    pub(super) fn death_rays(
        &mut self,
        wall_grid: &VfxWallGrid,
        snapshot: &RenderSnapshot,
        origin: Point,
        laika: bool,
        arena_mode: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        for ray in snapshot.death_rays() {
            let rgb = TankColors::for_tank(snapshot, ray.owner, laika, arena_mode).energy;
            let center = translated(ray.origin, origin);
            if ray.charge_radius > 0.0 {
                // 对齐 death_ray.as:104-135：15 帧蓄力期间炮口亮白+队色脉冲能量球与聚能电弧
                let charge_progress =
                    (1.0 - f64::from(ray.warmup_left) / f64::from(tank_core::special::DEATHRAYWARMUPTIME))
                        .clamp(0.15, 1.0);
                let pulse = 1.0 - f64::from(ray.warmup_left % 4) / 4.0;
                let base_r = ray.charge_radius.max(3.5 * unit);
                let outer = base_r * (1.45 + 0.45 * pulse);
                self.radial_disc(
                    center,
                    outer,
                    &[
                        (0.0, WHITE, 255),
                        (0.38, WHITE, 245),
                        (0.60, rgb, 235),
                        (0.82, rgb, 130),
                        (1.0, rgb, 0),
                    ],
                );
                let ring_alpha = opacity((150.0 + 95.0 * charge_progress) * (1.0 - 0.35 * pulse));
                self.radial_disc(
                    center,
                    base_r * (1.1 + 0.85 * (1.0 - pulse)),
                    &[
                        (0.0, WHITE, 0),
                        (0.64, WHITE, ring_alpha),
                        (0.80, rgb, ring_alpha / 2),
                        (1.0, rgb, 0),
                    ],
                );
                if ray.warmup_left > 0 {
                    let mut charge_rng = SplitMix64::new(
                        effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(16) ^ 0xC4A8_9E11,
                    );
                    let spoke_count = 3 + (charge_progress * 4.0) as usize;
                    for _ in 0..spoke_count {
                        let a = charge_rng.rand_01() * std::f64::consts::TAU;
                        let reach = outer * (1.15 + 0.75 * charge_rng.rand_01());
                        let mid_a = a + (charge_rng.rand_01() - 0.5) * 0.55;
                        let mid_r = reach * 0.55;
                        let p0 = Point::new(center.x + a.cos() * reach, center.y + a.sin() * reach);
                        let p1 = Point::new(center.x + mid_a.cos() * mid_r, center.y + mid_a.sin() * mid_r);
                        if let Some(arc) = polyline(&[p0, p1, center], false) {
                            self.stroke(&arc, rgb, 175, &beam_style((1.35 * unit).max(1.1)));
                            self.stroke(&arc, WHITE, 220, &beam_style((0.65 * unit).max(0.55)));
                        }
                    }
                }
            }
            if ray.thickness <= 0.0 {
                continue;
            }
            let points: Vec<_> = ray.points.iter().map(|&p| translated(p, origin)).collect();
            let [first, second, ..] = points.as_slice() else {
                continue;
            };
            let Some(path) = polyline(&points, false) else {
                continue;
            };
            let width = ray.thickness * (1.0 + 0.14 * (f64::from(ray.active_left) * 1.7).sin());
            self.stroke(&path, rgb, 65, &beam_style(width + 2.8 * unit));
            self.stroke(&path, 0x252333, 222, &beam_style(width + 0.75 * unit));
            self.stroke(&path, rgb, 235, &beam_style(width));
            let heading = delta(*second, *first);
            let length = magnitude(heading);
            if length <= f64::EPSILON {
                self.stroke(&path, WHITE, 255, &beam_style(width * 0.5));
                continue;
            }
            // 严格对齐新反编译的 DefineSprite_215_deathRay.as L396-L413：
            // 外束与 0.5x 内束使用反向滚动的 WHITE <-> ownerColor 线性渐变，
            // 并沿光束随机生成 8 段折线电弧（L250-L266）。
            let heading = scaled(heading, 1.0 / length);
            let scroll = f64::from(ray.active_left) * 5.5 * unit;
            for (dir, stroke_w) in [(1.0_f64, width), (-1.0_f64, width * 0.5)] {
                let start = translated(center, scaled(heading, dir * scroll));
                let end = translated(start, scaled(heading, dir * 55.0 * unit));
                if let Some(shader) = LinearGradient::new(
                    sk_point(start),
                    sk_point(end),
                    gradient_stops(&[(0.0, WHITE, 235), (0.5, rgb, 235), (1.0, WHITE, 235)]),
                    SpreadMode::Repeat,
                    Transform::identity(),
                ) {
                    let paint = Paint {
                        shader,
                        anti_alias: true,
                        ..Paint::default()
                    };
                    self.scene.stroke_path(
                        &path,
                        &paint,
                        &beam_style(stroke_w),
                        self.transform,
                        None,
                    );
                }
            }
            // 对齐 death_ray.as:230-269：仅在光束穿透墙段的真实交点处以 50% 概率画 8 段锯齿电弧
            if ray.active_left > 0 {
                let mut arc_rng = SplitMix64::new(
                    effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(24) ^ 0xD3A7_4A1C,
                );
                let mut wall_scratch = Vec::new();
                for pair in ray.points.windows(2) {
                    wall_grid.for_each_wall_in_segment(
                        snapshot,
                        pair[0],
                        pair[1],
                        &mut wall_scratch,
                        |wall| {
                            if let Some(hit) =
                                segment_intersection(pair[0], pair[1], wall.start(), wall.end())
                            {
                                if arc_rng.rand_01() <= 0.5 {
                                    let mut jagged = Vec::with_capacity(9);
                                    let mut cur = translated(hit, origin);
                                    jagged.push(cur);
                                    for _ in 0..8 {
                                        cur = Point::new(
                                            cur.x + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                            cur.y + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                        );
                                        jagged.push(cur);
                                    }
                                    if let Some(bolt) = polyline(&jagged, false) {
                                        self.stroke(&bolt, rgb, 175, &beam_style((1.5 * unit).max(1.2)));
                                        self.stroke(&bolt, WHITE, 215, &beam_style((0.75 * unit).max(0.65)));
                                    }
                                }
                            }
                        },
                    );
                }
            }
        }
    }

    pub(super) fn remote_waves(&mut self, frame: RenderFrame<'_>, origin: Point, laika: bool, arena_mode: bool) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        for signal in snapshot.remote_signals() {
            let source = snapshot
                .tanks()
                .iter()
                .find(|tank| tank.id == signal.owner)
                .map_or(signal.source, |tank| {
                    let pose = frame.tank_pose(tank.id, tank.pose);
                    local(pose.position, pose.angle_deg, tank.tank_scale, -10.0, 0.0)
                });
            let target = snapshot
                .projectiles()
                .iter()
                .enumerate()
                .find(|(_, shot)| {
                    shot.kind == ProjectileKind::RcMissile && shot.owner == signal.owner
                })
                .map_or(signal.target, |(index, &shot)| {
                    frame.projectile(index, shot).position
                });
            let from = translated(source, origin);
            let to = translated(target, origin);
            let rgb = TankColors::for_tank(snapshot, signal.owner, laika, arena_mode).energy;
            let heading = delta(to, from);
            let angle = heading.y.atan2(heading.x);
            // 严格对齐新反编译的 DefineSprite_266_rCSignal.as L45-L199：
            // 90° 扇形径向渐变雷达波束，3 道 team 色脉冲带沿发射方向向外扩散并淡出。
            let cone_radius = magnitude(heading)
                .min(signal.diameter * 0.55)
                .max(12.0 * unit);
            let half_angle = std::f64::consts::FRAC_PI_4;
            let mut wedge = PathBuilder::new();
            wedge.move_to(from.x as f32, from.y as f32);
            for step in 0..=16 {
                let a = angle - half_angle + (half_angle * 2.0) * (f64::from(step) / 16.0);
                wedge.line_to(
                    (from.x + cone_radius * a.cos()) as f32,
                    (from.y + cone_radius * a.sin()) as f32,
                );
            }
            wedge.close();
            if let Some(wedge_path) = wedge.finish() {
                let mut stops = vec![(0.0_f32, rgb, 0_u8)];
                let mut bands = [0.0_f64; 3];
                for (i, off) in [0.0, 1.0 / 3.0, 2.0 / 3.0].into_iter().enumerate() {
                    bands[i] = (signal.phase + off) % 1.0;
                }
                bands.sort_by(|a, b| a.total_cmp(b));
                for p in bands {
                    let center_t = (0.08 + 0.84 * p) as f32;
                    let low = (center_t - 0.06).max(0.01);
                    let high = (center_t + 0.06).min(0.99);
                    let peak_alpha = (204.0 * (1.0 - p * 0.72)) as u8;
                    stops.push((low, rgb, 0));
                    stops.push((center_t, rgb, peak_alpha));
                    stops.push((high, rgb, 0));
                }
                stops.push((1.0_f32, rgb, 0_u8));
                if let Some(shader) = RadialGradient::new(
                    sk_point(from),
                    sk_point(from),
                    cone_radius as f32,
                    gradient_stops(&stops),
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let paint = Paint {
                        shader,
                        anti_alias: true,
                        ..Paint::default()
                    };
                    self.scene.fill_path(
                        &wedge_path,
                        &paint,
                        FillRule::Winding,
                        self.transform,
                        None,
                    );
                }
            }
        }
    }

    pub(super) fn mine_warning(&mut self, mine: &MineSnapshot, center: Point, unit: f64, rgb: u32) {
        let pulse = match mine.detonation_left {
            Some(left) => {
                f64::from(MINEDETONATETIME - left.min(MINEDETONATETIME))
                    / f64::from(MINEDETONATETIME)
            }
            None => return,
        };
        let alpha = (mine.opacity * (45.0 + 125.0 * pulse)) as u8;
        self.radial_disc(
            center,
            (8.0 + 4.0 * pulse) * unit,
            &[
                (0.0, rgb, alpha / 3),
                (0.60, rgb, 0),
                (0.84, rgb, alpha),
                (1.0, rgb, 0),
            ],
        );
    }
}

fn sk_point(point: Point) -> SkPoint {
    SkPoint::from_xy(point.x as f32, point.y as f32)
}

fn gradient_stops(stops: &[(f32, u32, u8)]) -> Vec<GradientStop> {
    stops
        .iter()
        .map(|&(stop, rgb, alpha)| GradientStop::new(stop, color(rgb, alpha)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpolate::RenderFrame;
    use crate::render::{
        arena_origin, arena_view, tank::turret_variant, Frame, HudCache, FLOOR, HEIGHT, WIDTH,
    };
    use tank_core::battle::AFTERMATH_TICKS;
    use tank_core::{Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput, WeaponKind};
    use tiny_skia::Pixmap;

    const SIZE: (usize, usize) = (WIDTH * 2, HEIGHT * 2);
    const IDLE: TankInput = TankInput {
        forward: false,
        backward: false,
        left: false,
        right: false,
        fire: false,
    };
    const FIRE: TankInput = TankInput { fire: true, ..IDLE };

    fn corridor(spawn_columns: &[u32]) -> Battle {
        let passages: Vec<_> = (1..12)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(12, 1, &passages).unwrap();
        let spawns: Vec<_> = spawn_columns
            .iter()
            .map(|&column| TankPose::new(maze.cell_center(Cell::new(column, 0)).unwrap(), 90.0))
            .collect();
        Battle::new(maze, BattleSettings::default(), &spawns).unwrap()
    }

    fn headless() -> Frame {
        Frame::with_hud(HudCache::default(), None)
    }

    fn draw(frame: &mut Frame, snapshot: &RenderSnapshot) {
        frame
            .draw(RenderFrame::still(snapshot), false, None, SIZE)
            .unwrap();
    }

    fn preview(frame: &Frame, name: &str) {
        if let Some(directory) = std::env::var_os("TANK_VFX_PREVIEW_DIR") {
            frame
                .scene
                .as_ref()
                .unwrap()
                .save_png(std::path::Path::new(&directory).join(name))
                .unwrap();
        }
    }

    fn index(snapshot: &RenderSnapshot, point: Point, offset: (i32, i32)) -> usize {
        let mut point = sk_point(point);
        arena_view(snapshot, arena_origin(snapshot)).map_point(&mut point);
        (point.y * 2.0 + offset.1 as f32) as usize * SIZE.0
            + (point.x * 2.0 + offset.0 as f32) as usize
    }

    #[test]
    fn aimer_flickers_from_the_muzzle_and_fired_laser_keeps_the_turret_and_shadow_colors() {
        let mut battle = corridor(&[1, 10]);
        assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
        battle.step(&[IDLE, IDLE]).unwrap();
        let ready = battle.snapshot();
        let unit = ready.scale() / 50.0;
        let muzzle = translated(ready.aimers()[0].points[0], arena_origin(&ready));
        let turret = TankColors::player(0, false).turret;
        let mut frame = headless();
        let samples = (2..18).map(|x| {
            index(
                &ready,
                Point::new(muzzle.x + f64::from(x) * unit, muzzle.y),
                (0, 0),
            )
        });
        let mut pixels = Vec::new();
        preview_after_draw(&mut frame, &ready, "aimer.png");
        for tick in 0..8 {
            let snapshot = battle.snapshot();
            draw(&mut frame, &snapshot);
            if tick == 1 {
                preview(&frame, "aimer-next.png");
            }
            let same_tick = frame.pixels().to_vec();
            draw(&mut frame, &snapshot);
            assert_eq!(frame.pixels(), same_tick);
            pixels.push(
                samples
                    .clone()
                    .map(|index| frame.pixels()[index])
                    .collect::<Vec<_>>(),
            );
            battle.step(&[IDLE, IDLE]).unwrap();
        }
        assert!(pixels.iter().flatten().any(|&pixel| pixel == turret));
        assert!(pixels.iter().flatten().any(|&pixel| pixel == FLOOR));
        assert!(pixels.windows(2).filter(|pair| pair[0] != pair[1]).count() >= 5);

        battle.step(&[FIRE, IDLE]).unwrap();
        battle.step(&[IDLE, IDLE]).unwrap();
        let fired = battle.snapshot();
        assert_eq!(fired.lasers().len(), 1);
        draw(&mut frame, &fired);
        battle.step(&[IDLE, IDLE]).unwrap();
        let beam = battle.snapshot();
        preview_after_draw(&mut frame, &beam, "laser-fired.png");
        let x = muzzle.x + 23.0 * unit;
        assert_eq!(
            frame.pixels()[index(&beam, Point::new(x, muzzle.y), (0, 0))],
            turret
        );
        let shadow = frame.pixels()[index(&beam, Point::new(x, muzzle.y + 1.25 * unit), (0, 0))];
        assert!(shadow < FLOOR && shadow != turret);
    }

    fn preview_after_draw(frame: &mut Frame, snapshot: &RenderSnapshot, name: &str) {
        draw(frame, snapshot);
        preview(frame, name);
    }

    #[test]
    fn aimer_samples_one_hundred_segments_across_a_reflection() {
        struct AllLit(usize);
        impl GameRng for AllLit {
            fn rand_01(&mut self) -> f64 {
                self.0 += 1;
                0.8
            }

            fn rand_int(&mut self, _: u32) -> u32 {
                unreachable!()
            }
        }
        let points = [
            Point::new(10.0, 10.0),
            Point::new(85.0, 10.0),
            Point::new(85.0, 210.0),
        ];
        let mut rng = AllLit(0);
        let path = aimer_path(None, &points, Point::new(0.0, 0.0), 1.0, &mut rng).unwrap();
        assert_eq!(rng.0, 100);
        let mut scene = Pixmap::new(100, 220).unwrap();
        let mut canvas = Canvas {
            scene: &mut scene,
            transform: Transform::identity(),
        };
        canvas.laser_stroke(&path, 1.0, 0xE61919, 49);
        for (x, y) in [(12, 10), (84, 10), (85, 50), (85, 130)] {
            assert_eq!(scene.pixel(x, y).unwrap().red(), 0xE6);
        }
        assert_eq!(scene.pixel(85, 140).unwrap().alpha(), 0);

        // A gap that begins before the corner continues around the bend.
        let points = [
            Point::new(0.0, 0.0),
            Point::new(1.8, 0.0),
            Point::new(1.8, 3.0),
        ];
        let path = aimer_path(None, &points, Point::new(0.0, 0.0), 1.0, &mut AllLit(0)).unwrap();
        let left = tiny_skia::Point::from_xy(1.52, 0.0);
        let up = tiny_skia::Point::from_xy(1.8, 0.2);
        let actual = path.points();
        assert!((actual[1].x - left.x).abs() < 1e-6 && actual[1].y == left.y);
        assert!(actual[2].x == up.x && (actual[2].y - up.y).abs() < 1e-6);
    }

    #[test]
    fn destruction_draws_smoke_and_debris_and_shakes_the_arena_until_round_reset() {
        let mut battle = corridor(&[3, 4]);
        let mut frame = headless();
        draw(&mut frame, &battle.snapshot());
        battle.step(&[FIRE, IDLE]).unwrap();
        let destroyed = (0..20)
            .find_map(|_| {
                let snapshot = battle.snapshot();
                if !snapshot.tanks()[1].alive {
                    Some(snapshot)
                } else {
                    draw(&mut frame, &snapshot);
                    battle.step(&[IDLE, IDLE]).unwrap();
                    None
                }
            })
            .expect("the tank in the next cell is hit");
        draw(&mut frame, &destroyed);
        preview(&frame, "destroyed.png");
        assert_eq!(frame.vfx.debris.len(), TANK_FRAGMENTS);
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|c| c.style.diameter == EXPLOSION.diameter)
                .count(),
            TANK_SMOKE_CLOUDS
        );
        assert_eq!(frame.vfx.shake, 7.0);
        let origin = arena_origin(&destroyed);
        let offset = frame
            .vfx
            .screen_offset(2.0 * arena_view(&destroyed, origin).sx);
        assert_ne!(offset, (0, 0));
        let both = frame.pixels().to_vec();
        draw(&mut frame, &destroyed);
        assert_eq!(frame.pixels(), both);

        let wall = Point::new(origin.x + destroyed.scale() * 2.0, origin.y);
        assert_eq!(both[index(&destroyed, wall, offset)], super::super::WALL);
        let debris = std::mem::take(&mut frame.vfx.debris);
        draw(&mut frame, &destroyed);
        let smoke_only = frame.pixels().to_vec();
        assert!(both
            .iter()
            .zip(&smoke_only)
            .any(|(&with_debris, &without)| with_debris != without));
        let clouds = std::mem::take(&mut frame.vfx.clouds);
        draw(&mut frame, &destroyed);
        let low = smoke_only
            .iter()
            .zip(frame.pixels())
            .filter_map(|(&with_smoke, &without)| {
                (without == FLOOR
                    && with_smoke < FLOOR
                    && (with_smoke >> 16) == (with_smoke & 0xFF))
                    .then_some(with_smoke)
            })
            .min()
            .expect("smoke darkens the floor");
        assert!((0x000000..0xDADADA).contains(&low), "smoke floor {low:06x}");
        frame.vfx.debris = debris;
        frame.vfx.clouds = clouds;
        for tick in 1..=30 {
            battle.step(&[IDLE, IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
            match tick {
                7 => preview(&frame, "destroyed-spread.png"),
                15 => preview(&frame, "destroyed-15.png"),
                30 => preview(&frame, "destroyed-30.png"),
                _ => {}
            }
        }

        // Restoring the same entities on a new round clears the remembered destruction.
        battle.restart_round().unwrap();
        let next = battle.snapshot();
        draw(&mut frame, &next);
        let mut fresh = headless();
        draw(&mut fresh, &next);
        assert_eq!(frame.pixels(), fresh.pixels());
        assert!(
            frame.vfx.clouds.is_empty()
                && frame.vfx.debris.is_empty()
                && frame.vfx.flashes.is_empty()
        );
        assert_eq!(frame.vfx.screen_offset(2.0), (0, 0));
    }

    #[test]
    fn debris_corner_stops_at_the_wall_and_starts_fading() {
        let battle = corridor(&[3, 4]);
        let snapshot = battle.snapshot();
        let unit = snapshot.scale() / 50.0;
        let half_wall = snapshot.wall_thickness() / 2.0;
        let start = Point::new(half_wall + 2.0 * unit, snapshot.scale() / 2.0);
        let mut debris = Debris {
            owner: 0,
            track: false,
            corners: [
                Point::new(-1.0, -1.0),
                Point::new(1.0, -1.0),
                Point::new(1.0, 1.0),
                Point::new(-1.0, 1.0),
            ],
            position: start,
            velocity: Point::new(-1.5 * unit, 0.0),
            angle: 0.0,
            spin: 0.0,
            age: 0,
            alpha: 100.0,
            active: true,
        };
        let corner = local(start, 0.0, unit, -2.5, -1.0);
        assert!(battle.maze().hit_wall(corner.x, corner.y));
        let mut grid = VfxWallGrid::default();
        grid.sync(&snapshot);
        debris.tick(&snapshot, &grid, unit);
        assert!(!debris.active);
        assert_eq!(debris.position, start);
        assert_eq!(debris.alpha, 95.0);
    }

    #[test]
    fn crate_spawn_and_landing_render_dust_and_freeze_holds_the_particles() {
        let mut battle = corridor(&[3]);
        let mut frame = headless();
        for _ in 0..AFTERMATH_TICKS - 21 {
            battle.step(&[IDLE]).unwrap();
        }
        draw(&mut frame, &battle.snapshot());
        assert!(battle.debug_spawn_crate());
        let spawned = battle.snapshot();
        let center = translated(spawned.crates()[0].position, arena_origin(&spawned));
        draw(&mut frame, &spawned);
        assert_eq!(frame.vfx.clouds.len(), CRATE_PUFF_CLOUDS);
        assert!(frame.pixels()[index(&spawned, center, (0, 0))] < FLOOR);

        let landed = (0..25)
            .find_map(|_| {
                battle.step(&[IDLE]).unwrap();
                let snapshot = battle.snapshot();
                draw(&mut frame, &snapshot);
                snapshot.crates()[0].landed.then_some(snapshot)
            })
            .expect("crate lands before the freeze");
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|c| c.style.diameter == LANDING.diameter)
                .count(),
            CRATE_DUST_CLOUDS,
        );
        let dusty = frame.pixels().to_vec();
        let clouds = std::mem::take(&mut frame.vfx.clouds);
        draw(&mut frame, &landed);
        assert!(dusty.iter().zip(frame.pixels()).any(|(&dust, &bare)| {
            bare == FLOOR && dust < bare && (dust >> 16) == (dust & 0xFF)
        }));
        frame.vfx.clouds = clouds;

        while !battle.snapshot().frozen() {
            battle.step(&[IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
        }
        assert!(!frame.vfx.clouds.is_empty());
        let frozen = frame.pixels()[..SIZE.0 * 2 * super::super::ARENA as usize].to_vec();
        let age = (
            frame.vfx.clouds[0].radius,
            frame.vfx.clouds[0].alpha,
            frame.vfx.clouds[0].position,
        );
        battle.step(&[IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        let cloud = &frame.vfx.clouds[0];
        assert_eq!(age, (cloud.radius, cloud.alpha, cloud.position));
        assert_eq!(frozen, frame.pixels()[..frozen.len()]);
    }

    #[test]
    fn frag_detonation_flashes_once_at_the_fragment_origin() {
        let mut battle = corridor(&[1, 10]);
        let mut frame = headless();
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
        assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
        for _ in 0..18 {
            battle.step(&[IDLE, IDLE]).unwrap();
        }
        draw(&mut frame, &battle.snapshot());

        battle.step(&[FIRE, IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        assert!(frame
            .vfx
            .flashes
            .iter()
            .any(|flash| flash.muzzle_angle.is_some()));
        battle.step(&[IDLE, IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        battle.step(&[FIRE, IDLE]).unwrap();
        let burst = battle.snapshot();
        draw(&mut frame, &burst);
        preview(&frame, "frag-start.png");
        let position = burst.projectiles()[0].position;
        assert_eq!(burst.projectiles().len(), FRAGFRAGMENTS);
        assert_eq!(frame.vfx.flashes.len(), 1);
        assert_eq!(frame.vfx.flashes[0].position, position);
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|cloud| cloud.style.diameter == FRAG_SMOKE.diameter)
                .count(),
            FRAG_SMOKE_CLOUDS
        );

        let origin = arena_origin(&burst);
        let offset = frame.vfx.screen_offset(2.0 * arena_view(&burst, origin).sx);
        let sample = index(&burst, translated(position, origin), offset);
        let lit = frame.pixels()[sample] & 0xff;
        let flashes = std::mem::take(&mut frame.vfx.flashes);
        draw(&mut frame, &burst);
        let unlit = frame.pixels()[sample] & 0xff;
        assert!(
            lit > unlit + 35,
            "flash brightens the origin ({unlit} → {lit})"
        );
        frame.vfx.flashes = flashes;
        draw(&mut frame, &burst);
        assert_eq!(frame.vfx.flashes.len(), 1);
        assert_eq!(frame.vfx.sparks.len(), 40);
        for _ in 0..6 {
            battle.step(&[IDLE, IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
            if battle.snapshot().tick() == burst.tick() + 1 {
                preview(&frame, "frag-next.png");
            }
        }
        assert_eq!(
            frame
                .vfx
                .sparks
                .iter()
                .filter(|spark| spark.age == 6)
                .count(),
            40
        );
        preview(&frame, "frag-spread.png");
    }

    #[test]
    fn shield_rasterizes_gradient_rim_and_impact_wave() {
        let mut battle = corridor(&[3, 4]);
        assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
        let mut preview_frame = headless();
        for tick in 1..=35 {
            battle.step(&[IDLE, IDLE]).unwrap();
            if tick == 8 {
                preview_after_draw(&mut preview_frame, &battle.snapshot(), "shield-opening.png");
            }
        }
        let charged = battle.snapshot();
        battle.step(&[FIRE, IDLE]).unwrap();
        let impacted = (0..20)
            .find_map(|_| {
                let snapshot = battle.snapshot();
                if matches!(
                    snapshot.equipment()[0],
                    EquipmentSnapshot::Shield {
                        impacts_left: 1,
                        ..
                    }
                ) {
                    Some(snapshot)
                } else {
                    battle.step(&[IDLE, IDLE]).unwrap();
                    None
                }
            })
            .expect("the shield repels a bullet");
        assert!(impacted.tanks()[1].alive);
        let raster = |snapshot: &RenderSnapshot| {
            let mut scene = Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
            let mut canvas = Canvas {
                scene: &mut scene,
                transform: Transform::from_scale(2.0, 2.0),
            };
            let mut vfx = Vfx::default();
            canvas.shields(&mut vfx, RenderFrame::still(snapshot), arena_origin(snapshot), false, false);
            scene
        };
        let idle = raster(&charged);
        assert!(idle.pixels().iter().any(|pixel| pixel.green() > 115));
        assert!(idle
            .pixels()
            .iter()
            .any(|pixel| (25..65).contains(&pixel.alpha())));
        let impact = raster(&impacted);
        assert!(idle
            .pixels()
            .iter()
            .zip(impact.pixels())
            .any(|(old, new)| { new.red() > old.red() + 45 && new.blue() > old.blue() + 45 }));
        preview_after_draw(&mut preview_frame, &charged, "shield.png");
        preview_after_draw(&mut preview_frame, &impacted, "shield-impact.png");
    }

    #[test]
    fn png_output_is_identical_at_shared_ticks_at_25_and_60_fps() {
        let mut battle = corridor(&[1, 6, 10]);
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
        assert!(battle.debug_set_weapon(2, WeaponKind::Laser));
        let mut reference = headless();
        let mut frequent = headless();
        let size = (WIDTH, HEIGHT);
        for tick in 0..22 {
            let snapshot = battle.snapshot();
            let frame = RenderFrame::still(&snapshot);
            reference.draw(frame, false, None, size).unwrap();
            for _ in tick * 12 / 5..(tick + 1) * 12 / 5 {
                frequent.draw(frame, false, None, size).unwrap();
            }
            assert_eq!(reference.pixels(), frequent.pixels(), "tick {tick}");
            if tick == 3 {
                assert!(frequent.vfx.shake > 0.0);
            }
            if tick == 8 {
                assert!(!frequent.vfx.sparks.is_empty());
                let expected = reference.scene.as_ref().unwrap();
                let png = frequent.scene.as_ref().unwrap().encode_png().unwrap();
                assert_eq!(&Pixmap::decode_png(&png).unwrap(), expected);
            }
            let input = if matches!(tick, 0 | 2) { FIRE } else { IDLE };
            battle.step(&[input, IDLE, IDLE]).unwrap();
        }
    }

    #[test]
    fn toro_charge_draws_veiled_horn_ghosts_and_white_exhaust() {
        let mut battle = corridor(&[1, 10]);
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        let mut frame = headless();
        preview_after_draw(&mut frame, &battle.snapshot(), "toro-ready.png");
        battle.step(&[FIRE, IDLE]).unwrap();
        for _ in 0..10 {
            battle.step(&[IDLE, IDLE]).unwrap();
            let snapshot = battle.snapshot();
            draw(&mut frame, &snapshot);
        }
        assert!(!battle.snapshot().toro_trails().is_empty());
        assert!(frame
            .vfx
            .clouds
            .iter()
            .any(|cloud| cloud.rgb == WHITE && cloud.style.soft));
        preview(&frame, "toro-charge.png");
        for _ in 0..3 {
            battle.step(&[IDLE, IDLE]).unwrap();
            let snapshot = battle.snapshot();
            draw(&mut frame, &snapshot);
            if snapshot.equipment().iter().any(|equipment| {
                matches!(equipment, EquipmentSnapshot::ElToro {
                    phase: ToroPhase::Running { ticks_left }, ..
                } if ticks_left.is_multiple_of(3))
            }) {
                preview(&frame, "toro-pulse.png");
                break;
            }
        }
    }

    #[test]
    fn mine_blink_starts_at_one_tick_of_delay_and_counts_logical_ticks() {
        let mut battle = corridor(&[3, 10]);
        assert!(battle.debug_set_weapon(0, WeaponKind::Mine));
        let mut vfx = Vfx::default();
        vfx.update(&battle.snapshot());
        battle.step(&[FIRE, IDLE]).unwrap();
        for _ in 0..7 {
            battle
                .step(&[
                    TankInput {
                        backward: true,
                        ..IDLE
                    },
                    IDLE,
                ])
                .unwrap();
            vfx.update(&battle.snapshot());
        }
        let first = (0..20)
            .find_map(|_| {
                battle.step(&[IDLE, IDLE]).unwrap();
                let snapshot = battle.snapshot();
                vfx.update(&snapshot);
                (snapshot.mines()[0].deadly_delay == 1).then_some(snapshot)
            })
            .expect("the settled mine enters the flashing timeline");
        assert_eq!(vfx.mine_active_ticks(0, &first), Some(0));
        let mut frame = headless();
        preview_after_draw(&mut frame, &first, "mine-lit.png");
        for elapsed in 1..=20 {
            battle.step(&[IDLE, IDLE]).unwrap();
            let snapshot = battle.snapshot();
            for _ in 0..3 {
                vfx.update(&snapshot);
                assert_eq!(vfx.mine_active_ticks(0, &snapshot), Some(elapsed % 20));
            }
            if elapsed == 10 {
                preview_after_draw(&mut frame, &snapshot, "mine-dim.png");
            }
        }
        let forward = TankInput {
            forward: true,
            ..IDLE
        };
        let warning = (0..20)
            .find_map(|_| {
                battle.step(&[forward, IDLE]).unwrap();
                let snapshot = battle.snapshot();
                (snapshot.mines()[0].detonation_left == Some(2)).then_some(snapshot)
            })
            .expect("the armed mine warns as the tank departs");
        preview_after_draw(&mut frame, &warning, "mine-warning.png");
    }

    #[test]
    fn remote_and_death_ray_render_their_active_state_headlessly() {
        let mut battle = corridor(&[1, 10]);
        assert!(battle.debug_set_weapon(0, WeaponKind::DeathRay));
        assert!(battle.debug_set_weapon(1, WeaponKind::RcMissile));
        let mut frame = headless();
        draw(&mut frame, &battle.snapshot());
        battle.step(&[FIRE, FIRE]).unwrap();
        for _ in 0..6 {
            battle.step(&[IDLE, IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
        }
        let charging = battle.snapshot();
        assert!(charging.death_rays()[0].charge_radius > 0.0);
        assert_eq!(charging.remote_signals().len(), 1);
        assert_eq!(
            turret_variant(&charging, &charging.tanks()[1], None),
            Some("remote_spent")
        );
        preview(&frame, "remote-and-charge.png");
        while battle.snapshot().death_rays()[0].points.is_empty() {
            battle.step(&[IDLE, IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
        }
        assert!(
            turret_variant(&charging, &charging.tanks()[0], None)
                .is_some_and(|name| name.starts_with("death_ray_fire_"))
        );
        let firing = battle.snapshot();
        assert_eq!(
            turret_variant(&firing, &firing.tanks()[0], None),
            Some("death_ray_fire_11")
        );
        preview(&frame, "death-ray.png");
    }

    #[test]
    fn preview_rotated_armor_and_stage_margin() {
        if std::env::var_os("TANK_VFX_PREVIEW_DIR").is_none() {
            return;
        }
        let mut passages: Vec<_> = (0..4)
            .flat_map(|y| (1..7).map(move |x| (Cell::new(x - 1, y), Cell::new(x, y))))
            .collect();
        for (x, y) in [(1, 1), (3, 2), (5, 3)] {
            passages.push((Cell::new(x, y - 1), Cell::new(x, y)));
        }
        let maze = Maze::from_passages(7, 4, &passages).unwrap();
        let spawns = [(1, 1, 32.0), (5, 2, -46.0)]
            .map(|(x, y, angle)| TankPose::new(maze.cell_center(Cell::new(x, y)).unwrap(), angle));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        battle.step(&[IDLE, IDLE]).unwrap();
        let snapshot = battle.snapshot();
        let mut frame = Frame::new().unwrap();
        assert!(frame.skin_enabled, "preview needs the local skin pack");
        for (size, name) in [((WIDTH, HEIGHT), "armor.png"), (SIZE, "armor-2x.png")] {
            frame
                .draw(RenderFrame::still(&snapshot), false, None, size)
                .unwrap();
            assert_eq!(frame.pixels()[size.0 / 2], WHITE);
            preview(&frame, name);
        }
    }
}
