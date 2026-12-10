//! Pure-Rust 4399 light-stage renderer over [`Painter`] (`0xFFFFFF` page, `0xE6E6E6` floor,
//! `0x4D4D4D` walls, FNV-1a wall-coordinate cached static maze layer, sprite + vector tank/crate
//! fallback, 2～8 player bottom HUD, and overhead Chinese tank nameplates).

pub mod hud;
pub mod tank;

use tank_ai::LaikaStatus;
use tank_core::{
    CrateReward, EquipmentKind, EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot,
    RoundPhase, TankPose,
};

use crate::assets::{CrateItem, LaikaPose, Skin, Sprite, Team, PIXELS_PER_UNIT};
use crate::interpolate::RenderFrame;
use crate::painter::{
    Affine2d, LayerKey, Painter, PathCmd, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle,
    Viewport, ARENA_HEIGHT, STAGE_WIDTH,
};
use crate::vfx::Vfx;
use crate::{BusyFrameCounts, RawAssetPack};

pub use hud::HudTracker;
pub use tank::{draw_toro_horns_painter, draw_vector_tank, turret_variant, TankColors};

pub const PAGE: u32 = 0xFFFFFF;
pub const FLOOR: u32 = 0xE6E6E6;
pub const WALL: u32 = 0x4D4D4D;
pub const TRACK: u32 = 0x111111;
pub const WHITE: u32 = 0xFFFFFF;
pub const MUTED: u32 = 0x555555;
pub const PROBE: u32 = 0xAE4717;
const ARENA_MARGIN: f32 = 10.0;

pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
pub(crate) const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[inline]
pub(crate) fn fnv_mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(FNV_PRIME);
}

#[inline]
pub(crate) fn fnv_mix_f64(h: &mut u64, v: f64) {
    let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
    fnv_mix(h, bits);
}

#[inline]
pub(crate) fn fnv_mix_bytes(h: &mut u64, bytes: &[u8]) {
    fnv_mix(h, bytes.len() as u64);
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(FNV_PRIME);
    }
}

/// Computes a 64-bit FNV-1a hash of the maze dimensions, scale, wall thickness, viewport
/// backing transform, and **all wall segment `(start, end)` coordinates**, guaranteeing zero
/// stale wall ghosting across arbitrary map/round transitions.
pub fn compute_maze_content_hash(snapshot: &RenderSnapshot, viewport: Viewport) -> u64 {
    let mut h = FNV_OFFSET;
    let is_reset = matches!(snapshot.phase(), RoundPhase::Reset { .. });
    fnv_mix(&mut h, u64::from(is_reset));
    let (w, mh) = snapshot.dimensions();
    fnv_mix(&mut h, u64::from(w));
    fnv_mix(&mut h, u64::from(mh));
    fnv_mix_f64(&mut h, snapshot.scale());
    fnv_mix_f64(&mut h, snapshot.wall_thickness());
    fnv_mix(&mut h, u64::from(viewport.backing_width));
    fnv_mix(&mut h, u64::from(viewport.backing_height));
    fnv_mix(&mut h, u64::from(viewport.stage_scale.to_bits()));
    fnv_mix(&mut h, u64::from(viewport.stage_offset_x.to_bits()));
    fnv_mix(&mut h, u64::from(viewport.stage_offset_y.to_bits()));

    let walls = snapshot.wall_segments();
    fnv_mix(&mut h, walls.len() as u64);
    for wall in walls {
        let s = wall.start();
        let e = wall.end();
        fnv_mix_f64(&mut h, s.x);
        fnv_mix_f64(&mut h, s.y);
        fnv_mix_f64(&mut h, e.x);
        fnv_mix_f64(&mut h, e.y);
    }
    h
}

#[derive(Clone, Copy, Debug)]
pub struct RenderOptions<'a> {
    pub player_names: &'a [&'a str],
    pub show_nameplates: bool,
    pub show_probes: bool,
    pub laika_status: Option<LaikaStatus>,
    pub use_skin: bool,
    pub max_bullets: usize,
}

impl Default for RenderOptions<'static> {
    fn default() -> Self {
        Self {
            player_names: &[],
            show_nameplates: true,
            show_probes: false,
            laika_status: None,
            use_skin: true,
            max_bullets: 5,
        }
    }
}

