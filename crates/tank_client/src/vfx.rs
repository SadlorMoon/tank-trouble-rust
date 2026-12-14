//! Pure-Rust 4399 v4.0 visual effects system over [`Painter`], aligned directly against
//! native Adobe Flash Player 32 runtime captures and SWF timelines/scripts.
//!
//! Covers:
//! - 4-layer stage depth split (`mazebg` below maze walls vs `game` above maze walls, plus
//!   `BelowTanks` vs `AboveTanks` `swapDepths` ordering).
//! - Crisp `4x4`-supersampled flat-color circular disc clouds (`lineStyle(d, rgb, lineAlpha); moveTo(0,0); lineTo(0,1)`)
//!   with multiplicative `lineAlpha * (mc._alpha / 100)` decay (`mc._alpha: 100 -> 0`),
//!   batched into 64 opacity tiers with 120 Hz sub-tick `(prev, curr)` interpolation.
//! - Wall-contact-only tank skid smoke & `0x4D4D4D` stone-chip rubble (`gameTank.as:241-330`).
//! - Authentic `deathRay.as` dual counter-flowing 10-stop linear-gradient plasma beam (`owner_rot ± 90°`),
//!   1-tick 8-segment solid `turretColor` wall-pierce electric arcs (including outer termination wall),
//!   and `0x4D4D4D` stone chips on unclipped `mazebg`.
//! - Authentic Flash 32 `B9` Shield (`shield.as` `35 * unit` radius bubble with impact-point radial
//!   cutout + central white pulse wave + 50 `baseColor` round impact dots; uncalled dead-code
//!   `shieldGraphic.init()` hex grid omitted).
//! - Authentic El Toro (`elToro.as` 5-tick grey charging snort, solid `baseColor` ribbon quad trails
//!   with 120 Hz fade interpolation, wall-crash uncapped screen shake, and 10 `baseColor` deflection dots).
//! - Authentic Homing & RC missile launch/flight smoke (`target.baseColor` lock smoke), rear-antenna
//!   `90°` 11-stop radial-gradient `rCSignal` radar cone with 10-tick collapse fade-out, stochastic
//!   30%-lit `Aimer`, and 120 Hz arc-length-interpolated bouncing `Laser` beams.
//! - Authentic `destroyTank` (`10` dark smoke discs + `8` `1px`-outlined `mazebg` polygon fragments
//!   trailing `3 * unit` top-layer smoke), Frag/Mine detonation smoke, Crate/Mine landing floor dust,
//!   and Bullet/Gatling/Missile timeout `poof` smoke.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use tank_core::battle::{FROZEN_TICKS, RESET_TICKS};
use tank_core::equipment::ELTOROCHARGETIME;
use tank_core::special::{DEATHRAYWARMUPTIME, FRAGFRAGMENTS, MINEFRAGMENTS};
use tank_core::{
    DeathRaySnapshot, EquipmentSnapshot, GameRng, LaserSnapshot, Point, ProjectileKind,
    RenderSnapshot, RoundPhase, ShieldImpact, SplitMix64, TankPose, ToroPhase, WallSegment,
    WeaponKind,
};

use crate::interpolate::RenderFrame;
use crate::painter::{
    BitmapRgba, GradientStop, Painter, PathCmd, Rgba, SpriteId, StrokeStyle,
};
use crate::render::TankColors;

const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;
const DUST: u32 = 0xAAAAAA;
const WALL_CHIP_RGB: u32 = 0x4D4D4D;
const GRAY_STEP: u32 = 0x111111;

const TANK_SMOKE_CLOUDS: usize = 10;
const TANK_FRAGMENTS: usize = 8;
const FRAG_SMOKE_CLOUDS: usize = 10;
const BULLET_POOF_CLOUDS: usize = 20;
const GATLING_POOF_CLOUDS: usize = 10;
const CRATE_DUST_CLOUDS: usize = 20;
const MISSILE_SMOKE_CLOUDS: usize = 5;
const TORO_SNORTS: usize = 15;
const TORO_SNORT_TICKS: u32 = 5;
const AIMER_SEGMENTS: usize = 100;

const MAX_CLOUDS: usize = 960;
const MAX_DEBRIS: usize = 64;
const MAX_DOTS: usize = 320;
const MAX_LEGACY_WALL_CHIPS: usize = 160;
const MAX_LEGACY_FLASHES: usize = 48;

/// Selectable Death Ray rendering style (`T6.10`):
/// - [`DeathRayRenderStyle::T69FlashCode`] (default, user-confirmed Right-side original Flash SWF style):
///   drawn on `mazebg` below maze walls, `owner_rot ± 90°` counter-scrolling linear gradients,
///   single-frame jagged wall-intersection bolts, and `#4D4D4D` rubble dots.
/// - [`DeathRayRenderStyle::Desktop2af1767`]: legacy `main@2af1767` desktop look (kept for A/B
///   comparison on the `?vfx=1` showcase).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeathRayRenderStyle {
    Desktop2af1767,
    #[default]
    T69FlashCode,
}

const DISC_TEX_SIZE: u32 = 64;
const DISC_TEX_HALF: f32 = 32.0;
const DISC_TEX_RADIUS: f32 = 30.0;
const CLOUD_ALPHA_BUCKET_COUNT: usize = 64;
const DEBRIS_ALPHA_BUCKET_COUNT: usize = 16;

/// Explicit Flash stage depth bucket for circular disc clouds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudLayer {
    /// `_root.game.mazebg` — below `0x4D4D4D` maze walls (crate/mine landing dust, wall-skid dust).
    MazeBg,
    /// `_root.game` with `owner.swapDepths(s)` — above maze walls, below alive tanks (`elToro` snort).
    BelowTanks,
    /// `_root.game` top depth — above maze walls and alive tanks (explosion, debris, missile, poof smoke).
    AboveTanks,
}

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
struct CachedDiscSprite {
    id: SpriteId,
    bitmap: BitmapRgba,
    pad_ratio: f32,
}

/// Pre-bakes a `4x4`-supersampled crisp flat-color circular disc (`64x64` straight RGBA8),
/// matching Flash `lineStyle(diameter, rgb, alpha); moveTo(0, 0); lineTo(0, 1);`.
fn bake_disc_sprite(rgb: u32) -> CachedDiscSprite {
    let r_u8 = ((rgb >> 16) & 0xFF) as u8;
    let g_u8 = ((rgb >> 8) & 0xFF) as u8;
    let b_u8 = (rgb & 0xFF) as u8;
    let r2 = DISC_TEX_RADIUS * DISC_TEX_RADIUS;
    let inner_safe = (DISC_TEX_RADIUS - 0.85) * (DISC_TEX_RADIUS - 0.85);
    let outer_safe = (DISC_TEX_RADIUS + 0.85) * (DISC_TEX_RADIUS + 0.85);

    let mut data = vec![0u8; (DISC_TEX_SIZE as usize) * (DISC_TEX_SIZE as usize) * 4];
    for py in 0..DISC_TEX_SIZE {
        let cy = py as f32 + 0.5 - DISC_TEX_HALF;
        for px in 0..DISC_TEX_SIZE {
            let cx = px as f32 + 0.5 - DISC_TEX_HALF;
            let center_d2 = cx * cx + cy * cy;
            if center_d2 >= outer_safe {
                continue;
            }
            let alpha = if center_d2 <= inner_safe {
                255u8
            } else {
                let mut inside = 0u32;
                for sy in 0..4u32 {
                    let dy = py as f32 + (sy as f32 + 0.5) * 0.25 - DISC_TEX_HALF;
                    let dy2 = dy * dy;
                    for sx in 0..4u32 {
                        let dx = px as f32 + (sx as f32 + 0.5) * 0.25 - DISC_TEX_HALF;
                        if dx * dx + dy2 <= r2 {
                            inside += 1;
                        }
                    }
                }
                ((inside * 255 + 8) / 16) as u8
            };
            if alpha > 0 {
                let idx = ((py * DISC_TEX_SIZE + px) as usize) * 4;
                data[idx] = r_u8;
                data[idx + 1] = g_u8;
                data[idx + 2] = b_u8;
                data[idx + 3] = alpha;
            }
        }
    }
    let bitmap = BitmapRgba::new(DISC_TEX_SIZE, DISC_TEX_SIZE, data)
        .expect("non-empty baked crisp disc bitmap");
    CachedDiscSprite {
        id: next_vfx_sprite_id(),
        bitmap,
        pad_ratio: DISC_TEX_HALF / DISC_TEX_RADIUS,
    }
}

#[derive(Clone, Copy, Debug)]
struct CloudStyle {
    diameter: f64,
    growth: f64,
    damping: f64,
    fade: (f64, f64),
    layer: CloudLayer,
    wall_damp: bool,
}

// `frame_53.as:826-858` `destroyTank`: 15*u, +2%/tick, damping 0.93, fade 3 - rand*2
const TANK_EXPLOSION_SMOKE: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.02,
    damping: 0.93,
    fade: (3.0, 2.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: false,
};

// `fragbomb.as:44-70` & `mine.as:44-70`: 15*u, +2%/tick, damping 0.93, fade 3 - rand*2
const FRAG_SMOKE: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.02,
    damping: 0.93,
    fade: (3.0, 2.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: false,
};

