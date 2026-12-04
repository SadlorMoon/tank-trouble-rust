use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{Point, ProjectileKind, RenderSnapshot, TankSnapshot, WeaponKind};
use tiny_skia::{
    FillRule, GradientStop, LineJoin, LinearGradient, Paint, PathBuilder, Point as SkPoint,
    SpreadMode, Stroke, Transform,
};

use super::{add_line, color, Canvas, TRACK};

#[derive(Clone, Copy)]
pub(super) struct TankColors {
    body: u32,
    pub(super) turret: u32,
    pub(super) energy: u32,
    light: u32,
    shade: u32,
}

impl TankColors {
    pub(super) fn player(id: usize, laika: bool) -> Self {
        let (body, turret, light, shade, energy) = match (id, laika) {
            (0, _) => (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141),
            (1, true) => (0x262626, 0x666666, 0x959595, 0x484848, 0x8D95A7),
            (1, false) => (0x137A13, 0x19D919, 0x76EB58, 0x149714, 0x31BA5B),
            _ => (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC),
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub(super) fn arena_slot(id: usize) -> Self {
        const PALETTE: [(u32, u32, u32, u32, u32); 16] = [
            (0xAB1616, 0xE61919, 0xFF5353, 0xB01515, 0xEF4141), // 0: 红
            (0x137A13, 0x19D919, 0x76EB58, 0x149714, 0x31BA5B), // 1: 绿
            (0x173CB6, 0x1A53FF, 0x729BFF, 0x183CC5, 0x4E80EC), // 2: 蓝
            (0x2B303A, 0x626A78, 0x9AA2B0, 0x3F4652, 0x8D95A7), // 3: 炭灰
            (0xC96400, 0xFF8C00, 0xFFB84D, 0xB35900, 0xFF9F1C), // 4: 橙
            (0x008A94, 0x00C8D7, 0x66E6F0, 0x007580, 0x00D4E0), // 5: 青
            (0x6E1E9E, 0x9B30E8, 0xC678FF, 0x5D1887, 0xA84AF0), // 6: 紫
            (0xB38600, 0xE6B800, 0xFFE066, 0x997300, 0xF2C922), // 7: 金
            (0xB80D68, 0xF02492, 0xFF7AC2, 0x9E0A58, 0xF542A4), // 8: 粉
            (0x0D6E6E, 0x17A6A6, 0x5FD3D3, 0x0A5959, 0x20B8B8), // 9: 鸭青
            (0x528A00, 0x82D400, 0xB8F553, 0x457500, 0x94E01B), // 10: 荧光绿
            (0xBD310E, 0xF24E24, 0xFF8A6B, 0xA3290B, 0xF56038), // 11: 珊瑚
            (0x28479E, 0x4270F0, 0x85A6FF, 0x213B85, 0x5480F5), // 12: 宝蓝
            (0x1E8255, 0x2EC480, 0x7AE6B5, 0x176B45, 0x3CD18E), // 13: 薄荷
            (0x9E0E2F, 0xDB1A47, 0xFF6B8E, 0x870A27, 0xE62E59), // 14: 绯红
            (0x4E5D6C, 0x758A9E, 0xA7BACB, 0x3F4C59, 0x869BB0), // 15: 钢灰
        ];
        let (body, turret, light, shade, energy) = PALETTE[id % PALETTE.len()];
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
        } else if tank_count > 3 {
            Self::arena_slot(id)
        } else {
            Self::player(id, laika)
        }
    }

    pub(super) fn for_tank(snapshot: &RenderSnapshot, id: usize, laika: bool, arena_mode: bool) -> Self {
        if arena_mode {
            match snapshot.tanks().get(id).and_then(|t| t.team) {
                Some(1) => Self::arena_slot(0), // 红队
                Some(2) => Self::arena_slot(2), // 蓝队
                Some(3) => Self::arena_slot(1), // 绿队
                Some(4) => Self::arena_slot(7), // 黄队
                _ => Self::arena_slot(id),
            }
        } else {
            Self::player_for(id, snapshot.tanks().len(), laika)
        }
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

    /// 供霓虹/高对比主题使用的饱和度与明度增强（经典 4399 主题绝不调用）。
    pub(super) fn boosted(self) -> Self {
        fn boost_rgb(rgb: u32, lift: f32) -> u32 {
            let r = ((rgb >> 16) & 0xFF) as f32;
            let g = ((rgb >> 8) & 0xFF) as f32;
            let b = (rgb & 0xFF) as f32;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let mid = (max_c + min_c) * 0.5;
            let sat = 1.24_f32;
            let adjust = |c: f32| -> u32 {
                let v = (mid + (c - mid) * sat + lift).clamp(0.0, 255.0).round() as u32;
                v & 0xFF
            };
            (adjust(r) << 16) | (adjust(g) << 8) | adjust(b)
        }
        Self {
            body: boost_rgb(self.body, 14.0),
            turret: boost_rgb(self.turret, 24.0),
            energy: boost_rgb(self.energy, 28.0),
            light: boost_rgb(self.light, 22.0),
            shade: boost_rgb(self.shade, 10.0),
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
