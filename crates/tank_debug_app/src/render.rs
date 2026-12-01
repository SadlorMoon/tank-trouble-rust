//! 像素密度自适应的矢量光栅化，所有绘制从只读快照取得状态。

use std::{env, fs, io, path::PathBuf};
use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{
    EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot, RoundPhase, TankSnapshot, ToroPhase,
    WeaponKind,
};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, StrokeDash, Transform,
};
use ttf_parser::{Face, OutlineBuilder};

pub const WIDTH: usize = MOVIEWIDTH as usize;
pub const HEIGHT: usize = MOVIEHEIGHT as usize;
const ARENA: f32 = (MOVIEHEIGHT - HEIGHTTOBOTTOM) as f32;
const MIN_SCALE: f32 = 2.0;
const PAGE: u32 = 0x0B131F;
const FLOOR: u32 = 0x172738;
const FLOOR_ALT: u32 = 0x1A2B3D;
const WALL: u32 = 0x91AABF;
const TRACK: u32 = 0x0A1420;
const HUD: u32 = 0x111E2E;
const OUTLINE: u32 = 0x344A5E;
const WHITE: u32 = 0xEAF4FE;
const MUTED: u32 = 0xB3C8DB;
const PROBE: u32 = 0xFF9172;
const TEAM: [u32; 3] = [0x4CE0BB, 0xFFC876, 0xB8A4FF];

fn color(rgb: u32, opacity: u8) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, opacity)
}

fn paint(rgb: u32, opacity: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb, opacity));
    paint.anti_alias = true;
    paint
}

pub struct Frame {
    width: u32,
    height: u32,
    scene: Option<Pixmap>,
    display: Option<Pixmap>,
    pixels: Vec<u32>,
    font: Vec<u8>,
}

impl Frame {
    pub fn new() -> io::Result<Self> {
        let mut paths = Vec::new();
        if let Some(windows) = env::var_os("WINDIR") {
            let fonts = PathBuf::from(windows).join("Fonts");
            paths.extend(
                ["msyh.ttc", "msyh.ttf", "simhei.ttf", "simsun.ttc"].map(|file| fonts.join(file)),
            );
        }
        paths.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
        let font = paths
            .into_iter()
            .find_map(|path| {
                let data = fs::read(path).ok()?;
                Face::parse(&data, 0).ok()?.glyph_index('坦')?;
                Some(data)
            })
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "找不到包含简体中文字形的系统字体")
            })?;
        Ok(Self::with_font(font))
    }

    fn with_font(font: Vec<u8>) -> Self {
        Self {
            width: 0,
            height: 0,
            scene: None,
            display: None,
            pixels: Vec::new(),
            font,
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width as usize, self.height as usize)
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn draw(
        &mut self,
        snapshot: &RenderSnapshot,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        size: (usize, usize),
    ) -> io::Result<()> {
        let (width, height) = (size.0 as u32, size.1 as u32);
        let display_scale = (width as f32 / WIDTH as f32).min(height as f32 / HEIGHT as f32);
        let reduced = display_scale < MIN_SCALE;
        let scale = display_scale.max(MIN_SCALE);
        let scene_size = if reduced {
            (
                (WIDTH as f32 * scale) as u32,
                (HEIGHT as f32 * scale) as u32,
            )
        } else {
            (width, height)
        };
        let scene = pixmap(&mut self.scene, scene_size.0, scene_size.1)?;
        let offset = center_canvas(scene_size, scale);
        let transform = Transform::from_row(scale, 0.0, 0.0, scale, offset.0, offset.1);
        scene.fill(color(PAGE, 255));
        let face = Face::parse(&self.font, 0).ok();
        let mut canvas = Canvas { scene, transform };
        canvas.draw_scene(snapshot, show_probes);
        canvas.hud(snapshot, show_probes, laika, face.as_ref());

        let shown = if reduced {
            let target = pixmap(&mut self.display, width, height)?;
            target.fill(color(PAGE, 255));
            let (x, y) = center_canvas((width, height), display_scale);
            let ratio = display_scale / scale;
            target.draw_pixmap(
                0,
                0,
                scene.as_ref(),
                &PixmapPaint {
                    quality: FilterQuality::Bicubic,
                    ..PixmapPaint::default()
                },
                Transform::from_row(ratio, 0.0, 0.0, ratio, x, y),
                None,
            );
            target
        } else {
            scene
        };
        self.pixels.resize(shown.pixels().len(), 0);
        for (pixel, rgba) in self.pixels.iter_mut().zip(shown.pixels()) {
            *pixel = (u32::from(rgba.red()) << 16)
                | (u32::from(rgba.green()) << 8)
                | u32::from(rgba.blue());
        }
        (self.width, self.height) = (width, height);
        Ok(())
    }
}

