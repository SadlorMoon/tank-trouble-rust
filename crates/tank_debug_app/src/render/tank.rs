use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{Point, ProjectileKind, RenderSnapshot, TankSnapshot, WeaponKind};
use tiny_skia::{
    FillRule, GradientStop, LineJoin, LinearGradient, Paint, PathBuilder, Point as SkPoint,
    SpreadMode, Stroke, Transform,
};

use super::{add_line, color, Canvas, TRACK};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TankColors {
    body: u32,
    pub(super) turret: u32,
    pub(super) energy: u32,
    light: u32,
    shade: u32,
}

impl TankColors {
    pub(super) fn player(id: usize, laika: bool) -> Self {
        let (body, turret, light, shade, energy) = match (id % 16, laika) {
            (0, _) => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141),
            (1, true) => (0x262626, 0x666666, 0x959595, 0x484848, 0x8D95A7),
            (1, false) => (0x137A13, 0x19D919, 0x76EB58, 0x149714, 0x31BA5B),
            (2, _) => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC),
            (3, _) => (0xB35912, 0xE67E22, 0xFFA95C, 0x9E4B0D, 0xF39C3D),
            (4, _) => (0x6D1AB8, 0x9B30FF, 0xC688FF, 0x5E14A3, 0xB05CFF),
            (5, _) => (0x008291, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x26D0E3),
            (6, _) => (0xA81D62, 0xE62E8A, 0xFF78BC, 0x941655, 0xF052A1),
            (7, _) => (0x947200, 0xC89B00, 0xF5CF4C, 0x806200, 0xE0B319),
            // 8..15: high-contrast extended FFA palette for 9-16 player matches
            (8, _) => (0x0E745E, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x2DD4B0),
            (9, _) => (0xB83D32, 0xFF5E52, 0xFFA099, 0x992D24, 0xFF786E),
            (10, _) => (0x3730A3, 0x4F46E5, 0x9591FA, 0x2B2585, 0x6D66F2),
            (11, _) => (0x5A8C0A, 0x84CC16, 0xBEF264, 0x4A7308, 0x9FE034),
            (12, _) => (0x026AA7, 0x0EA5E9, 0x7DD3FC, 0x035388, 0x38BDF8),
            (13, _) => (0x9F1239, 0xE11D48, 0xFDA4AF, 0x881337, 0xF43F5E),
            (14, _) => (0x92400E, 0xD97706, 0xFCD34D, 0x78350F, 0xF59E0B),
            _ => (0x7E22CE, 0xC026D3, 0xF0ABFC, 0x6B21A8, 0xD946EF),
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub(super) fn for_team(team_id: u8) -> Self {
        let (body, turret, light, shade, energy) = match team_id % 8 {
            0 => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141), // Red
            1 => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC), // Blue
            2 => (0x137A13, 0x19B819, 0x76EB58, 0x149714, 0x31BA5B), // Green
            3 => (0xB36800, 0xE68A00, 0xFFC04D, 0x945200, 0xF59E0B), // Gold/Orange
            4 => (0x6D1AB8, 0x9B30FF, 0xC688FF, 0x5E14A3, 0xB05CFF), // Purple
            5 => (0x008291, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x26D0E3), // Cyan
            6 => (0xA81D62, 0xE62E8A, 0xFF78BC, 0x941655, 0xF052A1), // Magenta
            _ => (0x0E745E, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x2DD4B0), // Teal
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub(super) fn player_for(id: usize, tank_count: usize, laika: bool) -> Self {
        if tank_count == 6 {
            let (body, turret, light, shade, energy) = match id {
                0 => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141),
                1 => (0x921010, 0xCC1616, 0xFA4B4B, 0x9A1212, 0xDF3535),
                2 => (0xB82A14, 0xF0381C, 0xFF7058, 0xBD2C16, 0xF4583B),
                3 => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC),
                4 => (0x102A8A, 0x1540CC, 0x5A84EE, 0x1432A3, 0x3A68D8),
                _ => (0x1852A8, 0x2074F0, 0x7AB4FF, 0x1B62CC, 0x4C94FF),
            };
            Self {
                body,
                turret,
                energy,
                light,
                shade,
            }
        } else {
            Self::player(id, laika)
        }
    }

    pub(super) fn player_for_mode(
        id: usize,
        tank_count: usize,
        is_2v2: bool,
        laika: bool,
    ) -> Self {
        if is_2v2 {
            let (body, turret, light, shade, energy) = match id {
                0 => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141),
                1 => (0xC43B14, 0xFF5A1F, 0xFF9366, 0xA82E0C, 0xFF6B35),
                2 => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC),
                _ => (0x007594, 0x00A6CC, 0x5EE6F5, 0x005E78, 0x1BC5E0),
            };
            Self {
                body,
                turret,
                energy,
                light,
                shade,
            }
        } else {
            Self::player_for(id, tank_count, laika)
        }
    }

    pub(super) fn player_for_snapshot(
        id: usize,
        snapshot: &RenderSnapshot,
        laika: bool,
    ) -> Self {
        let count = snapshot.tanks().len();
        if snapshot.is_team_2v2()
            && snapshot.team_of(0) == Some(0)
            && snapshot.team_of(1) == Some(0)
            && snapshot.team_of(2) == Some(1)
            && snapshot.team_of(3) == Some(1)
        {
            return Self::player_for_mode(id, count, true, laika);
        }
        if count == 6
            && (0..3).all(|i| snapshot.team_of(i) == Some(0))
            && (3..6).all(|i| snapshot.team_of(i) == Some(1))
        {
            return Self::player_for(id, count, laika);
        }
        if let Some(team_id) = snapshot.team_of(id) {
            return Self::for_team(team_id);
        }
        Self::player(id, laika)
    }

    pub(super) fn debris(self, track: bool) -> u32 {
        // 对齐 02_main_loop_and_maze.as:812-813,984-991：
        // pNtrac 即车身基色 baseColor，pNturc 即炮塔色 turretColor（红/绿/蓝车两者同色，Laika 为深灰+浅灰）。
        if track {
            self.body
        } else {
            self.turret
        }
    }
}