impl RenderOptions<'_> {
    pub fn resolve_name(&self, id: usize, tank_count: usize) -> String {
        if let Some(&custom) = self.player_names.get(id).filter(|&&s| !s.trim().is_empty()) {
            return custom.to_owned();
        }
        if tank_count <= 3 {
            if id == 1 && self.laika_status.is_some() && tank_count == 2 {
                return "Laika AI".to_owned();
            }
            const CLASSIC: [&str; 3] = ["玩家 1", "玩家 2", "玩家 3"];
            return CLASSIC.get(id).copied().unwrap_or("玩家 1").to_owned();
        }
        format!("玩家 {}", id + 1)
    }
}

pub struct SceneRenderer {
    skin: Option<Skin>,
    vfx: Vfx,
    hud: HudTracker,
}

impl Default for SceneRenderer {
    fn default() -> Self {
        Self::new(None)
    }
}

impl SceneRenderer {
    pub fn new(pack: Option<&RawAssetPack>) -> Self {
        Self {
            skin: pack.and_then(Skin::from_raw_pack),
            vfx: Vfx::new(),
            hud: HudTracker::new(),
        }
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.skin = pack.and_then(Skin::from_raw_pack);
    }

    pub fn has_skin(&self) -> bool {
        self.skin.is_some()
    }

    pub fn skin(&self) -> Option<&Skin> {
        self.skin.as_ref()
    }

    pub fn vfx(&self) -> &Vfx {
        &self.vfx
    }

    pub fn vfx_mut(&mut self) -> &mut Vfx {
        &mut self.vfx
    }

    /// Steps VFX state from a new 25 Hz logical snapshot even when no frame is rendered yet.
    pub fn update_vfx(&mut self, snapshot: &RenderSnapshot) {
        self.vfx.update(snapshot);
    }

    pub fn render(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        frame: RenderFrame<'_>,
        options: &RenderOptions<'_>,
    ) -> BusyFrameCounts {
        let snapshot = frame.snapshot;
        self.vfx.update(snapshot);

        let stage_xf = viewport.stage_to_backing();
        let origin = arena_origin(snapshot);
        let arena_xf = arena_view(snapshot, origin);
        let arena_backing_xf = arena_xf.post_concat(stage_xf);

        let (shake_dx, shake_dy) = self.vfx.screen_offset(arena_backing_xf.a);
        if shake_dx != 0.0 || shake_dy != 0.0 {
            painter.clear(Rgba::rgb(PAGE));
        }

        let maze_key = LayerKey {
            slot: 0,
            content_hash: compute_maze_content_hash(snapshot, viewport),
            width: viewport.backing_width.max(1),
            height: viewport.backing_height.max(1),
        };
        painter.draw_cached_layer(maze_key, shake_dx, shake_dy, &mut |layer| {
            layer.clear(Rgba::rgb(PAGE));
            if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
                layer.set_transform(arena_backing_xf);
                draw_static_arena(layer, snapshot, origin);
                layer.set_transform(Affine2d::IDENTITY);
            }
        });

        let world_xf = arena_backing_xf.post_translate(shake_dx, shake_dy);
        let active_skin = self.skin.as_ref().filter(|_| options.use_skin);
        let laika = options.laika_status.is_some();

        if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
            painter.set_transform(world_xf);
            draw_dynamic_arena(
                painter,
                world_xf,
                &mut self.vfx,
                frame,
                origin,
                options,
                laika,
                active_skin,
            );

            if options.show_nameplates {
                draw_overhead_nameplates(
                    painter,
                    stage_xf,
                    arena_xf,
                    viewport.stage_scale,
                    (shake_dx, shake_dy),
                    frame,
                    origin,
                    options,
                    laika,
                );
            }
        }

        painter.set_transform(Affine2d::IDENTITY);
        self.hud
            .draw_cached(painter, viewport, snapshot, options, self.skin.is_some());

        if laika && snapshot.tanks().len() == 2 {
            if let Some(skin) = active_skin {
                draw_laika_portrait(painter, stage_xf, snapshot, skin);
            }
        }
        painter.set_transform(Affine2d::IDENTITY);

        let alive_tanks = snapshot.tanks().iter().filter(|t| t.alive).count() as u32;
        let visible_mines = snapshot
            .mines()
            .iter()
            .filter(|m| m.opacity > 0.0)
            .count() as u32;
        BusyFrameCounts {
            tanks: alive_tanks,
            projectiles: (snapshot.bullets().len() + snapshot.projectiles().len()) as u32,
            clouds: self.vfx.cloud_count() as u32,
            sparks: self.vfx.spark_count() as u32,
            mines: visible_mines,
            lasers: snapshot.lasers().len() as u32,
            death_rays: snapshot.death_rays().len() as u32,
        }
    }
}

