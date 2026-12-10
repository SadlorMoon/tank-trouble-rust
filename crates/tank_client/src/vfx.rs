//! Pure-Rust 4399 visual effects system (`2af1767` port over [`Painter`]).
//!
//! Includes track marks, track dust, wall-chip rubble, sparks, rotating polygon tank debris,
//! muzzle/blast flashes, 100-segment flickering laser aimers, laser beams, death-ray charge
//! orbs & wall-piercing electric beams, RC 90° 3-band radar waves, El Toro snort/exhaust &
//! horn afterimages, multi-phase shields with hex-grid impact ripples, and screen shake.
//!
//! **Performance invariant**: All radial smoke clouds (`soft` / `hard` per color), shield base
//! domes, 30 shield wave phases, blast flashes, and charge orbs are pre-baked in pure Rust
//! into fixed-size (`64x64` / `96x96`) straight-RGBA [`BitmapRgba`] textures, registered once
//! via `Painter::register_sprite`, and drawn via scaled `Painter::draw_sprite` calls — never
//! building dynamic per-particle radial gradients.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use tank_core::battle::{FROZEN_TICKS, RESET_TICKS};
use tank_core::equipment::ELTOROCHARGETIME;
use tank_core::special::{DEATHRAYWARMUPTIME, FRAGFRAGMENTS, MINEDETONATETIME, MINEFRAGMENTS};
use tank_core::{
    EquipmentSnapshot, GameRng, MineSnapshot, Point, ProjectileKind, RenderSnapshot, RoundPhase,
    SplitMix64, TankPose, ToroPhase, WallSegment, WeaponKind,
};

use crate::interpolate::RenderFrame;
use crate::painter::{BitmapRgba, LineCapStyle, LineJoinStyle, Painter, PathCmd, Rgba, SpriteId, StrokeStyle};
use crate::render::{draw_toro_horns_painter, TankColors};

const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;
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
const MAX_TRACK_MARKS: usize = 320;
const MAX_CLOUDS: usize = 360;
const MAX_DEBRIS: usize = 48;
const MAX_SPARKS: usize = 240;

const CLOUD_TEX_SIZE: u32 = 64;
const CLOUD_TEX_HALF: f32 = 32.0;
const CLOUD_TEX_RADIUS: f32 = 30.0;

const SHIELD_TEX_SIZE: u32 = 96;
const SHIELD_TEX_HALF: f32 = 48.0;
const SHIELD_TEX_RADIUS: f32 = 46.0;

/// Allocates unique procedural VFX `SpriteId`s in `0x8000_0000..=0xFFFF_FFFE`
/// (disjoint from `assets::Skin` which uses `1..0x7FFF_FFFF`).
pub(crate) fn next_vfx_sprite_id() -> SpriteId {
    static NEXT: AtomicU32 = AtomicU32::new(0x8000_0000);
    loop {
        let cur = NEXT.load(Ordering::Relaxed);
        let next = if cur >= 0xFFFF_FFFE {
            0x8000_0000
        } else {
            cur + 1
        };
        if NEXT
            .compare_exchange_weak(cur, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return SpriteId(cur);
        }
    }
}

#[derive(Clone, Debug)]
struct CachedRadialSprite {
    id: SpriteId,
    bitmap: BitmapRgba,
    pad_ratio: f32,
}

impl CachedRadialSprite {
    fn draw(&self, painter: &mut dyn Painter, cx: f32, cy: f32, world_radius: f32, alpha: f32) {
        if world_radius <= 0.0 || alpha <= 0.002 {
            return;
        }
        if !painter.has_sprite(self.id) {
            painter.register_sprite(self.id, &self.bitmap);
        }
        let half = world_radius * self.pad_ratio;
        painter.draw_sprite(
            self.id,
            cx - half,
            cy - half,
            half * 2.0,
            half * 2.0,
            alpha.clamp(0.0, 1.0),
        );
    }
}

/// Pure-Rust analytical radial gradient baker outputting straight (unpremultiplied) RGBA8.
fn bake_radial_bitmap(
    size: u32,
    center: f32,
    disc_radius: f32,
    stops: &[(f32, u32, u8)],
) -> CachedRadialSprite {
    let mut data = vec![0u8; (size as usize) * (size as usize) * 4];
    for py in 0..size {
        let dy = py as f32 + 0.5 - center;
        for px in 0..size {
            let dx = px as f32 + 0.5 - center;
            let t = dx.hypot(dy) / disc_radius;
            if t >= 1.0 {
                continue;
            }
            let rgba = sample_radial_stops(t, stops);
            if rgba.a > 0 {
                let idx = (py as usize * size as usize + px as usize) * 4;
                data[idx] = rgba.r;
                data[idx + 1] = rgba.g;
                data[idx + 2] = rgba.b;
                data[idx + 3] = rgba.a;
            }
        }
    }
    let bitmap = BitmapRgba::new(size, size, data).expect("non-empty baked radial bitmap");
    CachedRadialSprite {
        id: next_vfx_sprite_id(),
        bitmap,
        pad_ratio: center / disc_radius,
    }
}

fn sample_radial_stops(t: f32, stops: &[(f32, u32, u8)]) -> Rgba {
    if stops.is_empty() {
        return Rgba::TRANSPARENT;
    }
    if t <= stops[0].0 {
        return Rgba::rgba(stops[0].1, stops[0].2);
    }
    for pair in stops.windows(2) {
        let (t0, rgb0, a0) = pair[0];
        let (t1, rgb1, a1) = pair[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-6);
            let f = ((t - t0) / span).clamp(0.0, 1.0);
            let c0 = Rgba::rgba(rgb0, a0);
            let c1 = Rgba::rgba(rgb1, a1);
            if rgb0 == rgb1 {
                let a = (f32::from(a0) + (f32::from(a1) - f32::from(a0)) * f)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                return Rgba::rgba(rgb0, a);
            }
            // Interpolate multi-color stops in premultiplied space and unpremultiply to straight RGBA.
            let a0_f = f32::from(c0.a) / 255.0;
            let a1_f = f32::from(c1.a) / 255.0;
            let out_a = a0_f + (a1_f - a0_f) * f;
            if out_a <= 1.0 / 512.0 {
                return Rgba::TRANSPARENT;
            }
            let lerp_ch = |u0: u8, u1: u8| -> u8 {
                let p0 = f32::from(u0) * a0_f;
                let p1 = f32::from(u1) * a1_f;
                ((p0 + (p1 - p0) * f) / out_a).round().clamp(0.0, 255.0) as u8
            };
            return Rgba {
                r: lerp_ch(c0.r, c1.r),
                g: lerp_ch(c0.g, c1.g),
                b: lerp_ch(c0.b, c1.b),
                a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
            };
        }
    }
    let &(_, rgb, a) = stops.last().unwrap();
    Rgba::rgba(rgb, a)
}

fn bake_cloud_sprite(soft: bool, rgb: u32) -> CachedRadialSprite {
    let stops: [(f32, u32, u8); 4] = if soft {
        [(0.0, rgb, 255), (0.26, rgb, 191), (0.71, rgb, 42), (1.0, rgb, 0)]
    } else {
        [(0.0, rgb, 255), (0.68, rgb, 223), (0.92, rgb, 153), (1.0, rgb, 0)]
    };
    bake_radial_bitmap(CLOUD_TEX_SIZE, CLOUD_TEX_HALF, CLOUD_TEX_RADIUS, &stops)
}

fn bake_shield_base_sprite(tint: u32) -> CachedRadialSprite {
    let stops = [
        (0.0, tint, 130),
        (0.88, tint, 130),
        (0.98, tint, 115),
        (1.0, tint, 0),
    ];
    bake_radial_bitmap(SHIELD_TEX_SIZE, SHIELD_TEX_HALF, SHIELD_TEX_RADIUS, &stops)
}

fn bake_shield_wave_sprite(phase_idx: u8) -> CachedRadialSprite {
    let phase = f32::from(phase_idx) / 30.0;
    let peak = 0.08 + 0.34 * phase;
    let inner = (peak - 0.14).max(0.0);
    let outer = (peak + 0.18).min(0.85);
    let stops = [
        (0.0, WHITE, 18),
        (inner, WHITE, 24),
        (peak, WHITE, 148),
        (outer, WHITE, 0),
        (1.0, WHITE, 0),
    ];
    bake_radial_bitmap(SHIELD_TEX_SIZE, SHIELD_TEX_HALF, SHIELD_TEX_RADIUS, &stops)
}

