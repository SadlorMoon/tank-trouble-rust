//! 像素密度自适应的矢量光栅化，所有绘制从只读快照取得状态。

mod hud;
mod tank;

use crate::assets::{Skin, Sprite, Team};
use crate::interpolate::RenderFrame;
use hud::{HudCache, HudState};
use std::io;
use tank::TankColors;
use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::{EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot, TankPose, ToroPhase};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, StrokeDash, Transform,
};

pub const WIDTH: usize = MOVIEWIDTH as usize;
pub const HEIGHT: usize = MOVIEHEIGHT as usize;
const ARENA: f32 = (MOVIEHEIGHT - HEIGHTTOBOTTOM) as f32;
const PAGE: u32 = 0xFFFFFF;
const FLOOR: u32 = 0xE6E6E6;
const WALL: u32 = 0x4D4D4D;
const TRACK: u32 = 0x111111;
const WHITE: u32 = 0xFFFFFF;
const MUTED: u32 = 0x555555;
const PROBE: u32 = 0xAE4717;

fn color(rgb: u32, opacity: u8) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, opacity)
}

fn paint(rgb: u32, opacity: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb, opacity));
    paint.anti_alias = true;
    paint
}

#[derive(PartialEq, Eq)]
struct ArenaKey {
    round: u64,
    dimensions: (u32, u32),
    wall_count: usize,
    scene_size: (u32, u32),
}

pub struct Frame {
    size: (usize, usize),
    scene: Option<Pixmap>,
    static_arena_cache: Option<Pixmap>,
    arena_key: Option<ArenaKey>,
    hud_cache: HudCache,
    skin: Option<Skin>,
    skin_enabled: bool,
    pixels: Vec<u32>,
    #[cfg(test)]
    arena_redraws: usize,
}

impl Frame {
    pub fn new() -> io::Result<Self> {
        Ok(Self::with_hud(HudCache::new()?, Skin::discover()))
    }

    fn with_hud(hud_cache: HudCache, skin: Option<Skin>) -> Self {
        Self {
            size: (0, 0),
            scene: None,
            static_arena_cache: None,
            arena_key: None,
            hud_cache,
            skin_enabled: skin.is_some(),
            skin,
            pixels: Vec::new(),
            #[cfg(test)]
            arena_redraws: 0,
        }
    }

    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn toggle_skin(&mut self) {
        if self.skin.is_some() {
            self.skin_enabled = !self.skin_enabled;
        }
    }

    pub fn draw(
        &mut self,
        frame: RenderFrame<'_>,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        size: (usize, usize),
    ) -> io::Result<()> {
        let snapshot = frame.snapshot;
        let (width, height) = (size.0 as u32, size.1 as u32);
        let scale = (width as f32 / WIDTH as f32).min(height as f32 / HEIGHT as f32);
        let (x, y) = center_canvas((width, height), scale);
        let transform = Transform::from_row(scale, 0.0, 0.0, scale, x, y);
        let scene = pixmap(&mut self.scene, width, height)?;
        let arena_key = ArenaKey {
            round: snapshot.round_number(),
            dimensions: snapshot.dimensions(),
            wall_count: snapshot.wall_segments().len(),
            scene_size: (width, height),
        };
        let background = pixmap(&mut self.static_arena_cache, width, height)?;
        let origin = arena_origin(snapshot);
        if self.arena_key.as_ref() != Some(&arena_key) {
            background.fill(color(PAGE, 255));
            Canvas {
                scene: background,
                transform,
            }
            .draw_arena(snapshot, origin);
            self.arena_key = Some(arena_key);
            #[cfg(test)]
            {
                self.arena_redraws += 1;
            }
        }
        scene.data_mut().copy_from_slice(background.data());
        let active_skin = self.skin.as_ref().filter(|_| self.skin_enabled);
        Canvas { scene, transform }.draw_scene(
            frame,
            origin,
            show_probes,
            laika.is_some(),
            active_skin,
        );
        self.hud_cache.composite(
            scene,
            transform,
            HudState::new(
                snapshot,
                show_probes,
                laika,
                self.skin.as_ref().map(|_| self.skin_enabled),
            ),
            active_skin,
        )?;

        self.pixels.resize(scene.pixels().len(), 0);
        let (colors, []) = scene.data().as_chunks::<4>() else {
            unreachable!("an RGBA pixmap has four bytes per pixel");
        };
        for (pixel, rgba) in self.pixels.iter_mut().zip(colors) {
            // tiny-skia stores RGBA bytes, minifb expects a packed 0x00RRGGBB.
            *pixel = u32::from_be_bytes(*rgba) >> 8;
        }
        self.size = size;
        Ok(())
    }
}