pub fn arena_origin(snapshot: &RenderSnapshot) -> Point {
    let (width, height) = snapshot.dimensions();
    Point::new(
        (f64::from(STAGE_WIDTH) - (f64::from(width) * snapshot.scale()).floor()) / 2.0,
        (f64::from(ARENA_HEIGHT) - (f64::from(height) * snapshot.scale()).floor()) / 2.0,
    )
}

pub fn arena_view(snapshot: &RenderSnapshot, origin: Point) -> Affine2d {
    let border = ((snapshot.scale() / 16.0).floor() + 1.0) as f32;
    let width = (STAGE_WIDTH - 2.0 * (origin.x as f32 - border)).max(1.0);
    let height = (ARENA_HEIGHT - 2.0 * (origin.y as f32 - border)).max(1.0);
    let scale = ((STAGE_WIDTH - 2.0 * ARENA_MARGIN) / width)
        .min((ARENA_HEIGHT - 2.0 * ARENA_MARGIN) / height)
        .min(1.0);
    Affine2d::scale(scale, scale).post_translate(
        STAGE_WIDTH * (1.0 - scale) * 0.5,
        ARENA_HEIGHT * (1.0 - scale) * 0.5,
    )
}

fn translated(p: Point, origin: Point) -> Point {
    Point::new(p.x + origin.x, p.y + origin.y)
}

fn local(center: Point, angle_deg: f64, scale: f64, x: f64, y: f64) -> Point {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    Point::new(
        center.x + scale * (cos * x - sin * y),
        center.y + scale * (sin * x + cos * y),
    )
}

fn draw_static_arena(painter: &mut dyn Painter, snapshot: &RenderSnapshot, origin: Point) {
    let (gw, gh) = snapshot.dimensions();
    let scale = snapshot.scale();
    if gw == 0 || gh == 0 || scale <= 0.0 {
        return;
    }
    let width = (f64::from(gw) * scale).floor() as f32;
    let height = (f64::from(gh) * scale).floor() as f32;
    let (x, y) = (origin.x as f32, origin.y as f32);
    let half_wall = (scale / 16.0).floor() as f32;
    let border = half_wall + 1.0;

    painter.fill_rect(
        x - border,
        y - border,
        width + 2.0 * border,
        height + 2.0 * border,
        Rgba::BLACK,
    );
    painter.fill_rect(x, y, width, height, Rgba::rgb(FLOOR));

    let walls = snapshot.wall_segments();
    if !walls.is_empty() {
        let mut cmds = Vec::with_capacity(walls.len() * 2);
        let snap = |point: Point| {
            let p = translated(Point::new(point.x.floor(), point.y.floor()), origin);
            (p.x as f32, p.y as f32)
        };
        for wall in walls {
            let (sx, sy) = snap(wall.start());
            let (ex, ey) = snap(wall.end());
            cmds.push(PathCmd::MoveTo(sx, sy));
            cmds.push(PathCmd::LineTo(ex, ey));
        }
        painter.stroke_path(
            &cmds,
            Rgba::rgb(WALL),
            StrokeStyle::square((2.0 * half_wall).max(1.0)),
        );
    }
}

fn draw_rotated_sprite(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    sprite: &Sprite,
    pose: TankPose,
    scale: f64,
    alpha: f64,
) {
    if scale <= 0.0 || alpha <= 0.002 {
        return;
    }
    sprite.ensure_registered(painter);
    let s = scale as f32;
    let pose_xf = Affine2d::rotate_deg(pose.angle_deg as f32)
        .post_translate(pose.position.x as f32, pose.position.y as f32);
    painter.set_transform(world_xf.pre_concat(pose_xf));
    painter.draw_sprite(
        sprite.id,
        sprite.offset.0 * s,
        sprite.offset.1 * s,
        (sprite.image.width as f32 / PIXELS_PER_UNIT) * s,
        (sprite.image.height as f32 / PIXELS_PER_UNIT) * s,
        (alpha as f32).clamp(0.0, 1.0),
    );
    painter.set_transform(world_xf);
}