fn bake_blast_flash_sprite() -> CachedRadialSprite {
    let stops = [
        (0.0, WHITE, 255),
        (0.22, 0xFFEDCC, 255),
        (0.45, 0xFFBD79, 128),
        (0.69, 0xEE6540, 51),
        (1.0, 0xEE6540, 0),
    ];
    bake_radial_bitmap(CLOUD_TEX_SIZE, CLOUD_TEX_HALF, CLOUD_TEX_RADIUS, &stops)
}

fn bake_white_glow_sprite() -> CachedRadialSprite {
    let stops = [(0.0, WHITE, 255), (0.45, WHITE, 128), (1.0, WHITE, 0)];
    bake_radial_bitmap(48, 24.0, 22.0, &stops)
}

fn bake_death_ray_orbs(rgb: u32) -> (CachedRadialSprite, CachedRadialSprite) {
    let core = bake_radial_bitmap(
        CLOUD_TEX_SIZE,
        CLOUD_TEX_HALF,
        CLOUD_TEX_RADIUS,
        &[
            (0.0, WHITE, 255),
            (0.38, WHITE, 245),
            (0.60, rgb, 235),
            (0.82, rgb, 130),
            (1.0, rgb, 0),
        ],
    );
    let ring = bake_radial_bitmap(
        CLOUD_TEX_SIZE,
        CLOUD_TEX_HALF,
        CLOUD_TEX_RADIUS,
        &[
            (0.0, WHITE, 0),
            (0.64, WHITE, 240),
            (0.80, rgb, 120),
            (1.0, rgb, 0),
        ],
    );
    (core, ring)
}

#[derive(Clone, Copy, Debug)]
struct CloudStyle {
    diameter: f64,
    growth: f64,
    damping: f64,
    fade: (f64, f64),
    ground: bool,
    soft: bool,
    wall_damp: bool,
}