fn pixmap(slot: &mut Option<Pixmap>, width: u32, height: u32) -> io::Result<&mut Pixmap> {
    if slot
        .as_ref()
        .is_none_or(|image| image.width() != width || image.height() != height)
    {
        let image =
            Pixmap::new(width, height).ok_or_else(|| io::Error::other("无法分配矢量渲染缓冲区"))?;
        *slot = Some(image);
    }
    slot.as_mut()
        .ok_or_else(|| io::Error::other("无法分配矢量渲染缓冲区"))
}

fn center_canvas(size: (u32, u32), scale: f32) -> (f32, f32) {
    (
        (size.0 as f32 - WIDTH as f32 * scale) / 2.0,
        (size.1 as f32 - HEIGHT as f32 * scale) / 2.0,
    )
}

fn arena_origin(snapshot: &RenderSnapshot) -> Point {
    let (width, height) = snapshot.dimensions();
    Point::new(
        (WIDTH as f64 - (f64::from(width) * snapshot.scale()).floor()) / 2.0,
        (f64::from(ARENA) - (f64::from(height) * snapshot.scale()).floor()) / 2.0,
    )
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

fn add_line(path: &mut PathBuilder, from: Point, to: Point) {
    path.move_to(from.x as f32, from.y as f32);
    path.line_to(to.x as f32, to.y as f32);
}

fn polyline(points: &[Point], closed: bool) -> Option<Path> {
    let (start, rest) = points.split_first()?;
    let mut path = PathBuilder::new();
    path.move_to(start.x as f32, start.y as f32);
    for point in rest {
        path.line_to(point.x as f32, point.y as f32);
    }
    if closed {
        path.close();
    }
    path.finish()
}

struct Canvas<'a> {
    scene: &'a mut Pixmap,
    transform: Transform,
}

