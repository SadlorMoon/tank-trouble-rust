use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{Point, WeaponKind};
use tiny_skia::{
    FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Point as SkPoint, SpreadMode,
    Stroke, Transform,
};

use super::{add_line, color, Canvas, TRACK};

#[derive(Clone, Copy)]
pub(super) struct TankColors {
    body: u32,
    pub(super) turret: u32,
    light: u32,
    shade: u32,
}

impl TankColors {
    pub(super) fn player(id: usize, laika: bool) -> Self {
        let (body, turret, light, shade) = match (id, laika) {
            (0, _) => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515),
            (1, true) => (0x262626, 0x666666, 0x959595, 0x484848),
            (1, false) => (0x137A13, 0x19D919, 0x76EB58, 0x149714),
            _ => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5),
        };
        Self {
            body,
            turret,
            light,
            shade,
        }
    }
}

impl Canvas<'_> {
    pub(super) fn tank(
        &mut self,
        center: Point,
        angle: f64,
        size: f64,
        weapon: WeaponKind,
        colors: TankColors,
    ) {
        let transform = Transform::from_scale(size as f32, size as f32)
            .post_rotate(angle as f32)
            .post_translate(center.x as f32, center.y as f32);
        let mut art = Canvas {
            scene: self.scene,
            transform: self.transform.pre_concat(transform),
        };

        art.outlined_rect(-21.0, -33.0, 42.0, 70.0, colors.body);
        art.rectangle(-17.0, -30.0, 34.0, 13.0, colors.turret);
        art.rectangle(-14.0, 25.0, 28.0, 6.0, colors.shade);
        let mut grooves = PathBuilder::new();
        let half_width = HULL_HALF_WIDTH as f32;
        let half_height = HULL_HALF_HEIGHT as f32;
        for x in [-half_width, half_width - 12.0] {
            art.outlined_rect(x, -half_height, 12.0, 2.0 * half_height, 0x494949);
            for y in [-30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0] {
                add_line(
                    &mut grooves,
                    Point::new(f64::from(x + 2.0), y),
                    Point::new(f64::from(x + 10.0), y),
                );
            }
        }
        if let Some(path) = grooves.finish() {
            art.stroke(
                &path,
                0x838383,
                255,
                &Stroke {
                    width: 2.4,
                    ..Stroke::default()
                },
            );
        }

        art.barrel(weapon, colors);
        let base = Point::new(0.0, 1.0);
        art.circle(Point::new(0.0, 4.0), 21.0, colors.shade, 255);
        art.circle(base, 21.0, TRACK, 255);
        if let Some(path) = PathBuilder::from_circle(0.0, 1.0, 18.5) {
            let shader = LinearGradient::new(
                SkPoint::from_xy(-13.0, -13.0),
                SkPoint::from_xy(15.0, 16.0),
                vec![
                    GradientStop::new(0.0, color(colors.light, 255)),
                    GradientStop::new(0.52, color(colors.turret, 255)),
                    GradientStop::new(1.0, color(colors.shade, 255)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .expect("valid turret gradient");
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            art.scene
                .fill_path(&path, &paint, FillRule::Winding, art.transform, None);
        }
        art.circle(Point::new(3.0, 4.0), 6.0, colors.shade, 255);
        art.ring(Point::new(3.0, 4.0), 6.0, TRACK, 255, 1.5);
        art.rectangle(1.0, 1.0, 4.0, 2.0, colors.light);
    }

    fn outlined_rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: u32) {
        self.rectangle(x, y, width, height, TRACK);
        self.rectangle(x + 2.0, y + 2.0, width - 4.0, height - 4.0, color);
    }

    fn barrel(&mut self, weapon: WeaponKind, colors: TankColors) {
        let barrel = colors.turret;
        match weapon {
            WeaponKind::Bullet => {
                self.outlined_rect(-7.0, -52.0, 14.0, 42.0, barrel);
                self.outlined_rect(-9.0, -52.0, 18.0, 9.0, colors.shade);
            }
            WeaponKind::Laser => {
                self.outlined_rect(-5.0, -61.0, 10.0, 47.0, colors.light);
                for x in [-15.0, 7.0] {
                    self.outlined_rect(x, -40.0, 8.0, 24.0, barrel);
                }
            }
            WeaponKind::Frag => {
                self.outlined_rect(-13.0, -50.0, 26.0, 38.0, barrel);
                self.outlined_rect(-15.0, -55.0, 30.0, 12.0, colors.shade);
            }
            WeaponKind::Gatling => {
                for (x, y) in [(-12.0, -52.0), (-4.0, -56.0), (4.0, -52.0)] {
                    self.outlined_rect(x, y, 8.0, 43.0, barrel);
                }
                self.outlined_rect(-12.0, -44.0, 24.0, 7.0, colors.shade);
            }
            WeaponKind::Homing | WeaponKind::RcMissile => {
                let points = [
                    (0.0, -61.0),
                    (10.0, -47.0),
                    (10.0, -27.0),
                    (15.0, -14.0),
                    (-15.0, -14.0),
                    (-10.0, -27.0),
                    (-10.0, -47.0),
                ];
                self.silhouette(&points.map(|(x, y)| Point::new(x, y)), barrel, 255, 3.0);
                if weapon == WeaponKind::RcMissile {
                    self.outlined_rect(11.0, 10.0, 5.0, 24.0, colors.shade);
                    self.circle(Point::new(13.5, 34.0), 4.5, TRACK, 255);
                    self.circle(Point::new(13.5, 34.0), 2.5, colors.light, 255);
                }
            }
            WeaponKind::DeathRay => {
                self.outlined_rect(-13.0, -42.0, 26.0, 31.0, colors.shade);
                for x in [-13.0, 5.0] {
                    self.outlined_rect(x, -52.0, 8.0, 40.0, barrel);
                }
            }
            WeaponKind::Mine => {
                self.outlined_rect(-24.0, -28.0, 48.0, 21.0, barrel);
                self.rectangle(-19.0, -23.0, 38.0, 5.0, TRACK);
            }
        }
    }
}