const EXPLOSION: CloudStyle = CloudStyle {
    diameter: 16.0,
    growth: 0.032,
    damping: 0.93,
    fade: (3.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: false,
};

const FRAG_SMOKE: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.03,
    damping: 0.93,
    fade: (3.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: false,
};

const POOF_SMOKE: CloudStyle = CloudStyle {
    diameter: 5.0,
    growth: 0.02,
    damping: 0.93,
    fade: (15.0, 2.0),
    ground: false,
    soft: false,
    wall_damp: true,
};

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

const MISSILE_LAUNCH_SMOKE: CloudStyle = CloudStyle {
    diameter: 8.0,
    growth: 0.02,
    damping: 0.90,
    fade: (4.0, 3.0),
    ground: false,
    soft: false,
    wall_damp: false,
};

#[derive(Clone, Debug)]
struct TrackMark {
    position: Point,
    angle_deg: f64,
    unit: f64,
    age: u8,
    lifetime: u8,
}

#[derive(Clone, Debug)]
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
    fn tick(
        &mut self,
        snapshot: &RenderSnapshot,
        grid: &VfxWallGrid,
        rng: &mut SplitMix64,
    ) -> bool {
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

#[derive(Clone, Debug)]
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
            let travel = self.velocity.x.hypot(self.velocity.y) / unit.max(1e-6);
            let spin_travel = self.spin.to_radians().abs() * 7.0;
            let steps = (2.0 * (travel + spin_travel)).ceil().max(1.0) as u32;
            for step in 1..=steps {
                let fraction = f64::from(step) / f64::from(steps);
                let position = between(self.position, next, fraction);
                let angle = self.angle + (next_angle - self.angle) * fraction;
                if self.corners.iter().any(|point| {
                    grid.hit_wall(snapshot, local(position, angle, unit, point.x, point.y))
                }) {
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

/// Spatial wall lookup grid accelerating particle/debris wall tests and death-ray wall sparks.
#[derive(Clone, Debug, Default)]
pub struct VfxWallGrid {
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

    pub fn hit_wall(&self, snapshot: &RenderSnapshot, point: Point) -> bool {
        if point.x < self.min_x
            || point.x > self.max_x
            || point.y < self.min_y
            || point.y > self.max_y
        {
            return false;
        }
        let cx =
            ((point.x * self.inv_scale).floor() as isize).clamp(0, self.width as isize - 1) as usize;
        let cy = ((point.y * self.inv_scale).floor() as isize).clamp(0, self.height as isize - 1)
            as usize;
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

    pub fn for_each_wall_in_segment(
        &self,
        snapshot: &RenderSnapshot,
        a: Point,
        b: Point,
        scratch: &mut Vec<u32>,
        mut f: impl FnMut(WallSegment),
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

#[derive(Clone, Debug)]
struct Flash {
    position: Point,
    muzzle_angle: Option<f64>,
    radius: f64,
    age: u8,
    lifetime: u8,
}

#[derive(Clone, Copy, Debug)]
enum SparkColor {
    Team(usize),
    Charcoal,
    WallChip,
    Ember,
}

#[derive(Clone, Debug)]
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

const TRACK_ALPHA_BUCKETS: [u8; 6] = [8, 15, 23, 31, 39, 46];
const CLOUD_ALPHA_BUCKET_COUNT: usize = 20;
const SPARK_TAIL_ALPHAS: [u8; 3] = [18, 36, 56];
const SPARK_BODY_ALPHAS: [u8; 4] = [64, 128, 192, 242];
const DEBRIS_ALPHAS: [u8; 4] = [64, 128, 192, 255];

struct PathBatchEntry<K> {
    key: K,
    cmds: Vec<PathCmd>,
}

struct PathBatchPool<K> {
    entries: Vec<PathBatchEntry<K>>,
    active_len: usize,
}

impl<K: Copy + Eq> PathBatchPool<K> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            active_len: 0,
        }
    }

    fn reset(&mut self) {
        for entry in &mut self.entries[..self.active_len] {
            entry.cmds.clear();
        }
        self.active_len = 0;
    }

    fn bucket_mut(&mut self, key: K) -> &mut Vec<PathCmd> {
        if let Some(pos) = self.entries[..self.active_len]
            .iter()
            .position(|entry| entry.key == key)
        {
            return &mut self.entries[pos].cmds;
        }
        let idx = self.active_len;
        if idx < self.entries.len() {
            self.entries[idx].key = key;
            self.entries[idx].cmds.clear();
        } else {
            self.entries.push(PathBatchEntry {
                key,
                cmds: Vec::with_capacity(64),
            });
        }
        self.active_len += 1;
        &mut self.entries[idx].cmds
    }

    fn active_entries(&self) -> &[PathBatchEntry<K>] {
        &self.entries[..self.active_len]
    }
}

pub struct Vfx {
    previous: Option<RenderSnapshot>,
    vfx_step_serial: u64,
    track_marks: Vec<TrackMark>,
    track_cache_key: Option<(u64, u64, u64)>,
    track_path_buckets: [Vec<PathCmd>; 6],
    clouds: Vec<Cloud>,
    cloud_buckets: [Vec<(SpriteId, f32, f32, f32)>; CLOUD_ALPHA_BUCKET_COUNT],
    checked_cloud_ids: Vec<SpriteId>,
    debris: Vec<Debris>,
    flashes: Vec<Flash>,
    sparks: Vec<Spark>,
    spark_tail_batches: PathBatchPool<(u32, u8)>,
    spark_body_batches: PathBatchPool<(u32, u8)>,
    debris_fill_batches: PathBatchPool<(u32, u8)>,
    debris_stroke_buckets: [Vec<PathCmd>; 4],
    mine_blink_started: Vec<Option<u64>>,
    last_shots: Vec<Option<(WeaponKind, u64)>>,
    rng: SplitMix64,
    shake: f64,
    offset: Point,
    wall_grid: VfxWallGrid,
    cloud_sprites: BTreeMap<(bool, u32), CachedRadialSprite>,
    shield_base_sprites: BTreeMap<u32, CachedRadialSprite>,
    shield_wave_sprites: [Option<CachedRadialSprite>; 30],
    blast_flash_sprite: Option<CachedRadialSprite>,
    white_glow_sprite: Option<CachedRadialSprite>,
    death_ray_orb_sprites: BTreeMap<u32, (CachedRadialSprite, CachedRadialSprite)>,
}

impl Default for Vfx {
    fn default() -> Self {
        Self::new()
    }
}

impl Vfx {
    pub fn new() -> Self {
        Self {
            previous: None,
            vfx_step_serial: 1,
            track_marks: Vec::new(),
            track_cache_key: None,
            track_path_buckets: std::array::from_fn(|_| Vec::new()),
            clouds: Vec::new(),
            cloud_buckets: std::array::from_fn(|_| Vec::new()),
            checked_cloud_ids: Vec::with_capacity(16),
            debris: Vec::new(),
            flashes: Vec::new(),
            sparks: Vec::new(),
            spark_tail_batches: PathBatchPool::new(),
            spark_body_batches: PathBatchPool::new(),
            debris_fill_batches: PathBatchPool::new(),
            debris_stroke_buckets: std::array::from_fn(|_| Vec::new()),
            mine_blink_started: Vec::new(),
            last_shots: Vec::new(),
            rng: SplitMix64::new(0x4399),
            shake: 0.0,
            offset: Point::new(0.0, 0.0),
            wall_grid: VfxWallGrid::default(),
            cloud_sprites: BTreeMap::new(),
            shield_base_sprites: BTreeMap::new(),
            shield_wave_sprites: std::array::from_fn(|_| None),
            blast_flash_sprite: None,
            white_glow_sprite: None,
            death_ray_orb_sprites: BTreeMap::new(),
        }
    }

    pub fn wall_grid(&self) -> &VfxWallGrid {
        &self.wall_grid
    }

    pub fn cloud_count(&self) -> usize {
        self.clouds.len()
    }

    pub fn spark_count(&self) -> usize {
        self.sparks.len()
    }

    pub fn debris_count(&self) -> usize {
        self.debris.len()
    }

    pub fn track_mark_count(&self) -> usize {
        self.track_marks.len()
    }

    pub fn cached_cloud_sprite_count(&self) -> usize {
        self.cloud_sprites.len()
    }

    /// Explicitly emits tank destruction smoke, 8 rotating polygon debris fragments, and screen shake
    /// (used when `BusyBenchHarness` revives a killed tank on the very same tick).
    pub fn notify_tank_destroyed(&mut self, tank_id: usize, position: Point, unit: f64) {
        self.burst(position, unit, TANK_SMOKE_CLOUDS, EXPLOSION);
        for _ in 0..TANK_FRAGMENTS {
            self.debris
                .push(Debris::new(tank_id, position, unit, &mut self.rng));
        }
        self.enforce_particle_caps();
        self.kick();
    }

    fn enforce_particle_caps(&mut self) {
        if self.clouds.len() > MAX_CLOUDS {
            self.clouds.drain(0..(self.clouds.len() - MAX_CLOUDS));
        }
        if self.debris.len() > MAX_DEBRIS {
            self.debris.drain(0..(self.debris.len() - MAX_DEBRIS));
        }
        if self.sparks.len() > MAX_SPARKS {
            self.sparks.drain(0..(self.sparks.len() - MAX_SPARKS));
        }
    }

    pub fn update(&mut self, snapshot: &RenderSnapshot) {
        self.wall_grid.sync(snapshot);
        if self
            .previous
            .as_ref()
            .is_some_and(|prev| same_vfx_snapshot(prev, snapshot))
        {
            return;
        }
        let previous = self.previous.take();
        self.vfx_step_serial = self.vfx_step_serial.wrapping_add(1);
        let Some(previous) = previous.filter(|old| {
            old.round_number() == snapshot.round_number() && old.tick() <= snapshot.tick()
        }) else {
            self.track_marks.clear();
            self.track_cache_key = None;
            for bucket in &mut self.track_path_buckets {
                bucket.clear();
            }
            self.clouds.clear();
            self.debris.clear();
            self.flashes.clear();
            self.sparks.clear();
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
                if self.track_marks.is_empty()
                    && self.clouds.is_empty()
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
            self.enforce_particle_caps();
            if active_ticks > 0 || self.shake != old_shake {
                let mut shake_rng = SplitMix64::new(effect_tick(snapshot) ^ 0xB9B3);
                self.offset = scaled(jitter(&mut shake_rng), self.shake / 2.0);
            }
        }
        self.previous = Some(snapshot.clone());
    }

    fn update_mine_timers(&mut self, previous: Option<&RenderSnapshot>, snapshot: &RenderSnapshot) {
        let tick = effect_tick(snapshot);
        let previous_tick = previous.map_or(tick, effect_tick);
        let old_mines = previous.map_or(&[][..], RenderSnapshot::mines);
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

    pub fn mine_active_ticks(&self, index: usize, snapshot: &RenderSnapshot) -> Option<u32> {
        let started = (*self.mine_blink_started.get(index)?)?;
        Some((effect_tick(snapshot).saturating_sub(started) % 20) as u32)
    }

    pub fn shot_age(
        &self,
        snapshot: &RenderSnapshot,
        owner: usize,
        weapon: WeaponKind,
    ) -> Option<u64> {
        let (fired_weapon, tick) = (*self.last_shots.get(owner)?)?;
        (fired_weapon == weapon).then(|| effect_tick(snapshot).saturating_sub(tick))
    }

    /// Screen shake offset in backing device pixels (`(dx, dy)` rounded to whole pixels).
    pub fn screen_offset(&self, arena_scale_to_backing: f32) -> (f32, f32) {
        let scale = f64::from(arena_scale_to_backing);
        (
            (self.offset.x * scale).round() as f32,
            (self.offset.y * scale).round() as f32,
        )
    }

    fn advance_particles(&mut self, snapshot: &RenderSnapshot, unit: f64) {
        self.track_marks.retain_mut(|mark| {
            mark.age = mark.age.saturating_add(1);
            mark.age < mark.lifetime
        });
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
                self.notify_tank_destroyed(tank.id, tank.pose.position, unit);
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
            let mut c = cloud(
                position,
                velocity,
                unit,
                rgb,
                f64::from(48 + self.rng.rand_int(26)),
                style,
            );
            if style.soft {
                let size = 0.48 + self.rng.rand_01() * 0.73;
                c.radius *= size;
                c.growth *= size;
            }
            self.clouds.push(c);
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
        let elapsed = snapshot.tick().saturating_sub(previous.tick());
        if elapsed == 0 {
            return;
        }
        let mut burst_points = Vec::new();
        let proj = snapshot.projectiles();
        let mut start = 0;
        while start < proj.len() {
            let first = &proj[start];
            let mut end = start + 1;
            while end < proj.len()
                && proj[end].owner == first.owner
                && proj[end].kind == first.kind
                && proj[end].position == first.position
            {
                end += 1;
            }
            let batch_len = end - start;
            if first.kind == ProjectileKind::Fragment
                && batch_len >= FRAGFRAGMENTS.min(MINEFRAGMENTS)
                && !previous.projectiles().iter().any(|old| {
                    old.kind == first.kind
                        && old.owner == first.owner
                        && old.position == first.position
                })
            {
                burst_points.push((first.owner, first.position));
                self.explosion_flash(first.position, first.owner, unit, FRAG_SMOKE_CLOUDS, 40);
            }
            start = end;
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
                    self.emit_track_marks(tank.pose, unit, snapshot.tick());
                    continue;
                }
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
                let moved = magnitude(motion) > 0.05 * unit;
                if moved {
                    self.track_dust(tank.pose, motion, unit);
                    self.emit_track_marks(tank.pose, unit, snapshot.tick());
                }
            }
        }
        // El Toro horn bullet deflection sparks (`eq_el_toro.as`).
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
        // Shield hit 50-spark burst (`DefineSprite_271_shieldGraphic.as`).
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
        // Death Ray wall-pierce rubble chips (`death_ray.as`).
        let mut wall_scratch = Vec::new();
        for ray in snapshot
            .death_rays()
            .iter()
            .filter(|ray| ray.active_left > 0 && ray.points.len() >= 2)
        {
            for pair in ray.points.windows(2) {
                let rng = &mut self.rng;
                let sparks = &mut self.sparks;
                self.wall_grid.for_each_wall_in_segment(
                    snapshot,
                    pair[0],
                    pair[1],
                    &mut wall_scratch,
                    |wall| {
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
                    },
                );
            }
        }
    }

    fn emit_track_marks(&mut self, pose: TankPose, unit: f64, tick: u64) {
        if !tick.is_multiple_of(2) {
            return;
        }
        if self.track_marks.len() + 2 > MAX_TRACK_MARKS {
            let drain = (self.track_marks.len() + 2) - MAX_TRACK_MARKS;
            self.track_marks.drain(0..drain);
        }
        for side in [-1.0, 1.0] {
            let pos = local(pose.position, pose.angle_deg, unit, side * 5.6, 7.6);
            self.track_marks.push(TrackMark {
                position: pos,
                angle_deg: pose.angle_deg,
                unit,
                age: 0,
                lifetime: 40,
            });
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
            let rgb = if self.rng.rand_01() > 0.35 {
                WHITE
            } else {
                0xC5CED7
            };
            self.clouds
                .push(cloud(position, velocity, unit, rgb, 58.0, SNORT));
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

    // --- Drawing routines over `Painter` (caller sets `world_xf` on `painter` beforehand) ---

    pub fn draw_track_marks(&mut self, painter: &mut dyn Painter, origin: Point) {
        if self.track_marks.is_empty() {
            return;
        }
        let cache_key = (self.vfx_step_serial, origin.x.to_bits(), origin.y.to_bits());
        if self.track_cache_key != Some(cache_key) {
            for bucket in &mut self.track_path_buckets {
                bucket.clear();
            }
            for mark in &self.track_marks {
                let life = 1.0 - f32::from(mark.age) / f32::from(mark.lifetime.max(1));
                let alpha = (46.0 * life * life).round() as u8;
                if alpha <= 3 {
                    continue;
                }
                let tier = ((usize::from(alpha).saturating_sub(4)) * 6 / 43).min(5);
                let cx = mark.position.x + origin.x;
                let cy = mark.position.y + origin.y;
                let (sin, cos) = mark.angle_deg.to_radians().sin_cos();
                let u = mark.unit;
                let dx_x = cos * 1.25 * u;
                let dx_y = sin * 1.25 * u;
                let dy_x = -sin * 0.85 * u;
                let dy_y = cos * 0.85 * u;
                let p0 = ((cx - dx_x - dy_x) as f32, (cy - dx_y - dy_y) as f32);
                let p1 = ((cx + dx_x - dy_x) as f32, (cy + dx_y - dy_y) as f32);
                let p2 = ((cx + dx_x + dy_x) as f32, (cy + dx_y + dy_y) as f32);
                let p3 = ((cx - dx_x + dy_x) as f32, (cy - dx_y + dy_y) as f32);
                let cmds = &mut self.track_path_buckets[tier];
                cmds.push(PathCmd::MoveTo(p0.0, p0.1));
                cmds.push(PathCmd::LineTo(p1.0, p1.1));
                cmds.push(PathCmd::LineTo(p2.0, p2.1));
                cmds.push(PathCmd::LineTo(p3.0, p3.1));
                cmds.push(PathCmd::Close);
            }
            self.track_cache_key = Some(cache_key);
        }

        for (bucket, &alpha) in self.track_path_buckets.iter().zip(&TRACK_ALPHA_BUCKETS) {
            if !bucket.is_empty() {
                painter.fill_path(bucket, Rgba::rgba(0x888888, alpha));
            }
        }
    }

    pub fn draw_clouds(
        &mut self,
        painter: &mut dyn Painter,
        origin: Point,
        ground: bool,
        snapshot: &RenderSnapshot,
        laika: bool,
    ) {
        self.checked_cloud_ids.clear();
        for bucket in &mut self.cloud_buckets {
            bucket.clear();
        }
        for c in &self.clouds {
            if c.style.ground != ground {
                continue;
            }
            let alpha_u8 = opacity(c.alpha);
            if alpha_u8 < 4 || c.radius <= 0.0 {
                continue;
            }
            let center = translated(c.position, origin);
            let rgb = c.team_target.map_or(c.rgb, |id| {
                TankColors::player_for_snapshot(id, snapshot, laika).turret
            });
            let key = (c.style.soft, rgb);
            let sprite = self
                .cloud_sprites
                .entry(key)
                .or_insert_with(|| bake_cloud_sprite(key.0, key.1));
            if !self.checked_cloud_ids.contains(&sprite.id) {
                self.checked_cloud_ids.push(sprite.id);
                if !painter.has_sprite(sprite.id) {
                    painter.register_sprite(sprite.id, &sprite.bitmap);
                }
            }
            let half = c.radius as f32 * sprite.pad_ratio;
            let size = half * 2.0;
            let bucket_idx = ((usize::from(alpha_u8) * CLOUD_ALPHA_BUCKET_COUNT) / 256)
                .min(CLOUD_ALPHA_BUCKET_COUNT - 1);
            self.cloud_buckets[bucket_idx].push((
                sprite.id,
                center.x as f32 - half,
                center.y as f32 - half,
                size,
            ));
        }

        for (bucket_idx, bucket) in self.cloud_buckets.iter_mut().enumerate() {
            if bucket.is_empty() {
                continue;
            }
            let bucket_alpha = (bucket_idx + 1) as f32 / (CLOUD_ALPHA_BUCKET_COUNT as f32);
            for &(id, dst_x, dst_y, size) in bucket.iter() {
                painter.draw_sprite(id, dst_x, dst_y, size, size, bucket_alpha);
            }
            bucket.clear();
        }
    }

    pub fn draw_particles(
        &mut self,
        painter: &mut dyn Painter,
        origin: Point,
        unit: f64,
        laika: bool,
        snapshot: &RenderSnapshot,
    ) {
        self.draw_clouds(painter, origin, false, snapshot, laika);

        if !self.sparks.is_empty() {
            self.spark_tail_batches.reset();
            self.spark_body_batches.reset();

            for spark in &self.sparks {
                let cx = spark.position.x + origin.x;
                let cy = spark.position.y + origin.y;
                let life = 1.0 - f64::from(spark.age) / f64::from(spark.lifetime.max(1));
                let radius = spark.radius * (0.45 + life * 0.55);
                if radius <= 0.0 {
                    continue;
                }
                let (rgb, alpha) = match spark.color {
                    SparkColor::Team(owner) => (
                        TankColors::player_for_snapshot(owner, snapshot, laika).turret,
                        118.0,
                    ),
                    SparkColor::Charcoal => (0x19181B, 118.0),
                    SparkColor::WallChip => (0x4D4D4D, 235.0),
                    SparkColor::Ember => (0xE7953A, 192.0),
                };

                let tail_alpha = (alpha * life * 0.22) as u8;
                if tail_alpha >= 6 {
                    let tx = cx - spark.velocity.x * 0.56;
                    let ty = cy - spark.velocity.y * 0.56;
                    if (tx - cx).abs() > 1e-4 || (ty - cy).abs() > 1e-4 {
                        let q_tail = if tail_alpha <= 24 {
                            SPARK_TAIL_ALPHAS[0]
                        } else if tail_alpha <= 44 {
                            SPARK_TAIL_ALPHAS[1]
                        } else {
                            SPARK_TAIL_ALPHAS[2]
                        };
                        let cmds = self.spark_tail_batches.bucket_mut((rgb, q_tail));
                        cmds.push(PathCmd::MoveTo(tx as f32, ty as f32));
                        cmds.push(PathCmd::LineTo(cx as f32, cy as f32));
                    }
                }

                let body_alpha = (alpha * life.sqrt()) as u8;
                if body_alpha >= 4 {
                    let q_body = if body_alpha <= 95 {
                        SPARK_BODY_ALPHAS[0]
                    } else if body_alpha <= 159 {
                        SPARK_BODY_ALPHAS[1]
                    } else if body_alpha <= 217 {
                        SPARK_BODY_ALPHAS[2]
                    } else {
                        SPARK_BODY_ALPHAS[3]
                    };
                    let v_len = spark.velocity.x.hypot(spark.velocity.y);
                    let (sin, cos) = if v_len > 1e-9 {
                        (spark.velocity.y / v_len, spark.velocity.x / v_len)
                    } else {
                        (0.0, 1.0)
                    };
                    let p0 = (
                        (cx + radius * cos * 1.27) as f32,
                        (cy + radius * sin * 1.27) as f32,
                    );
                    let p1 = (
                        (cx - radius * sin * 0.85) as f32,
                        (cy + radius * cos * 0.85) as f32,
                    );
                    let p2 = (
                        (cx - radius * cos * 1.04) as f32,
                        (cy - radius * sin * 1.04) as f32,
                    );
                    let p3 = (
                        (cx + radius * sin * 0.72) as f32,
                        (cy - radius * cos * 0.72) as f32,
                    );
                    let cmds = self.spark_body_batches.bucket_mut((rgb, q_body));
                    cmds.push(PathCmd::MoveTo(p0.0, p0.1));
                    cmds.push(PathCmd::LineTo(p1.0, p1.1));
                    cmds.push(PathCmd::LineTo(p2.0, p2.1));
                    cmds.push(PathCmd::LineTo(p3.0, p3.1));
                    cmds.push(PathCmd::Close);
                }
            }

            let tail_stroke = StrokeStyle {
                width: (0.95 * unit).max(0.75) as f32,
                cap: LineCapStyle::Butt,
                join: LineJoinStyle::Miter,
            };
            for entry in self.spark_tail_batches.active_entries() {
                if !entry.cmds.is_empty() {
                    let (rgb, a) = entry.key;
                    painter.stroke_path(&entry.cmds, Rgba::rgba(rgb, a), tail_stroke);
                }
            }
            for entry in self.spark_body_batches.active_entries() {
                if !entry.cmds.is_empty() {
                    let (rgb, a) = entry.key;
                    painter.fill_path(&entry.cmds, Rgba::rgba(rgb, a));
                }
            }
        }

        if !self.debris.is_empty() {
            self.debris_fill_batches.reset();
            for bucket in &mut self.debris_stroke_buckets {
                bucket.clear();
            }
            for fragment in &self.debris {
                let alpha = opacity(fragment.alpha);
                if alpha == 0 {
                    continue;
                }
                let tier = if alpha <= 95 {
                    0
                } else if alpha <= 159 {
                    1
                } else if alpha <= 223 {
                    2
                } else {
                    3
                };
                let q_alpha = DEBRIS_ALPHAS[tier];
                let cx = fragment.position.x + origin.x;
                let cy = fragment.position.y + origin.y;
                let (sin, cos) = fragment.angle.to_radians().sin_cos();
                let pts = fragment.corners.map(|p| {
                    (
                        (cx + unit * (cos * p.x - sin * p.y)) as f32,
                        (cy + unit * (sin * p.x + cos * p.y)) as f32,
                    )
                });
                let rgb = TankColors::player_for_snapshot(fragment.owner, snapshot, laika)
                    .debris(fragment.track);

                let fill_cmds = self.debris_fill_batches.bucket_mut((rgb, q_alpha));
                fill_cmds.push(PathCmd::MoveTo(pts[0].0, pts[0].1));
                fill_cmds.push(PathCmd::LineTo(pts[1].0, pts[1].1));
                fill_cmds.push(PathCmd::LineTo(pts[2].0, pts[2].1));
                fill_cmds.push(PathCmd::LineTo(pts[3].0, pts[3].1));
                fill_cmds.push(PathCmd::Close);

                let stroke_cmds = &mut self.debris_stroke_buckets[tier];
                stroke_cmds.push(PathCmd::MoveTo(pts[0].0, pts[0].1));
                stroke_cmds.push(PathCmd::LineTo(pts[1].0, pts[1].1));
                stroke_cmds.push(PathCmd::LineTo(pts[2].0, pts[2].1));
                stroke_cmds.push(PathCmd::LineTo(pts[3].0, pts[3].1));
                stroke_cmds.push(PathCmd::Close);
            }

            for entry in self.debris_fill_batches.active_entries() {
                if !entry.cmds.is_empty() {
                    let (rgb, a) = entry.key;
                    painter.fill_path(&entry.cmds, Rgba::rgba(rgb, a));
                }
            }
            let debris_stroke = StrokeStyle::round((0.95 * unit).max(0.8) as f32);
            for (cmds, &a) in self.debris_stroke_buckets.iter().zip(&DEBRIS_ALPHAS) {
                if !cmds.is_empty() {
                    painter.stroke_path(cmds, Rgba::rgba(BLACK, a), debris_stroke);
                }
            }
        }

        for flash in &self.flashes {
            let Some(angle) = flash.muzzle_angle else {
                continue;
            };
            let progress = f64::from(flash.age) / f64::from(flash.lifetime.max(1));
            let radius = flash.radius * (1.0 + progress);
            let center = translated(flash.position, origin);
            let alpha = (255.0 * (1.0 - progress)) as u8;
            if alpha == 0 {
                continue;
            }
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
            .map(|(x, y)| {
                let pt = local(center, angle, radius, x, y);
                (pt.x as f32, pt.y as f32)
            });
            painter.fill_polygon(&points, Rgba::rgba(0xFFAE39, alpha));
            painter.fill_circle(
                center.x as f32,
                center.y as f32,
                (0.35 * radius) as f32,
                Rgba::rgba(WHITE, alpha),
            );
        }
    }

    pub fn draw_blast_flashes(&mut self, painter: &mut dyn Painter, origin: Point) {
        for i in 0..self.flashes.len() {
            if self.flashes[i].muzzle_angle.is_some() {
                continue;
            }
            let progress =
                f64::from(self.flashes[i].age) / f64::from(self.flashes[i].lifetime.max(1));
            let radius = (self.flashes[i].radius * (1.0 + progress)) as f32;
            let center = translated(self.flashes[i].position, origin);
            let alpha = (1.0 - progress as f32).clamp(0.0, 1.0);
            let sprite = self
                .blast_flash_sprite
                .get_or_insert_with(bake_blast_flash_sprite);
            sprite.draw(painter, center.x as f32, center.y as f32, radius, alpha);
        }
    }

    pub fn draw_aimers(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let mut cmds = Vec::new();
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
            cmds.clear();
            build_aimer_cmds(first_override, &mark.points, origin, unit, &mut rng, &mut cmds);
            if !cmds.is_empty() {
                painter.stroke_path(
                    &cmds,
                    Rgba::rgba(BLACK, 92),
                    StrokeStyle {
                        width: (2.7 * unit).max(2.3) as f32,
                        cap: LineCapStyle::Butt,
                        join: LineJoinStyle::Round,
                    },
                );
                let turret = TankColors::player_for_snapshot(mark.owner, snapshot, laika).turret;
                painter.stroke_path(
                    &cmds,
                    Rgba::rgb(turret),
                    StrokeStyle {
                        width: (1.75 * unit).max(1.5) as f32,
                        cap: LineCapStyle::Butt,
                        join: LineJoinStyle::Round,
                    },
                );
            }
        }
    }

    pub fn draw_lasers(
        &self,
        painter: &mut dyn Painter,
        snapshot: &RenderSnapshot,
        origin: Point,
        laika: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        let mut pts = Vec::new();
        for beam in snapshot.lasers() {
            if beam.points.len() < 2 {
                continue;
            }
            pts.clear();
            pts.extend(beam.points.iter().map(|&p| {
                let tp = translated(p, origin);
                (tp.x as f32, tp.y as f32)
            }));
            let turret = TankColors::player_for_snapshot(beam.owner, snapshot, laika).turret;
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgba(BLACK, 76),
                StrokeStyle::round((3.2 * unit).max(2.6) as f32),
            );
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgb(turret),
                StrokeStyle::round((2.2 * unit).max(1.8) as f32),
            );
        }
    }

    pub fn draw_shields(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        for &equipment in snapshot.equipment() {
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
            let center = snapshot
                .tanks()
                .iter()
                .find(|tank| tank.id == owner)
                .map_or(center, |tank| frame.tank_pose(owner, tank.pose).position);
            let center = translated(center, origin);
            let tint = TankColors::player_for_snapshot(owner, snapshot, laika).turret;
            let strength = if impacts_left == 0 { 0.62_f32 } else { 1.0_f32 };
            let scale_a = |v: u8| (f32::from(v) * strength).round() as u8;

            draw_shield_hex_grid(
                painter,
                center,
                radius,
                unit,
                tint,
                scale_a(34),
                scale_a(52),
                snapshot.tick(),
                &impacts,
            );

            let base_sprite = self
                .shield_base_sprites
                .entry(tint)
                .or_insert_with(|| bake_shield_base_sprite(tint));
            base_sprite.draw(
                painter,
                center.x as f32,
                center.y as f32,
                radius as f32,
                strength,
            );

            let phase_idx = (wave_phase % 30) as usize;
            let wave_sprite = self.shield_wave_sprites[phase_idx]
                .get_or_insert_with(|| bake_shield_wave_sprite(phase_idx as u8));
            wave_sprite.draw(
                painter,
                center.x as f32,
                center.y as f32,
                radius as f32,
                strength,
            );

            for impact in impacts
                .into_iter()
                .flatten()
                .filter(|impact| impact.age < 12)
            {
                let t = f64::from(impact.age) / 12.0;
                let angle = impact.offset.y.atan2(impact.offset.x);
                let wave_radius = radius * (0.80 - 0.26 * t);
                let light = (212.0 * (1.0 - t).powi(2)) as u8;
                if light == 0 {
                    continue;
                }
                let arc = arc_points(center, wave_radius, angle, 0.38 + 0.87 * t);
                painter.stroke_polyline(
                    &arc,
                    false,
                    Rgba::rgba(0xFFF1DE, light / 4),
                    StrokeStyle::round((radius * 0.12) as f32),
                );
                painter.stroke_polyline(
                    &arc,
                    false,
                    Rgba::rgba(WHITE, light / 2),
                    StrokeStyle::round((radius * 0.064) as f32),
                );
                painter.stroke_polyline(
                    &arc,
                    false,
                    Rgba::rgba(WHITE, light),
                    StrokeStyle::round((radius * 0.028) as f32),
                );
            }
        }
    }

    pub fn draw_toro_highlight(
        &mut self,
        painter: &mut dyn Painter,
        center: Point,
        angle_deg: f64,
        unit: f64,
        phase: ToroPhase,
    ) {
        let ToroPhase::Charging { ticks_left } = phase else {
            return;
        };
        let alpha = (48.0 + (f64::from(ticks_left) * 1.1).sin().abs() * 84.0) as f32 / 255.0;
        let glow = self
            .white_glow_sprite
            .get_or_insert_with(bake_white_glow_sprite);
        for side in [-1.0, 1.0] {
            let p = local(center, angle_deg, unit, side * 4.1, -12.2);
            glow.draw(painter, p.x as f32, p.y as f32, (1.6 * unit) as f32, alpha);
        }
    }

    pub fn draw_toro_trails(
        &self,
        painter: &mut dyn Painter,
        world_xf: crate::painter::Affine2d,
        snapshot: &RenderSnapshot,
        origin: Point,
        laika: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        for trail in snapshot.toro_trails().iter().rev() {
            let [a, b, c, d] = trail.corners;
            let side = delta(d, a);
            let angle = side.y.atan2(side.x).to_degrees();
            let center =
                translated(between(between(a, d, 0.5), between(b, c, 0.5), 0.5), origin);
            let center = local(center, angle, unit, 0.0, -3.125);
            let alpha = (108.0 - f64::from(trail.age) * 23.0).max(0.0) as u8;
            if alpha == 0 {
                continue;
            }
            let rgb = TankColors::player_for_snapshot(trail.owner, snapshot, laika).energy;
            for (back, front, side_sign) in [(a, b, -1.0), (d, c, 1.0)] {
                let back = translated(back, origin);
                let front = translated(front, origin);
                let p1 = local(front, angle, unit, 2.8 * side_sign, 0.0);
                let p2 = local(front, angle, unit, 0.0, -2.4);
                let shoulders = [
                    (back.x as f32, back.y as f32),
                    (p1.x as f32, p1.y as f32),
                    (p2.x as f32, p2.y as f32),
                ];
                painter.fill_polygon(&shoulders, Rgba::rgba(rgb, alpha));
                painter.stroke_line(
                    back.x as f32,
                    back.y as f32,
                    front.x as f32,
                    front.y as f32,
                    Rgba::rgba(WHITE, alpha),
                    StrokeStyle::round((0.82 * unit) as f32),
                );
            }
            draw_toro_horns_painter(painter, world_xf, center, angle, unit, alpha / 2);
        }
    }

    pub fn draw_death_rays(
        &mut self,
        painter: &mut dyn Painter,
        snapshot: &RenderSnapshot,
        origin: Point,
        laika: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        for ray in snapshot.death_rays() {
            let rgb = TankColors::player_for_snapshot(ray.owner, snapshot, laika).energy;
            let center = translated(ray.origin, origin);
            if ray.charge_radius > 0.0 {
                let charge_progress = (1.0
                    - f64::from(ray.warmup_left) / f64::from(DEATHRAYWARMUPTIME))
                .clamp(0.15, 1.0);
                let pulse = 1.0 - f64::from(ray.warmup_left % 4) / 4.0;
                let base_r = ray.charge_radius.max(3.5 * unit);
                let outer = (base_r * (1.45 + 0.45 * pulse)) as f32;
                let ring_r = (base_r * (1.1 + 0.85 * (1.0 - pulse))) as f32;
                let ring_alpha =
                    (((150.0 + 95.0 * charge_progress) * (1.0 - 0.35 * pulse)) / 255.0) as f32;
                let (core_orb, ring_orb) = self
                    .death_ray_orb_sprites
                    .entry(rgb)
                    .or_insert_with(|| bake_death_ray_orbs(rgb));
                core_orb.draw(painter, center.x as f32, center.y as f32, outer, 1.0);
                ring_orb.draw(
                    painter,
                    center.x as f32,
                    center.y as f32,
                    ring_r,
                    ring_alpha.clamp(0.0, 1.0),
                );

                if ray.warmup_left > 0 {
                    let mut charge_rng = SplitMix64::new(
                        effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(16) ^ 0xC4A8_9E11,
                    );
                    let spoke_count = 3 + (charge_progress * 4.0) as usize;
                    for _ in 0..spoke_count {
                        let a = charge_rng.rand_01() * std::f64::consts::TAU;
                        let reach = f64::from(outer) * (1.15 + 0.75 * charge_rng.rand_01());
                        let mid_a = a + (charge_rng.rand_01() - 0.5) * 0.55;
                        let mid_r = reach * 0.55;
                        let pts = [
                            (
                                (center.x + a.cos() * reach) as f32,
                                (center.y + a.sin() * reach) as f32,
                            ),
                            (
                                (center.x + mid_a.cos() * mid_r) as f32,
                                (center.y + mid_a.sin() * mid_r) as f32,
                            ),
                            (center.x as f32, center.y as f32),
                        ];
                        painter.stroke_polyline(
                            &pts,
                            false,
                            Rgba::rgba(rgb, 175),
                            StrokeStyle::round((1.35 * unit).max(1.1) as f32),
                        );
                        painter.stroke_polyline(
                            &pts,
                            false,
                            Rgba::rgba(WHITE, 220),
                            StrokeStyle::round((0.65 * unit).max(0.55) as f32),
                        );
                    }
                }
            }
            if ray.thickness <= 0.0 || ray.points.len() < 2 {
                continue;
            }
            let pts: Vec<(f32, f32)> = ray
                .points
                .iter()
                .map(|&p| {
                    let tp = translated(p, origin);
                    (tp.x as f32, tp.y as f32)
                })
                .collect();
            let width = ray.thickness * (1.0 + 0.14 * (f64::from(ray.active_left) * 1.7).sin());
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgba(rgb, 65),
                StrokeStyle::round((width + 2.8 * unit) as f32),
            );
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgba(0x252333, 222),
                StrokeStyle::round((width + 0.75 * unit) as f32),
            );
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgba(rgb, 235),
                StrokeStyle::round(width as f32),
            );
            // Pulsing bright inner plasma core + scrolling white energy pulses along the beam.
            let pulse_alpha = (185.0 + 60.0 * (f64::from(ray.active_left) * 0.9).cos().abs()) as u8;
            painter.stroke_polyline(
                &pts,
                false,
                Rgba::rgba(WHITE, pulse_alpha),
                StrokeStyle::round((width * 0.5) as f32),
            );

            if ray.active_left > 0 {
                let mut arc_rng = SplitMix64::new(
                    effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(24) ^ 0xD3A7_4A1C,
                );
                let mut wall_scratch = Vec::new();
                for pair in ray.points.windows(2) {
                    self.wall_grid.for_each_wall_in_segment(
                        snapshot,
                        pair[0],
                        pair[1],
                        &mut wall_scratch,
                        |wall| {
                            if let Some(hit) =
                                segment_intersection(pair[0], pair[1], wall.start(), wall.end())
                            {
                                if arc_rng.rand_01() <= 0.5 {
                                    let mut jagged = [(0.0f32, 0.0f32); 9];
                                    let mut cur = translated(hit, origin);
                                    jagged[0] = (cur.x as f32, cur.y as f32);
                                    for slot in jagged.iter_mut().skip(1) {
                                        cur = Point::new(
                                            cur.x + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                            cur.y + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                        );
                                        *slot = (cur.x as f32, cur.y as f32);
                                    }
                                    painter.stroke_polyline(
                                        &jagged,
                                        false,
                                        Rgba::rgba(rgb, 175),
                                        StrokeStyle::round((1.5 * unit).max(1.2) as f32),
                                    );
                                    painter.stroke_polyline(
                                        &jagged,
                                        false,
                                        Rgba::rgba(WHITE, 215),
                                        StrokeStyle::round((0.75 * unit).max(0.65) as f32),
                                    );
                                }
                            }
                        },
                    );
                }
            }
        }
    }

    pub fn draw_remote_waves(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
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
            let rgb = TankColors::player_for_snapshot(signal.owner, snapshot, laika).energy;
            let heading = delta(to, from);
            let angle = heading.y.atan2(heading.x);
            let cone_radius = magnitude(heading)
                .min(signal.diameter * 0.55)
                .max(12.0 * unit);
            let half_angle = std::f64::consts::FRAC_PI_4;

            for off in [0.0, 1.0 / 3.0, 2.0 / 3.0] {
                let p = (signal.phase + off) % 1.0;
                let band_r = cone_radius * (0.08 + 0.84 * p);
                let peak_alpha = (204.0 * (1.0 - p * 0.72)).round() as u8;
                if peak_alpha <= 4 {
                    continue;
                }
                let arc = arc_points(from, band_r, angle, half_angle);
                let band_w = (cone_radius * 0.085).max(1.8 * unit) as f32;
                painter.stroke_polyline(
                    &arc,
                    false,
                    Rgba::rgba(rgb, peak_alpha / 3),
                    StrokeStyle::round(band_w * 1.65),
                );
                painter.stroke_polyline(
                    &arc,
                    false,
                    Rgba::rgba(rgb, peak_alpha),
                    StrokeStyle::round(band_w * 0.72),
                );
            }
        }
    }

    pub fn draw_mine_warning(
        &self,
        painter: &mut dyn Painter,
        mine: &MineSnapshot,
        center: Point,
        unit: f64,
        rgb: u32,
    ) {
        let Some(left) = mine.detonation_left else {
            return;
        };
        let pulse = f64::from(MINEDETONATETIME - left.min(MINEDETONATETIME))
            / f64::from(MINEDETONATETIME);
        let alpha = (mine.opacity * (45.0 + 125.0 * pulse)).round() as u8;
        if alpha == 0 {
            return;
        }
        let outer_r = ((8.0 + 4.0 * pulse) * unit) as f32;
        painter.fill_circle(
            center.x as f32,
            center.y as f32,
            outer_r * 0.55,
            Rgba::rgba(rgb, alpha / 3),
        );
        painter.stroke_circle(
            center.x as f32,
            center.y as f32,
            outer_r * 0.84,
            Rgba::rgba(rgb, alpha),
            StrokeStyle::round((2.1 * unit).max(1.4) as f32),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_shield_hex_grid(
    painter: &mut dyn Painter,
    center: Point,
    radius: f64,
    unit: f64,
    tint: u32,
    fill_alpha: u8,
    stroke_alpha: u8,
    tick: u64,
    impacts: &[Option<tank_core::ShieldImpact>; 2],
) {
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
    let stroke = StrokeStyle::round((0.9 * unit).max(0.75) as f32);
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
            if shake <= 0.0 {
                continue;
            }
            let pts: [(f32, f32); 6] = std::array::from_fn(|k| {
                let a = f64::from(k as u32) / 6.0 * std::f64::consts::TAU;
                (
                    (hx + jx + a.sin() * half) as f32,
                    (hy + jy + a.cos() * half) as f32,
                )
            });
            let ripple = (shake / 5.0).clamp(0.0, 1.0);
            let fa = (f64::from(fill_alpha) * ripple).round() as u8;
            let sa = (f64::from(stroke_alpha) * ripple).round() as u8;
            painter.fill_polygon(&pts, Rgba::rgba(tint, fa));
            painter.stroke_polyline(&pts, true, Rgba::rgba(WHITE, sa), stroke);
        }
    }
}