fn draw_silhouette(painter: &mut dyn Painter, points: &[(f32, f32)], rgb: u32, alpha: u8, edge: f32) {
    painter.fill_polygon(points, Rgba::rgba(rgb, alpha));
    if edge > 0.0 {
        painter.stroke_polyline(
            points,
            true,
            Rgba::rgba(TRACK, alpha),
            StrokeStyle::round(edge),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dynamic_arena(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    vfx: &mut Vfx,
    frame: RenderFrame<'_>,
    origin: Point,
    options: &RenderOptions<'_>,
    laika: bool,
    skin: Option<&Skin>,
) {
    let snapshot = frame.snapshot;
    let unit = snapshot.scale() / 50.0;

    vfx.draw_track_marks(painter, origin);
    vfx.draw_clouds(painter, origin, true, snapshot, laika);

    // Crates
    for (index, item) in snapshot.crates().iter().enumerate() {
        let scale = frame.crate_scale(item);
        if scale <= 0.0 {
            continue;
        }
        let center = translated(item.position, origin);
        if let Some(sprite) = skin.and_then(|skin| {
            snapshot
                .crate_reward(index)
                .and_then(|reward| {
                    let item = match reward {
                        CrateReward::Weapon(weapon) => CrateItem::Weapon(weapon),
                        CrateReward::Equipment(EquipmentKind::Shield) => CrateItem::Shield,
                        CrateReward::Equipment(EquipmentKind::ElToro) => CrateItem::ElToro,
                    };
                    skin.crate_face(item)
                })
                .or_else(|| {
                    [
                        "crates/generic_dots.png",
                        "crates/generic_triangle.png",
                        "crates/unlabeled_triangles.png",
                    ]
                    .into_iter()
                    .find_map(|path| skin.sprite_named(path))
                })
                .or(skin.crate_pickup.as_ref())
        }) {
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, item.angle_deg),
                scale,
                1.0,
            );
            continue;
        }

        let t = |(x, y)| {
            let p = local(center, item.angle_deg, scale, x, y);
            (p.x as f32, p.y as f32)
        };
        draw_silhouette(
            painter,
            &[t((-10.0, -10.0)), t((10.0, -10.0)), t((10.0, 10.0)), t((-10.0, 10.0))],
            0xC9974E,
            255,
            1.2,
        );
        for y in [-4.0, 3.0] {
            let (x0, y0) = t((-9.0, y));
            let (x1, y1) = t((9.0, y));
            painter.stroke_line(
                x0,
                y0,
                x1,
                y1,
                Rgba::rgb(0x825627),
                StrokeStyle::solid(scale as f32),
            );
        }
        draw_silhouette(
            painter,
            &[t((-9.0, 6.0)), t((6.0, -9.0)), t((9.0, -6.0)), t((-6.0, 9.0))],
            0xE2B775,
            255,
            (scale * 0.85) as f32,
        );
        if let Some(reward) = snapshot.crate_reward(index) {
            let badge_rgb = match reward {
                CrateReward::Equipment(EquipmentKind::Shield) => 0x1A53FF,
                CrateReward::Equipment(EquipmentKind::ElToro) => 0xE68A00,
                CrateReward::Weapon(_) => 0x3D2612,
            };
            painter.fill_circle(
                center.x as f32,
                center.y as f32,
                (3.0 * scale) as f32,
                Rgba::rgba(badge_rgb, 200),
            );
        }
    }

    vfx.draw_aimers(painter, frame, origin, laika);
    vfx.draw_toro_trails(painter, world_xf, snapshot, origin, laika);

    // Alive Tanks
    for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
        let pose = frame.tank_pose(tank.id, tank.pose);
        let center = translated(pose.position, origin);
        let toro_phase = snapshot
            .equipment()
            .iter()
            .find_map(|equipment| match *equipment {
                EquipmentSnapshot::ElToro { owner, phase, .. } if owner == tank.id => Some(phase),
                _ => None,
            });
        let toro = toro_phase.is_some();
        let team = Team::player_for_snapshot(tank.id, snapshot, laika);

        if let Some([hull, turret]) = skin.and_then(|skin| {
            let [hull, turret] = skin.tank(tank.weapon, toro, team)?;
            let turret = if toro {
                turret
            } else {
                let age = vfx.shot_age(snapshot, tank.id, tank.weapon);
                turret_variant(snapshot, tank, age)
                    .and_then(|name| skin.turret_variant(name, team))
                    .unwrap_or(turret)
            };
            Some([hull, turret])
        }) {
            hull.ensure_registered(painter);
            turret.ensure_registered(painter);
            let s = tank.tank_scale as f32;
            let tank_xf = Affine2d::rotate_deg(pose.angle_deg as f32)
                .post_translate(center.x as f32, center.y as f32);
            painter.set_transform(world_xf.pre_concat(tank_xf));
            for sp in [hull, turret] {
                painter.draw_sprite(
                    sp.id,
                    sp.offset.0 * s,
                    sp.offset.1 * s,
                    (sp.image.width as f32 / PIXELS_PER_UNIT) * s,
                    (sp.image.height as f32 / PIXELS_PER_UNIT) * s,
                    1.0,
                );
            }
            painter.set_transform(world_xf);
        } else {
            draw_vector_tank(
                painter,
                world_xf,
                center,
                pose.angle_deg,
                tank.tank_scale,
                tank.weapon,
                TankColors::player_for_snapshot(tank.id, snapshot, laika),
            );
            if toro {
                draw_toro_horns_painter(painter, world_xf, center, pose.angle_deg, unit, 255);
            }
        }
        if let Some(phase) = toro_phase {
            vfx.draw_toro_highlight(painter, center, pose.angle_deg, unit, phase);
        }
    }

    vfx.draw_remote_waves(painter, frame, origin, laika);
    vfx.draw_death_rays(painter, snapshot, origin, laika);
    draw_mines(
        painter,
        world_xf,
        vfx,
        snapshot,
        origin,
        options.show_probes,
        laika,
        skin,
    );
    vfx.draw_shields(painter, frame, origin, laika);
    vfx.draw_particles(painter, origin, unit, laika, snapshot);

    // Ordinary Bullets
    for (index, bullet) in snapshot.bullets().iter().enumerate() {
        let p = translated(frame.bullet_position(index, bullet.position), origin);
        let is_laika_owner = laika && snapshot.team_of(bullet.owner).is_none() && bullet.owner == 1;
        let core_rgb = if is_laika_owner {
            0x3D4552
        } else {
            TankColors::player_for_snapshot(bullet.owner, snapshot, laika).turret
        };
        let highlight_alpha = if is_laika_owner { 215 } else { 165 };
        painter.fill_circle(
            p.x as f32,
            p.y as f32,
            (3.05 * unit) as f32,
            Rgba::rgba(0x1E232B, 245),
        );
        painter.fill_circle(
            p.x as f32,
            p.y as f32,
            (2.25 * unit) as f32,
            Rgba::rgb(core_rgb),
        );
        painter.fill_circle(
            (p.x - 0.65 * unit) as f32,
            (p.y - 0.65 * unit) as f32,
            (0.85 * unit) as f32,
            Rgba::rgba(WHITE, highlight_alpha),
        );
    }

    // Special Projectiles
    for (index, &raw_proj) in snapshot.projectiles().iter().enumerate() {
        let projectile = frame.projectile(index, raw_proj);
        let center = translated(projectile.position, origin);
        let team_rgb = TankColors::player_for_snapshot(projectile.owner, snapshot, laika).turret;
        let gatling_core =
            if laika && snapshot.team_of(projectile.owner).is_none() && projectile.owner == 1 {
                0x4E5766
            } else {
                team_rgb
            };

        if let Some(sprite) = skin.and_then(|skin| {
            skin.projectile(
                projectile.kind,
                Team::player_for_snapshot(projectile.owner, snapshot, laika),
            )
        }) {
            let sprite_scale = if projectile.kind == ProjectileKind::Fragment {
                1.7 * unit
            } else {
                unit
            };
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, projectile.angle_deg),
                sprite_scale,
                projectile.opacity,
            );
            if projectile.kind == ProjectileKind::Gatling {
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (1.05 * unit) as f32,
                    Rgba::rgba(gatling_core, 235),
                );
            }
            continue;
        }

        let t = |(x, y)| {
            let p = local(center, projectile.angle_deg, unit, x, y);
            (p.x as f32, p.y as f32)
        };
        match projectile.kind {
            ProjectileKind::FragBomb => {
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (3.6 * unit) as f32,
                    Rgba::rgb(TRACK),
                );
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (2.6 * unit) as f32,
                    Rgba::rgb(team_rgb),
                );
                let (hx, hy) = t((0.0, -1.3));
                painter.fill_circle(hx, hy, (0.75 * unit) as f32, Rgba::WHITE);
            }
            ProjectileKind::Fragment => {
                let alpha = (240.0 * projectile.opacity).round().clamp(0.0, 255.0) as u8;
                if alpha > 0 {
                    draw_silhouette(
                        painter,
                        &[
                            t((-0.7, -3.3)),
                            t((1.6, -0.85)),
                            t((0.5, 2.65)),
                            t((-1.45, 0.95)),
                        ],
                        0x222026,
                        alpha,
                        0.0,
                    );
                    draw_silhouette(
                        painter,
                        &[t((-0.7, -3.3)), t((1.6, -0.85)), t((-0.4, 0.75))],
                        team_rgb,
                        alpha,
                        0.0,
                    );
                }
            }
            ProjectileKind::Gatling => {
                draw_silhouette(
                    painter,
                    &[
                        t((-1.2, -2.0)),
                        t((1.2, -2.0)),
                        t((1.2, 1.7)),
                        t((-1.2, 1.7)),
                    ],
                    TRACK,
                    255,
                    0.0,
                );
                draw_silhouette(
                    painter,
                    &[
                        t((-0.75, -1.35)),
                        t((0.75, -1.35)),
                        t((0.75, 1.05)),
                        t((-0.75, 1.05)),
                    ],
                    gatling_core,
                    255,
                    0.0,
                );
            }
            ProjectileKind::RcMissile => {
                draw_silhouette(
                    painter,
                    &[
                        t((0.0, -5.25)),
                        t((2.45, -1.8)),
                        t((2.45, 1.1)),
                        t((3.85, 4.5)),
                        t((0.0, 3.5)),
                        t((-3.85, 4.5)),
                        t((-2.45, 1.1)),
                        t((-2.45, -1.8)),
                    ],
                    team_rgb,
                    255,
                    unit as f32,
                );
                let (cx, cy) = t((0.0, -0.8));
                painter.fill_circle(cx, cy, (1.2 * unit) as f32, Rgba::WHITE);
            }
            ProjectileKind::Homing => {
                draw_silhouette(
                    painter,
                    &[
                        t((0.0, -5.25)),
                        t((2.2, -1.8)),
                        t((3.85, 4.0)),
                        t((0.0, 2.6)),
                        t((-3.85, 4.0)),
                        t((-2.2, -1.8)),
                    ],
                    team_rgb,
                    255,
                    1.0,
                );
            }
        }
    }

    vfx.draw_blast_flashes(painter, origin);
    vfx.draw_lasers(painter, snapshot, origin, laika);

    if options.show_probes {
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            for &point in tank.collision_points.as_slice() {
                let tp = translated(point, origin);
                painter.fill_circle(tp.x as f32, tp.y as f32, 1.5, Rgba::rgb(PROBE));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mines(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    vfx: &Vfx,
    snapshot: &RenderSnapshot,
    origin: Point,
    show_probes: bool,
    laika: bool,
    skin: Option<&Skin>,
) {
    let unit = snapshot.scale() / 50.0;
    for (index, mine) in snapshot.mines().iter().enumerate() {
        let center = translated(mine.position, origin);
        if show_probes {
            painter.stroke_circle(
                center.x as f32,
                center.y as f32,
                mine.trigger_radius as f32,
                Rgba::rgba(PROBE, 175),
                StrokeStyle::solid(unit as f32),
            );
            if mine.opacity <= 0.0 {
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (1.3 * unit) as f32,
                    Rgba::rgba(PROBE, 205),
                );
            }
        }
        if mine.opacity <= 0.0 {
            continue;
        }
        let active_ticks = vfx.mine_active_ticks(index, snapshot);
        let lit = active_ticks.is_some_and(|ticks| ticks % 20 < 10);
        let team_color = TankColors::player_for_snapshot(mine.owner, snapshot, laika).energy;
        vfx.draw_mine_warning(painter, mine, center, unit, team_color);

        if let Some(sprite) = skin.and_then(|skin| {
            let team = Team::player_for_snapshot(mine.owner, snapshot, laika);
            match active_ticks {
                Some(ticks) => skin.mine_blink(ticks, team),
                None => skin.mine(false, team),
            }
        }) {
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, mine.angle_deg),
                unit * 0.25,
                mine.opacity,
            );
            continue;
        }

        let body_rgb = if lit { team_color } else { 0x343339 };
        let alpha = (255.0 * mine.opacity).round().clamp(0.0, 255.0) as u8;
        let t = |(x, y)| {
            let p = local(center, mine.angle_deg, unit, x, y);
            (p.x as f32, p.y as f32)
        };
        draw_silhouette(
            painter,
            &[
                t((-4.5, -3.5)),
                t((4.5, -3.5)),
                t((6.0, -1.0)),
                t((5.0, 3.5)),
                t((2.0, 4.5)),
                t((-2.0, 4.5)),
                t((-5.0, 3.5)),
                t((-6.0, -1.0)),
            ],
            body_rgb,
            alpha,
            unit as f32,
        );
        let light = if lit { team_color } else { 0x898991 };
        painter.fill_circle(
            center.x as f32,
            center.y as f32,
            (1.6 * unit) as f32,
            Rgba::rgba(light, alpha),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overhead_nameplates(
    painter: &mut dyn Painter,
    stage_xf: Affine2d,
    arena_xf: Affine2d,
    stage_scale: f32,
    shake_backing: (f32, f32),
    frame: RenderFrame<'_>,
    origin: Point,
    options: &RenderOptions<'_>,
    laika: bool,
) {
    let snapshot = frame.snapshot;
    let count = snapshot.tanks().len();
    if count == 0 {
        return;
    }
    let inv_scale = 1.0 / stage_scale.max(1e-4);
    let shake_sx = shake_backing.0 * inv_scale;
    let shake_sy = shake_backing.1 * inv_scale;

    painter.set_transform(stage_xf);
    let font_size = if count >= 6 { 9.2_f32 } else { 10.0_f32 };
    let pill_h = font_size + 4.4;
    let dot_r = 2.2_f32;
    let pad_x = 4.6_f32;
    let gap = 3.2_f32;

    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let pose = frame.tank_pose(tank.id, tank.pose);
        let arena_pt = translated(pose.position, origin);
        let (sx, sy) = arena_xf.apply(arena_pt.x as f32, arena_pt.y as f32);
        let tx = sx + shake_sx;
        let ty = sy + shake_sy;

        let name = options.resolve_name(tank.id, count);
        let tw = painter.measure_text(&name, font_size, true).max(16.0);
        let pill_w = pad_x * 2.0 + dot_r * 2.0 + gap + tw;
        let offset_up = (tank.tank_scale as f32 * 44.0 * arena_xf.a).max(11.0) + pill_h * 0.5 + 3.0;

        let cx = tx.clamp(3.0 + pill_w * 0.5, STAGE_WIDTH - 3.0 - pill_w * 0.5);
        let cy = (ty - offset_up).clamp(3.0 + pill_h * 0.5, ARENA_HEIGHT - 3.0 - pill_h * 0.5);
        let px = cx - pill_w * 0.5;
        let py = cy - pill_h * 0.5;

        let accent = TankColors::player_for_snapshot(tank.id, snapshot, laika).turret;
        painter.fill_rounded_rect(px, py, pill_w, pill_h, 4.2, Rgba::rgba(0xFFFFFF, 214));
        painter.stroke_rounded_rect(
            px,
            py,
            pill_w,
            pill_h,
            4.2,
            Rgba::rgba(accent, 172),
            StrokeStyle::solid(0.95),
        );
        painter.fill_circle(px + pad_x + dot_r, cy, dot_r, Rgba::rgb(accent));
        painter.draw_text(
            &name,
            px + pad_x + dot_r * 2.0 + gap,
            cy,
            TextStyle {
                size_px: font_size,
                weight_bold: true,
                color: Rgba::rgb(0x181C24),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

fn draw_laika_portrait(
    painter: &mut dyn Painter,
    stage_xf: Affine2d,
    snapshot: &RenderSnapshot,
    skin: &Skin,
) {
    let pose = laika_expression(snapshot);
    let Some(sprite) = skin.laika(pose).or_else(|| skin.laika(LaikaPose::Idle)) else {
        return;
    };
    sprite.ensure_registered(painter);
    let scale = 0.30_f32;
    let x = STAGE_WIDTH - 15.0 - 34.0;
    let y = ARENA_HEIGHT + 6.0;
    let flip_xf = Affine2d::scale(-scale, scale).post_translate(x, y);
    painter.set_transform(stage_xf.pre_concat(flip_xf));
    painter.draw_sprite(
        sprite.id,
        sprite.offset.0,
        sprite.offset.1,
        sprite.image.width as f32 / PIXELS_PER_UNIT,
        sprite.image.height as f32 / PIXELS_PER_UNIT,
        1.0,
    );
    painter.set_transform(Affine2d::IDENTITY);
}

pub fn laika_expression(snapshot: &RenderSnapshot) -> LaikaPose {
    let laika_alive = snapshot.tanks().get(1).is_some_and(|tank| tank.alive);
    let opponent_dead = snapshot
        .tanks()
        .iter()
        .any(|tank| tank.id != 1 && !tank.alive);
    if !laika_alive && snapshot.tanks().len() > 1 {
        LaikaPose::Growl
    } else if opponent_dead {
        LaikaPose::Scoff
    } else if snapshot.tick() % 90 < 3 {
        LaikaPose::Blink
    } else {
        LaikaPose::Idle
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::painter::{BitmapRgba, GradientStop, SpriteId};
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankPose};

    #[derive(Default)]
    struct MockPainter {
        size: (u32, u32),
        sprites: HashMap<SpriteId, (u32, u32)>,
        layer_keys: HashMap<u8, LayerKey>,
        layer_rebuilds: HashMap<u8, usize>,
        sprite_draws: usize,
        text_draws: Vec<String>,
    }

    impl MockPainter {
        fn new(w: u32, h: u32) -> Self {
            Self {
                size: (w, h),
                ..Self::default()
            }
        }
    }

    impl Painter for MockPainter {
        fn size_px(&self) -> (u32, u32) {
            self.size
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
        }
        fn stroke_polyline(
            &mut self,
            _points: &[(f32, f32)],
            _closed: bool,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_polygon(&mut self, _points: &[(f32, f32)], _color: Rgba) {}
        fn fill_path(&mut self, _cmds: &[PathCmd], _color: Rgba) {}
        fn stroke_path(&mut self, _cmds: &[PathCmd], _color: Rgba, _stroke: StrokeStyle) {}
        fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
            self.sprites.insert(id, (bitmap.width, bitmap.height));
        }
        fn has_sprite(&self, id: SpriteId) -> bool {
            self.sprites.contains_key(&id)
        }
        fn draw_sprite(
            &mut self,
            _id: SpriteId,
            _dst_x: f32,
            _dst_y: f32,
            _dst_w: f32,
            _dst_h: f32,
            _alpha: f32,
        ) {
            self.sprite_draws += 1;
        }
        fn draw_cached_layer(
            &mut self,
            key: LayerKey,
            _dst_x: f32,
            _dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            if self.layer_keys.get(&key.slot) != Some(&key) {
                self.layer_keys.insert(key.slot, key);
                *self.layer_rebuilds.entry(key.slot).or_insert(0) += 1;
                let mut sub = MockPainter::new(key.width, key.height);
                build(&mut sub);
                self.text_draws.extend(sub.text_draws);
            }
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.85
        }
        fn draw_text(&mut self, text: &str, _x: f32, _y: f32, _style: TextStyle) {
            self.text_draws.push(text.to_owned());
        }
    }

    #[test]
    fn maze_fnv1a_hash_distinguishes_same_size_same_wall_count_mazes() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        // Both mazes are 3x2 with exactly 1 internal passage opened (so identical dimensions,
        // identical round_number, and identical wall segment count), differing only in coordinates!
        let maze_a = Maze::from_passages(3, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let maze_b = Maze::from_passages(3, 2, &[(Cell::new(1, 1), Cell::new(2, 1))]).unwrap();
        let spawns_a = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|c| TankPose::new(maze_a.cell_center(c).unwrap(), 0.0));
        let spawns_b = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|c| TankPose::new(maze_b.cell_center(c).unwrap(), 0.0));
        let battle_a = Battle::new(maze_a, BattleSettings::default(), &spawns_a).unwrap();
        let battle_b = Battle::new(maze_b, BattleSettings::default(), &spawns_b).unwrap();
        let snap_a = battle_a.snapshot();
        let snap_b = battle_b.snapshot();

        assert_eq!(snap_a.dimensions(), snap_b.dimensions());
        assert_eq!(snap_a.round_number(), snap_b.round_number());
        assert_eq!(snap_a.wall_segments().len(), snap_b.wall_segments().len());
        assert_ne!(
            compute_maze_content_hash(&snap_a, vp),
            compute_maze_content_hash(&snap_b, vp),
            "FNV-1a maze hash must change whenever any wall coordinate changes"
        );

        let mut painter = MockPainter::new(1384, 960);
        let mut renderer = SceneRenderer::new(None);
        let names = ["红队先锋", "莱卡猎犬"];
        let opts = RenderOptions {
            player_names: &names,
            ..RenderOptions::default()
        };
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_a), &opts);
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_a), &opts);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(1));
        assert!(painter.text_draws.iter().any(|t| t == "红队先锋"));

        // Switching to maze_b immediately invalidates slot 0 even though round & wall count match.
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_b), &opts);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(2));
    }
}