pub(super) fn turret_variant(
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    shot_age: Option<u64>,
) -> Option<&'static str> {
    let has_shot = |kind| {
        snapshot
            .projectiles()
            .iter()
            .any(|shot| shot.owner == tank.id && shot.kind == kind)
    };
    match tank.weapon {
        WeaponKind::Bullet => match shot_age? {
            0 => Some("bullet_recoil"),
            1 => Some("bullet_recover"),
            _ => None,
        },
        WeaponKind::Frag => match shot_age? {
            0 => Some("frag_recoil"),
            1 => Some("frag_recover_1"),
            2 => Some("frag_recover_2"),
            3 => Some("frag_recover_3"),
            _ => None,
        },
        WeaponKind::Gatling => match shot_age? % 3 {
            1 => Some("gatling_spin_2"),
            2 => Some("gatling_spin_3"),
            _ => None,
        },
        WeaponKind::Homing if has_shot(ProjectileKind::Homing) => Some("homing_spent"),
        WeaponKind::RcMissile if tank.control_locked && has_shot(ProjectileKind::RcMissile) => {
            Some("remote_spent")
        }
        WeaponKind::DeathRay => {
            const FIRING: [&str; 11] = [
                "death_ray_fire_01",
                "death_ray_fire_02",
                "death_ray_fire_03",
                "death_ray_fire_04",
                "death_ray_fire_05",
                "death_ray_fire_06",
                "death_ray_fire_07",
                "death_ray_fire_08",
                "death_ray_fire_09",
                "death_ray_fire_10",
                "death_ray_fire_11",
            ];
            use tank_core::special::DEATHRAYWARMUPTIME;
            // 对齐 02_main_loop_and_maze.as:1405：fireDeathRay 在蓄力开始当帧即调用 owner.turret.play()，
            // 蓄力期播放第 21..31 帧（death_ray_fire_01..11），光束激活期间保持末帧。
            let ray = snapshot
                .death_rays()
                .iter()
                .find(|ray| ray.owner == tank.id)?;
            let elapsed = if ray.warmup_left > 0 {
                DEATHRAYWARMUPTIME.saturating_sub(ray.warmup_left) as usize
            } else {
                FIRING.len() - 1
            };
            Some(FIRING[elapsed.min(FIRING.len() - 1)])
        }
        _ => None,
    }
}

impl Canvas<'_> {
    pub(super) fn toro_horns(&mut self, center: Point, angle: f64, unit: f64, alpha: u8) {
        if alpha == 0 {
            return;
        }
        let mut path = PathBuilder::new();
        path.move_to(10.1, -7.7);
        path.quad_to(17.3, -12.5, 17.7, -20.0);
        path.line_to(16.8, -25.6);
        path.quad_to(22.9, -22.4, 24.3, -16.0);
        path.quad_to(24.4, -9.4, 18.4, -4.0);
        path.line_to(15.4, -3.5);
        path.close();
        let path = path.finish().expect("a closed horn profile");
        let shader = LinearGradient::new(
            SkPoint::from_xy(14.7, -16.2),
            SkPoint::from_xy(22.2, -12.3),
            vec![
                GradientStop::new(0.0, color(0xDBE4E9, alpha)),
                GradientStop::new(0.42, color(0xFFFFFF, alpha)),
                GradientStop::new(0.53, color(0xF7FAFC, alpha)),
                GradientStop::new(0.68, color(0xC3CEDB, alpha)),
                GradientStop::new(1.0, color(0x93A4B5, alpha)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .expect("a nonzero horn bevel gradient");
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        for side in [-1.0, 1.0] {
            let transform = Transform::from_scale(side * unit as f32, unit as f32)
                .post_rotate(angle as f32)
                .post_translate(center.x as f32, center.y as f32);
            let mut horn = Canvas {
                scene: self.scene,
                transform: self.transform.pre_concat(transform),
            };
            horn.scene
                .fill_path(&path, &paint, FillRule::Winding, horn.transform, None);
            horn.stroke(
                &path,
                0x171B23,
                alpha,
                &Stroke {
                    width: 1.36,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
            );
        }
    }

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