pub fn effect_tick(snapshot: &RenderSnapshot) -> u64 {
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
    (percent * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8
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

fn translated(p: Point, origin: Point) -> Point {
    Point::new(p.x + origin.x, p.y + origin.y)
}

fn local(center: Point, angle: f64, scale: f64, x: f64, y: f64) -> Point {
    let (sin, cos) = angle.to_radians().sin_cos();
    Point::new(
        center.x + scale * (cos * x - sin * y),
        center.y + scale * (sin * x + cos * y),
    )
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

fn arc_points(center: Point, radius: f64, direction: f64, half_sweep: f64) -> [(f32, f32); 13] {
    std::array::from_fn(|index| {
        let angle = direction + half_sweep * (index as f64 / 6.0 - 1.0);
        (
            (center.x + radius * angle.cos()) as f32,
            (center.y + radius * angle.sin()) as f32,
        )
    })
}

pub fn build_aimer_cmds(
    first_override: Option<Point>,
    points: &[Point],
    origin: Point,
    unit: f64,
    rng: &mut impl GameRng,
    out: &mut Vec<PathCmd>,
) {
    if points.len() < 2 {
        return;
    }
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
                    return;
                }
                segments += 1;
                remaining = stride;
                lit = rng.rand_01() > 0.69 && run < 2;
                run = if lit { run + 1 } else { 0 };
                if lit {
                    let start = translated(between(p0, p1, covered / length), origin);
                    out.push(PathCmd::MoveTo(start.x as f32, start.y as f32));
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
                out.push(PathCmd::LineTo(end.x as f32, end.y as f32));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankInput};

    #[test]
    fn radial_cloud_and_shield_bakers_produce_straight_rgba_with_clean_transparent_borders() {
        let soft = bake_cloud_sprite(true, 0xFF5533);
        let hard = bake_cloud_sprite(false, 0x333333);
        assert_eq!((soft.bitmap.width, soft.bitmap.height), (64, 64));
        assert_eq!((hard.bitmap.width, hard.bitmap.height), (64, 64));
        // Corner pixel (0, 0) must be completely transparent.
        assert_eq!(&soft.bitmap.data[0..4], &[0, 0, 0, 0]);
        // Center pixel (32, 32) must have full straight RGB color and high alpha.
        let center_idx = (32 * 64 + 32) * 4;
        assert_eq!(soft.bitmap.data[center_idx], 0xFF);
        assert_eq!(soft.bitmap.data[center_idx + 1], 0x55);
        assert_eq!(soft.bitmap.data[center_idx + 2], 0x33);
        assert!(soft.bitmap.data[center_idx + 3] > 230);

        let shield = bake_shield_base_sprite(0x1A53FF);
        let wave = bake_shield_wave_sprite(15);
        assert_eq!((shield.bitmap.width, shield.bitmap.height), (96, 96));
        assert_eq!((wave.bitmap.width, wave.bitmap.height), (96, 96));
        assert_eq!(&shield.bitmap.data[0..4], &[0, 0, 0, 0]);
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
                0
            }
        }
        let points = [
            Point::new(10.0, 10.0),
            Point::new(85.0, 10.0),
            Point::new(85.0, 210.0),
        ];
        let mut rng = AllLit(0);
        let mut cmds = Vec::new();
        build_aimer_cmds(None, &points, Point::new(0.0, 0.0), 1.0, &mut rng, &mut cmds);
        assert_eq!(rng.0, 100);
        assert!(!cmds.is_empty());
    }

    #[test]
    fn tank_destruction_spawns_smoke_debris_and_screen_shake_then_clears_on_restart() {
        let passages: Vec<_> = (1..8)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(8, 1, &passages).unwrap();
        let spawns = [2u32, 3u32]
            .map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());
        let idle = TankInput::default();
        let fire = TankInput { fire: true, ..idle };
        battle.step(&[fire, idle]).unwrap();
        for _ in 0..25 {
            let snap = battle.snapshot();
            vfx.update(&snap);
            if !snap.tanks()[1].alive {
                break;
            }
            battle.step(&[idle, idle]).unwrap();
        }
        assert_eq!(vfx.debris_count(), TANK_FRAGMENTS);
        assert!(vfx.cloud_count() >= TANK_SMOKE_CLOUDS);
        assert_ne!(vfx.screen_offset(2.0), (0.0, 0.0));

        battle.restart_round().unwrap();
        vfx.update(&battle.snapshot());
        assert_eq!(vfx.cloud_count(), 0);
        assert_eq!(vfx.debris_count(), 0);
        assert_eq!(vfx.screen_offset(2.0), (0.0, 0.0));
    }

    #[test]
    fn batched_track_marks_clouds_and_particles_cap_draw_calls_and_alpha_switches() {
        use std::collections::HashSet;
        use crate::painter::{Affine2d, GradientStop, LayerKey, TextStyle};

        #[derive(Default)]
        struct BatchSpyPainter {
            sprites: HashSet<SpriteId>,
            fill_path_calls: usize,
            stroke_path_calls: usize,
            fill_polygon_calls: usize,
            stroke_line_calls: usize,
            alpha_switches: usize,
            last_alpha: Option<u32>,
        }

        impl BatchSpyPainter {
            fn clear_counters(&mut self) {
                self.fill_path_calls = 0;
                self.stroke_path_calls = 0;
                self.fill_polygon_calls = 0;
                self.stroke_line_calls = 0;
                self.alpha_switches = 0;
                self.last_alpha = None;
            }
        }

        impl Painter for BatchSpyPainter {
            fn size_px(&self) -> (u32, u32) {
                (1384, 960)
            }
            fn clear(&mut self, _color: Rgba) {}
            fn save(&mut self) {}
            fn restore(&mut self) {}
            fn set_transform(&mut self, _xf: Affine2d) {}
            fn clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
            fn fill_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _color: Rgba) {}
            fn stroke_rect(
                &mut self,
                _x: f32,
                _y: f32,
                _w: f32,
                _h: f32,
                _color: Rgba,
                _stroke: StrokeStyle,
            ) {
            }
            fn fill_rounded_rect(
                &mut self,
                _x: f32,
                _y: f32,
                _w: f32,
                _h: f32,
                _radius: f32,
                _color: Rgba,
            ) {
            }
            fn stroke_rounded_rect(
                &mut self,
                _x: f32,
                _y: f32,
                _w: f32,
                _h: f32,
                _radius: f32,
                _color: Rgba,
                _stroke: StrokeStyle,
            ) {
            }
            fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _color: Rgba) {}
            fn fill_circle_linear_gradient(
                &mut self,
                _cx: f32,
                _cy: f32,
                _r: f32,
                _x0: f32,
                _y0: f32,
                _x1: f32,
                _y1: f32,
                _stops: &[GradientStop],
            ) {
            }
            fn stroke_circle(
                &mut self,
                _cx: f32,
                _cy: f32,
                _r: f32,
                _color: Rgba,
                _stroke: StrokeStyle,
            ) {
            }
            fn stroke_line(
                &mut self,
                _x0: f32,
                _y0: f32,
                _x1: f32,
                _y1: f32,
                _color: Rgba,
                _stroke: StrokeStyle,
            ) {
                self.stroke_line_calls += 1;
            }
            fn stroke_polyline(
                &mut self,
                _points: &[(f32, f32)],
                _closed: bool,
                _color: Rgba,
                _stroke: StrokeStyle,
            ) {
            }
            fn fill_polygon(&mut self, _points: &[(f32, f32)], _color: Rgba) {
                self.fill_polygon_calls += 1;
            }
            fn fill_path(&mut self, _cmds: &[PathCmd], _color: Rgba) {
                self.fill_path_calls += 1;
            }
            fn stroke_path(&mut self, _cmds: &[PathCmd], _color: Rgba, _stroke: StrokeStyle) {
                self.stroke_path_calls += 1;
            }
            fn register_sprite(&mut self, id: SpriteId, _bitmap: &BitmapRgba) {
                self.sprites.insert(id);
            }
            fn has_sprite(&self, id: SpriteId) -> bool {
                self.sprites.contains(&id)
            }
            fn draw_sprite(
                &mut self,
                _id: SpriteId,
                _dst_x: f32,
                _dst_y: f32,
                _dst_w: f32,
                _dst_h: f32,
                alpha: f32,
            ) {
                let bits = alpha.to_bits();
                if self.last_alpha != Some(bits) {
                    self.last_alpha = Some(bits);
                    self.alpha_switches += 1;
                }
            }
            fn draw_cached_layer(
                &mut self,
                _key: LayerKey,
                _dst_x: f32,
                _dst_y: f32,
                _build: &mut dyn FnMut(&mut dyn Painter),
            ) {
            }
            fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
                text.len() as f32 * size_px
            }
            fn draw_text(&mut self, _text: &str, _x: f32, _y: f32, _style: TextStyle) {}
        }

        let passages: Vec<_> = (1..6)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(6, 1, &passages).unwrap();
        let spawns = [0u32, 5u32]
            .map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());

        let drive = TankInput {
            forward: true,
            ..TankInput::default()
        };
        for _ in 0..24 {
            battle.step(&[drive, drive]).unwrap();
            vfx.update(&battle.snapshot());
        }
        let snap = battle.snapshot();
        let unit = snap.scale() / 50.0;
        vfx.notify_tank_destroyed(0, snap.tanks()[0].pose.position, unit);
        vfx.scatter(snap.tanks()[0].pose.position, 0, unit, 80);
        assert!(vfx.track_mark_count() >= 16);
        assert!(vfx.cloud_count() >= 20);
        assert!(vfx.spark_count() >= 80);
        assert!(vfx.debris_count() >= 8);

        let mut spy = BatchSpyPainter::default();
        let origin = Point::new(12.0, 18.0);
        vfx.draw_track_marks(&mut spy, origin);
        assert_eq!(spy.fill_polygon_calls, 0);
        assert!((1..=6).contains(&spy.fill_path_calls));
        let cached_key = vfx.track_cache_key;
        assert!(cached_key.is_some());

        // Second 120Hz interpolated frame with same snapshot & origin reuses cached track paths.
        spy.clear_counters();
        vfx.draw_track_marks(&mut spy, origin);
        assert_eq!(vfx.track_cache_key, cached_key);
        assert!((1..=6).contains(&spy.fill_path_calls));

        // Cloud layer batches all clouds into at most 20 opacity transitions.
        spy.clear_counters();
        vfx.draw_clouds(&mut spy, origin, false, &snap, false);
        assert!((1..=20).contains(&spy.alpha_switches));

        // Particles batch spark tails, spark diamonds, and debris without per-particle polygons/lines.
        spy.clear_counters();
        vfx.draw_particles(&mut spy, origin, unit, false, &snap);
        assert_eq!(spy.fill_polygon_calls, 0);
        assert_eq!(spy.stroke_line_calls, 0);
        assert!((1..=24).contains(&spy.fill_path_calls));
        assert!((1..=16).contains(&spy.stroke_path_calls));
    }
}