// `bullet.as:136-175`, `homingbullet.as:287-325`, `rCMissile.as:194-232`: 5*u, +2%/tick, damping 0.93, fade 15 - rand*2, wall x0.25
const POOF_SMOKE: CloudStyle = CloudStyle {
    diameter: 5.0,
    growth: 0.02,
    damping: 0.93,
    fade: (15.0, 2.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: true,
};

// `gatlingBullet.as:126-165`: 2*u, +2%/tick, damping 0.93, fade 15 - rand*2, wall x0.25
const GATLING_POOF_SMOKE: CloudStyle = CloudStyle {
    diameter: 2.0,
    ..POOF_SMOKE
};

// `crate.as:49-78`, `mine.as:149-177`, `gameTank.as:292-326`: 10*u, 0xAAAAAA, +2%/tick, damping 0.85, fade 4 - rand*2 on `mazebg`
const LANDING_DUST: CloudStyle = CloudStyle {
    diameter: 10.0,
    growth: 0.02,
    damping: 0.85,
    fade: (4.0, 2.0),
    layer: CloudLayer::MazeBg,
    wall_damp: false,
};

// `frame_53.as:911-933`: debris smoke trail on `_root.game`, 3*u, lineAlpha 30, +2%/tick, damping 0.90, fade 3 - rand*3
const DEBRIS_SMOKE: CloudStyle = CloudStyle {
    diameter: 3.0,
    growth: 0.02,
    damping: 0.90,
    fade: (3.0, 3.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: false,
};

// `homingbullet.as:213-250` & `rCMissile.as:126-163`: 4*u, alpha 20, +2%/tick, damping 0.95, fade 4 - rand*4
const MISSILE_FLIGHT_SMOKE: CloudStyle = CloudStyle {
    diameter: 4.0,
    growth: 0.02,
    damping: 0.95,
    fade: (4.0, 4.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: false,
};

// `frame_53.as:1326-1355` & `1436-1465`: 8*u, alpha 40, +2%/tick, damping 0.90, fade 4 - rand*3
const MISSILE_LAUNCH_SMOKE: CloudStyle = CloudStyle {
    diameter: 8.0,
    growth: 0.02,
    damping: 0.90,
    fade: (4.0, 3.0),
    layer: CloudLayer::AboveTanks,
    wall_damp: false,
};

// `elToro.as:33-77`: 4*u, alpha 20, +5%/tick, damping 0.85, fade 10 - rand*10, below owner tank (`swapDepths`)
const TORO_SNORT_SMOKE: CloudStyle = CloudStyle {
    diameter: 4.0,
    growth: 0.05,
    damping: 0.85,
    fade: (10.0, 10.0),
    layer: CloudLayer::BelowTanks,
    wall_damp: false,
};

// Legacy `main@2af1767` crate spawn rainbow puff (`NUMBEROFPUFFCLOUDS = 0` in authentic 4399).
const LEGACY_CRATE_PUFF: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.02,
    damping: 0.85,
    fade: (8.0, 5.0),
    layer: CloudLayer::MazeBg,
    wall_damp: false,
};

// Legacy `main@2af1767` fake blue El Toro exhaust (`0x7898B5`).
const LEGACY_TORO_EXHAUST: CloudStyle = CloudStyle {
    diameter: 7.0,
    growth: 0.05,
    damping: 0.83,
    fade: (8.2, 1.4),
    layer: CloudLayer::BelowTanks,
    wall_damp: false,
};

#[derive(Clone, Debug)]
struct Cloud {
    prev_position: Point,
    position: Point,
    velocity: Point,
    rgb: u32,
    /// When `Some(tank_id)`, resolves to locked target's `baseColor` (`TankColors.body`) per `homingbullet.as:35`.
    target_body_owner: Option<usize>,
    /// Flash `lineStyle(..., alpha)` stroke opacity (`0..=100`), multiplied with `mc_alpha / 100.0`.
    stroke_alpha: f64,
    /// Flash `MovieClip._alpha` (`100.0 -> 0.0`), decremented each tick by `style.fade`.
    prev_mc_alpha: f64,
    mc_alpha: f64,
    prev_radius: f64,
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
        if self.mc_alpha <= 0.0 {
            return false;
        }
        self.prev_position = self.position;
        self.prev_radius = self.radius;
        self.prev_mc_alpha = self.mc_alpha;

        self.radius += self.growth;
        self.mc_alpha =
            (self.mc_alpha - (self.style.fade.0 - rng.rand_01() * self.style.fade.1)).max(0.0);
        self.velocity = scaled(self.velocity, self.style.damping);
        self.position = translated(self.position, self.velocity);
        if self.style.wall_damp && grid.hit_wall(snapshot, self.position) {
            self.velocity = scaled(self.velocity, 0.25);
        }
        self.mc_alpha > 0.0 || self.prev_mc_alpha > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
enum DotColor {
    Fixed(u32),
    OwnerBody(usize),
}

#[derive(Clone, Copy, Debug)]
enum DotFadeRule {
    /// Holds initial alpha for `hold_ticks`, then subtracts `fade_per_tick` each tick (`deathRay.as`, `shieldGraphic.as`, `elToro.as`).
    HoldThenLinear {
        hold_left: i32,
        fade_per_tick: f64,
    },
    /// Fades by `15 - rand * 10` once `|vx| < 0.5*u && |vy| < 0.5*u`, stopping on wall hit (`gameTank.as:266-280`).
    WallSkidRubble,
}

/// Crisp round Flash dot particle (`p.lineStyle(d, color); p.moveTo(0,0); p.lineTo(1,0);`).
#[derive(Clone, Debug)]
struct DotParticle {
    prev_position: Point,
    position: Point,
    velocity: Point,
    radius: f64,
    damping: f64,
    color: DotColor,
    ground: bool,
    t69_death_ray_only: bool,
    prev_alpha: f64,
    alpha: f64,
    rule: DotFadeRule,
}

impl DotParticle {
    fn tick(
        &mut self,
        snapshot: &RenderSnapshot,
        grid: &VfxWallGrid,
        _unit: f64,
        rng: &mut SplitMix64,
    ) -> bool {
        if self.alpha <= 0.0 {
            return false;
        }
        self.prev_position = self.position;
        self.prev_alpha = self.alpha;

        match &mut self.rule {
            DotFadeRule::HoldThenLinear {
                hold_left,
                fade_per_tick,
            } => {
                self.position = translated(self.position, self.velocity);
                self.velocity = scaled(self.velocity, self.damping);
                *hold_left -= 1;
                if *hold_left <= 0 {
                    self.alpha = (self.alpha - *fade_per_tick).max(0.0);
                }
            }
            DotFadeRule::WallSkidRubble => {
                // `gameTank.as:266`: unscaled 0.5 stage-pixel velocity threshold before fade-out.
                if self.velocity.x.abs() < 0.5 && self.velocity.y.abs() < 0.5 {
                    self.alpha = (self.alpha - (15.0 - rng.rand_01() * 10.0)).max(0.0);
                }
                self.velocity = scaled(self.velocity, self.damping);
                self.position = translated(self.position, self.velocity);
                if grid.hit_wall(snapshot, self.position) {
                    self.velocity = Point::new(0.0, 0.0);
                }
            }
        }
        self.alpha > 0.0 || self.prev_alpha > 0.0
    }
}

/// Exact `main@2af1767` `SparkColor::WallChip` (`0x4D4D4D` diamond chip with butt-capped motion streak).
#[derive(Clone, Copy, Debug)]
struct LegacyWallChip {
    prev_position: Point,
    position: Point,
    velocity: Point,
    radius: f64,
    age: u8,
    lifetime: u8,
}

impl LegacyWallChip {
    fn tick(&mut self) -> bool {
        self.prev_position = self.position;
        self.age = self.age.saturating_add(1);
        self.position = translated(self.position, self.velocity);
        self.velocity = scaled(self.velocity, 0.89);
        self.age < self.lifetime
    }
}

/// Legacy `main@2af1767` orange muzzle flash star (`muzzle_angle.is_some()`) & blast fireball (`None`),
/// retained strictly for `Desktop2af1767` A/B comparison on the `?vfx=1` showcase.
#[derive(Clone, Copy, Debug)]
struct LegacyFlash {
    muzzle_angle: Option<f64>,
    position: Point,
    radius: f64,
    age: u8,
    lifetime: u8,
}

impl LegacyFlash {
    fn tick(&mut self) -> bool {
        self.age = self.age.saturating_add(1);
        self.age < self.lifetime
    }
}

/// Rotating 4-corner tank fragment on `mazebg` (`frame_53.as:860-965`).
#[derive(Clone, Debug)]
struct Debris {
    owner: usize,
    track: bool,
    corners: [Point; 4],
    prev_position: Point,
    position: Point,
    velocity: Point,
    prev_angle: f64,
    angle: f64,
    spin: f64,
    spawn_counter: u32,
    prev_alpha: f64,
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
        let position = Point::new(
            center.x + velocity.x * f64::from(2 + rng.rand_int(5)),
            center.y + velocity.y * f64::from(2 + rng.rand_int(5)),
        );
        let angle = f64::from(rng.rand_int(360));
        Self {
            owner,
            track: rng.rand_01() > 0.4,
            corners,
            prev_position: between(center, position, 0.5),
            position,
            velocity,
            prev_angle: angle,
            angle,
            spin: signed(rng) * 60.0,
            spawn_counter: 0,
            prev_alpha: 100.0,
            alpha: 100.0,
            active: true,
        }
    }

    fn tick(&mut self, snapshot: &RenderSnapshot, grid: &VfxWallGrid, unit: f64) -> bool {
        if self.alpha <= 0.0 {
            return false;
        }
        self.prev_position = self.position;
        self.prev_angle = self.angle;
        self.prev_alpha = self.alpha;
        self.spawn_counter = self.spawn_counter.wrapping_add(1);

        if self.active {
            let next = translated(self.position, self.velocity);
            let next_angle = self.angle + self.spin * 0.97;
            let travel = self.velocity.x.hypot(self.velocity.y) / unit.max(1e-6);
            let spin_travel = self.spin.to_radians().abs() * 7.0;
            let steps = (2.0 * (travel + spin_travel)).ceil().max(1.0) as u32;
            for step in 1..=steps {
                let fraction = f64::from(step) / f64::from(steps);
                let pos = between(self.position, next, fraction);
                let ang = self.angle + (next_angle - self.angle) * fraction;
                if self.corners.iter().any(|point| {
                    grid.hit_wall(snapshot, local(pos, ang, unit, point.x, point.y))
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
        // `frame_53.as:951`: fades -5/tick once stopped on wall or `|vx| < 0.5*u && |vy| < 0.5*u`.
        if !self.active
            || (self.velocity.x.abs() < 0.5 * unit && self.velocity.y.abs() < 0.5 * unit)
        {
            self.alpha = (self.alpha - 5.0).max(0.0);
        }
        self.alpha > 0.0 || self.prev_alpha > 0.0
    }
}

#[derive(Clone, Debug)]
struct DeathRayArc {
    points: [Point; 9],
    width: f64,
}

#[derive(Clone, Debug)]
struct DeathRayVisualState {
    owner: usize,
    origin: Point,
    owner_angle_deg: f64,
    points: Vec<Point>,
    /// Monotonic tick counter tracking the exact `-5` fraction scroll of `deathRay.as:329-346`.
    scroll_ticks: u32,
    prev_thickness: f64,
    curr_thickness: f64,
    dying_fade_out: bool,
    arcs: Vec<DeathRayArc>,
}

impl DeathRayVisualState {
    fn new(ray: &DeathRaySnapshot, owner_angle_deg: f64) -> Self {
        Self {
            owner: ray.owner,
            origin: ray.origin,
            owner_angle_deg,
            points: ray.points.clone(),
            scroll_ticks: 1,
            prev_thickness: ray.thickness,
            curr_thickness: ray.thickness,
            dying_fade_out: false,
            arcs: Vec::new(),
        }
    }

    /// Evaluates the exact 10-stop alternating `White <-> ownerColor` fractions at continuous
    /// sub-tick time (`scroll_ticks - 1 + sub_alpha`), matching `deathRay.as:88-91, 329-346`.
    fn build_stops(&self, sub_alpha: f32, owner_rgb: u32, out: &mut [GradientStop; 10]) {
        // After `k >= 1` ticks in `deathRay.as`:
        // Tick 1 shifts `0` out, pushes `250`, and subtracts `5` -> `[20, 45, ..., 245]` starting with `ownerColor`.
        // Every 5 ticks (`k = 1..5`, `6..10`, ...), `fractions[0]` runs `20 -> 15 -> 10 -> 5 -> 0` and toggles lead color!
        let continuous = (self.scroll_ticks.saturating_sub(1) as f32) + sub_alpha.clamp(0.0, 1.0);
        let cycle = (continuous / 5.0).floor() as u32;
        let rem_ticks = continuous - (cycle as f32) * 5.0; // in [0.0, 5.0]
        let base_first = 20.0 - 5.0 * rem_ticks; // 20.0 -> -5.0 (clamped in [0, 255]; visible arena sits inside 35..220!)
        let lead_is_owner = cycle.is_multiple_of(2);
        let owner_c = Rgba::rgb(owner_rgb);
        for (i, slot) in out.iter_mut().enumerate() {
            let frac = (base_first + (i as f32) * 25.0).clamp(0.0, 255.0) / 255.0;
            let is_owner = if i.is_multiple_of(2) {
                lead_is_owner
            } else {
                !lead_is_owner
            };
            *slot = GradientStop {
                offset: frac,
                color: if is_owner { owner_c } else { Rgba::WHITE },
            };
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ShieldPeelLayer {
    impact_offset: Option<Point>,
    prev_fractions: [f32; 5],
    fractions: [f32; 5],
}

impl Default for ShieldPeelLayer {
    fn default() -> Self {
        let init = [0.0, 1.0, 2.0, 3.0, 250.0];
        Self {
            impact_offset: None,
            prev_fractions: init,
            fractions: init,
        }
    }
}

/// Authentic Flash 32 `B9` Shield (`shield.as:30-98`): `35 * unit` radius bubble with
/// impact-point radial cutout + central white pulse ring (no dead-code hex grid).
#[derive(Clone, Debug)]
struct ShieldDomeState {
    owner: usize,
    center: Point,
    prev_radius: f64,
    curr_radius: f64,
    dying_fade_out: bool,
    seen_impacts: usize,
    layers: [ShieldPeelLayer; 2],
    prev_wave_fractions: [f32; 5],
    wave_fractions: [f32; 5],
    prev_wave_alpha: f32,
    wave_alpha: f32,
}

impl ShieldDomeState {
    fn new(owner: usize, center: Point, radius: f64) -> Self {
        let init = [0.0, 1.0, 2.0, 3.0, 250.0];
        Self {
            owner,
            center,
            prev_radius: 0.0,
            curr_radius: radius,
            dying_fade_out: false,
            seen_impacts: 0,
            layers: [ShieldPeelLayer::default(), ShieldPeelLayer::default()],
            prev_wave_fractions: init,
            wave_fractions: init,
            prev_wave_alpha: 80.0,
            wave_alpha: 80.0,
        }
    }

    fn step(
        &mut self,
        center: Point,
        radius: f64,
        impacts_left: usize,
        impacts: &[Option<ShieldImpact>; 2],
    ) {
        self.center = center;
        self.prev_radius = self.curr_radius;
        self.curr_radius = radius;

        for (k, slot) in self.layers.iter_mut().enumerate() {
            slot.prev_fractions = slot.fractions;
            if slot.impact_offset.is_none() {
                if let Some(hit) = impacts[k] {
                    slot.impact_offset = Some(hit.offset);
                }
            }
            if slot.impact_offset.is_some() && slot.fractions[1] <= 140.0 {
                slot.fractions[3] += 15.0;
                if slot.fractions[3] > 18.0 {
                    slot.fractions[2] += 15.0;
                }
                if slot.fractions[2] > 17.0 {
                    slot.fractions[1] += 15.0;
                }
            }
        }

        self.prev_wave_fractions = self.wave_fractions;
        self.prev_wave_alpha = self.wave_alpha;
        self.wave_fractions[3] += 2.0;
        if self.wave_fractions[3] > 15.0 {
            self.wave_fractions[2] += 2.0;
        }
        if self.wave_fractions[2] > 15.0 {
            self.wave_fractions[1] += 2.0;
        }
        if self.wave_fractions[1] > 60.0 {
            self.wave_fractions = [0.0, 1.0, 2.0, 3.0, 250.0];
            self.prev_wave_fractions = self.wave_fractions;
        }
        if impacts_left == 0 {
            self.wave_alpha = (self.wave_alpha - 10.0).max(0.0);
        }
    }
}

/// Rear-antenna `90°` 11-stop radial-gradient radar cone (`rCSignal.as:35-162`).
#[derive(Clone, Debug)]
struct RcSignalVisualState {
    owner: usize,
    last_tank_center: Point,
    last_antenna_pos: Point,
    last_target_pos: Point,
    active_this_tick: bool,
    prev_angle_size: f64,
    angle_size: f64,
    prev_master_alpha: f32,
    master_alpha: f32,
    prev_fractions: [f32; 11],
    fractions: [f32; 11],
    prev_alphas: [f32; 11],
    alphas: [f32; 11],
}

impl RcSignalVisualState {
    fn new(owner: usize, tank_center: Point, antenna_pos: Point, target_pos: Point) -> Self {
        let init_f = [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 250.0];
        let init_a = [0.0, 0.0, 80.0, 0.0, 0.0, 80.0, 0.0, 0.0, 80.0, 0.0, 0.0];
        let mut s = Self {
            owner,
            last_tank_center: tank_center,
            last_antenna_pos: antenna_pos,
            last_target_pos: target_pos,
            active_this_tick: true,
            prev_angle_size: std::f64::consts::FRAC_PI_2,
            angle_size: std::f64::consts::FRAC_PI_2,
            prev_master_alpha: 100.0,
            master_alpha: 100.0,
            prev_fractions: init_f,
            fractions: init_f,
            prev_alphas: init_a,
            alphas: init_a,
        };
        s.step_wave(true);
        s.prev_fractions = s.fractions;
        s.prev_alphas = s.alphas;
        s
    }

    fn step_wave(&mut self, active: bool) -> bool {
        if self.master_alpha <= 0.0 {
            return false;
        }
        self.active_this_tick = active;
        self.prev_angle_size = self.angle_size;
        self.prev_master_alpha = self.master_alpha;
        self.prev_fractions = self.fractions;
        self.prev_alphas = self.alphas;

        if !active {
            self.angle_size = (self.angle_size - 0.1).max(0.05);
            self.master_alpha = (self.master_alpha - 10.0).max(0.0);
        }

        // Exact `rCSignal.as:64-105` `outgoing = true` 3-band wave propagation:
        self.fractions[9] += 5.0;
        if self.fractions[9] > 10.0 {
            self.fractions[8] += 5.0;
        }
        if self.fractions[8] > 10.0 {
            self.fractions[7] += 5.0;
            self.alphas[8] = (self.alphas[8] - 3.0).max(0.0);
        }
        if self.fractions[7] > 20.0 {
            self.fractions[6] += 5.0;
        }
        if self.fractions[6] > 10.0 {
            self.fractions[5] += 5.0;
        }
        if self.fractions[5] > 10.0 {
            self.fractions[4] += 5.0;
            self.alphas[5] = (self.alphas[5] - 3.0).max(0.0);
        }
        if self.fractions[4] > 20.0 {
            self.fractions[3] += 5.0;
        }
        if self.fractions[3] > 10.0 {
            self.fractions[2] += 5.0;
        }
        if self.fractions[2] > 10.0 {
            self.fractions[1] += 5.0;
            self.alphas[2] = (self.alphas[2] - 3.0).max(0.0);
        }
        if self.fractions[1] > 130.0 {
            for idx in 1..=9 {
                self.fractions[idx] = 1.0;
            }
            self.alphas[2] = 80.0;
            self.alphas[5] = 80.0;
            self.alphas[8] = 80.0;
            self.prev_fractions = self.fractions;
            self.prev_alphas = self.alphas;
        }
        self.master_alpha > 0.0 || self.prev_master_alpha > 0.0
    }
}

/// Spatial wall lookup grid accelerating particle/debris wall tests, tank wall-skid detection,
/// and Death Ray wall-pierce collision points.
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

    #[inline]
    pub fn hit_wall(&self, snapshot: &RenderSnapshot, point: Point) -> bool {
        self.hit_wall_padded(snapshot, point, 0.0)
    }

    pub fn hit_wall_padded(&self, snapshot: &RenderSnapshot, point: Point, pad: f64) -> bool {
        let p = pad.max(0.0);
        if point.x < self.min_x - p
            || point.x > self.max_x + p
            || point.y < self.min_y - p
            || point.y > self.max_y + p
        {
            return false;
        }
        let max_cx = self.width as isize - 1;
        let max_cy = self.height as isize - 1;
        let cx0 = (((point.x - p) * self.inv_scale).floor() as isize).clamp(0, max_cx) as usize;
        let cx1 = (((point.x + p) * self.inv_scale).floor() as isize).clamp(0, max_cx) as usize;
        let cy0 = (((point.y - p) * self.inv_scale).floor() as isize).clamp(0, max_cy) as usize;
        let cy1 = (((point.y + p) * self.inv_scale).floor() as isize).clamp(0, max_cy) as usize;
        let walls = snapshot.wall_segments();
        let half = self.half + p;
        for cy in cy0..=cy1 {
            let row = cy * self.width;
            for cx in cx0..=cx1 {
                let cell = row + cx;
                let start = self.offsets[cell] as usize;
                let end = self.offsets[cell + 1] as usize;
                for &idx in &self.indices[start..end] {
                    let wall = walls[idx as usize];
                    let (s, e) = (wall.start(), wall.end());
                    if (s.x - half..=e.x + half).contains(&point.x)
                        && (s.y - half..=e.y + half).contains(&point.y)
                    {
                        return true;
                    }
                }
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
            || x.toro_hits != y.toro_hits
            || x.toro_wall_crash != y.toro_wall_crash
            || x.skid_move_step != y.skid_move_step
            || x.gatling_spinning != y.gatling_spinning
            || x.missile_launched != y.missile_launched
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
    style: DeathRayRenderStyle,
    previous: Option<RenderSnapshot>,
    prev_lasers: Vec<LaserSnapshot>,
    clouds: Vec<Cloud>,
    disc_buckets: [Vec<(SpriteId, f32, f32, f32)>; CLOUD_ALPHA_BUCKET_COUNT],
    checked_disc_ids: Vec<SpriteId>,
    dots: Vec<DotParticle>,
    legacy_wall_chips: Vec<LegacyWallChip>,
    legacy_flashes: Vec<LegacyFlash>,
    legacy_chip_rng: SplitMix64,
    debris: Vec<Debris>,
    debris_fill_batches: PathBatchPool<(u32, u8)>,
    debris_stroke_buckets: [Vec<PathCmd>; DEBRIS_ALPHA_BUCKET_COUNT],
    death_rays: Vec<DeathRayVisualState>,
    shield_domes: Vec<ShieldDomeState>,
    rc_signals: Vec<RcSignalVisualState>,
    mine_blink_started: Vec<Option<u64>>,
    last_shots: Vec<Option<(WeaponKind, u64)>>,
    gatling_spin_ticks: Vec<u32>,
    rng: SplitMix64,
    shake: f64,
    offset: Point,
    wall_grid: VfxWallGrid,
    disc_sprites: BTreeMap<u32, CachedDiscSprite>,
    bullet_trails: crate::bullet_trails::BulletTrails,
}

impl Default for Vfx {
    fn default() -> Self {
        Self::new()
    }
}

impl Vfx {
    pub fn new() -> Self {
        Self {
            style: DeathRayRenderStyle::default(),
            previous: None,
            prev_lasers: Vec::new(),
            clouds: Vec::new(),
            disc_buckets: std::array::from_fn(|_| Vec::new()),
            checked_disc_ids: Vec::with_capacity(16),
            dots: Vec::new(),
            legacy_wall_chips: Vec::new(),
            legacy_flashes: Vec::new(),
            legacy_chip_rng: SplitMix64::new(0x2AF1_7670),
            debris: Vec::new(),
            debris_fill_batches: PathBatchPool::new(),
            debris_stroke_buckets: std::array::from_fn(|_| Vec::new()),
            death_rays: Vec::new(),
            shield_domes: Vec::new(),
            rc_signals: Vec::new(),
            mine_blink_started: Vec::new(),
            last_shots: Vec::new(),
            gatling_spin_ticks: Vec::new(),
            rng: SplitMix64::new(0x4399),
            shake: 0.0,
            offset: Point::new(0.0, 0.0),
            wall_grid: VfxWallGrid::default(),
            disc_sprites: BTreeMap::new(),
            bullet_trails: crate::bullet_trails::BulletTrails::default(),
        }
    }

    /// Display-only bullet trails, followed on every snapshot even while hidden so that
    /// turning them on shows them at once.
    pub fn bullet_trails(&self) -> &crate::bullet_trails::BulletTrails {
        &self.bullet_trails
    }

    pub const fn style(&self) -> DeathRayRenderStyle {
        self.style
    }

    pub fn set_style(&mut self, style: DeathRayRenderStyle) {
        self.style = style;
    }

    /// Active Gatling barrel spin frame counter (`0, 1, 2, 3, ...`) from trigger pull (`spinSpeed: 0 -> 10`)
    /// through burst firing and motor spin-down (`gatling.as:17-82`, `frame_53.as:1256`).
    pub fn gatling_spin_phase(&self, tank_id: usize) -> Option<u32> {
        let ticks = *self.gatling_spin_ticks.get(tank_id)?;
        (ticks > 0).then(|| ticks - 1)
    }

    pub fn wall_grid(&self) -> &VfxWallGrid {
        &self.wall_grid
    }

    pub fn cloud_count(&self) -> usize {
        self.clouds.len()
    }

    pub fn spark_count(&self) -> usize {
        let arc_count: usize = self.death_rays.iter().map(|r| r.arcs.len()).sum();
        self.dots.len() + arc_count
    }

    pub fn debris_count(&self) -> usize {
        self.debris.len()
    }

    pub fn cached_cloud_sprite_count(&self) -> usize {
        self.disc_sprites.len()
    }

    /// Explicitly emits `destroyTank` (`frame_53.as:816-975`): 10 dark smoke discs on `game`,
    /// 8 rotating `1px`-outlined polygon fragments on `mazebg`, and `+7` screen shake (cap `8`).
    pub fn notify_tank_destroyed(&mut self, tank_id: usize, position: Point, unit: f64) {
        self.burst(position, unit, TANK_SMOKE_CLOUDS, TANK_EXPLOSION_SMOKE);
        for _ in 0..TANK_FRAGMENTS {
            self.debris
                .push(Debris::new(tank_id, position, unit, &mut self.rng));
        }
        if self.style == DeathRayRenderStyle::Desktop2af1767 {
            self.legacy_flashes.push(LegacyFlash {
                muzzle_angle: None,
                position,
                radius: 16.0 * unit,
                age: 0,
                lifetime: 7,
            });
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
        if self.dots.len() > MAX_DOTS {
            self.dots.drain(0..(self.dots.len() - MAX_DOTS));
        }
        if self.legacy_wall_chips.len() > MAX_LEGACY_WALL_CHIPS {
            self.legacy_wall_chips
                .drain(0..(self.legacy_wall_chips.len() - MAX_LEGACY_WALL_CHIPS));
        }
        if self.legacy_flashes.len() > MAX_LEGACY_FLASHES {
            self.legacy_flashes
                .drain(0..(self.legacy_flashes.len() - MAX_LEGACY_FLASHES));
        }
    }

    pub fn update(&mut self, snapshot: &RenderSnapshot) {
        self.wall_grid.sync(snapshot);
        self.bullet_trails.update(snapshot);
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
            self.prev_lasers.clear();
            self.clouds.clear();
            self.dots.clear();
            self.legacy_wall_chips.clear();
            self.legacy_flashes.clear();
            self.legacy_chip_rng = SplitMix64::new(0x2AF1_7670);
            self.debris.clear();
            self.death_rays.clear();
            self.shield_domes.clear();
            self.rc_signals.clear();
            self.mine_blink_started.clear();
            self.last_shots.clear();
            self.last_shots.resize(snapshot.tanks().len(), None);
            self.gatling_spin_ticks.clear();
            self.gatling_spin_ticks.resize(
                snapshot.tanks().len(),
                0,
            );
            if self.style == DeathRayRenderStyle::T69FlashCode {
                for tank in snapshot.tanks() {
                    if tank.alive && tank.gatling_spinning {
                        self.gatling_spin_ticks[tank.id] = 1;
                    }
                }
            }
            self.update_mine_timers(None, snapshot);
            self.shake = 0.0;
            self.offset = Point::new(0.0, 0.0);
            self.rng = SplitMix64::new(0x4399);
            let unit = snapshot.scale() / 50.0;
            self.sync_stateful_effects(snapshot, unit, false);
            self.prev_lasers.extend_from_slice(snapshot.lasers());
            self.previous = Some(snapshot.clone());
            return;
        };

        let unit = snapshot.scale() / 50.0;
        let active_ticks = effect_tick(snapshot).saturating_sub(effect_tick(&previous));
        self.update_mine_timers(Some(&previous), snapshot);
        self.last_shots.resize(snapshot.tanks().len(), None);
        self.gatling_spin_ticks.resize(snapshot.tanks().len(), 0);
        for tank in snapshot.tanks() {
            let shot = &mut self.last_shots[tank.id];
            if !tank.alive || shot.is_some_and(|(weapon, _)| weapon != tank.weapon) {
                *shot = None;
            }
            if !tank.alive || !tank.gatling_spinning || self.style != DeathRayRenderStyle::T69FlashCode {
                self.gatling_spin_ticks[tank.id] = 0;
            }
        }
        if !previous.frozen() {
            for _ in 0..active_ticks {
                if self.clouds.is_empty()
                    && self.debris.is_empty()
                    && self.dots.is_empty()
                    && self.legacy_wall_chips.is_empty()
                    && self.legacy_flashes.is_empty()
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
                self.sync_stateful_effects(snapshot, unit, true);
            } else {
                self.sync_stateful_effects(snapshot, unit, false);
            }
            self.enforce_particle_caps();
            if active_ticks > 0 || self.shake != old_shake {
                let mut shake_rng = SplitMix64::new(effect_tick(snapshot) ^ 0xB9B3);
                self.offset = scaled(jitter(&mut shake_rng), self.shake / 2.0);
            }
        }
        self.prev_lasers.clear();
        self.prev_lasers.extend_from_slice(previous.lasers());
        self.previous = Some(snapshot.clone());
    }

    fn sync_stateful_effects(&mut self, snapshot: &RenderSnapshot, unit: f64, step_tick: bool) {
        // 1. Death Rays (`deathRay.as`): scroll gradient bands, update thickness, emit 1-tick wall-pierce arcs & 16-tick stone chips.
        for state in &mut self.death_rays {
            state.arcs.clear();
        }
        self.death_rays.retain(|s| !s.dying_fade_out);

        for ray in snapshot.death_rays() {
            let owner_angle = snapshot
                .tanks()
                .get(ray.owner)
                .map_or(0.0, |t| t.pose.angle_deg);
            let idx = if let Some(pos) = self
                .death_rays
                .iter()
                .position(|s| s.owner == ray.owner && !s.dying_fade_out)
            {
                let s = &mut self.death_rays[pos];
                s.origin = ray.origin;
                s.owner_angle_deg = owner_angle;
                if !ray.points.is_empty() {
                    s.points.clear();
                    s.points.extend_from_slice(&ray.points);
                }
                if step_tick {
                    s.scroll_ticks = s.scroll_ticks.wrapping_add(1);
                    // On the exact tick `warmup` reaches 0 (`curr_thickness: 0 -> 1*unit`), Flash immediately
                    // draws at `1 * unit` alongside its first wall-pierce electric arc (`deathRay.as:187, 348`).
                    s.prev_thickness = if s.curr_thickness <= 0.0 && ray.thickness > 0.0 {
                        ray.thickness
                    } else {
                        s.curr_thickness
                    };
                }
                s.curr_thickness = ray.thickness;
                pos
            } else {
                self.death_rays
                    .push(DeathRayVisualState::new(ray, owner_angle));
                self.death_rays.len() - 1
            };

            if step_tick && ray.active_left > 0 && ray.points.len() >= 2 {
                // Collect `collisionPoints` along `ray.points` where `mazemc` walls are pierced (`deathRay.as:153-169`),
                // plus 2 forward `scale/16` probe steps past `ray.points.last()` so the outer termination wall
                // (popped by `tank_core::death_ray::trace`) also emits arcs & `#4D4D4D` chips (`Flash 32 B3`).
                let mut collision_pts: Vec<Point> = Vec::new();
                let mut prev_hit = false;
                for (i, &pt) in ray.points.iter().enumerate() {
                    let hit = self.wall_grid.hit_wall(snapshot, pt);
                    if i > 0 {
                        if hit {
                            collision_pts.push(pt);
                        } else if !prev_hit {
                            let mid = between(ray.points[i - 1], pt, 0.5);
                            if self.wall_grid.hit_wall(snapshot, mid) {
                                collision_pts.push(mid);
                            }
                        }
                    }
                    prev_hit = hit;
                }
                let n = ray.points.len();
                let tail_delta = delta(ray.points[n - 1], ray.points[n - 2]);
                let tail_len = magnitude(tail_delta);
                if tail_len > 1e-6 {
                    let stride = snapshot.scale() / 16.0;
                    let step_vec = Point::new(
                        tail_delta.x / tail_len * stride,
                        tail_delta.y / tail_len * stride,
                    );
                    let last = ray.points[n - 1];
                    for k in 1..=2 {
                        let probe = Point::new(
                            last.x + step_vec.x * f64::from(k),
                            last.y + step_vec.y * f64::from(k),
                        );
                        if self.wall_grid.hit_wall(snapshot, probe) {
                            collision_pts.push(probe);
                        }
                    }
                }

                // Loop 1 (`deathRay.as:190-230`): 50% chance per collisionPoint -> 1-tick 8-segment random-walk electric arc.
                let mut new_arcs = Vec::new();
                for &cp in &collision_pts {
                    if self.rng.rand_01() <= 0.5 {
                        let width = (1.0 + self.rng.rand_01()) * unit;
                        let mut pts = [cp; 9];
                        let mut dx = 0.0;
                        let mut dy = 0.0;
                        for slot in pts.iter_mut().skip(1) {
                            dx += (self.rng.rand_01() * 10.0 - 5.0) * unit;
                            dy += (self.rng.rand_01() * 10.0 - 5.0) * unit;
                            *slot = Point::new(cp.x + dx, cp.y + dy);
                        }
                        new_arcs.push(DeathRayArc { points: pts, width });
                    }
                }
                self.death_rays[idx].arcs = new_arcs;

                // Loop 2 (`deathRay.as:233-274`): 50% chance per collisionPoint -> `0x4D4D4D` round stone chip on `mazebg`.
                for &cp in &collision_pts {
                    if self.rng.rand_01() <= 0.5 {
                        let ang = self.rng.rand_01() * 360.0;
                        let speed = (0.5 + 2.0 * self.rng.rand_01()) * unit;
                        let vel = Point::new(ang.cos() * speed, ang.sin() * speed);
                        let radius = 0.5 * (1.0 + 2.0 * self.rng.rand_01()) * unit;
                        self.dots.push(DotParticle {
                            prev_position: cp,
                            position: cp,
                            velocity: vel,
                            radius,
                            damping: 0.95,
                            color: DotColor::Fixed(WALL_CHIP_RGB),
                            ground: true,
                            t69_death_ray_only: true,
                            prev_alpha: 100.0,
                            alpha: 100.0,
                            rule: DotFadeRule::HoldThenLinear {
                                hold_left: 12,
                                fade_per_tick: 25.0,
                            },
                        });
                    }
                }

                // Exact `main@2af1767` `SparkColor::WallChip` (`vfx.rs:1507-1536`):
                // 50% chance at each segment-wall intersection -> 14-tick `0x4D4D4D` diamond chip on `game`.
                if self.style == DeathRayRenderStyle::Desktop2af1767 {
                    let mut wall_scratch = Vec::new();
                    for pair in ray.points.windows(2) {
                        let chip_rng = &mut self.legacy_chip_rng;
                        let chips = &mut self.legacy_wall_chips;
                        self.wall_grid.for_each_wall_in_segment(
                            snapshot,
                            pair[0],
                            pair[1],
                            &mut wall_scratch,
                            |wall| {
                                if let Some(hit) =
                                    segment_intersection(pair[0], pair[1], wall.start(), wall.end())
                                {
                                    if chip_rng.rand_01() <= 0.5 {
                                        let angle = chip_rng.rand_01() * std::f64::consts::TAU;
                                        let speed = (0.5 + 2.0 * chip_rng.rand_01()) * unit;
                                        let velocity =
                                            Point::new(angle.cos() * speed, angle.sin() * speed);
                                        chips.push(LegacyWallChip {
                                            prev_position: hit,
                                            position: hit,
                                            velocity,
                                            radius: (0.45 + 0.85 * chip_rng.rand_01()) * unit,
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
        }

        // Any Death Ray that just vanished on this tick transitions smoothly `prev_thickness -> 0.0` across 120Hz sub-frames.
        for state in &mut self.death_rays {
            let still_present = snapshot.death_rays().iter().any(|r| r.owner == state.owner);
            if !still_present {
                let owner_alive = snapshot
                    .tanks()
                    .get(state.owner)
                    .is_some_and(|t| t.alive);
                if step_tick && owner_alive && state.curr_thickness > 0.0 {
                    state.scroll_ticks = state.scroll_ticks.wrapping_add(1);
                    state.prev_thickness = state.curr_thickness;
                    state.curr_thickness = 0.0;
                    state.dying_fade_out = true;
                } else {
                    state.curr_thickness = 0.0;
                    state.prev_thickness = 0.0;
                    state.dying_fade_out = true;
                }
            }
        }
        self.death_rays
            .retain(|s| !s.dying_fade_out || s.prev_thickness > 0.0);

        // 2. Shields (Flash 32 `B9`: `shield.as` radial bubble + impact-point cutout + 50 `baseColor` dots; zero hex grid).
        self.shield_domes.retain(|d| !d.dying_fade_out);
        for &eq in snapshot.equipment() {
            let EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                impacts,
                ..
            } = eq
            else {
                continue;
            };
            let hit_count = impacts.iter().flatten().count();

            let dome_idx = if let Some(pos) =
                self.shield_domes.iter().position(|d| d.owner == owner)
            {
                if hit_count == 0 && self.shield_domes[pos].seen_impacts > 0 {
                    self.shield_domes[pos] = ShieldDomeState::new(owner, center, radius);
                } else if step_tick {
                    self.shield_domes[pos].step(center, radius, impacts_left, &impacts);
                } else {
                    self.shield_domes[pos].center = center;
                    self.shield_domes[pos].curr_radius = radius;
                }
                pos
            } else {
                let mut dome = ShieldDomeState::new(owner, center, radius);
                if hit_count > 0 {
                    dome.step(center, radius, impacts_left, &impacts);
                }
                self.shield_domes.push(dome);
                self.shield_domes.len() - 1
            };

            while self.shield_domes[dome_idx].seen_impacts < hit_count {
                let k = self.shield_domes[dome_idx].seen_impacts;
                self.shield_domes[dome_idx].seen_impacts += 1;
                if step_tick {
                    if let Some(hit) = impacts[k] {
                        let hit_pos = translated(center, hit.offset);
                        // `shieldGraphic.as:56-93` (live portion of `impact()`, seen in Flash 32 `B9`):
                        // 50 round `baseColor` dots at 20% initial alpha, holding 12 ticks then fading -2%/tick.
                        for _ in 0..50 {
                            let ang = self.rng.rand_01() * 360.0;
                            let speed = 3.0 * (0.5 + 2.0 * self.rng.rand_01()) * unit;
                            let vel = Point::new(ang.cos() * speed, ang.sin() * speed);
                            let start = translated(hit_pos, vel);
                            let radius = 0.5 * (1.0 + 2.0 * self.rng.rand_01()) * unit;
                            self.dots.push(DotParticle {
                                prev_position: hit_pos,
                                position: start,
                                velocity: vel,
                                radius,
                                damping: 0.90,
                                color: DotColor::OwnerBody(owner),
                                ground: false,
                                t69_death_ray_only: false,
                                prev_alpha: 20.0,
                                alpha: 20.0,
                                rule: DotFadeRule::HoldThenLinear {
                                    hold_left: 12,
                                    fade_per_tick: 2.0,
                                },
                            });
                        }
                    }
                }
            }
        }

        for dome in &mut self.shield_domes {
            let has_shield = snapshot.equipment().iter().any(|eq| {
                matches!(eq, EquipmentSnapshot::Shield { owner, .. } if *owner == dome.owner)
            });
            if !has_shield {
                let owner_alive = snapshot
                    .tanks()
                    .get(dome.owner)
                    .is_some_and(|t| t.alive);
                if step_tick && owner_alive && dome.curr_radius > 0.0 {
                    dome.prev_radius = dome.curr_radius;
                    dome.curr_radius = 0.0;
                    dome.dying_fade_out = true;
                } else {
                    dome.prev_radius = 0.0;
                    dome.curr_radius = 0.0;
                    dome.dying_fade_out = true;
                }
            }
        }
        self.shield_domes
            .retain(|d| !d.dying_fade_out || d.prev_radius > 0.0);

        // 3. RC Signals (`rCSignal.as`: rear-antenna `90°` 3-band cone + 10-tick collapse fade-out).
        for sig in snapshot.remote_signals() {
            let (tank_center, antenna_pos) = snapshot
                .tanks()
                .get(sig.owner)
                .map_or((sig.source, sig.source), |tank| {
                    (
                        tank.pose.position,
                        local(tank.pose.position, tank.pose.angle_deg, unit, 0.0, 10.0),
                    )
                });
            if let Some(existing) = self.rc_signals.iter_mut().find(|s| s.owner == sig.owner) {
                if !existing.active_this_tick {
                    // Brand-new RC missile fired while old cone was fading out -> reset cone fresh!
                    *existing =
                        RcSignalVisualState::new(sig.owner, tank_center, antenna_pos, sig.target);
                } else {
                    existing.last_tank_center = tank_center;
                    existing.last_antenna_pos = antenna_pos;
                    existing.last_target_pos = sig.target;
                    if step_tick {
                        existing.step_wave(true);
                    }
                }
            } else {
                self.rc_signals.push(RcSignalVisualState::new(
                    sig.owner,
                    tank_center,
                    antenna_pos,
                    sig.target,
                ));
            }
        }
        if step_tick {
            self.rc_signals.retain_mut(|state| {
                let still_active = snapshot
                    .remote_signals()
                    .iter()
                    .any(|s| s.owner == state.owner);
                if still_active {
                    true
                } else {
                    if let Some(tank) = snapshot.tanks().get(state.owner).filter(|t| t.alive) {
                        state.last_tank_center = tank.pose.position;
                        state.last_antenna_pos =
                            local(tank.pose.position, tank.pose.angle_deg, unit, 0.0, 10.0);
                    }
                    state.step_wave(false)
                }
            });
        }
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
        let grid = &self.wall_grid;
        let rng = &mut self.rng;
        self.clouds
            .retain_mut(|cloud| cloud.tick(snapshot, grid, rng));
        self.dots
            .retain_mut(|dot| dot.tick(snapshot, grid, unit, rng));
        self.legacy_wall_chips.retain_mut(LegacyWallChip::tick);
        self.legacy_flashes.retain_mut(LegacyFlash::tick);

        let mut new_debris_smoke = Vec::new();
        self.debris.retain_mut(|fragment| {
            // `frame_53.as:902-934`: emits 3*u alpha=30 dark smoke on `game` top layer whenever `spawnCounter % 3 != 0` while moving!
            if fragment.active && !(fragment.spawn_counter + 1).is_multiple_of(3) {
                let velocity = scaled(jitter(rng), 0.5 * unit);
                let rgb = rng.rand_int(4) * GRAY_STEP;
                new_debris_smoke.push(new_cloud(
                    fragment.position,
                    velocity,
                    unit,
                    rgb,
                    30.0,
                    DEBRIS_SMOKE,
                ));
            }
            fragment.tick(snapshot, grid, unit)
        });
        self.clouds.extend(new_debris_smoke);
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
        // Crates (`frame_53.as:2132`: `NUMBEROFPUFFCLOUDS = 0`, `crate.as:49`: 20 floor dust discs upon landing).
        for item in snapshot.crates() {
            let old = previous
                .crates()
                .iter()
                .find(|old| old.position == item.position && old.angle_deg == item.angle_deg);
            if old.is_none() && self.style == DeathRayRenderStyle::Desktop2af1767 {
                // Legacy `main@2af1767` emitted 10 colorful spawn puffs on crate birth.
                for _ in 0..10 {
                    let vel = scaled(jitter(&mut self.rng), unit);
                    let mult = 1.0 + 3.0 * self.rng.rand_01();
                    let pos = Point::new(
                        item.position.x + vel.x * mult + signed(&mut self.rng) * unit,
                        item.position.y + vel.y * mult + signed(&mut self.rng) * unit,
                    );
                    let rgb = 0x888888_u32
                        .wrapping_add((self.rng.rand_01() * 16_777_215.0) as u32)
                        & 0xFF_FFFF;
                    let alpha = f64::from(40 + self.rng.rand_int(20));
                    self.clouds
                        .push(new_cloud(pos, vel, unit, rgb, alpha, LEGACY_CRATE_PUFF));
                }
            }
            if item.landed && old.is_none_or(|old| !old.landed) {
                self.burst(item.position, unit, CRATE_DUST_CLOUDS, LANDING_DUST);
            }
        }
        // Mines (`mine.as:149`: 10 floor dust discs upon settling).
        for mine in snapshot.mines().iter().filter(|mine| mine.settled) {
            let was_settled = previous.mines().iter().any(|old| {
                old.owner == mine.owner
                    && old.angle_deg == mine.angle_deg
                    && distance(old.position, mine.position) <= 4.0 * unit
                    && old.settled
            });
            if !was_settled {
                self.burst(mine.position, unit, CRATE_DUST_CLOUDS / 2, LANDING_DUST);
            }
        }
        self.detonations(previous, snapshot, unit);
        self.track_fired_shots(previous, snapshot, unit);
    }

    /// `destroyTank` & `mine.detonate`: `_root.shake = Math.min(_root.MAXSHAKE, _root.shake + 7)` (cap 8).
    fn kick(&mut self) {
        self.shake = (self.shake + 7.0).min(8.0);
    }

    /// `fragbomb.detonate` & `elToro` wall crash: `_root.shake = Math.max(_root.MAXSHAKE, _root.shake + 7)` (uncapped).
    fn kick_uncapped(&mut self) {
        self.shake = (self.shake + 7.0).max(8.0);
    }

    fn burst(&mut self, center: Point, unit: f64, count: usize, style: CloudStyle) {
        let is_floor_dust = style.layer == CloudLayer::MazeBg;
        for _ in 0..count {
            let velocity = scaled(jitter(&mut self.rng), unit);
            let (position, rgb) = if is_floor_dust {
                // `crate.as:56-59` & `mine.as:155-158`: `x + vel * (1..4) + (-1..1)*u`
                let drift = scaled(jitter(&mut self.rng), unit);
                let mult = 1.0 + 3.0 * self.rng.rand_01();
                (
                    Point::new(
                        center.x + velocity.x * mult + drift.x,
                        center.y + velocity.y * mult + drift.y,
                    ),
                    DUST,
                )
            } else {
                // `frame_53.as:828-834`, `fragbomb.as:48-51`, `mine.as:48-51`:
                // `vel = [-1..1]*u`, `pos = center + vel * (random(6)+1) + (random(2)-1)*u`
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
            // `40 + random(20)` in Flash (`40..59`)
            let alpha = f64::from(40 + self.rng.rand_int(20));
            let mut c = new_cloud(position, velocity, unit, rgb, alpha, style);
            c.prev_position = between(center, position, 0.65);
            self.clouds.push(c);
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
                let from_mine = previous.mines().iter().any(|m| {
                    m.owner == first.owner && distance(m.position, first.position) <= 4.0 * unit
                });
                // Authentic `fragbomb.as` (`max(8, shake+7)`) / `mine.as` (`min(8, shake+7)`): 10 dark smoke discs.
                self.burst(first.position, unit, FRAG_SMOKE_CLOUDS, FRAG_SMOKE);
                if self.style == DeathRayRenderStyle::Desktop2af1767 {
                    self.legacy_flashes.push(LegacyFlash {
                        muzzle_angle: None,
                        position: first.position,
                        radius: 15.0 * unit,
                        age: 0,
                        lifetime: 7,
                    });
                }
                if from_mine {
                    self.kick();
                } else {
                    self.kick_uncapped();
                }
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
                // `homingbullet.as:258-264` & `rCMissile.as:171-177`:
                // On tank hit, ONLY `destroyTank` runs (no extra missile explosion!).
                // On lifetime timeout (`!killed_any`), emits 20 `poof` smoke discs.
                let killed_any = snapshot.tanks().iter().any(|tank| {
                    !tank.alive
                        && previous
                            .tanks()
                            .iter()
                            .any(|prev| prev.id == tank.id && prev.alive)
                });
                if !killed_any {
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
                    self.burst(old.position, unit, FRAG_SMOKE_CLOUDS, FRAG_SMOKE);
                    self.kick_uncapped();
                }
            }
        }
        if elapsed > 1 {
            for mine in previous.mines().iter().filter(|mine| {
                mine.detonation_left
                    .is_some_and(|left| u64::from(left) <= elapsed)
                    && !burst_points.contains(&(mine.owner, mine.position))
            }) {
                self.burst(mine.position, unit, FRAG_SMOKE_CLOUDS, FRAG_SMOKE);
                self.kick();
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
                .push(new_cloud(center, velocity, unit, rgb, alpha, style));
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
        let tank_muzzle = |owner_id: usize| -> Option<Point> {
            let tank = snapshot.tanks().get(owner_id)?;
            Some(local(
                tank.pose.position,
                tank.pose.angle_deg,
                snapshot.scale(),
                0.0,
                -4.5 / 16.0,
            ))
        };
        let curr_bullets = snapshot.bullets();
        let mut used_bullets: Vec<bool> = curr_bullets
            .iter()
            .map(|cur| {
                // Exclude newly muzzle-born bullets so they never steal an expiring bullet's match.
                tank_muzzle(cur.owner).is_some_and(|m| distance(cur.position, m) <= 0.75 * unit)
            })
            .collect();
        for old in previous.bullets() {
            let reach = magnitude(old.velocity) * elapsed + 4.0 * unit;
            let predicted = translated(old.position, scaled(old.velocity, elapsed));
            let matched = curr_bullets
                .iter()
                .enumerate()
                .filter(|&(i, cur)| {
                    !used_bullets[i]
                        && cur.owner == old.owner
                        && distance(cur.position, old.position) <= reach
                })
                .min_by(|(_, a), (_, b)| {
                    distance(a.position, predicted).total_cmp(&distance(b.position, predicted))
                })
                .map(|(i, _)| i);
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
        let mut used_gatling: Vec<bool> = curr_gatling
            .iter()
            .map(|cur| {
                tank_muzzle(cur.owner).is_some_and(|m| distance(cur.position, m) <= 0.75 * unit)
            })
            .collect();
        for old in previous
            .projectiles()
            .iter()
            .filter(|shot| shot.kind == ProjectileKind::Gatling)
        {
            let reach = magnitude(old.velocity) * elapsed + 4.0 * unit;
            let predicted = translated(old.position, scaled(old.velocity, elapsed));
            let matched = curr_gatling
                .iter()
                .enumerate()
                .filter(|&(i, cur)| {
                    !used_gatling[i]
                        && cur.owner == old.owner
                        && distance(cur.position, old.position) <= reach
                })
                .min_by(|(_, a), (_, b)| {
                    distance(a.position, predicted).total_cmp(&distance(b.position, predicted))
                })
                .map(|(i, _)| i);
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

    /// Tracks newly fired shots for barrel recoil sprite selection (`last_shots`) and emits
    /// `15` grey launch smoke discs ONLY for Homing & Remote missiles (`frame_53.as:1326, 1436`).
    /// Ordinary bullets, Gatling, Frag, and Laser have ZERO muzzle flash stars or muzzle smoke in 4399!
    fn track_fired_shots(
        &mut self,
        previous: &RenderSnapshot,
        snapshot: &RenderSnapshot,
        unit: f64,
    ) {
        if previous.tick() == snapshot.tick() {
            return;
        }
        let old: Vec<_> = shots(previous).collect();
        let mut matched = vec![false; old.len()];
        let elapsed = snapshot.tick().saturating_sub(previous.tick()).max(1) as f64;
        let mut emitted_missile_launch = [false; 16];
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
                if let Some(weapon) =
                    weapon.filter(|&weapon| owner.weapon == weapon && owner.alive)
                {
                    self.last_shots[owner.id] = Some((weapon, effect_tick(snapshot)));
                }
                if self.style == DeathRayRenderStyle::Desktop2af1767 {
                    self.legacy_flashes.push(LegacyFlash {
                        muzzle_angle: Some(pose.angle_deg),
                        position: muzzle,
                        radius: 4.2 * unit,
                        age: 0,
                        lifetime: 3,
                    });
                }
                if matches!(
                    shot.kind,
                    Some(ProjectileKind::Homing | ProjectileKind::RcMissile)
                ) {
                    if owner.id < emitted_missile_launch.len() {
                        emitted_missile_launch[owner.id] = true;
                    }
                    self.emit_missile_launch_smoke(pose, snapshot.scale(), unit);
                }
            }
        }
        // Guarantee `15` `8*u` launch smoke clouds even if a Homing / RC missile was launched and
        // immediately bounced or scored a point-blank kill on its birth tick (`frame_53.as:1326, 1436`).
        let emitted_cap = emitted_missile_launch.len();
        for tank in snapshot.tanks().iter().filter(|t| t.alive && t.id < emitted_cap) {
            if emitted_missile_launch[tank.id] {
                continue;
            }
            if let Some(prev_tank) = previous.tanks().get(tank.id) {
                let launched_now = !prev_tank.missile_launched && tank.missile_launched;
                let point_blank_missile_kill = matches!(
                    prev_tank.weapon,
                    WeaponKind::Homing | WeaponKind::RcMissile
                ) && !prev_tank.missile_launched
                    && tank.weapon == WeaponKind::Bullet
                    && snapshot.tanks().iter().any(|victim| {
                        !victim.alive
                            && previous
                                .tanks()
                                .get(victim.id)
                                .is_some_and(|old_v| old_v.alive)
                            && distance(victim.pose.position, tank.pose.position) <= 42.0 * unit
                    });
                if launched_now || point_blank_missile_kill {
                    emitted_missile_launch[tank.id] = true;
                    self.emit_missile_launch_smoke(tank.pose, snapshot.scale(), unit);
                }
            }
        }
    }

    /// Exact `frame_53.as:1326-1358` (`fireHoming`) & `1436-1468` (`fireRemote`):
    /// `15` grey `8*u` discs at `40%` alpha with independent `x` and `y` random recoil components,
    /// forming the round 2D hull smoke cluster seen in Flash 32 `B6` and `B7`.
    fn emit_missile_launch_smoke(&mut self, pose: TankPose, scale: f64, unit: f64) {
        let launch_origin = local(pose.position, pose.angle_deg, scale, 0.0, -2.0 / 16.0);
        let back = local(Point::new(0.0, 0.0), pose.angle_deg, scale, 0.0, 0.1);
        for _ in 0..(3 * MISSILE_SMOKE_CLOUDS) {
            let kx = self.rng.rand_01();
            let ky = self.rng.rand_01();
            let velocity = Point::new(
                (2.0 * self.rng.rand_01() - 1.0) * unit + back.x * kx,
                (2.0 * self.rng.rand_01() - 1.0) * unit + back.y * ky,
            );
            let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
            self.clouds.push(new_cloud(
                launch_origin,
                velocity,
                unit,
                rgb,
                40.0,
                MISSILE_LAUNCH_SMOKE,
            ));
        }
    }

    fn emit_continuous(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        // 1. Homing & RC Missile flight exhaust (`homingbullet.as:213-250`, `rCMissile.as:126-163`):
        // 5 discs/tick, 4*u diameter, 20% alpha, -0.2 * shot_vel + (-0.5..0.5)*u, target.baseColor when Homing locked!
        for shot in snapshot.projectiles().iter().filter(|shot| {
            matches!(
                shot.kind,
                ProjectileKind::Homing | ProjectileKind::RcMissile
            )
        }) {
            let v_mag = magnitude(shot.velocity);
            let dir = if v_mag > 1e-6 {
                Point::new(shot.velocity.x / v_mag, shot.velocity.y / v_mag)
            } else {
                local(Point::new(0.0, 0.0), shot.angle_deg, 1.0, 0.0, -1.0)
            };
            for _ in 0..MISSILE_SMOKE_CLOUDS {
                let velocity = Point::new(
                    -0.2 * shot.velocity.x + (self.rng.rand_01() - 0.5) * unit,
                    -0.2 * shot.velocity.y + (self.rng.rand_01() - 0.5) * unit,
                );
                let spawn_pos = Point::new(
                    shot.position.x + (-8.0 * dir.x + (5.0 * self.rng.rand_01() - 2.5)) * unit,
                    shot.position.y + (-8.0 * dir.y + (5.0 * self.rng.rand_01() - 2.5)) * unit,
                );
                let target_body_owner = if shot.kind == ProjectileKind::Homing
                    && shot.homing_active
                    && self.rng.rand_01() > 0.5
                {
                    shot.homing_target
                } else {
                    None
                };
                let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
                let mut puff = new_cloud(
                    spawn_pos,
                    velocity,
                    unit,
                    rgb,
                    20.0,
                    MISSILE_FLIGHT_SMOKE,
                );
                puff.target_body_owner = target_body_owner;
                self.clouds.push(puff);
            }
        }

        // 2. Alive Tanks: Gatling motor spin counter (`gatling.as:17-82`), El Toro 5-tick charging snort (`elToro.as:30-81`),
        // & wall-collision rear exhaust smoke + `#4D4D4D` dark rubble (`gameTank.as:125-155, 241-330`).
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            if self.style == DeathRayRenderStyle::T69FlashCode && tank.gatling_spinning {
                if let Some(slot) = self.gatling_spin_ticks.get_mut(tank.id) {
                    *slot = slot.saturating_add(1);
                }
            }

            let toro = snapshot
                .equipment()
                .iter()
                .find_map(|equipment| match *equipment {
                    EquipmentSnapshot::ElToro { owner, phase, .. } if owner == tank.id => {
                        Some(phase)
                    }
                    _ => None,
                });
            if let Some(ToroPhase::Charging { ticks_left }) = toro {
                if ticks_left > ELTOROCHARGETIME - TORO_SNORT_TICKS {
                    self.emit_toro_snort(tank.pose, snapshot.scale(), unit, TORO_SNORTS);
                }
            }

            if self.style == DeathRayRenderStyle::Desktop2af1767 {
                // Legacy `main@2af1767` behavior (Left panel in `?vfx=1&compare=1`):
                // fake blue Toro exhaust + open-space driving dust + ZERO smoke when stationary pushing a wall.
                if let Some(ToroPhase::Running { ticks_left }) = toro {
                    let alpha = if ticks_left.is_multiple_of(3) { 66.0 } else { 30.0 };
                    for side in [-1.0, 1.0] {
                        let pos = local(tank.pose.position, tank.pose.angle_deg, unit, 5.9 * side, 10.4);
                        let vel = translated(
                            local(Point::new(0.0, 0.0), tank.pose.angle_deg, unit, side, 4.8),
                            scaled(jitter(&mut self.rng), 0.7 * unit),
                        );
                        self.clouds.push(new_cloud(
                            pos,
                            vel,
                            unit,
                            0x7898B5,
                            alpha,
                            LEGACY_TORO_EXHAUST,
                        ));
                    }
                    continue;
                }
                if let Some(old) = previous
                    .tanks()
                    .iter()
                    .find(|old| old.alive && old.id == tank.id)
                {
                    let motion = delta(tank.pose.position, old.pose.position);
                    let dist = magnitude(motion);
                    if dist > 0.05 * unit {
                        let backward = scaled(motion, -3.0 * unit / dist);
                        for side in [-1.0, 1.0] {
                            let pos = local(tank.pose.position, tank.pose.angle_deg, unit, side * 6.0, 9.0);
                            let vel = translated(backward, scaled(jitter(&mut self.rng), unit));
                            self.clouds.push(new_cloud(pos, vel, unit, DUST, 45.0, LANDING_DUST));
                        }
                    }
                }
            } else if let Some(move_step) = tank.skid_move_step {
                // Exact `gameTank.as:125-154`: fires EVERY tick `smooth && hitSomething` is true,
                // including when a tank keeps driving straight into a flat wall (`move_dist == 0`)!
                self.emit_wall_skid_marks_exact(tank.pose, move_step, unit);
            }
        }

        // 3. El Toro horn bullet deflection 10 round dots (`elToro.as:82-125`).
        for tank in snapshot.tanks() {
            if tank.toro_wall_crash {
                self.kick_uncapped();
            }
            for &(hit_pos, substep_velocity) in &tank.toro_hits {
                let owner = tank.id;
                let reflected_bias = scaled(substep_velocity, 2.0);
                for _ in 0..10 {
                    let ang = self.rng.rand_01() * 360.0;
                    let spd = (0.5 + self.rng.rand_01()) * unit;
                    let vel = Point::new(
                        ang.cos() * spd + reflected_bias.x,
                        ang.sin() * spd + reflected_bias.y,
                    );
                    let start = translated(hit_pos, vel);
                    let radius = 0.5 * (0.4 + 1.6 * self.rng.rand_01()) * unit;
                    self.dots.push(DotParticle {
                        prev_position: hit_pos,
                        position: start,
                        velocity: vel,
                        radius,
                        damping: 0.95,
                        color: DotColor::OwnerBody(owner),
                        ground: false,
                        t69_death_ray_only: false,
                        prev_alpha: 100.0,
                        alpha: 100.0,
                        rule: DotFadeRule::HoldThenLinear {
                            hold_left: 12,
                            fade_per_tick: 5.0,
                        },
                    });
                }
            }
        }
    }

    /// Emits `spawnSmokeSkidMarks(moveSize)` (`2` `0xAAAAAA` `10*u` floor discs) + `70%`
    /// `spawnRubbleSkidMarks(moveSize)` (`1` `100%` opaque `0x4D4D4D` dark charcoal rubble mark)
    /// using the exact commanded per-substep `moveSize` (`gameTank.as:125-154, 241-330`),
    /// continuously billowing out behind the rear tracks even when stationary against a wall!
    fn emit_wall_skid_marks_exact(&mut self, pose: TankPose, move_step: f64, unit: f64) {
        let forward = local(Point::new(0.0, 0.0), pose.angle_deg, 1.0, 0.0, -1.0);

        for _ in 0..2 {
            let neg_move = if move_step.abs() < 1e-9 {
                if self.rng.rand_01() <= 0.5 {
                    0.5 * unit
                } else {
                    -0.5 * unit
                }
            } else {
                -move_step
            };
            let vx = neg_move * forward.x * 3.0 + signed(&mut self.rng) * unit;
            let vy = neg_move * forward.y * 3.0 + signed(&mut self.rng) * unit;
            let vel = Point::new(vx, vy);
            let mult = 1.0 + 3.0 * self.rng.rand_01();
            let pos = Point::new(
                pose.position.x + vx * mult + signed(&mut self.rng) * unit,
                pose.position.y + vy * mult + signed(&mut self.rng) * unit,
            );
            let alpha = f64::from(40 + self.rng.rand_int(20));
            let mut c = new_cloud(pos, vel, unit, DUST, alpha, LANDING_DUST);
            c.prev_position = between(pose.position, pos, 0.7);
            self.clouds.push(c);
        }

        if self.rng.rand_01() > 0.3 {
            let neg_move = if move_step.abs() < 1e-9 {
                if self.rng.rand_01() <= 0.5 {
                    0.5 * unit
                } else {
                    -0.5 * unit
                }
            } else {
                -move_step
            };
            let vx = neg_move * forward.x * 5.0 + signed(&mut self.rng) * unit;
            let vy = neg_move * forward.y * 5.0 + signed(&mut self.rng) * unit;
            let vel = Point::new(vx, vy);
            let mult = 1.0 + 3.0 * self.rng.rand_01();
            let side_j = (self.rng.rand_01() - 0.5) * 4.0;
            let pos = Point::new(
                pose.position.x + vx * mult + signed(&mut self.rng) * unit - vy * side_j,
                pose.position.y + vy * mult + signed(&mut self.rng) * unit + vx * side_j,
            );
            // `gameTank.as:247-249`: `lineStyle((Math.random() * 2) + 1, 0x4D4D4D, 100); moveTo(0, 0); lineTo(0, 1);`
            // Unscaled `1..3` stage-px stroke width + `1` stage-px vertical capsule length!
            let stroke_w = 1.0 + 2.0 * self.rng.rand_01();
            let radius = 0.5 * stroke_w;
            self.dots.push(DotParticle {
                prev_position: between(pose.position, pos, 0.75),
                position: pos,
                velocity: vel,
                radius,
                damping: 0.85,
                color: DotColor::Fixed(WALL_CHIP_RGB),
                ground: true,
                t69_death_ray_only: false,
                prev_alpha: 100.0,
                alpha: 100.0,
                rule: DotFadeRule::WallSkidRubble,
            });
        }
    }

    /// Exact `elToro.as:30-81` `snort(angle)`: 15 grey `4*u` discs at `20%` alpha, `+5%/tick`, below tank.
    fn emit_toro_snort(&mut self, pose: TankPose, scale: f64, unit: f64, count: usize) {
        let angle = (pose.angle_deg - 90.0).to_radians();
        let (sin_a, cos_a) = angle.sin_cos();
        let el_toro_pos = Point::new(
            pose.position.x + cos_a * scale * 4.5 / 16.0,
            pose.position.y + sin_a * scale * 4.5 / 16.0,
        );
        for _ in 0..count {
            let right_nostril = self.rng.rand_01() > 0.5;
            let (vx, vy, sx, sy) = if right_nostril {
                let a = angle + 0.9;
                (
                    (a.sin() * 5.0 + 2.0 * (self.rng.rand_01() - 0.5)) * unit,
                    (-a.cos() * 5.0 + 2.0 * (self.rng.rand_01() - 0.5)) * unit,
                    el_toro_pos.x + (-cos_a + sin_a) * scale / 16.0,
                    el_toro_pos.y + (-sin_a - cos_a) * scale / 16.0,
                )
            } else {
                let a = angle - 0.9;
                (
                    (-a.sin() * 5.0 + 2.0 * (self.rng.rand_01() - 0.5)) * unit,
                    (a.cos() * 5.0 + 2.0 * (self.rng.rand_01() - 0.5)) * unit,
                    el_toro_pos.x + (-cos_a - sin_a) * scale / 16.0,
                    el_toro_pos.y + (-sin_a + cos_a) * scale / 16.0,
                )
            };
            let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
            self.clouds.push(new_cloud(
                Point::new(sx, sy),
                Point::new(vx, vy),
                unit,
                rgb,
                20.0,
                TORO_SNORT_SMOKE,
            ));
        }
    }

    // --- Drawing routines over `Painter` (caller sets `world_xf` on `painter` beforehand) ---

    pub fn draw_clouds(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        layer: CloudLayer,
        laika: bool,
    ) {
        let snapshot = frame.snapshot;
        let sub = frame.alpha();
        self.checked_disc_ids.clear();
        for bucket in &mut self.disc_buckets {
            bucket.clear();
        }
        for c in &self.clouds {
            if c.style.layer != layer {
                continue;
            }
            let interp_mc_alpha = c.prev_mc_alpha + (c.mc_alpha - c.prev_mc_alpha) * sub;
            let alpha_u8 = opacity(c.stroke_alpha * interp_mc_alpha / 100.0);
            let interp_radius = c.prev_radius + (c.radius - c.prev_radius) * sub;
            if alpha_u8 < 2 || interp_radius <= 0.0 {
                continue;
            }
            let pos = between(c.prev_position, c.position, sub);
            let center = translated(pos, origin);
            let rgb = c.target_body_owner.map_or(c.rgb, |id| {
                TankColors::player_for_snapshot(id, snapshot, laika).body
            });
            let sprite = self
                .disc_sprites
                .entry(rgb)
                .or_insert_with(|| bake_disc_sprite(rgb));
            if !self.checked_disc_ids.contains(&sprite.id) {
                self.checked_disc_ids.push(sprite.id);
                if !painter.has_sprite(sprite.id) {
                    painter.register_sprite(sprite.id, &sprite.bitmap);
                }
            }
            let half = interp_radius as f32 * sprite.pad_ratio;
            let size = half * 2.0;
            let bucket_idx = ((usize::from(alpha_u8) * CLOUD_ALPHA_BUCKET_COUNT) / 256)
                .min(CLOUD_ALPHA_BUCKET_COUNT - 1);
            self.disc_buckets[bucket_idx].push((
                sprite.id,
                center.x as f32 - half,
                center.y as f32 - half,
                size,
            ));
        }

        for (bucket_idx, bucket) in self.disc_buckets.iter_mut().enumerate() {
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

    pub fn draw_dots(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        ground: bool,
        include_t69_death_ray_chips: bool,
        laika: bool,
    ) {
        if self.dots.is_empty() {
            return;
        }
        let snapshot = frame.snapshot;
        let sub = frame.alpha();
        self.checked_disc_ids.clear();
        for bucket in &mut self.disc_buckets {
            bucket.clear();
        }
        for dot in &self.dots {
            if dot.ground != ground || (dot.t69_death_ray_only && !include_t69_death_ray_chips) {
                continue;
            }
            let interp_alpha = dot.prev_alpha + (dot.alpha - dot.prev_alpha) * sub;
            let alpha_u8 = opacity(interp_alpha);
            if alpha_u8 < 2 || dot.radius <= 0.0 {
                continue;
            }
            let pos = between(dot.prev_position, dot.position, sub);
            let center = translated(pos, origin);
            let rgb = match dot.color {
                DotColor::Fixed(c) => c,
                DotColor::OwnerBody(owner) => {
                    TankColors::player_for_snapshot(owner, snapshot, laika).body
                }
            };
            if matches!(dot.rule, DotFadeRule::WallSkidRubble) {
                // gameTank.as:247-249, moveTo(0,0); lineTo(0,1) with round caps.
                painter.stroke_line(
                    center.x as f32, center.y as f32, center.x as f32, (center.y + 1.0) as f32,
                    Rgba::rgba(rgb, alpha_u8), StrokeStyle::round((2.0 * dot.radius) as f32),
                );
                continue;
            }
            let sprite = self
                .disc_sprites
                .entry(rgb)
                .or_insert_with(|| bake_disc_sprite(rgb));
            if !self.checked_disc_ids.contains(&sprite.id) {
                self.checked_disc_ids.push(sprite.id);
                if !painter.has_sprite(sprite.id) {
                    painter.register_sprite(sprite.id, &sprite.bitmap);
                }
            }
            let half = (dot.radius as f32).max(0.45) * sprite.pad_ratio;
            let size = half * 2.0;
            let bucket_idx = ((usize::from(alpha_u8) * CLOUD_ALPHA_BUCKET_COUNT) / 256)
                .min(CLOUD_ALPHA_BUCKET_COUNT - 1);
            self.disc_buckets[bucket_idx].push((
                sprite.id,
                center.x as f32 - half,
                center.y as f32 - half,
                size,
            ));
        }

        for (bucket_idx, bucket) in self.disc_buckets.iter_mut().enumerate() {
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

    pub fn draw_debris(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        if self.debris.is_empty() {
            return;
        }
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let sub = frame.alpha();

        self.debris_fill_batches.reset();
        for bucket in &mut self.debris_stroke_buckets {
            bucket.clear();
        }
        for fragment in &self.debris {
            let interp_alpha = fragment.prev_alpha + (fragment.alpha - fragment.prev_alpha) * sub;
            let alpha = opacity(interp_alpha);
            if alpha == 0 {
                continue;
            }
            let tier = ((usize::from(alpha) * DEBRIS_ALPHA_BUCKET_COUNT) / 256)
                .min(DEBRIS_ALPHA_BUCKET_COUNT - 1);
            let q_alpha = (((tier + 1) * 255) / DEBRIS_ALPHA_BUCKET_COUNT) as u8;

            let pos = between(fragment.prev_position, fragment.position, sub);
            let ang = fragment.prev_angle + (fragment.angle - fragment.prev_angle) * sub;
            let cx = pos.x + origin.x;
            let cy = pos.y + origin.y;
            let (sin, cos) = ang.to_radians().sin_cos();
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
        // `frame_53.as:870`: `f.lineStyle(1, 0, 100)` crisp 1px black outline!
        let debris_stroke = StrokeStyle::round(1.0);
        for (tier, cmds) in self.debris_stroke_buckets.iter().enumerate() {
            if !cmds.is_empty() {
                let q_alpha = (((tier + 1) * 255) / DEBRIS_ALPHA_BUCKET_COUNT) as u8;
                painter.stroke_path(cmds, Rgba::rgba(BLACK, q_alpha), debris_stroke);
            }
        }
    }

    /// Exact `main@2af1767` Death Ray rendering (`crates/tank_debug_app/src/render/vfx.rs:2401-2548`):
    /// - Drawn on `game` above `mazemc` walls and tank barrels.
    /// - 15-tick charging muzzle pulse orb (2 radial-gradient discs + 3..7 dual-stroked lightning spokes).
    /// - 3 solid base/outline strokes (`rgb@65 width+2.8u`, `0x252333@222 width+0.75u`, `rgb@235 width`)
    ///   with `1.0 + 0.14 * sin(active_left * 1.7)` breathing modulation.
    /// - Dual counter-scrolling `55 * unit` repeating linear gradients (`WHITE@235 <-> rgb@235`),
    ///   expanded into exact multi-period stops so Web Canvas 2D matches `tiny-skia` `SpreadMode::Repeat`.
    /// - Wall-intersection 8-segment dual-stroked electric bolts (`rgb@175` + `WHITE@215` hot core).
    pub fn draw_death_rays_2af1767(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        let snapshot = frame.snapshot;
        if snapshot.death_rays().is_empty() {
            return;
        }
        let unit = snapshot.scale() / 50.0;
        let mut pts_buf: Vec<(f32, f32)> = Vec::new();
        let mut repeat_stops: Vec<GradientStop> = Vec::with_capacity(65);
        let mut wall_scratch: Vec<u32> = Vec::new();

        for ray in snapshot.death_rays() {
            let rgb = TankColors::player_for_snapshot(ray.owner, snapshot, laika).energy;
            let center = translated(ray.origin, origin);
            let cx = center.x as f32;
            let cy = center.y as f32;

            if ray.charge_radius > 0.0 {
                let charge_progress = (1.0
                    - f64::from(ray.warmup_left) / f64::from(DEATHRAYWARMUPTIME))
                .clamp(0.15, 1.0);
                let pulse = 1.0 - f64::from(ray.warmup_left % 4) / 4.0;
                let base_r = ray.charge_radius.max(3.5 * unit);
                let outer = (base_r * (1.45 + 0.45 * pulse)) as f32;
                let orb_stops = [
                    GradientStop {
                        offset: 0.0,
                        color: Rgba::rgba(WHITE, 255),
                    },
                    GradientStop {
                        offset: 0.38,
                        color: Rgba::rgba(WHITE, 245),
                    },
                    GradientStop {
                        offset: 0.60,
                        color: Rgba::rgba(rgb, 235),
                    },
                    GradientStop {
                        offset: 0.82,
                        color: Rgba::rgba(rgb, 130),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Rgba::rgba(rgb, 0),
                    },
                ];
                painter.fill_circle_radial_gradient(cx, cy, outer, cx, cy, outer, &orb_stops);

                let ring_alpha =
                    opacity((150.0 + 95.0 * charge_progress) * (1.0 - 0.35 * pulse));
                let ring_r = (base_r * (1.1 + 0.85 * (1.0 - pulse))) as f32;
                let ring_stops = [
                    GradientStop {
                        offset: 0.0,
                        color: Rgba::rgba(WHITE, 0),
                    },
                    GradientStop {
                        offset: 0.64,
                        color: Rgba::rgba(WHITE, ring_alpha),
                    },
                    GradientStop {
                        offset: 0.80,
                        color: Rgba::rgba(rgb, ring_alpha / 2),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Rgba::rgba(rgb, 0),
                    },
                ];
                painter.fill_circle_radial_gradient(cx, cy, ring_r, cx, cy, ring_r, &ring_stops);

                if ray.warmup_left > 0 {
                    let mut charge_rng = SplitMix64::new(
                        effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(16) ^ 0xC4A8_9E11,
                    );
                    let spoke_count = 3 + (charge_progress * 4.0) as usize;
                    let outer_f64 = f64::from(outer);
                    for _ in 0..spoke_count {
                        let a = charge_rng.rand_01() * std::f64::consts::TAU;
                        let reach = outer_f64 * (1.15 + 0.75 * charge_rng.rand_01());
                        let mid_a = a + (charge_rng.rand_01() - 0.5) * 0.55;
                        let mid_r = reach * 0.55;
                        let p0 = (
                            (center.x + a.cos() * reach) as f32,
                            (center.y + a.sin() * reach) as f32,
                        );
                        let p1 = (
                            (center.x + mid_a.cos() * mid_r) as f32,
                            (center.y + mid_a.sin() * mid_r) as f32,
                        );
                        let arc = [p0, p1, (cx, cy)];
                        painter.stroke_polyline(
                            &arc,
                            false,
                            Rgba::rgba(rgb, 175),
                            StrokeStyle::round(((1.35 * unit).max(1.1)) as f32),
                        );
                        painter.stroke_polyline(
                            &arc,
                            false,
                            Rgba::rgba(WHITE, 220),
                            StrokeStyle::round(((0.65 * unit).max(0.55)) as f32),
                        );
                    }
                }
            }

            if ray.thickness <= 0.0 || ray.points.len() < 2 {
                continue;
            }

            let first = translated(ray.points[0], origin);
            let second = translated(ray.points[1], origin);
            pts_buf.clear();
            pts_buf.extend(ray.points.iter().map(|&p| {
                let tp = translated(p, origin);
                (tp.x as f32, tp.y as f32)
            }));

            let width = ray.thickness * (1.0 + 0.14 * (f64::from(ray.active_left) * 1.7).sin());
            painter.stroke_polyline(
                &pts_buf,
                false,
                Rgba::rgba(rgb, 65),
                StrokeStyle::round((width + 2.8 * unit) as f32),
            );
            painter.stroke_polyline(
                &pts_buf,
                false,
                Rgba::rgba(0x252333, 222),
                StrokeStyle::round((width + 0.75 * unit) as f32),
            );
            painter.stroke_polyline(
                &pts_buf,
                false,
                Rgba::rgba(rgb, 235),
                StrokeStyle::round(width as f32),
            );

            let heading_raw = delta(second, first);
            let length = magnitude(heading_raw);
            if length <= f64::EPSILON {
                painter.stroke_polyline(
                    &pts_buf,
                    false,
                    Rgba::WHITE,
                    StrokeStyle::round((width * 0.5) as f32),
                );
                continue;
            }

            let heading = scaled(heading_raw, 1.0 / length);
            let period = (55.0 * unit).max(1.0);
            let scroll = f64::from(ray.active_left) * 5.5 * unit;

            let mut proj_min = 0.0_f64;
            let mut proj_max = 0.0_f64;
            for (i, &(px, py)) in pts_buf.iter().enumerate() {
                let pr = (f64::from(px) - center.x) * heading.x
                    + (f64::from(py) - center.y) * heading.y;
                if i == 0 {
                    proj_min = pr;
                    proj_max = pr;
                } else {
                    proj_min = proj_min.min(pr);
                    proj_max = proj_max.max(pr);
                }
            }

            let c_white = Rgba::rgba(WHITE, 235);
            let c_rgb = Rgba::rgba(rgb, 235);
            for (dir, stroke_w) in [(1.0_f64, width), (-1.0_f64, width * 0.5)] {
                let pad = stroke_w + 4.0;
                let phase_origin = dir * scroll;
                let k_min = ((proj_min - pad - phase_origin) / period).floor() as i32;
                let k_max = (((proj_max + pad - phase_origin) / period).ceil() as i32)
                    .max(k_min + 1)
                    .min(k_min + 64);
                let n_periods = (k_max - k_min) as usize;
                let p0 = phase_origin + f64::from(k_min) * period;
                let p1 = phase_origin + f64::from(k_max) * period;
                let gx0 = (center.x + heading.x * p0) as f32;
                let gy0 = (center.y + heading.y * p0) as f32;
                let gx1 = (center.x + heading.x * p1) as f32;
                let gy1 = (center.y + heading.y * p1) as f32;

                let total_half_steps = 2 * n_periods;
                let denom = total_half_steps as f32;
                repeat_stops.clear();
                for m in 0..=total_half_steps {
                    repeat_stops.push(GradientStop {
                        offset: (m as f32) / denom,
                        color: if m % 2 == 0 { c_white } else { c_rgb },
                    });
                }
                painter.stroke_polyline_linear_gradient(
                    &pts_buf,
                    false,
                    gx0,
                    gy0,
                    gx1,
                    gy1,
                    &repeat_stops,
                    StrokeStyle::round(stroke_w as f32),
                );
            }

            if ray.active_left > 0 {
                let mut arc_rng = SplitMix64::new(
                    effect_tick(snapshot) ^ (ray.owner as u64).rotate_left(24) ^ 0xD3A7_4A1C,
                );
                let w_outer = ((1.5 * unit).max(1.2)) as f32;
                let w_inner = ((0.75 * unit).max(0.65)) as f32;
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
                                    let mut bolt = [(0.0f32, 0.0f32); 9];
                                    let mut cur = translated(hit, origin);
                                    bolt[0] = (cur.x as f32, cur.y as f32);
                                    for slot in bolt.iter_mut().skip(1) {
                                        cur = Point::new(
                                            cur.x + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                            cur.y + (arc_rng.rand_01() * 10.0 - 5.0) * unit,
                                        );
                                        *slot = (cur.x as f32, cur.y as f32);
                                    }
                                    painter.stroke_polyline(
                                        &bolt,
                                        false,
                                        Rgba::rgba(rgb, 175),
                                        StrokeStyle::round(w_outer),
                                    );
                                    painter.stroke_polyline(
                                        &bolt,
                                        false,
                                        Rgba::rgba(WHITE, 215),
                                        StrokeStyle::round(w_inner),
                                    );
                                }
                            }
                        },
                    );
                }
            }
        }
    }

    /// Draws `main@2af1767` `SparkColor::WallChip` (`0x4D4D4D` diamond chips + motion streak tails) on `game`.
    pub fn draw_legacy_wall_chips(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
    ) {
        if self.legacy_wall_chips.is_empty() {
            return;
        }
        let sub = frame.alpha();
        for chip in &self.legacy_wall_chips {
            let age_f = (f64::from(chip.age) + (sub - 1.0)).clamp(0.0, f64::from(chip.lifetime));
            let life = (1.0 - age_f / f64::from(chip.lifetime)).clamp(0.0, 1.0);
            if life <= 0.0 {
                continue;
            }
            let radius = chip.radius * (0.45 + life * 0.55);
            let pos = between(chip.prev_position, chip.position, sub);
            let center = translated(pos, origin);
            let angle = chip.velocity.y.atan2(chip.velocity.x).to_degrees();
            let points = [(1.27, 0.0), (0.0, 0.85), (-1.04, 0.0), (0.0, -0.72)].map(|(x, y)| {
                let p = local(center, angle, radius, x, y);
                (p.x as f32, p.y as f32)
            });
            let tail_alpha = (235.0 * life * 0.22) as u8;
            if tail_alpha >= 4 {
                let tail = translated(center, scaled(chip.velocity, -0.56));
                painter.stroke_line(
                    tail.x as f32,
                    tail.y as f32,
                    center.x as f32,
                    center.y as f32,
                    Rgba::rgba(WALL_CHIP_RGB, tail_alpha),
                    StrokeStyle::solid(radius as f32),
                );
            }
            let fill_alpha = (235.0 * life.sqrt()).round().clamp(0.0, 255.0) as u8;
            if fill_alpha > 0 {
                painter.fill_polygon(&points, Rgba::rgba(WALL_CHIP_RGB, fill_alpha));
            }
        }
    }

    /// `T6.9` `deathRay.as` experimental rendering on `mazebg` (below `mazemc` walls),
    /// retained for live Old/New A/B switching on the `?vfx=1` showcase:
    /// - Zero muzzle charge orb or radial spokes during `warmup_left > 0`.
    /// - Dual counter-scrolling 10-stop linear gradient (`owner_rot + 90°` full width + `owner_rot - 90°` half width).
    /// - 1-tick 8-segment solid `owner.turretColor` jagged electric arcs at wall-pierce `collisionPoints`.
    pub fn draw_death_rays_t69(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        if self.death_rays.is_empty() {
            return;
        }
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let sub = frame.alpha();
        let sub_f32 = sub as f32;
        let half_box = (750.0 * unit) as f32;

        let mut pts_buf: Vec<(f32, f32)> = Vec::new();
        let mut stops = [GradientStop {
            offset: 0.0,
            color: Rgba::WHITE,
        }; 10];

        for state in &self.death_rays {
            let owner_rgb = TankColors::player_for_snapshot(state.owner, snapshot, laika).turret;

            // Draw 1-tick solid `ownerColor` wall-pierce jagged electric arcs (`deathRay.as:196-223`).
            for arc in &state.arcs {
                let mut arc_pts = [(0.0f32, 0.0f32); 9];
                for (dst, &src) in arc_pts.iter_mut().zip(&arc.points) {
                    let tp = translated(src, origin);
                    *dst = (tp.x as f32, tp.y as f32);
                }
                painter.stroke_polyline(
                    &arc_pts,
                    false,
                    Rgba::rgb(owner_rgb),
                    StrokeStyle::round((arc.width as f32).max(0.8)),
                );
            }

            let thickness =
                state.prev_thickness + (state.curr_thickness - state.prev_thickness) * sub;
            if thickness <= 0.02 || state.points.len() < 2 {
                continue;
            }

            pts_buf.clear();
            pts_buf.extend(state.points.iter().map(|&p| {
                let tp = translated(p, origin);
                (tp.x as f32, tp.y as f32)
            }));

            state.build_stops(sub_f32, owner_rgb, &mut stops);

            let orig = translated(state.origin, origin);
            let ox = orig.x as f32;
            let oy = orig.y as f32;
            let r1 = (state.owner_angle_deg + 90.0).to_radians();
            let (sin_r1, cos_r1) = (r1.sin() as f32, r1.cos() as f32);
            let x0 = ox - half_box * cos_r1;
            let y0 = oy - half_box * sin_r1;
            let x1 = ox + half_box * cos_r1;
            let y1 = oy + half_box * sin_r1;

            let outer_w = thickness as f32;
            let inner_w = (0.5 * thickness) as f32;

            // Pass 1 (`deathRay.as:348-357`): full width along `owner_rot + 90°`.
            painter.stroke_polyline_linear_gradient(
                &pts_buf,
                false,
                x0,
                y0,
                x1,
                y1,
                &stops,
                StrokeStyle::round(outer_w),
            );
            // Pass 2 (`deathRay.as:358-367`): half width along `owner_rot - 90°` (exact opposite gradient axis!).
            if inner_w > 0.05 {
                painter.stroke_polyline_linear_gradient(
                    &pts_buf,
                    false,
                    x1,
                    y1,
                    x0,
                    y0,
                    &stops,
                    StrokeStyle::round(inner_w),
                );
            }
        }
    }

    /// Authentic Flash 32 `B9` Shield (`shield.as:30-98`): `35 * unit` radius bubble with
    /// two `baseColor` radial-cutout layers + central white pulse ring on `game`.
    pub fn draw_shields(
        &mut self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        if self.shield_domes.is_empty() {
            return;
        }
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let sub = frame.alpha();
        let sub_f32 = sub as f32;
        let grad_outer_r = (140.0 * unit) as f32; // `w = 4 * SHIELDSIZE * unit => outer_r = w/2 = 140 * unit`

        for dome in &self.shield_domes {
            let radius = dome.prev_radius + (dome.curr_radius - dome.prev_radius) * sub;
            if radius <= 0.2 {
                continue;
            }
            let world_center = snapshot
                .tanks()
                .get(dome.owner)
                .filter(|t| t.alive)
                .map_or(dome.center, |tank| frame.tank_pose(dome.owner, tank.pose).position);
            let center = translated(world_center, origin);
            let cx = center.x as f32;
            let cy = center.y as f32;
            let r = radius as f32;
            let base_rgb = TankColors::player_for_snapshot(dome.owner, snapshot, laika).body;

            // Draw the 2 shield layers (`layerAlphas = [0, 0, 70%, 30%, 30%]`).
            for layer in &dome.layers {
                if let Some(hit_off) = layer.impact_offset {
                    let f1 = layer.prev_fractions[1]
                        + (layer.fractions[1] - layer.prev_fractions[1]) * sub_f32;
                    if f1 >= 140.0 {
                        // Layer has finished peeling off the opposite rim.
                        continue;
                    }
                    let f2 = layer.prev_fractions[2]
                        + (layer.fractions[2] - layer.prev_fractions[2]) * sub_f32;
                    let f3 = layer.prev_fractions[3]
                        + (layer.fractions[3] - layer.prev_fractions[3]) * sub_f32;
                    let stops = [
                        GradientStop {
                            offset: 0.0,
                            color: Rgba::rgba(base_rgb, 0),
                        },
                        GradientStop {
                            offset: (f1 / 255.0).clamp(0.0, 1.0),
                            color: Rgba::rgba(base_rgb, 0),
                        },
                        GradientStop {
                            offset: (f2 / 255.0).clamp(0.0, 1.0),
                            color: Rgba::rgba(base_rgb, 179),
                        },
                        GradientStop {
                            offset: (f3 / 255.0).clamp(0.0, 1.0),
                            color: Rgba::rgba(base_rgb, 77),
                        },
                        GradientStop {
                            offset: (250.0 / 255.0),
                            color: Rgba::rgba(base_rgb, 77),
                        },
                    ];
                    painter.fill_circle_radial_gradient(
                        cx,
                        cy,
                        r,
                        cx + hit_off.x as f32,
                        cy + hit_off.y as f32,
                        grad_outer_r,
                        &stops,
                    );
                } else {
                    // Unhit layer sits inside the uniform 30% pad region (`77 / 255`).
                    painter.fill_circle(cx, cy, r, Rgba::rgba(base_rgb, 77));
                }
            }

            // Central white wave (`waveAlphas = [0, 0, wave_alpha, 0, 0]`, `waveFractions = [0, f1, f2, f3, 250]`).
            let peak_a =
                dome.prev_wave_alpha + (dome.wave_alpha - dome.prev_wave_alpha) * sub_f32;
            let peak_u8 = opacity(f64::from(peak_a));
            if peak_u8 > 1 {
                let wf1 = dome.prev_wave_fractions[1]
                    + (dome.wave_fractions[1] - dome.prev_wave_fractions[1]) * sub_f32;
                let wf2 = dome.prev_wave_fractions[2]
                    + (dome.wave_fractions[2] - dome.prev_wave_fractions[2]) * sub_f32;
                let wf3 = dome.prev_wave_fractions[3]
                    + (dome.wave_fractions[3] - dome.prev_wave_fractions[3]) * sub_f32;
                let wave_stops = [
                    GradientStop {
                        offset: 0.0,
                        color: Rgba::rgba(WHITE, 0),
                    },
                    GradientStop {
                        offset: (wf1 / 255.0).clamp(0.0, 1.0),
                        color: Rgba::rgba(WHITE, 0),
                    },
                    GradientStop {
                        offset: (wf2 / 255.0).clamp(0.0, 1.0),
                        color: Rgba::rgba(WHITE, peak_u8),
                    },
                    GradientStop {
                        offset: (wf3 / 255.0).clamp(0.0, 1.0),
                        color: Rgba::rgba(WHITE, 0),
                    },
                    GradientStop {
                        offset: 250.0 / 255.0,
                        color: Rgba::rgba(WHITE, 0),
                    },
                ];
                painter.fill_circle_radial_gradient(cx, cy, r, cx, cy, grad_outer_r, &wave_stops);
            }
        }
    }

    /// Authentic `elToro.as:4-28` `trail`: solid `owner.baseColor` quads `[a, b, c, d]` below tank,
    /// fading `80% -> 60% -> 40% -> 20% -> 0%` smoothly across 120 Hz sub-ticks!
    pub fn draw_toro_trails(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        let snapshot = frame.snapshot;
        let sub = frame.alpha();
        for trail in snapshot.toro_trails().iter().rev() {
            // At integer tick (`sub == 1.0`), `age = 0..3` -> `80%, 60%, 40%, 20%`; across sub-ticks `0..1`, interpolates smoothly!
            let age_interp = (f64::from(trail.age) + (sub - 1.0)).max(0.0);
            let alpha_pct = (80.0 - age_interp * 20.0).clamp(0.0, 80.0);
            let alpha = opacity(alpha_pct);
            if alpha == 0 {
                continue;
            }
            let rgb = TankColors::player_for_snapshot(trail.owner, snapshot, laika).body;
            let quad = trail.corners.map(|pt| {
                let tp = translated(pt, origin);
                (tp.x as f32, tp.y as f32)
            });
            painter.fill_polygon(&quad, Rgba::rgba(rgb, alpha));
        }
    }

    /// Draws legacy `main@2af1767` orange muzzle flash stars (`blast_only == false`) and radial
    /// blast fireballs (`blast_only == true`) when `style == Desktop2af1767` in `?vfx=1`.
    pub fn draw_legacy_flashes(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        blast_only: bool,
    ) {
        if self.style != DeathRayRenderStyle::Desktop2af1767 || self.legacy_flashes.is_empty() {
            return;
        }
        let sub = frame.alpha();
        for flash in &self.legacy_flashes {
            if flash.muzzle_angle.is_none() != blast_only {
                continue;
            }
            let age_f = (f64::from(flash.age) + (sub - 1.0)).clamp(0.0, f64::from(flash.lifetime));
            let progress = (age_f / f64::from(flash.lifetime.max(1))).clamp(0.0, 1.0);
            let alpha = (255.0 * (1.0 - progress)).round().clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }
            let radius = flash.radius * (1.0 + progress);
            let center = translated(flash.position, origin);
            if let Some(angle) = flash.muzzle_angle {
                let pts = [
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
                    let p = local(center, angle, radius, x, y);
                    (p.x as f32, p.y as f32)
                });
                painter.fill_polygon(&pts, Rgba::rgba(0xFFAE39, alpha));
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (0.35 * radius) as f32,
                    Rgba::rgba(WHITE, alpha),
                );
            } else {
                let cx = center.x as f32;
                let cy = center.y as f32;
                let r = radius as f32;
                let stops = [
                    GradientStop {
                        offset: 0.0,
                        color: Rgba::rgba(WHITE, alpha),
                    },
                    GradientStop {
                        offset: 0.22,
                        color: Rgba::rgba(0xFFEDCC, alpha),
                    },
                    GradientStop {
                        offset: 0.45,
                        color: Rgba::rgba(0xFFBD79, alpha / 2),
                    },
                    GradientStop {
                        offset: 0.69,
                        color: Rgba::rgba(0xEE6540, alpha / 5),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Rgba::rgba(0xEE6540, 0),
                    },
                ];
                painter.fill_circle_radial_gradient(cx, cy, r, cx, cy, r, &stops);
            }
        }
    }

    /// Authentic `rCSignal.as` rear-antenna `90°` 11-stop radial-gradient cone + 10-tick collapse fade-out.
    #[allow(clippy::needless_range_loop)]
    pub fn draw_remote_waves(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
    ) {
        if self.style == DeathRayRenderStyle::Desktop2af1767 {
            let snapshot = frame.snapshot;
            let unit = snapshot.scale() / 50.0;
            let mut arc_pts = [(0.0f32, 0.0f32); 13];
            for sig in snapshot.remote_signals() {
                let center = translated(sig.source, origin);
                let aim = delta(sig.target, sig.source);
                let base_ang = aim.y.atan2(aim.x);
                let max_r = magnitude(aim).min(70.0 * unit).max(6.0 * unit);
                let rgb = TankColors::player_for_snapshot(sig.owner, snapshot, laika).energy;
                for band in 0..3u32 {
                    let t = ((sig.phase + f64::from(band) / 3.0) % 1.0).clamp(0.05, 1.0);
                    let r = max_r * t;
                    let a = ((1.0 - t) * 190.0).round().clamp(0.0, 255.0) as u8;
                    if a < 4 {
                        continue;
                    }
                    let half = std::f64::consts::FRAC_PI_6;
                    for (k, slot) in arc_pts.iter_mut().enumerate() {
                        let ang = base_ang - half + (k as f64 / 12.0) * (2.0 * half);
                        *slot = (
                            (center.x + ang.cos() * r) as f32,
                            (center.y + ang.sin() * r) as f32,
                        );
                    }
                    painter.stroke_polyline(
                        &arc_pts,
                        false,
                        Rgba::rgba(rgb, a),
                        StrokeStyle::round((1.8 * unit) as f32),
                    );
                }
            }
            return;
        }
        if self.rc_signals.is_empty() {
            return;
        }
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let sub = frame.alpha();
        let sub_f32 = sub as f32;
        let mut cmds = Vec::with_capacity(18);
        let mut stops = [GradientStop {
            offset: 0.0,
            color: Rgba::TRANSPARENT,
        }; 11];

        for state in &self.rc_signals {
            let master_a = (state.prev_master_alpha
                + (state.master_alpha - state.prev_master_alpha) * sub_f32)
                / 100.0;
            if master_a <= 0.005 {
                continue;
            }
            let angle_size =
                state.prev_angle_size + (state.angle_size - state.prev_angle_size) * sub;

            let (tank_center, antenna_world) = snapshot
                .tanks()
                .get(state.owner)
                .filter(|t| t.alive)
                .map_or((state.last_tank_center, state.last_antenna_pos), |tank| {
                    let pose = frame.tank_pose(tank.id, tank.pose);
                    (
                        pose.position,
                        local(pose.position, pose.angle_deg, unit, 0.0, 10.0),
                    )
                });
            let target_world = if state.active_this_tick {
                snapshot
                    .projectiles()
                    .iter()
                    .enumerate()
                    .find(|(_, shot)| {
                        shot.kind == ProjectileKind::RcMissile && shot.owner == state.owner
                    })
                    .map_or(state.last_target_pos, |(index, &shot)| {
                        frame.projectile(index, shot).position
                    })
            } else {
                state.last_target_pos
            };

            let from = translated(antenna_world, origin);
            let aim_delta = delta(target_world, tank_center);
            let angle = aim_delta.y.atan2(aim_delta.x);
            let sector_r = magnitude(aim_delta).min(70.0) * unit;

            let rgb = TankColors::player_for_snapshot(state.owner, snapshot, laika).turret;
            for i in 0..11 {
                let f = state.prev_fractions[i]
                    + (state.fractions[i] - state.prev_fractions[i]) * sub_f32;
                let a =
                    state.prev_alphas[i] + (state.alphas[i] - state.prev_alphas[i]) * sub_f32;
                stops[i] = GradientStop {
                    offset: (f / 255.0).clamp(0.0, 1.0),
                    color: Rgba::rgba(rgb, opacity(f64::from(a * master_a))),
                };
            }

            // Exact `rCSignal.as:151-160`: steps `local_ang` from `+angleSize/2` by `-0.2` rad to `-angleSize/2`.
            cmds.clear();
            cmds.push(PathCmd::MoveTo(from.x as f32, from.y as f32));
            let half = 0.5 * angle_size;
            let mut local_ang = half;
            while local_ang > -half {
                let a = angle + local_ang;
                let px = (from.x + a.cos() * sector_r) as f32;
                let py = (from.y + a.sin() * sector_r) as f32;
                cmds.push(PathCmd::LineTo(px, py));
                local_ang -= 0.2;
            }
            let end_a = angle - half;
            cmds.push(PathCmd::LineTo(
                (from.x + end_a.cos() * sector_r) as f32,
                (from.y + end_a.sin() * sector_r) as f32,
            ));
            cmds.push(PathCmd::Close);

            painter.fill_path_radial_gradient(
                &cmds,
                from.x as f32,
                from.y as f32,
                (2.0 * sector_r) as f32,
                &stops,
            );
        }
    }

    /// Authentic `aimer.as:90-98`: 100 steps (`2 * unit` each), each independently `30%` lit (`rand > 0.7`),
    /// drawn with `3 * unit` `rgba(0,0,0,76)` round under-stroke + `2 * unit` `owner.turretColor` round core.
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
                    Rgba::rgba(BLACK, 76),
                    StrokeStyle::round((3.0 * unit) as f32),
                );
                let turret = TankColors::player_for_snapshot(mark.owner, snapshot, laika).turret;
                painter.stroke_path(
                    &cmds,
                    Rgba::rgb(turret),
                    StrokeStyle::round((2.0 * unit) as f32),
                );
            }
        }
    }

    /// Authentic `laser.as:103-120` (`3 * unit` `30%` black under-stroke + `2 * unit` `100%` `turretColor` core)
    /// with 120 Hz arc-length sub-tick head/tail glide around wall bounce vertices!
    pub(crate) fn flash_laser_owner_mask(&self, frame: RenderFrame<'_>) -> u16 {
        let mut mask = 0;
        if self.style == DeathRayRenderStyle::T69FlashCode {
            for beam in frame.snapshot.lasers() {
                mask |= 1u16 << beam.owner;
            }
            if frame.alpha() < 0.999 && !frame.snapshot.frozen() {
                for beam in &self.prev_lasers {
                    mask |= 1u16 << beam.owner;
                }
            }
        }
        mask
    }

    pub(crate) fn draw_lasers(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
        only_owner: Option<usize>,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let sub = frame.alpha();
        let mut pts: Vec<(f32, f32)> = Vec::new();
        let mut matched_prev = [false; 16];

        for beam in snapshot.lasers() {
            if only_owner.is_some_and(|owner| owner != beam.owner) { continue; }
            if beam.points.len() < 2 {
                continue;
            }
            pts.clear();
            if sub < 0.999 {
                let prev_match = self
                    .prev_lasers
                    .iter()
                    .enumerate()
                    .find(|(idx, old)| {
                        *idx < matched_prev.len()
                            && !matched_prev[*idx]
                            && old.owner == beam.owner
                            && old.points.len() >= 2
                    });
                if let Some((idx, old)) = prev_match {
                    matched_prev[idx] = true;
                    interpolate_laser_polyline(&old.points, &beam.points, sub, origin, &mut pts);
                } else {
                    // Birth tick (`0 -> L_curr` head emergence from muzzle):
                    slice_polyline_prefix(&beam.points, sub, origin, &mut pts);
                }
            } else {
                pts.extend(beam.points.iter().map(|&p| {
                    let tp = translated(p, origin);
                    (tp.x as f32, tp.y as f32)
                }));
            }

            if pts.len() >= 2 {
                let turret = TankColors::player_for_snapshot(beam.owner, snapshot, laika).turret;
                painter.stroke_polyline(
                    &pts,
                    false,
                    Rgba::rgba(BLACK, 76),
                    StrokeStyle::round((3.0 * unit) as f32),
                );
                painter.stroke_polyline(
                    &pts,
                    false,
                    Rgba::rgb(turret),
                    StrokeStyle::round((2.0 * unit) as f32),
                );
                if self.style == DeathRayRenderStyle::Desktop2af1767 {
                    painter.stroke_polyline(
                        &pts,
                        false,
                        Rgba::rgba(WHITE, 185),
                        StrokeStyle::round((0.8 * unit) as f32),
                    );
                }
            }
        }

        // Retracting tail on the final tick when a laser disappears from `snapshot.lasers()` (`L_prev -> 0`).
        if sub < 0.999 && !snapshot.frozen() {
            for (idx, old) in self.prev_lasers.iter().enumerate() {
                if only_owner.is_some_and(|owner| owner != old.owner) { continue; }
                let already_matched = idx < matched_prev.len() && matched_prev[idx];
                if already_matched || old.points.len() < 2 {
                    continue;
                }
                if snapshot.lasers().iter().any(|b| b.owner == old.owner) {
                    continue;
                }
                pts.clear();
                slice_polyline_suffix(&old.points, 1.0 - sub, origin, &mut pts);
                if pts.len() >= 2 {
                    let turret = TankColors::player_for_snapshot(old.owner, snapshot, laika).turret;
                    painter.stroke_polyline(
                        &pts,
                        false,
                        Rgba::rgba(BLACK, 76),
                        StrokeStyle::round((3.0 * unit) as f32),
                    );
                    painter.stroke_polyline(
                        &pts,
                        false,
                        Rgba::rgb(turret),
                        StrokeStyle::round((2.0 * unit) as f32),
                    );
                    if self.style == DeathRayRenderStyle::Desktop2af1767 {
                        painter.stroke_polyline(
                            &pts,
                            false,
                            Rgba::rgba(WHITE, 185),
                            StrokeStyle::round((0.8 * unit) as f32),
                        );
                    }
                }
            }
        }
    }
}

fn polyline_length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| distance(w[0], w[1])).sum()
}

fn slice_polyline_prefix(
    points: &[Point],
    fraction: f64,
    origin: Point,
    out: &mut Vec<(f32, f32)>,
) {
    let total = polyline_length(points);
    let target = (total * fraction.clamp(0.02, 1.0)).max(1e-3);
    let start = translated(points[0], origin);
    out.push((start.x as f32, start.y as f32));
    let mut acc = 0.0;
    for pair in points.windows(2) {
        let seg = distance(pair[0], pair[1]);
        if seg <= 1e-9 {
            continue;
        }
        if acc + seg >= target {
            let t = ((target - acc) / seg).clamp(0.0, 1.0);
            let p = translated(between(pair[0], pair[1], t), origin);
            out.push((p.x as f32, p.y as f32));
            return;
        }
        acc += seg;
        let p = translated(pair[1], origin);
        out.push((p.x as f32, p.y as f32));
    }
}

fn slice_polyline_suffix(
    points: &[Point],
    keep_fraction: f64,
    origin: Point,
    out: &mut Vec<(f32, f32)>,
) {
    let total = polyline_length(points);
    let skip = total * (1.0 - keep_fraction.clamp(0.02, 1.0));
    let mut acc = 0.0;
    let mut started = false;
    for pair in points.windows(2) {
        let seg = distance(pair[0], pair[1]);
        if seg <= 1e-9 {
            continue;
        }
        if !started {
            if acc + seg >= skip {
                let t = ((skip - acc) / seg).clamp(0.0, 1.0);
                let p0 = translated(between(pair[0], pair[1], t), origin);
                let p1 = translated(pair[1], origin);
                out.push((p0.x as f32, p0.y as f32));
                if t < 0.9999 {
                    out.push((p1.x as f32, p1.y as f32));
                }
                started = true;
            }
            acc += seg;
        } else {
            let p1 = translated(pair[1], origin);
            out.push((p1.x as f32, p1.y as f32));
        }
    }
}

fn interpolate_laser_polyline(
    prev_pts: &[Point],
    curr_pts: &[Point],
    sub: f64,
    origin: Point,
    out: &mut Vec<(f32, f32)>,
) {
    let prev_len = polyline_length(prev_pts);
    let curr_len = polyline_length(curr_pts);
    let same_tail = distance(prev_pts[0], curr_pts[0]) <= 1e-3;
    let same_head = distance(*prev_pts.last().unwrap(), *curr_pts.last().unwrap()) <= 1e-3;

    if same_tail && curr_len >= prev_len {
        let target_len = prev_len + (curr_len - prev_len) * sub;
        let frac = if curr_len > 1e-6 {
            target_len / curr_len
        } else {
            1.0
        };
        slice_polyline_prefix(curr_pts, frac, origin, out);
    } else if same_head && prev_len >= curr_len {
        let target_len = prev_len + (curr_len - prev_len) * sub;
        let keep_frac = if prev_len > 1e-6 {
            target_len / prev_len
        } else {
            1.0
        };
        slice_polyline_suffix(prev_pts, keep_frac, origin, out);
    } else {
        // Simultaneous head advance & tail shift (if ever present): slice suffix+prefix on combined path.
        out.extend(curr_pts.iter().map(|&p| {
            let tp = translated(p, origin);
            (tp.x as f32, tp.y as f32)
        }));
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

fn new_cloud(
    position: Point,
    velocity: Point,
    unit: f64,
    rgb: u32,
    stroke_alpha: f64,
    style: CloudStyle,
) -> Cloud {
    let radius = style.diameter * unit / 2.0;
    Cloud {
        prev_position: position,
        position,
        velocity,
        rgb,
        target_body_owner: None,
        stroke_alpha,
        prev_mc_alpha: 100.0,
        mc_alpha: 100.0,
        prev_radius: radius,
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

/// Exact `aimer.as:34-99` segment builder: 100 substeps of `2 * unit`, each step independently
/// `rng.rand_01() > 0.7` (`30%` lit), with full `2 * unit` sub-segment coverage when lit.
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
                lit = rng.rand_01() > 0.7;
                if lit {
                    let start = translated(between(p0, p1, covered / length), origin);
                    out.push(PathCmd::MoveTo(start.x as f32, start.y as f32));
                }
            }
            let step = remaining.min(length - covered);
            covered += step;
            remaining -= step;
            if lit && step > 1e-9 {
                let end = translated(between(p0, p1, covered / length), origin);
                out.push(PathCmd::LineTo(end.x as f32, end.y as f32));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput};

    #[test]
    fn crisp_disc_baker_produces_flat_opaque_interior_and_clean_transparent_border() {
        let disc = bake_disc_sprite(0xFF5533);
        assert_eq!((disc.bitmap.width, disc.bitmap.height), (64, 64));
        // Corner pixel (0, 0) must be completely transparent.
        assert_eq!(&disc.bitmap.data[0..4], &[0, 0, 0, 0]);
        // Both center (32, 32) and 85%-radius interior (32 + 25, 32) must be flat full-alpha 255!
        for px in [32usize, 32 + 25] {
            let idx = (32 * 64 + px) * 4;
            assert_eq!(disc.bitmap.data[idx], 0xFF);
            assert_eq!(disc.bitmap.data[idx + 1], 0x55);
            assert_eq!(disc.bitmap.data[idx + 2], 0x33);
            assert_eq!(disc.bitmap.data[idx + 3], 255);
        }
    }

    #[test]
    fn aimer_samples_one_hundred_independent_segments_across_a_reflection() {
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
    fn open_space_driving_emits_zero_dust_while_wall_scraping_emits_skid_smoke_and_rubble() {
        let passages: Vec<_> = (1..6)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(6, 1, &passages).unwrap();
        let s = maze.scale();
        // P0 centered in corridor (open air), P1 angled into bottom wall (`y = s`).
        let spawns = [
            TankPose::new(Point::new(0.6 * s, 0.50 * s), 90.0),
            TankPose::new(Point::new(3.0 * s, 0.50 * s), 90.0),
        ];
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());

        let fwd = TankInput {
            forward: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        for _ in 0..8 {
            battle.step(&[fwd, idle]).unwrap();
            vfx.update(&battle.snapshot());
        }
        assert_eq!(
            vfx.cloud_count(),
            0,
            "open-space tank movement must NOT emit fake dust clouds"
        );
        assert_eq!(
            vfx.spark_count(),
            0,
            "open-space tank movement must NOT emit rubble sparks"
        );

        // Now drive P0 diagonally into the bottom wall until scraping!
        let steer_into_wall = TankInput {
            forward: true,
            right: true,
            ..idle
        };
        for _ in 0..18 {
            battle.step(&[steer_into_wall, idle]).unwrap();
            vfx.update(&battle.snapshot());
        }
        assert!(
            vfx.cloud_count() > 0,
            "scraping a maze wall must emit mazebg skid smoke discs"
        );
    }

    #[test]
    fn eight_ticks_parallel_wall_and_center_never_guess_a_skid() {
        let p: Vec<_> = (1..6).map(|x| (Cell::new(x-1, 0), Cell::new(x, 0))).collect();
        let maze = Maze::from_passages(6, 1, &p).unwrap();
        let s = maze.scale();
        for (smooth, y, heading, pushes_wall) in [
            (true, 0.23, 90.0, false), (false, 0.23, 90.0, false),
            (true, 0.5, 90.0, false), (false, 0.5, 90.0, false),
            (true, 0.5, 0.0, true),
        ] {
            let mut battle = Battle::new(maze.clone(), BattleSettings {
                use_smooth_collision: smooth, ..BattleSettings::default()
            }, &[
                TankPose::new(Point::new(s, y*s), heading),
                TankPose::new(Point::new(5.5*s, 0.5*s), 270.0),
            ]).unwrap();
            let keys = [TankInput {forward: true, ..TankInput::default()}, TankInput::default()];
            if pushes_wall {
                for _ in 0..16 { battle.step(&keys).unwrap(); }
            }
            let mut v = Vfx::new();
            v.update(&battle.snapshot());
            for tick in 1..=8 {
                battle.step(&keys).unwrap();
                let snap = battle.snapshot();
                assert_eq!(snap.tanks()[0].skid_move_step.is_some(), pushes_wall);
                v.update(&snap);
                if pushes_wall { assert!(v.cloud_count() >= 2*tick); }
                else { assert_eq!((v.cloud_count(), v.spark_count()), (0, 0)); }
            }
            if pushes_wall { assert!(v.spark_count() > 0); }
        }
    }

    #[test]
    fn toro_dots_use_actual_contact_and_outgoing_substep_not_nearest_bullet() {
        let p: Vec<_> = (1..6).map(|x| (Cell::new(x-1, 0), Cell::new(x, 0))).collect();
        let maze = Maze::from_passages(6, 1, &p).unwrap();
        let s = maze.scale();
        let mut b = Battle::new(maze, BattleSettings::default(), &[
            TankPose::new(Point::new(2.5*s, 0.5*s), 90.0),
            TankPose::new(Point::new(4.0*s, 0.55*s), 270.0),
        ]).unwrap();
        assert!(b.set_equipment(0, Some(EquipmentKind::ElToro)));
        let mut v = Vfx::new();
        v.update(&b.snapshot());
        let idle = TankInput::default();
        for i in 0..40 {
            b.step(&[idle, TankInput { fire: i == 0, ..idle }]).unwrap();
            let snap = b.snapshot();
            v.update(&snap);
            if let Some(&(at, vel)) = snap.tanks()[0].toro_hits.first() {
                // Off-center impact, not the midpoint of both horns.
                assert!((at.y - snap.tanks()[0].pose.position.y).abs() > 0.02*s);
                let birth: Vec<_> = v.dots.iter().filter(|d|
                    matches!(d.color, DotColor::OwnerBody(0)) && d.prev_position == at).collect();
                assert_eq!(birth.len(), 10);
                for d in birth {
                    let jitter_speed = magnitude(delta(d.velocity, scaled(vel, 2.0))) / (s/50.0);
                    assert!((0.5..=1.5).contains(&jitter_speed));
                }
                let count = v.dots.len();
                v.update(&snap);
                assert_eq!(v.dots.len(), count);
                return;
            }
        }
        panic!("no actual horn contact");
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
    fn batched_clouds_dots_debris_and_shield_hexes_cap_draw_calls_and_alpha_switches() {
        use std::collections::HashSet;
        use crate::painter::{Affine2d, LayerKey, TextStyle};

        #[derive(Default)]
        struct BatchSpyPainter {
            sprites: HashSet<SpriteId>,
            fill_path_calls: usize,
            stroke_path_calls: usize,
            fill_polygon_calls: usize,
            radial_circle_calls: usize,
            alpha_switches: usize,
            last_alpha: Option<u32>,
            rubble: Vec<(f32, f32, Rgba, StrokeStyle)>,
            gradient_radius: Vec<f32>,
        }

        impl BatchSpyPainter {
            fn clear_counters(&mut self) {
                self.fill_path_calls = 0;
                self.stroke_path_calls = 0;
                self.fill_polygon_calls = 0;
                self.radial_circle_calls = 0;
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
            fn fill_circle_radial_gradient(
                &mut self,
                _cx: f32,
                _cy: f32,
                _r: f32,
                _grad_cx: f32,
                _grad_cy: f32,
                _grad_r: f32,
                _stops: &[GradientStop],
            ) {
                self.radial_circle_calls += 1;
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
            fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, stroke: StrokeStyle) {
                self.rubble.push((x1-x0, y1-y0, c, stroke));
            }
            fn fill_path_radial_gradient(&mut self, _: &[PathCmd], _: f32, _: f32, radius: f32, _: &[GradientStop]) {
                self.gradient_radius.push(radius);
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
        let spawns = [1u32, 2u32]
            .map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());

        let idle = TankInput::default();
        let fire = TankInput { fire: true, ..idle };
        for t in 0..18 {
            battle
                .step(&[if t == 10 { fire } else { idle }, idle])
                .unwrap();
            vfx.update(&battle.snapshot());
        }
        let snap = battle.snapshot();
        let unit = snap.scale() / 50.0;
        vfx.notify_tank_destroyed(0, snap.tanks()[0].pose.position, unit);
        assert!(vfx.cloud_count() >= 10);
        assert!(vfx.spark_count() >= 50);
        assert!(vfx.debris_count() >= 8);

        let mut spy = BatchSpyPainter::default();
        let origin = Point::new(12.0, 18.0);
        let frame = RenderFrame::still(&snap);

        vfx.draw_clouds(&mut spy, frame, origin, CloudLayer::AboveTanks, false);
        assert!((1..=CLOUD_ALPHA_BUCKET_COUNT).contains(&spy.alpha_switches));

        spy.clear_counters();
        vfx.draw_dots(&mut spy, frame, origin, false, false, false);
        assert!((1..=CLOUD_ALPHA_BUCKET_COUNT).contains(&spy.alpha_switches));

        spy.clear_counters();
        vfx.draw_debris(&mut spy, frame, origin, false);
        assert_eq!(spy.fill_polygon_calls, 0);
        assert!((1..=16).contains(&spy.fill_path_calls));
        assert!((1..=16).contains(&spy.stroke_path_calls));

        spy.clear_counters();
        vfx.draw_shields(&mut spy, frame, origin, false);
        assert!(spy.radial_circle_calls >= 2);

        for _ in 0..16 { vfx.emit_wall_skid_marks_exact(snap.tanks()[0].pose, 1.0, unit); }
        spy.rubble.clear();
        vfx.draw_dots(&mut spy, frame, origin, true, false, false);
        assert!(!spy.rubble.is_empty());
        for &(dx, dy, c, stroke) in &spy.rubble {
            assert_eq!(dx, 0.0);
            assert!((dy - 1.0).abs() < 0.0001);
            assert_eq!(c, Rgba::rgb(WALL_CHIP_RGB));
            assert_eq!(stroke.cap, crate::painter::LineCapStyle::Round);
            assert!((1.0..=3.0).contains(&stroke.width));
        }
        // rCSignal.as:32,155: measure world distance first, cap at 70, THEN scale.
        // Gradient radius is twice the sector radius; very short waves have no 4u floor.
        let center = snap.tanks()[0].pose.position;
        for d in [0.5_f64, 100.0] {
            vfx.rc_signals.clear();
            vfx.rc_signals.push(RcSignalVisualState::new(0, center, center,
                Point::new(center.x + d, center.y)));
            vfx.draw_remote_waves(&mut spy, frame, origin, false);
            let r = spy.gradient_radius.pop().expect("actual radial sector draw");
            assert!((r - (2.0 * d.min(70.0) * unit) as f32).abs() < 1e-4);
        }
    }

    #[test]
    fn cloud_multiplicative_mc_alpha_preserves_full_flash_50_tick_plume_lifetime() {
        let passages = [(Cell::new(0, 0), Cell::new(1, 0))];
        let maze = Maze::from_passages(2, 1, &passages).unwrap();
        let spawns = [0u32, 1u32]
            .map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let snap = battle.snapshot();
        let mut grid = VfxWallGrid::default();
        grid.sync(&snap);
        let mut rng = SplitMix64::new(0x4399);
        let mut puff = new_cloud(
            Point::new(25.0, 25.0),
            Point::new(0.0, 0.0),
            1.0,
            0x777777,
            20.0,
            MISSILE_FLIGHT_SMOKE,
        );
        let mut ticks_alive = 0usize;
        while puff.tick(&snap, &grid, &mut rng) {
            ticks_alive += 1;
        }
        assert!(
            ticks_alive >= 26,
            "20% stroke_alpha missile flight puff must decay mc_alpha from 100->0 over >=26 ticks (got {ticks_alive})"
        );
    }

    #[test]
    fn vfx_pacing_is_identical_at_60_120_and_144hz_for_shared_timestamps() {
        use crate::interpolate::Interpolator;
        use crate::painter::{Affine2d, LayerKey, TextStyle, Viewport};
        use crate::render::{RenderOptions, SceneRenderer};
        use tank_core::{CrateSettings, WeaponKind};

        #[derive(Default)]
        struct PacingAuditPainter {
            ops: Vec<(u8, i32, i32, u32)>,
            sprites: BTreeMap<SpriteId, (u32, u32)>,
        }
        impl PacingAuditPainter {
            fn q(v: f32) -> i32 {
                (v * 100.0).round() as i32
            }
            fn record(&mut self, tag: u8, x: f32, y: f32, extra: u32) {
                self.ops.push((tag, Self::q(x), Self::q(y), extra));
            }
        }
        impl Painter for PacingAuditPainter {
            fn size_px(&self) -> (u32, u32) {
                (1384, 960)
            }
            fn clear(&mut self, c: Rgba) {
                self.record(1, 0.0, 0.0, u32::from(c.a));
            }
            fn save(&mut self) {}
            fn restore(&mut self) {}
            fn set_transform(&mut self, _xf: Affine2d) {}
            fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
                self.record(2, x + w, y + h, 0);
            }
            fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
                self.record(3, x + w, y + h, u32::from(c.a));
            }
            fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba, _s: StrokeStyle) {
                self.record(4, x + w, y + h, u32::from(c.a));
            }
            fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, _r: f32, c: Rgba) {
                self.record(5, x + w, y + h, u32::from(c.a));
            }
            fn stroke_rounded_rect(
                &mut self,
                x: f32,
                y: f32,
                w: f32,
                h: f32,
                _r: f32,
                c: Rgba,
                _s: StrokeStyle,
            ) {
                self.record(6, x + w, y + h, u32::from(c.a));
            }
            fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
                self.record(7, cx + r, cy, u32::from(c.a));
            }
            fn fill_circle_linear_gradient(
                &mut self,
                cx: f32,
                cy: f32,
                r: f32,
                _x0: f32,
                _y0: f32,
                _x1: f32,
                _y1: f32,
                stops: &[GradientStop],
            ) {
                self.record(8, cx + r, cy, stops.len() as u32);
            }
            fn fill_circle_radial_gradient(
                &mut self,
                cx: f32,
                cy: f32,
                r: f32,
                gx: f32,
                gy: f32,
                gr: f32,
                stops: &[GradientStop],
            ) {
                self.record(9, cx + gx, cy + gy + r + gr, stops.len() as u32);
            }
            fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba, _s: StrokeStyle) {
                self.record(10, cx + r, cy, u32::from(c.a));
            }
            fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, _s: StrokeStyle) {
                self.record(11, x0 + x1, y0 + y1, u32::from(c.a));
            }
            fn stroke_polyline(
                &mut self,
                pts: &[(f32, f32)],
                _closed: bool,
                c: Rgba,
                s: StrokeStyle,
            ) {
                let (fx, fy) = pts.first().copied().unwrap_or((0.0, 0.0));
                self.record(
                    12,
                    fx + s.width,
                    fy,
                    ((pts.len() as u32) << 8) | u32::from(c.a),
                );
            }
            fn stroke_polyline_linear_gradient(
                &mut self,
                pts: &[(f32, f32)],
                _closed: bool,
                x0: f32,
                y0: f32,
                x1: f32,
                y1: f32,
                stops: &[GradientStop],
                s: StrokeStyle,
            ) {
                self.record(
                    13,
                    x0 + x1 + s.width,
                    y0 + y1,
                    ((pts.len() as u32) << 16) | (stops.len() as u32),
                );
            }
            fn fill_polygon(&mut self, pts: &[(f32, f32)], c: Rgba) {
                let (fx, fy) = pts.first().copied().unwrap_or((0.0, 0.0));
                self.record(14, fx, fy, ((pts.len() as u32) << 8) | u32::from(c.a));
            }
            fn fill_path(&mut self, cmds: &[PathCmd], c: Rgba) {
                self.record(15, 0.0, 0.0, ((cmds.len() as u32) << 8) | u32::from(c.a));
            }
            fn fill_path_radial_gradient(
                &mut self,
                cmds: &[PathCmd],
                gx: f32,
                gy: f32,
                gr: f32,
                stops: &[GradientStop],
            ) {
                self.record(
                    16,
                    gx + gr,
                    gy,
                    ((cmds.len() as u32) << 16) | (stops.len() as u32),
                );
            }
            fn stroke_path(&mut self, cmds: &[PathCmd], c: Rgba, _s: StrokeStyle) {
                self.record(17, 0.0, 0.0, ((cmds.len() as u32) << 8) | u32::from(c.a));
            }
            fn register_sprite(&mut self, id: SpriteId, bm: &BitmapRgba) {
                self.sprites.insert(id, (bm.width, bm.height));
            }
            fn has_sprite(&self, id: SpriteId) -> bool {
                self.sprites.contains_key(&id)
            }
            fn draw_sprite(&mut self, _id: SpriteId, x: f32, y: f32, w: f32, h: f32, a: f32) {
                self.record(18, x + w, y + h, (a * 1000.0).round() as u32);
            }
            fn draw_cached_layer(
                &mut self,
                key: LayerKey,
                dx: f32,
                dy: f32,
                _b: &mut dyn FnMut(&mut dyn Painter),
            ) {
                self.record(19, dx, dy, u32::from(key.slot));
            }
            fn measure_text(&mut self, text: &str, sz: f32, _b: bool) -> f32 {
                (text.chars().count() as f32) * sz * 0.6
            }
            fn draw_text(&mut self, text: &str, x: f32, y: f32, _s: TextStyle) {
                self.record(20, x, y, text.len() as u32);
            }
        }

        // Simulate a rich 2.0s (50-tick) 4-tank battle with Death Ray, Shield + impact, Homing,
        // Frag explosion, wall-scrape dust, and tank destruction at a given display refresh rate `hz`,
        // capturing exact VFX state + draw ops at t = 500ms (alpha=0.5), 1000ms (alpha=0.0),
        // 1500ms (alpha=0.5), and 2000ms (alpha=0.0).
        #[allow(clippy::type_complexity)]
        fn run_at_refresh_hz(hz: u32) -> Vec<(u64, (u32, u32, u32, u32), Vec<(u8, i32, i32, u32)>)> {
            let mut passages = Vec::new();
            for x in 0..5u32 {
                if x != 2 {
                    passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                }
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(0, 0), Cell::new(0, 1)));
            passages.push((Cell::new(5, 0), Cell::new(5, 1)));
            let maze = Maze::from_passages(6, 2, &passages).unwrap();
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(0.8 * s, 0.5 * s), 90.0),
                TankPose::new(Point::new(4.5 * s, 0.5 * s), 270.0),
                TankPose::new(Point::new(1.2 * s, 1.5 * s), 90.0),
                TankPose::new(Point::new(4.8 * s, 1.5 * s), 270.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                BattleSettings::default().with_crates(CrateSettings::new(0, 1.0)),
                &spawns,
            )
            .unwrap();
            battle.debug_set_weapon(0, WeaponKind::DeathRay);
            battle.set_equipment(2, Some(EquipmentKind::Shield));
            battle.debug_set_weapon(3, WeaponKind::Homing);

            let mut interp = Interpolator::new(&battle);
            let mut renderer = SceneRenderer::new(None);
            renderer.update_vfx(interp.current());

            let vp = Viewport::from_backing_pixels(1384, 960);
            let names = ["P1", "P2", "P3", "P4"];
            let opts = RenderOptions {
                player_names: &names,
                show_nameplates: false,
                show_probes: false,
                laika_status: None,
                laika_1v1_appearance: false,
                use_skin: false,
                max_bullets: 8,
                seat_extras: None,
                portraits: None,
                bullet_trails: false,
                replay: false,
            };

            let idle = TankInput::default();
            let fire = TankInput { fire: true, ..idle };
            let total_frames = 2 * hz; // 2.0 seconds = 2000 ms
            let mut cur_tick = 0u32;
            let mut checkpoints = Vec::new();

            for frame_idx in 1..=total_frames {
                let now_ms = (f64::from(frame_idx) * 1000.0) / f64::from(hz);
                let target_ticks = ((now_ms + 1e-7) / 40.0).floor() as u32;
                while cur_tick < target_ticks {
                    let next_t = cur_tick + 1;
                    let p0 = if next_t == 1 { fire } else { idle };
                    let p2 = TankInput {
                        forward: (2..=18).contains(&next_t),
                        right: (2..=8).contains(&next_t),
                        ..idle
                    };
                    let p3 = if next_t == 3 || next_t == 22 { fire } else { idle };
                    battle.step(&[p0, idle, p2, p3]).unwrap();
                    interp.advance(&battle);
                    renderer.update_vfx(interp.current());
                    cur_tick = next_t;
                }
                let rem_ms = (now_ms - f64::from(cur_tick) * 40.0).clamp(0.0, 40.0);
                let alpha = (rem_ms / 40.0) as f32;

                let mut painter = PacingAuditPainter::default();
                let counts = renderer.render(&mut painter, vp, interp.frame_f32(alpha), &opts);

                // Every 500 ms (frame_idx * 2 % hz == 0): exact shared wall-clock checkpoint across 60/120/144Hz!
                if (frame_idx * 2).is_multiple_of(hz) {
                    let ms_tag = ((frame_idx * 2 / hz) * 500) as u64;
                    checkpoints.push((
                        ms_tag,
                        (
                            counts.clouds,
                            counts.sparks,
                            counts.projectiles,
                            renderer.vfx().legacy_wall_chips.len() as u32,
                        ),
                        painter.ops,
                    ));
                }
            }
            checkpoints
        }

        let c60 = run_at_refresh_hz(60);
        let c120 = run_at_refresh_hz(120);
        let c144 = run_at_refresh_hz(144);
        assert_eq!(c60.len(), 4);
        assert_eq!(c60, c120, "120Hz VFX pacing/rendering must match 60Hz identically at 500/1000/1500/2000ms");
        assert_eq!(c60, c144, "144Hz VFX pacing/rendering must match 60Hz identically at 500/1000/1500/2000ms");
    }

    #[test]
    fn stationary_perpendicular_wall_push_continuously_emits_rear_smoke_and_dark_rubble() {
        // 2x1 maze where cell (0,0) and (1,0) have a closed vertical wall at x = s between them!
        let maze = Maze::from_passages(2, 1, &[]).unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(1.5 * s, 0.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());

        let fwd = TankInput {
            forward: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        // Drive East until tank 0 hits and stops completely against the vertical wall at x = s.
        for _ in 0..10 {
            battle.step(&[fwd, idle]).unwrap();
            vfx.update(&battle.snapshot());
        }
        let stopped_pos = battle.snapshot().tanks()[0].pose.position;
        let clouds_at_contact = vfx.cloud_count();
        let rubble_at_contact = vfx.spark_count();

        // Now keep holding Forward for 20 more ticks while blocked against the wall at x = s
        // (clear_sides/clear_ends only jitters around stopped_pos without advancing past the wall).
        let mut blocked_skid_ticks = 0usize;
        for _ in 0..20 {
            battle.step(&[fwd, idle]).unwrap();
            let snap = battle.snapshot();
            let after = snap.tanks()[0].pose.position;
            if after.x <= stopped_pos.x + 1.0 * (s / 50.0) && snap.tanks()[0].skid_move_step.is_some()
            {
                blocked_skid_ticks += 1;
            }
            vfx.update(&snap);
        }
        assert!(
            blocked_skid_ticks >= 18,
            "tank pushing perpendicular wall must keep triggering skid_move_step while blocked (got {blocked_skid_ticks})"
        );
        assert!(
            vfx.cloud_count() > clouds_at_contact + 15 && vfx.cloud_count() >= 30,
            "holding forward into wall must stack >=30 active rear smoke clouds (got {})",
            vfx.cloud_count()
        );
        assert!(
            vfx.spark_count() > rubble_at_contact && vfx.spark_count() >= 8,
            "holding forward into wall must emit #4D4D4D dark charcoal rubble marks (got {})",
            vfx.spark_count()
        );
        // Verify clouds billow behind the tank's rear tail (`x < stopped_pos.x` when facing 90° East).
        let rear_clouds = vfx
            .clouds
            .iter()
            .filter(|c| c.style.layer == CloudLayer::MazeBg && c.position.x < stopped_pos.x)
            .count();
        assert!(
            rear_clouds * 4 >= vfx.clouds.len() * 3,
            "majority of wall-push smoke must billow behind rear tracks ({rear_clouds} / {})",
            vfx.clouds.len()
        );

        // Also verify Classic Mouse (`set_mouse_aim`) pushing straight into the same wall
        // (zero turning, zero net forward travel) continuously emits rear smoke & dark rubble!
        let maze_cm = Maze::from_passages(2, 1, &[]).unwrap();
        let mut battle_cm = Battle::new(maze_cm, BattleSettings::default(), &spawns).unwrap();
        let mut vfx_cm = Vfx::new();
        vfx_cm.update(&battle_cm.snapshot());
        assert!(battle_cm.set_mouse_aim(0, Some(Point::new(1.8 * s, 0.5 * s))));
        for _ in 0..10 {
            assert!(battle_cm.set_mouse_aim(0, Some(Point::new(1.8 * s, 0.5 * s))));
            battle_cm.step(&[idle, idle]).unwrap();
            vfx_cm.update(&battle_cm.snapshot());
        }
        let mut cm_skid_ticks = 0usize;
        for _ in 0..20 {
            assert!(battle_cm.set_mouse_aim(0, Some(Point::new(1.8 * s, 0.5 * s))));
            battle_cm.step(&[idle, idle]).unwrap();
            let snap = battle_cm.snapshot();
            if snap.tanks()[0].skid_move_step.is_some() {
                cm_skid_ticks += 1;
            }
            vfx_cm.update(&snap);
        }
        assert_eq!(
            cm_skid_ticks, 20,
            "Classic Mouse pushing straight into a flat wall must emit skid_move_step every single tick"
        );
        assert!(vfx_cm.cloud_count() >= 30 && vfx_cm.spark_count() >= 8);
    }

    #[test]
    fn gatling_barrel_spins_immediately_during_ten_tick_motor_warmup_and_spindown() {
        let passages = [(Cell::new(0, 0), Cell::new(1, 0))];
        let maze = Maze::from_passages(2, 1, &passages).unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(1.5 * s, 0.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
        let mut vfx = Vfx::new();
        vfx.update(&battle.snapshot());
        assert_eq!(vfx.gatling_spin_phase(0), None);

        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        // Step 6 ticks inside the 10-tick motor spin-up (zero bullets fired yet!).
        let mut warmup_phases = Vec::new();
        for _ in 0..6 {
            battle.step(&[fire, idle]).unwrap();
            let snap = battle.snapshot();
            assert!(
                snap.projectiles().is_empty(),
                "no Gatling bullet fires during early warmup"
            );
            vfx.update(&snap);
            warmup_phases.push(vfx.gatling_spin_phase(0));
        }
        assert_eq!(
            warmup_phases,
            vec![Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)],
            "Gatling barrel must spin every tick during motor warmup before first shot"
        );
    }
}