impl Canvas<'_> {
    fn sprite(&mut self, sprite: &Sprite, pose: TankPose, scale: f64, opacity: f64) {
        let transform = sprite.transform(
            scale as f32,
            pose.angle_deg as f32,
            pose.position.x as f32,
            pose.position.y as f32,
        );
        self.scene.draw_pixmap(
            0,
            0,
            sprite.image.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                opacity: opacity as f32,
                ..PixmapPaint::default()
            },
            self.transform.pre_concat(transform),
            None,
        );
    }

    fn fill(&mut self, path: &Path, rgb: u32, opacity: u8) {
        self.scene.fill_path(
            path,
            &paint(rgb, opacity),
            FillRule::Winding,
            self.transform,
            None,
        );
    }

    fn stroke(&mut self, path: &Path, rgb: u32, opacity: u8, style: &Stroke) {
        self.scene
            .stroke_path(path, &paint(rgb, opacity), style, self.transform, None);
    }

    fn rectangle(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: u32) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            self.scene
                .fill_rect(rect, &paint(rgb, 255), self.transform, None);
        }
    }

    fn circle(&mut self, point: Point, radius: f64, rgb: u32, opacity: u8) {
        if let Some(path) = PathBuilder::from_circle(point.x as f32, point.y as f32, radius as f32)
        {
            self.fill(&path, rgb, opacity);
        }
    }

    fn ring(&mut self, point: Point, radius: f64, rgb: u32, opacity: u8, width: f64) {
        if let Some(path) = PathBuilder::from_circle(point.x as f32, point.y as f32, radius as f32)
        {
            self.stroke(
                &path,
                rgb,
                opacity,
                &Stroke {
                    width: width as f32,
                    ..Stroke::default()
                },
            );
        }
    }

    fn weapon_effects(
        &mut self,
        snapshot: &RenderSnapshot,
        origin: Point,
        show_probes: bool,
        laika: bool,
        skin: Option<&Skin>,
    ) {
        let unit = snapshot.scale() / 50.0;
        for signal in snapshot.remote_signals() {
            let from = translated(signal.source, origin);
            let to = translated(signal.target, origin);
            let color = TankColors::player(signal.owner, laika).turret;
            if let Some(path) = polyline(&[from, to], false) {
                self.stroke(
                    &path,
                    color,
                    105,
                    &Stroke {
                        width: unit as f32,
                        dash: StrokeDash::new(
                            vec![4.0 * unit as f32, 5.0 * unit as f32],
                            (signal.phase * 9.0 * unit) as f32,
                        ),
                        ..Stroke::default()
                    },
                );
            }
            for phase in [signal.phase, (signal.phase + 0.5) % 1.0] {
                self.ring(
                    from,
                    signal.diameter * (0.1 + phase * 0.4),
                    color,
                    (120.0 * (1.0 - phase)) as u8,
                    0.9 * unit,
                );
            }
        }
        for ray in snapshot.death_rays() {
            let color = TankColors::player(ray.owner, laika).turret;
            let center = translated(ray.origin, origin);
            if ray.charge_radius > 0.0 {
                self.circle(center, ray.charge_radius, color, 110);
                self.ring(center, ray.charge_radius, color, 220, unit);
                self.circle(center, ray.charge_radius * 0.35, WHITE, 230);
            }
            let points: Vec<_> = ray.points.iter().map(|&p| translated(p, origin)).collect();
            if let Some(path) = polyline(&points, false) {
                let mut style = Stroke {
                    width: (ray.thickness + 3.0 * unit) as f32,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                self.stroke(&path, color, 110, &style);
                style.width = ray.thickness as f32;
                self.stroke(&path, color, 255, &style);
                style.width *= 0.45;
                self.stroke(&path, WHITE, 245, &style);
            }
        }
        for mine in snapshot.mines() {
            let center = translated(mine.position, origin);
            if show_probes {
                self.ring(center, mine.trigger_radius, PROBE, 175, unit);
                if mine.opacity == 0.0 {
                    self.circle(center, 1.3 * unit, PROBE, 205);
                }
            }
            if mine.opacity == 0.0 {
                continue;
            }
            if let Some(sprite) = skin.and_then(|skin| {
                skin.mine(
                    mine.armed || mine.detonation_left.is_some(),
                    Team::player(mine.owner, laika),
                )
            }) {
                self.sprite(
                    sprite,
                    TankPose::new(center, mine.angle_deg),
                    unit * 0.25,
                    mine.opacity,
                );
                continue;
            }
            let color = TankColors::player(mine.owner, laika).turret;
            let opacity = (255.0 * mine.opacity) as u8;
            let transform = |(x, y)| local(center, mine.angle_deg, unit, x, y);
            self.silhouette(
                &[
                    (-4.5, -3.5),
                    (4.5, -3.5),
                    (6.0, -1.0),
                    (5.0, 3.5),
                    (2.0, 4.5),
                    (-2.0, 4.5),
                    (-5.0, 3.5),
                    (-6.0, -1.0),
                ]
                .map(transform),
                color,
                opacity,
                unit as f32,
            );
            let light = if mine.detonation_left.is_some() {
                0xFF5939
            } else if mine.armed {
                0xFFC451
            } else {
                WHITE
            };
            self.circle(center, 1.6 * unit, light, opacity);
        }
    }

    fn equipment(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        let unit = snapshot.scale() / 50.0;
        for equipment in snapshot.equipment() {
            match *equipment {
                EquipmentSnapshot::ElToro {
                    owner,
                    phase,
                    horns,
                    radius,
                    ..
                } => {
                    let color = TankColors::player(owner, laika).turret;
                    let horns = horns.map(|p| translated(p, origin));
                    if let Some(path) = polyline(&horns, false) {
                        self.stroke(
                            &path,
                            color,
                            120,
                            &Stroke {
                                width: (1.5 * unit) as f32,
                                ..Stroke::default()
                            },
                        );
                    }
                    for horn in horns {
                        let opacity = match phase {
                            ToroPhase::Ready => 115,
                            ToroPhase::Charging { ticks_left } => 255 - 12 * ticks_left as u8,
                            ToroPhase::Running { .. } => 255,
                        };
                        self.circle(horn, radius * 0.75, color, opacity);
                        self.ring(horn, radius * 0.75, WHITE, opacity, 0.9 * unit);
                    }
                }
                EquipmentSnapshot::Shield {
                    owner,
                    center,
                    radius,
                    impacts_left,
                    wave_phase,
                    impacts,
                } => {
                    let center = translated(center, origin);
                    let color = TankColors::player(owner, laika).turret;
                    self.circle(
                        center,
                        radius,
                        color,
                        if impacts_left == 0 { 20 } else { 38 },
                    );
                    self.ring(
                        center,
                        radius,
                        color,
                        if impacts_left == 0 { 118 } else { 225 },
                        1.5 * unit,
                    );
                    self.ring(
                        center,
                        radius * (0.45 + 0.55 * f64::from(wave_phase) / 42.0),
                        WHITE,
                        if impacts_left == 0 { 35 } else { 95 },
                        unit,
                    );
                    for impact in impacts
                        .into_iter()
                        .flatten()
                        .filter(|impact| impact.age < 12)
                    {
                        let age = f64::from(impact.age);
                        let position =
                            Point::new(center.x + impact.offset.x, center.y + impact.offset.y);
                        self.ring(
                            position,
                            (1.5 + age * 0.6) * unit,
                            WHITE,
                            (235.0 * (1.0 - age / 12.0)) as u8,
                            1.1 * unit,
                        );
                    }
                }
            }
        }
    }

    fn silhouette(&mut self, points: &[Point], rgb: u32, opacity: u8, edge: f32) {
        if let Some(path) = polyline(points, true) {
            self.fill(&path, rgb, opacity);
            if edge > 0.0 {
                self.stroke(
                    &path,
                    TRACK,
                    opacity,
                    &Stroke {
                        width: edge,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    fn draw_arena(&mut self, snapshot: &RenderSnapshot, origin: Point) {
        let (width, height) = snapshot.dimensions();
        let scale = snapshot.scale();
        let width = (f64::from(width) * scale).floor() as f32;
        let height = (f64::from(height) * scale).floor() as f32;
        let (x, y) = (origin.x as f32, origin.y as f32);
        let half_wall = (scale / 16.0).floor() as f32;
        let border = half_wall + 1.0;
        // The current maze grid is rectangular and every cell has a floor.
        self.rectangle(
            x - border,
            y - border,
            width + 2.0 * border,
            height + 2.0 * border,
            0x000000,
        );
        self.rectangle(x, y, width, height, FLOOR);
        let mut walls = PathBuilder::new();
        let snap = |point: Point| translated(Point::new(point.x.floor(), point.y.floor()), origin);
        for wall in snapshot.wall_segments() {
            add_line(&mut walls, snap(wall.start()), snap(wall.end()));
        }
        if let Some(path) = walls.finish() {
            self.stroke(
                &path,
                WALL,
                255,
                &Stroke {
                    width: 2.0 * half_wall,
                    line_cap: LineCap::Square,
                    ..Stroke::default()
                },
            );
        }
    }

    fn draw_scene(
        &mut self,
        frame: RenderFrame<'_>,
        origin: Point,
        show_probes: bool,
        laika: bool,
        skin: Option<&Skin>,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        for item in snapshot.crates() {
            let scale = frame.crate_scale(item);
            if scale <= 0.0 {
                continue;
            }
            let center = translated(item.position, origin);
            if let Some(sprite) = skin.and_then(|skin| skin.crate_pickup.as_ref()) {
                self.sprite(sprite, TankPose::new(center, item.angle_deg), scale, 1.0);
                continue;
            }
            let t = |(x, y)| local(center, item.angle_deg, scale, x, y);
            self.silhouette(
                &[(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)].map(t),
                0xC9974E,
                255,
                1.2,
            );
            let mut slats = PathBuilder::new();
            for y in [-4.0, 3.0] {
                add_line(&mut slats, t((-9.0, y)), t((9.0, y)));
            }
            if let Some(path) = slats.finish() {
                self.stroke(
                    &path,
                    0x825627,
                    255,
                    &Stroke {
                        width: scale as f32,
                        ..Stroke::default()
                    },
                );
            }
            self.silhouette(
                &[(-9.0, 6.0), (6.0, -9.0), (9.0, -6.0), (-6.0, 9.0)].map(t),
                0xE2B775,
                255,
                (scale * 0.85) as f32,
            );
        }

        for mark in snapshot.aimers() {
            let mut points: Vec<_> = mark.points.iter().map(|&p| translated(p, origin)).collect();
            let split = match mark.reflection {
                Some(index) => index,
                None if points.len() == 2 => {
                    let from = points[0];
                    let to = points[1];
                    let length = (to.x - from.x).hypot(to.y - from.y);
                    let fraction = (20.0 * unit / length).min(1.0);
                    points.insert(
                        1,
                        Point::new(
                            from.x + (to.x - from.x) * fraction,
                            from.y + (to.y - from.y) * fraction,
                        ),
                    );
                    1
                }
                None => continue,
            };
            if let Some(path) = polyline(&points[..=split], false) {
                self.stroke(
                    &path,
                    TankColors::player(mark.owner, laika).turret,
                    180,
                    &Stroke {
                        width: unit as f32,
                        ..Stroke::default()
                    },
                );
            }
            if let Some(path) = polyline(&points[split..], false) {
                self.stroke(
                    &path,
                    TankColors::player(mark.owner, laika).turret,
                    210,
                    &Stroke {
                        width: unit as f32,
                        dash: StrokeDash::new(vec![5.0, 4.0], 0.0),
                        ..Stroke::default()
                    },
                );
            }
        }

        for trail in snapshot.toro_trails() {
            self.silhouette(
                &trail.corners.map(|p| translated(p, origin)),
                TankColors::player(trail.owner, laika).turret,
                168 - trail.age as u8 * 42,
                0.0,
            );
        }
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            let pose = frame.tank_pose(tank.id, tank.pose);
            let center = translated(pose.position, origin);
            let toro = snapshot.equipment().iter().any(|equipment| {
                matches!(equipment, EquipmentSnapshot::ElToro { owner, .. } if *owner == tank.id)
            });
            if let Some(sprites) =
                skin.and_then(|skin| skin.tank(tank.weapon, toro, Team::player(tank.id, laika)))
            {
                for sprite in sprites {
                    self.sprite(
                        sprite,
                        TankPose::new(center, pose.angle_deg),
                        tank.tank_scale,
                        1.0,
                    );
                }
                continue;
            }
            self.tank(
                center,
                pose.angle_deg,
                tank.tank_scale,
                tank.weapon,
                TankColors::player(tank.id, laika),
            );
        }
        self.weapon_effects(snapshot, origin, show_probes, laika, skin);
        self.equipment(snapshot, origin, laika);
        for (index, bullet) in snapshot.bullets().iter().enumerate() {
            let p = translated(frame.bullet_position(index, bullet.position), origin);
            if let Some(sprite) = skin.and_then(|skin| skin.bullet.as_ref()) {
                self.sprite(sprite, TankPose::new(p, 0.0), unit, 1.0);
            } else {
                self.circle(p, 2.75 * unit, TRACK, 255);
            }
        }
        for (index, &projectile) in snapshot.projectiles().iter().enumerate() {
            let projectile = frame.projectile(index, projectile);
            let center = translated(projectile.position, origin);
            let t = |(x, y)| local(center, projectile.angle_deg, unit, x, y);
            let team = TankColors::player(projectile.owner, laika).turret;
            match projectile.kind {
                ProjectileKind::RcMissile => {
                    for (distance, radius, opacity) in
                        [(6.0, 2.2, 135), (9.0, 1.8, 90), (12.0, 1.2, 45)]
                    {
                        self.circle(t((0.0, distance)), radius * unit, team, opacity);
                    }
                }
                ProjectileKind::Homing => {
                    let trail = if projectile.homing_active {
                        team
                    } else {
                        MUTED
                    };
                    for (distance, size, alpha) in
                        [(6.5, 2.3, 130), (9.0, 1.8, 85), (12.0, 1.4, 40)]
                    {
                        self.circle(t((0.0, distance)), size * unit, trail, alpha);
                    }
                }
                _ => {}
            }
            if let Some(sprite) = skin.and_then(|skin| {
                skin.projectile(projectile.kind, Team::player(projectile.owner, laika))
            }) {
                self.sprite(
                    sprite,
                    TankPose::new(center, projectile.angle_deg),
                    unit,
                    projectile.opacity,
                );
                continue;
            }
            match projectile.kind {
                ProjectileKind::FragBomb => {
                    self.circle(center, 3.6 * unit, TRACK, 255);
                    self.circle(center, 2.6 * unit, team, 255);
                    self.circle(t((0.0, -1.3)), 0.75 * unit, WHITE, 255);
                }
                ProjectileKind::Fragment => {
                    self.silhouette(
                        &[(0.0, -2.5), (1.8, 0.5), (0.0, 2.0), (-1.6, 0.5)].map(t),
                        team,
                        (255.0 * projectile.opacity) as u8,
                        0.0,
                    );
                }
                ProjectileKind::Gatling => {
                    self.silhouette(
                        &[(-1.2, -2.0), (1.2, -2.0), (1.2, 1.7), (-1.2, 1.7)].map(t),
                        TRACK,
                        255,
                        0.0,
                    );
                }
                ProjectileKind::RcMissile => {
                    self.silhouette(
                        &[
                            (0.0, -5.25),
                            (2.45, -1.8),
                            (2.45, 1.1),
                            (3.85, 4.5),
                            (0.0, 3.5),
                            (-3.85, 4.5),
                            (-2.45, 1.1),
                            (-2.45, -1.8),
                        ]
                        .map(t),
                        team,
                        255,
                        unit as f32,
                    );
                    self.circle(t((0.0, -0.8)), 1.2 * unit, WHITE, 255);
                }
                ProjectileKind::Homing => {
                    self.silhouette(
                        &[
                            (0.0, -5.25),
                            (2.2, -1.8),
                            (3.85, 4.0),
                            (0.0, 2.6),
                            (-3.85, 4.0),
                            (-2.2, -1.8),
                        ]
                        .map(t),
                        team,
                        255,
                        1.0,
                    );
                }
            }
        }
        for beam in snapshot.lasers() {
            let points: Vec<_> = beam.points.iter().map(|&p| translated(p, origin)).collect();
            if let Some(path) = polyline(&points, false) {
                let mut style = Stroke {
                    width: 5.0 * unit as f32,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                self.stroke(
                    &path,
                    TankColors::player(beam.owner, laika).turret,
                    115,
                    &style,
                );
                style.width = 2.0 * unit as f32;
                self.stroke(&path, WHITE, 255, &style);
            }
        }
        if show_probes {
            for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
                for &point in &tank.collision_points {
                    self.circle(translated(point, origin), 1.5, PROBE, 255);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput, TankPose};

    #[test]
    fn equipped_tanks_add_shield_and_charge_vectors_to_the_headless_frame() {
        let passages: Vec<_> = (1..12)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(12, 1, &passages).unwrap();
        let spawns =
            [3, 9].map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1384, 960);
        frame
            .draw(RenderFrame::still(&battle.snapshot()), false, None, size)
            .unwrap();
        let before = frame.pixels().to_vec();
        assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        let idle = TankInput::default();
        for _ in 0..35 {
            battle.step(&[idle, idle]).unwrap();
        }
        let fire = TankInput { fire: true, ..idle };
        battle.step(&[idle, fire]).unwrap();
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let mut differences = [0, 0];
        for (index, (&old, &new)) in before.iter().zip(frame.pixels()).enumerate() {
            if old != new {
                differences[usize::from(index % size.0 > size.0 / 2)] += 1;
            }
        }
        assert!(differences[0] > 250 && differences[1] > 100);
        for _ in 1..10 {
            battle.step(&[idle, idle]).unwrap();
        }
        let snapshot = battle.snapshot();
        assert_eq!(snapshot.toro_trails().len(), 1);
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
    }

    #[test]
    fn vector_frame_uses_native_size_and_produces_fractional_edge_coverage() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 61).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1730, 1200);
        frame
            .draw(RenderFrame::still(&battle.snapshot()), true, None, size)
            .unwrap();
        assert_eq!(frame.size(), size);
        assert_eq!(frame.scene.as_ref().unwrap().width(), 1730);
        assert_eq!(frame.pixels().len(), size.0 * size.1);
        let arena = frame.static_arena_cache.as_ref().unwrap();
        assert!(arena.pixels().iter().any(|pixel| {
            pixel.red() == pixel.green()
                && pixel.green() == pixel.blue()
                && (0x4E..0xE6).contains(&pixel.red())
        }));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_font_reuses_chinese_outlines_across_hud_changes() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let snapshot = battle.snapshot();
        let snapshot = RenderFrame::still(&snapshot);
        let mut frame = Frame::new().unwrap();
        assert!("玩家普通弹激光破片加特林追踪导弹遥控死光地雷活局探针"
            .chars()
            .all(|ch| frame.hud_cache.glyph_outline(ch).is_some()));
        let glyph = std::ptr::from_ref(frame.hud_cache.glyph_outline('玩').unwrap());
        let size = (1384, 960);
        frame.draw(snapshot, false, None, size).unwrap();
        frame.draw(snapshot, false, None, size).unwrap();
        assert_eq!(frame.hud_cache.redraws, 1);
        frame
            .draw(snapshot, false, Some(LaikaStatus::Dodging), size)
            .unwrap();
        assert_eq!(frame.hud_cache.redraws, 2);
        assert_eq!(
            glyph,
            std::ptr::from_ref(frame.hud_cache.glyph_outline('玩').unwrap())
        );
        for y in 817..849 {
            if frame.pixels()[y * size.0 + 102..y * size.0 + 192].contains(&TRACK) {
                return;
            }
        }
        panic!("没有绘出玩家姓名的黑色字形");
    }

    #[test]
    fn small_windows_render_directly_at_output_size_with_white_letterboxing() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 3).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame
            .draw(
                RenderFrame::still(&battle.snapshot()),
                false,
                None,
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.size(), (900, 480));
        assert_eq!(frame.scene.as_ref().unwrap().width(), 900);
        assert_eq!(frame.scene.as_ref().unwrap().height(), 480);
        assert_eq!(frame.pixels()[240 * 900 + 40], 0xFFFFFF);
        assert_eq!(frame.pixels()[470 * 900 + 450], 0xFFFFFF);
    }

    #[test]
    fn background_and_hud_cache_are_reused_and_invalidated_independently() {
        let mut battle = Battle::new_random_round(2, BattleSettings::default(), None, 17).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1384, 960);
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let background = frame.static_arena_cache.as_ref().unwrap().data().to_vec();
        battle
            .step(&[
                TankInput {
                    left: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 1);
        assert_eq!(
            frame.static_arena_cache.as_ref().unwrap().data(),
            background
        );
        frame
            .draw(
                RenderFrame::still(&snapshot),
                true,
                Some(LaikaStatus::Idle),
                size,
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 2);
        frame
            .draw(
                RenderFrame::still(&snapshot),
                true,
                Some(LaikaStatus::Idle),
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 2);
        assert_eq!(frame.hud_cache.redraws, 3);
        battle.restart_round().unwrap();
        frame
            .draw(
                RenderFrame::still(&battle.snapshot()),
                true,
                Some(LaikaStatus::Idle),
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 3);
        assert_eq!(frame.hud_cache.redraws, 4);
    }

    #[test]
    fn classic_palette_has_exact_solid_floor_wall_outline_and_tank_colors() {
        let maze = Maze::from_passages(6, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let spawns = [Cell::new(0, 0), Cell::new(4, 0), Cell::new(5, 1)]
            .map(|cell| TankPose::new(maze.cell_center(cell).unwrap(), 0.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let snapshot = battle.snapshot();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame
            .draw(
                RenderFrame::still(&snapshot),
                false,
                None,
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        let origin = arena_origin(&snapshot);
        let half_wall = (snapshot.scale() / 16.0).floor();
        let index =
            |x: f64, y: f64| (y * 2.0).floor() as usize * WIDTH * 2 + (x * 2.0).floor() as usize;
        let x = origin.x + snapshot.scale() * 1.5;
        assert_eq!(
            frame.pixels()[index(x, origin.y - half_wall - 2.0)],
            0xFFFFFF
        );
        assert_eq!(
            frame.pixels()[index(x, origin.y - half_wall - 0.5)],
            0x000000
        );
        assert_eq!(frame.pixels()[index(x, origin.y)], 0x4D4D4D);
        for column in [1.5, 2.5] {
            assert_eq!(
                frame.pixels()[index(
                    origin.x + snapshot.scale() * column,
                    origin.y + snapshot.scale() * 0.5
                )],
                0xE6E6E6
            );
        }
        let arena = &frame.pixels()[..(ARENA as usize * 2 * WIDTH * 2)];
        for rgb in [0xE61919, 0x19D919, 0x1A53FF] {
            assert!(arena.contains(&rgb));
        }
        frame
            .draw(
                RenderFrame::still(&snapshot),
                false,
                Some(LaikaStatus::Idle),
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        let arena = &frame.pixels()[..(ARENA as usize * 2 * WIDTH * 2)];
        assert!(arena.contains(&0x262626) && arena.contains(&0x666666));
        assert!(!arena.contains(&0x19D919));

        let idle = TankInput::default();
        battle
            .step(&[TankInput { fire: true, ..idle }, idle, idle])
            .unwrap();
        let fired = battle.snapshot();
        let bullet = translated(fired.bullets()[0].position, origin);
        frame
            .draw(
                RenderFrame::still(&fired),
                false,
                Some(LaikaStatus::Idle),
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        assert_eq!(frame.pixels()[index(bullet.x, bullet.y)], 0x111111);
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 3);
    }
}
