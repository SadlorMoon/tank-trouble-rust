//! Tank color palettes, turret animation variant selection, and vector fallback
//! tank/horn rendering over [`Painter`].

use tank_core::special::DEATHRAYWARMUPTIME;
use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{Point, ProjectileKind, RenderSnapshot, TankSnapshot, WeaponKind};

use crate::painter::{Affine2d, GradientStop, Painter, PathCmd, Rgba, StrokeStyle};

use super::TRACK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TankColors {
    pub body: u32,
    pub turret: u32,
    pub energy: u32,
    pub light: u32,
    pub shade: u32,
}

impl TankColors {
    pub fn player(id: usize, laika: bool) -> Self {
        // `body` and `turret` match `assets::COLORS` / 4399 `baseColor` & `turretColor` 1:1
        // (`0xFF0000` red, `0x00FF00` green, `0x0000FF` blue, `0x262626`/`0x666666` Laika)
        // so all runtime VFX (Shield, El Toro ribbon, tank debris, Laser, Death Ray, RC Signal,
        // and Homing target smoke) match Adobe Flash Player 32 and tinted tank sprites identically.
        let (body, turret, light, shade, energy) = match (id % 16, laika) {
            (0, _) => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xFF0000),
            (1, true) => (0x262626, 0x666666, 0x959595, 0x484848, 0x666666),
            (1, false) => (0x00FF00, 0x00FF00, 0x76FF76, 0x149714, 0x00FF00),
            (2, _) => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x0000FF),
            (3, _) => (0xE67E22, 0xE67E22, 0xFFA95C, 0x9E4B0D, 0xE67E22),
            (4, _) => (0x9B30FF, 0x9B30FF, 0xC688FF, 0x5E14A3, 0x9B30FF),
            (5, _) => (0x00B8CC, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x00B8CC),
            (6, _) => (0xE62E8A, 0xE62E8A, 0xFF78BC, 0x941655, 0xE62E8A),
            (7, _) => (0xC89B00, 0xC89B00, 0xF5CF4C, 0x806200, 0xC89B00),
            (8, _) => (0x14B896, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x14B896),
            (9, _) => (0xFF5E52, 0xFF5E52, 0xFFA099, 0x992D24, 0xFF5E52),
            (10, _) => (0x4F46E5, 0x4F46E5, 0x9591FA, 0x2B2585, 0x4F46E5),
            (11, _) => (0x84CC16, 0x84CC16, 0xBEF264, 0x4A7308, 0x84CC16),
            (12, _) => (0x0EA5E9, 0x0EA5E9, 0x7DD3FC, 0x035388, 0x0EA5E9),
            (13, _) => (0xE11D48, 0xE11D48, 0xFDA4AF, 0x881337, 0xE11D48),
            (14, _) => (0xD97706, 0xD97706, 0xFCD34D, 0x78350F, 0xD97706),
            _ => (0xC026D3, 0xC026D3, 0xF0ABFC, 0x6B21A8, 0xC026D3),
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub fn for_team(team_id: u8) -> Self {
        let (body, turret, light, shade, energy) = match team_id % 8 {
            0 => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xFF0000), // Red
            1 => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x0000FF), // Blue
            2 => (0x00FF00, 0x00FF00, 0x76FF76, 0x149714, 0x00FF00), // Green
            3 => (0xE68A00, 0xE68A00, 0xFFC04D, 0x945200, 0xE68A00), // Gold/Orange
            4 => (0x9B30FF, 0x9B30FF, 0xC688FF, 0x5E14A3, 0x9B30FF), // Purple
            5 => (0x00B8CC, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x00B8CC), // Cyan
            6 => (0xE62E8A, 0xE62E8A, 0xFF78BC, 0x941655, 0xE62E8A), // Magenta
            _ => (0x14B896, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x14B896), // Teal
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub fn player_2v2(id: usize) -> Self {
        let (body, turret, light, shade, energy) = match id {
            0 => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xFF0000),
            1 => (0xFF5A2E, 0xFF5A2E, 0xFF9366, 0xA82E0C, 0xFF5A2E),
            2 => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x0000FF),
            _ => (0x00B8CC, 0x00B8CC, 0x5EE6F5, 0x005E78, 0x00B8CC),
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    pub fn player_3v3(id: usize) -> Self {
        let (body, turret, light, shade, energy) = match id {
            0 => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xFF0000),
            1 => (0xCC1616, 0xCC1616, 0xFA4B4B, 0x9A1212, 0xCC1616),
            2 => (0xFF5A2E, 0xFF5A2E, 0xFF9366, 0xBD2C16, 0xFF5A2E),
            3 => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x0000FF),
            4 => (0x1540CC, 0x1540CC, 0x5A84EE, 0x1432A3, 0x1540CC),
            _ => (0x0EA5E9, 0x0EA5E9, 0x7AB4FF, 0x1B62CC, 0x0EA5E9),
        };
        Self {
            body,
            turret,
            energy,
            light,
            shade,
        }
    }

    /// Strictly reads team membership from `snapshot.team_of(id)` / `snapshot.is_team_2v2()`.
    pub fn player_for_snapshot(id: usize, snapshot: &RenderSnapshot, laika: bool) -> Self {
        let count = snapshot.tanks().len();
        if snapshot.is_team_2v2()
            && snapshot.team_of(0) == Some(0)
            && snapshot.team_of(1) == Some(0)
            && snapshot.team_of(2) == Some(1)
            && snapshot.team_of(3) == Some(1)
        {
            return Self::player_2v2(id);
        }
        if count == 6
            && (0..3).all(|i| snapshot.team_of(i) == Some(0))
            && (3..6).all(|i| snapshot.team_of(i) == Some(1))
        {
            return Self::player_3v3(id);
        }
        if let Some(team_id) = snapshot.team_of(id) {
            return Self::for_team(team_id);
        }
        Self::player(id, laika)
    }

    pub fn debris(self, track: bool) -> u32 {
        if track {
            self.body
        } else {
            self.turret
        }
    }
}