fn pixmap(slot: &mut Option<Pixmap>, width: u32, height: u32) -> io::Result<&mut Pixmap> {
    if slot
        .as_ref()
        .is_none_or(|image| image.width() != width || image.height() != height)
    {
        *slot = Pixmap::new(width, height);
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
            self.fill(&PathBuilder::from_rect(rect), rgb, 255);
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

    fn weapon_effects(&mut self, snapshot: &RenderSnapshot, origin: Point, show_probes: bool) {
        let unit = snapshot.scale() / 50.0;
        for signal in snapshot.remote_signals() {
            let from = translated(signal.source, origin);
            let to = translated(signal.target, origin);
            let color = TEAM[signal.owner];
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
            let color = TEAM[ray.owner];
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
            let color = TEAM[mine.owner];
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

    fn equipment(&mut self, snapshot: &RenderSnapshot, origin: Point) {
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
                    let color = TEAM[owner];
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
                    let color = TEAM[owner];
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

    fn draw_scene(&mut self, snapshot: &RenderSnapshot, show_probes: bool) {
        let (width, height) = snapshot.dimensions();
        let s = snapshot.scale();
        let unit = s / 50.0;
        let origin = Point::new(
            (WIDTH as f64 - f64::from(width) * s) / 2.0,
            (f64::from(ARENA) - f64::from(height) * s) / 2.0,
        );
        self.rectangle(
            origin.x as f32,
            origin.y as f32,
            (f64::from(width) * s) as f32,
            (f64::from(height) * s) as f32,
            FLOOR,
        );
        // 绘制整格底色，墙线用独立路径和方形线帽。
        let mut tiles = PathBuilder::new();
        for y in 0..height {
            for x in 0..width {
                if (x + y) % 2 == 0 {
                    if let Some(rect) = Rect::from_xywh(
                        (origin.x + f64::from(x) * s) as f32,
                        (origin.y + f64::from(y) * s) as f32,
                        s as f32,
                        s as f32,
                    ) {
                        tiles.push_rect(rect);
                    }
                }
            }
        }
        if let Some(path) = tiles.finish() {
            self.fill(&path, FLOOR_ALT, 255);
        }
        let mut walls = PathBuilder::new();
        for wall in snapshot.wall_segments() {
            add_line(
                &mut walls,
                translated(wall.start(), origin),
                translated(wall.end(), origin),
            );
        }
        if let Some(path) = walls.finish() {
            self.stroke(
                &path,
                WALL,
                255,
                &Stroke {
                    width: snapshot.wall_thickness() as f32,
                    line_cap: LineCap::Square,
                    ..Stroke::default()
                },
            );
        }

        for item in snapshot.crates() {
            let t = |(x, y)| {
                local(
                    translated(item.position, origin),
                    item.angle_deg,
                    item.scale,
                    x,
                    y,
                )
            };
            self.silhouette(
                &[(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)].map(t),
                0xECAB50,
                255,
                1.1,
            );
            self.silhouette(
                &[(-2.0, -7.0), (7.0, -2.0), (2.0, 7.0), (-7.0, 2.0)].map(t),
                0x704720,
                240,
                0.0,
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
                    TEAM[mark.owner],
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
                    TEAM[mark.owner],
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
                TEAM[trail.owner],
                168 - trail.age as u8 * 42,
                0.0,
            );
        }
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            self.tank(tank, origin);
        }
        self.weapon_effects(snapshot, origin, show_probes);
        self.equipment(snapshot, origin);
        for bullet in snapshot.bullets() {
            let p = translated(bullet.position, origin);
            self.circle(p, 2.35 * unit, TRACK, 255);
            self.circle(p, 1.6 * unit, TEAM[bullet.owner], 255);
        }
        for projectile in snapshot.projectiles() {
            let center = translated(projectile.position, origin);
            let t = |(x, y)| local(center, projectile.angle_deg, unit, x, y);
            let team = TEAM[projectile.owner];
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
                        0xFFF2BB,
                        255,
                        0.0,
                    );
                }
                ProjectileKind::RcMissile => {
                    for (distance, radius, opacity) in
                        [(6.0, 2.2, 135), (9.0, 1.8, 90), (12.0, 1.2, 45)]
                    {
                        self.circle(t((0.0, distance)), radius * unit, team, opacity);
                    }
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
                self.stroke(&path, TEAM[beam.owner], 115, &style);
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

    fn tank(&mut self, tank: &TankSnapshot, origin: Point) {
        let center = translated(tank.pose.position, origin);
        let t = |(x, y)| local(center, tank.pose.angle_deg, tank.tank_scale, x, y);
        self.silhouette(
            &tank.hull.map(|p| translated(p, origin)),
            0x234158,
            255,
            1.0,
        );
        for side in [-1.0, 1.0] {
            let edge = HULL_HALF_WIDTH * side;
            let inner = 20.0 * side;
            self.silhouette(
                &[
                    (inner, -HULL_HALF_HEIGHT),
                    (edge, -HULL_HALF_HEIGHT),
                    (edge, HULL_HALF_HEIGHT),
                    (inner, HULL_HALF_HEIGHT),
                ]
                .map(t),
                TRACK,
                255,
                0.0,
            );
            let mut treads = PathBuilder::new();
            for y in [-30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0] {
                add_line(&mut treads, t((inner, y)), t((edge - 2.0 * side, y)));
            }
            if let Some(path) = treads.finish() {
                self.stroke(
                    &path,
                    OUTLINE,
                    255,
                    &Stroke {
                        width: 0.85,
                        ..Stroke::default()
                    },
                );
            }
        }
        let front = tank
            .turret_profile
            .iter()
            .map(|&(_, y)| y)
            .fold(0.0, f64::min);
        let team = TEAM[tank.id];
        let points: Vec<_> = tank.turret_profile.iter().copied().map(t).collect();
        self.silhouette(&points, team, 255, 1.0);
        self.circle(center, tank.tank_scale * 8.5, TRACK, 225);
        self.circle(center, tank.tank_scale * 4.5, WHITE, 230);
        if tank.weapon == WeaponKind::Gatling {
            let mut barrels = PathBuilder::new();
            for x in [-5.0, 5.0] {
                add_line(&mut barrels, t((x, front + 3.0)), t((x, -24.0)));
            }
            if let Some(path) = barrels.finish() {
                self.stroke(
                    &path,
                    TRACK,
                    255,
                    &Stroke {
                        width: 0.9,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    fn hud(
        &mut self,
        snapshot: &RenderSnapshot,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        face: Option<&Face<'_>>,
    ) {
        self.rectangle(0.0, ARENA, WIDTH as f32, HEIGHTTOBOTTOM as f32, HUD);
        self.rectangle(0.0, ARENA, WIDTH as f32, 1.0, OUTLINE);
        let Some(face) = face else {
            return;
        };
        for tank in snapshot.tanks() {
            let x = 15.0 + 171.0 * tank.id as f32;
            let state = if tank.alive { "" } else { "  出局" };
            let name = if tank.id == 1 && laika.is_some() {
                String::from("Laika AI")
            } else {
                format!("玩家 {}", tank.id + 1)
            };
            self.text(
                face,
                (x, 421.0),
                18.0,
                &format!("{name}   {}{state}", tank.score),
                TEAM[tank.id],
            );
            self.text(
                face,
                (x, 442.0),
                13.0,
                &format!("{}   活弹 {}", tank.weapon.name(), tank.live_bullets),
                WHITE,
            );
        }
        let mode = if let Some(state) = laika {
            let action = match state {
                LaikaStatus::Idle => "待命",
                LaikaStatus::Pursuing => "追击",
                LaikaStatus::Collecting => "拾取",
                LaikaStatus::Retreating => "撤退",
                LaikaStatus::Dodging => "规避",
                LaikaStatus::Recovering => "脱困",
                LaikaStatus::Aiming => "瞄准",
                LaikaStatus::Firing => "开火",
            };
            format!("1P 对战 AI   {action}")
        } else {
            String::from("2P 本地对战")
        };
        self.text(face, (357.0, 421.0), 15.0, &mode, WHITE);
        let status = match snapshot.phase() {
            RoundPhase::Playing => String::from("对战中"),
            RoundPhase::Aftermath { ticks_left } => {
                format!("余震 {:.1} 秒", f32::from(ticks_left) / 25.0)
            }
            RoundPhase::Frozen { .. } => match snapshot.tanks().iter().find(|tank| tank.alive) {
                Some(tank) if tank.id == 1 && laika.is_some() => String::from("Laika 获胜"),
                Some(tank) => format!("玩家 {} 获胜", tank.id + 1),
                None => String::from("平局"),
            },
            RoundPhase::Reset { .. } => String::from("准备下一局"),
        };
        self.text(
            face,
            (535.0, 421.0),
            16.0,
            &format!("第 {} 局", snapshot.round_number()),
            WHITE,
        );
        self.text(face, (535.0, 442.0), 13.0, &status, MUTED);
        self.rectangle(15.0, 450.0, 662.0, 1.0, OUTLINE);
        let probes = if show_probes { "显示" } else { "隐藏" };
        let p2_controls = if laika.is_none() {
            "  方向键 + M"
        } else {
            ""
        };
        self.text(
            face,
            (15.0, 472.0),
            13.0,
            &format!(
                "WASD + 空格 / Q{p2_controls}   F2 模式   R 重开   F1 / Tab 探针{probes}   Esc 退出"
            ),
            MUTED,
        );
    }

    fn text(
        &mut self,
        face: &Face<'_>,
        (x, baseline): (f32, f32),
        size: f32,
        text: &str,
        rgb: u32,
    ) {
        let mut outline = GlyphOutline {
            path: PathBuilder::new(),
            x,
            baseline,
            unit: size / f32::from(face.units_per_em()),
        };
        for ch in text.chars() {
            let Some(glyph) = face.glyph_index(ch) else {
                continue;
            };
            face.outline_glyph(glyph, &mut outline);
            outline.x += f32::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * outline.unit;
        }
        if let Some(path) = outline.path.finish() {
            self.fill(&path, rgb, 255);
        }
    }
}

struct GlyphOutline {
    path: PathBuilder,
    x: f32,
    baseline: f32,
    unit: f32,
}

impl GlyphOutline {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.unit, self.baseline - y * self.unit)
    }
}

impl OutlineBuilder for GlyphOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let (a, b) = self.point(a, b);
        let (x, y) = self.point(x, y);
        self.path.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (a, b) = self.point(a, b);
        let (c, d) = self.point(c, d);
        let (x, y) = self.point(x, y);
        self.path.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.path.close();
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
        let mut frame = Frame::with_font(Vec::new());
        let size = (1384, 960);
        frame.draw(&battle.snapshot(), false, None, size).unwrap();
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
        frame.draw(&snapshot, false, None, size).unwrap();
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
        frame.draw(&snapshot, false, None, size).unwrap();
    }

    #[test]
    fn vector_frame_uses_native_size_and_produces_fractional_edge_coverage() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 61).unwrap();
        let mut frame = Frame::with_font(Vec::new());
        let size = (1730, 1200);
        frame.draw(&battle.snapshot(), true, None, size).unwrap();
        assert_eq!(frame.size(), size);
        assert_eq!(frame.scene.as_ref().unwrap().width(), 1730);
        assert_eq!(frame.pixels().len(), size.0 * size.1);
        assert!(frame.pixels().contains(&WALL));
        assert!(frame.pixels().iter().copied().any(|pixel| {
            let red = pixel >> 16;
            let green = (pixel >> 8) & 0xFF;
            (0x55..0x90).contains(&red) && (0x70..0xA9).contains(&green) && !TEAM.contains(&pixel)
        }));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_font_renders_chinese_hud_as_antialiased_outlines() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let mut frame = Frame::new().unwrap();
        let face = Face::parse(&frame.font, 0).unwrap();
        assert!("玩家普通弹激光破片加特林追踪导弹遥控死光地雷枚活局探针"
            .chars()
            .all(|ch| face.glyph_index(ch).is_some()));
        frame
            .draw(
                &battle.snapshot(),
                false,
                Some(LaikaStatus::Dodging),
                (1384, 960),
            )
            .unwrap();
        let row_start = 1384 * 805;
        let hud_pixels = &frame.pixels()[row_start..1384 * 847];
        assert!(hud_pixels.contains(&TEAM[0]));
        assert!(hud_pixels.iter().copied().any(|pixel| {
            let g = (pixel >> 8) & 0xff;
            (0x50..0xD0).contains(&g) && !TEAM.contains(&pixel)
        }));
    }

    #[test]
    fn below_two_times_resolution_is_supersampled_and_letterboxed() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 3).unwrap();
        let mut frame = Frame::with_font(Vec::new());
        frame
            .draw(&battle.snapshot(), false, None, (900, 480))
            .unwrap();
        assert_eq!(frame.size(), (900, 480));
        assert_eq!(frame.scene.as_ref().unwrap().width(), 1384);
        assert_eq!(frame.scene.as_ref().unwrap().height(), 960);
        assert_eq!(frame.pixels()[240 * 900 + 40], PAGE);
        assert_eq!(frame.pixels()[470 * 900 + 450], HUD);
    }
}