pub fn turret_variant(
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

pub fn draw_toro_horns_painter(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    center: Point,
    angle_deg: f64,
    unit: f64,
    alpha: u8,
) {
    if alpha == 0 {
        return;
    }
    const HORN_CMDS: [PathCmd; 7] = [
        PathCmd::MoveTo(10.1, -7.7),
        PathCmd::QuadTo(17.3, -12.5, 17.7, -20.0),
        PathCmd::LineTo(16.8, -25.6),
        PathCmd::QuadTo(22.9, -22.4, 24.3, -16.0),
        PathCmd::QuadTo(24.4, -9.4, 18.4, -4.0),
        PathCmd::LineTo(15.4, -3.5),
        PathCmd::Close,
    ];
    const HORN_HIGHLIGHT: [PathCmd; 5] = [
        PathCmd::MoveTo(14.5, -8.5),
        PathCmd::QuadTo(19.2, -13.2, 18.6, -21.0),
        PathCmd::QuadTo(21.4, -18.5, 21.8, -14.0),
        PathCmd::QuadTo(21.5, -9.8, 17.2, -5.6),
        PathCmd::Close,
    ];
    for side in [-1.0_f32, 1.0_f32] {
        let local_xf = Affine2d::scale(side * unit as f32, unit as f32)
            .post_rotate_deg(angle_deg as f32)
            .post_translate(center.x as f32, center.y as f32);
        painter.set_transform(world_xf.pre_concat(local_xf));
        painter.fill_path(&HORN_CMDS, Rgba::rgba(0xD8E2EC, alpha));
        painter.fill_path(&HORN_HIGHLIGHT, Rgba::rgba(0xFFFFFF, alpha.saturating_sub(25)));
        painter.stroke_path(
            &HORN_CMDS,
            Rgba::rgba(0x171B23, alpha),
            StrokeStyle::round(1.36),
        );
    }
    painter.set_transform(world_xf);
}

pub fn draw_vector_tank(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    center: Point,
    angle_deg: f64,
    size: f64,
    weapon: WeaponKind,
    colors: TankColors,
) {
    let local_xf = Affine2d::scale(size as f32, size as f32)
        .post_rotate_deg(angle_deg as f32)
        .post_translate(center.x as f32, center.y as f32);
    painter.set_transform(world_xf.pre_concat(local_xf));

    outlined_rect(painter, -21.0, -33.0, 42.0, 70.0, colors.body);
    painter.fill_rect(-17.0, -30.0, 34.0, 13.0, Rgba::rgb(colors.turret));
    painter.fill_rect(-14.0, 25.0, 28.0, 6.0, Rgba::rgb(colors.shade));

    let half_width = HULL_HALF_WIDTH as f32;
    let half_height = HULL_HALF_HEIGHT as f32;
    let mut groove_cmds = Vec::with_capacity(28);
    for x in [-half_width, half_width - 12.0] {
        outlined_rect(painter, x, -half_height, 12.0, 2.0 * half_height, 0x494949);
        for y in [-30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0] {
            groove_cmds.push(PathCmd::MoveTo(x + 2.0, y));
            groove_cmds.push(PathCmd::LineTo(x + 10.0, y));
        }
    }
    painter.stroke_path(
        &groove_cmds,
        Rgba::rgb(0x838383),
        StrokeStyle::solid(2.4),
    );

    draw_vector_barrel(painter, weapon, colors);

    painter.fill_circle(0.0, 4.0, 21.0, Rgba::rgb(colors.shade));
    painter.fill_circle(0.0, 1.0, 21.0, Rgba::rgb(TRACK));
    let dome_stops = [
        GradientStop {
            offset: 0.0,
            color: Rgba::rgb(colors.light),
        },
        GradientStop {
            offset: 0.52,
            color: Rgba::rgb(colors.turret),
        },
        GradientStop {
            offset: 1.0,
            color: Rgba::rgb(colors.shade),
        },
    ];
    painter.fill_circle_linear_gradient(0.0, 1.0, 18.5, -13.0, -13.0, 15.0, 16.0, &dome_stops);
    painter.fill_circle(3.0, 4.0, 6.0, Rgba::rgb(colors.shade));
    painter.stroke_circle(3.0, 4.0, 6.0, Rgba::rgb(TRACK), StrokeStyle::solid(1.5));
    painter.fill_rect(1.0, 1.0, 4.0, 2.0, Rgba::rgb(colors.light));

    painter.set_transform(world_xf);
}

fn outlined_rect(painter: &mut dyn Painter, x: f32, y: f32, w: f32, h: f32, rgb: u32) {
    painter.fill_rect(x, y, w, h, Rgba::rgb(TRACK));
    painter.fill_rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, Rgba::rgb(rgb));
}

fn draw_vector_barrel(painter: &mut dyn Painter, weapon: WeaponKind, colors: TankColors) {
    let barrel = colors.turret;
    match weapon {
        WeaponKind::Bullet => {
            outlined_rect(painter, -7.0, -52.0, 14.0, 42.0, barrel);
            outlined_rect(painter, -9.0, -52.0, 18.0, 9.0, colors.shade);
        }
        WeaponKind::Laser => {
            outlined_rect(painter, -5.0, -61.0, 10.0, 47.0, colors.light);
            for x in [-15.0, 7.0] {
                outlined_rect(painter, x, -40.0, 8.0, 24.0, barrel);
            }
        }
        WeaponKind::Frag => {
            outlined_rect(painter, -13.0, -50.0, 26.0, 38.0, barrel);
            outlined_rect(painter, -15.0, -55.0, 30.0, 12.0, colors.shade);
        }
        WeaponKind::Gatling => {
            for (x, y) in [(-12.0, -52.0), (-4.0, -56.0), (4.0, -52.0)] {
                outlined_rect(painter, x, y, 8.0, 43.0, barrel);
            }
            outlined_rect(painter, -12.0, -44.0, 24.0, 7.0, colors.shade);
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
            painter.fill_polygon(&points, Rgba::rgb(barrel));
            painter.stroke_polyline(&points, true, Rgba::rgb(TRACK), StrokeStyle::round(3.0));
            if weapon == WeaponKind::RcMissile {
                outlined_rect(painter, 11.0, 10.0, 5.0, 24.0, colors.shade);
                painter.fill_circle(13.5, 34.0, 4.5, Rgba::rgb(TRACK));
                painter.fill_circle(13.5, 34.0, 2.5, Rgba::rgb(colors.light));
            }
        }
        WeaponKind::DeathRay => {
            outlined_rect(painter, -13.0, -42.0, 26.0, 31.0, colors.shade);
            for x in [-13.0, 5.0] {
                outlined_rect(painter, x, -52.0, 8.0, 40.0, barrel);
            }
        }
        WeaponKind::Mine => {
            outlined_rect(painter, -24.0, -28.0, 48.0, 21.0, barrel);
            painter.fill_rect(-19.0, -23.0, 38.0, 5.0, Rgba::rgb(TRACK));
        }
    }
}
