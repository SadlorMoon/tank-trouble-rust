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
            (0, _) => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xEF4141),
            (1, true) => (0x262626, 0x666666, 0x959595, 0x484848, 0x8D95A7),
            (1, false) => (0x00FF00, 0x00FF00, 0x76FF76, 0x149714, 0x31BA5B),
            (2, _) => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x4E80EC),
            (3, _) => (0xE67E22, 0xE67E22, 0xFFA95C, 0x9E4B0D, 0xF39C3D),
            (4, _) => (0x9B30FF, 0x9B30FF, 0xC688FF, 0x5E14A3, 0xB05CFF),
            (5, _) => (0x00B8CC, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x26D0E3),
            (6, _) => (0xE62E8A, 0xE62E8A, 0xFF78BC, 0x941655, 0xF052A1),
            (7, _) => (0xC89B00, 0xC89B00, 0xF5CF4C, 0x806200, 0xE0B319),
            (8, _) => (0x14B896, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x2DD4B0),
            (9, _) => (0xFF5E52, 0xFF5E52, 0xFFA099, 0x992D24, 0xFF786E),
            (10, _) => (0x4F46E5, 0x4F46E5, 0x9591FA, 0x2B2585, 0x6D66F2),
            (11, _) => (0x84CC16, 0x84CC16, 0xBEF264, 0x4A7308, 0x9FE034),
            (12, _) => (0x0EA5E9, 0x0EA5E9, 0x7DD3FC, 0x035388, 0x38BDF8),
            (13, _) => (0xE11D48, 0xE11D48, 0xFDA4AF, 0x881337, 0xF43F5E),
            (14, _) => (0xD97706, 0xD97706, 0xFCD34D, 0x78350F, 0xF59E0B),
            _ => (0xC026D3, 0xC026D3, 0xF0ABFC, 0x6B21A8, 0xD946EF),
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
            0 => (0xFF0000, 0xFF0000, 0xFF6666, 0xB01515, 0xEF4141), // Red
            1 => (0x0000FF, 0x0000FF, 0x6680FF, 0x1028A8, 0x4E80EC), // Blue
            2 => (0x00FF00, 0x00FF00, 0x76FF76, 0x149714, 0x31BA5B), // Green
            3 => (0xE68A00, 0xE68A00, 0xFFC04D, 0x945200, 0xF59E0B), // Gold/Orange
            4 => (0x9B30FF, 0x9B30FF, 0xC688FF, 0x5E14A3, 0xB05CFF), // Purple
            5 => (0x00B8CC, 0x00B8CC, 0x5EE6F5, 0x006E7A, 0x26D0E3), // Cyan
            6 => (0xE62E8A, 0xE62E8A, 0xFF78BC, 0x941655, 0xF052A1), // Magenta
            _ => (0x14B896, 0x14B896, 0x6EE7CE, 0x0A5C4A, 0x2DD4B0), // Teal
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
        if let Some(slot) = snapshot
            .seat_palette(id)
            .and_then(|i| crate::assets::Team(usize::from(i)).default_slot())
        {
            return Self::player(slot, false);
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
    turret_variant_with_gatling(snapshot, tank, shot_age, None)
}

pub fn turret_variant_with_gatling(
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    shot_age: Option<u64>,
    gatling_spin_phase: Option<u32>,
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
        WeaponKind::Gatling => {
            let phase = gatling_spin_phase.or_else(|| shot_age.map(|a| a as u32))?;
            match phase % 3 {
                1 => Some("gatling_spin_2"),
                2 => Some("gatling_spin_3"),
                _ => None,
            }
        }
        WeaponKind::Homing if tank.missile_launched || has_shot(ProjectileKind::Homing) => {
            Some("homing_spent")
        }
        WeaponKind::RcMissile
            if (tank.missile_launched || tank.control_locked)
                && has_shot(ProjectileKind::RcMissile) =>
        {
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
            // `frame_53.as:1271` calls `owner.turret.play()` from Frame 20 on the trigger tick
            // (`warmup_left == DEATHRAYWARMUPTIME == 15`), so Frame 20 (`None`, 0 bars) holds on
            // the trigger tick, then Frames 21..=25 (bar 1), 26..=30 (bar 2), 31 (bar 3, `stop()`)
            // step sequentially across the 15-tick (`0.60s`) warmup before beam eruption.
            if ray.warmup_left >= DEATHRAYWARMUPTIME {
                return None;
            }
            let idx = if ray.warmup_left > 0 {
                (DEATHRAYWARMUPTIME - 1 - ray.warmup_left) as usize
            } else {
                FIRING.len() - 1
            };
            Some(FIRING[idx.min(FIRING.len() - 1)])
        }
        _ => None,
    }
}

/// Returns how many of the 3 horizontal nose coils (`0..=3`) are charged on a `DeathRay` turret
/// (`GameTank.swf` `DefineSprite_68` frames `20 -> 21..25 -> 26..30 -> 31`).
pub fn death_ray_charge_bars(snapshot: &RenderSnapshot, tank_id: usize) -> u8 {
    let Some(ray) = snapshot.death_rays().iter().find(|r| r.owner == tank_id) else {
        return 0;
    };
    if ray.warmup_left >= DEATHRAYWARMUPTIME {
        0
    } else if ray.warmup_left >= 10 {
        1
    } else if ray.warmup_left >= 5 {
        2
    } else {
        3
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

#[allow(clippy::too_many_arguments)]
pub fn draw_vector_tank(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    center: Point,
    angle_deg: f64,
    size: f64,
    weapon: WeaponKind,
    death_ray_bars: u8,
    gatling_phase: u8,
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

    draw_vector_barrel(painter, weapon, death_ray_bars, gatling_phase, colors);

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

fn draw_vector_barrel(
    painter: &mut dyn Painter,
    weapon: WeaponKind,
    death_ray_bars: u8,
    gatling_phase: u8,
    colors: TankColors,
) {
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
            let ys = match gatling_phase % 3 {
                1 => [-56.0_f32, -52.0, -52.0],
                2 => [-52.0_f32, -52.0, -56.0],
                _ => [-52.0_f32, -56.0, -52.0],
            };
            for ((x, _), y) in [(-12.0, 0), (-4.0, 1), (4.0, 2)].into_iter().zip(ys) {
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
            outlined_rect(painter, -8.0, -55.0, 16.0, 42.0, barrel);
            for (idx, y) in [(-31.0_f32), -41.0, -51.0].into_iter().enumerate() {
                let fill = if (idx as u8) < death_ray_bars {
                    0x2D3138
                } else {
                    colors.light
                };
                outlined_rect(painter, -16.0, y, 32.0, 7.5, fill);
            }
        }
        WeaponKind::Mine => {
            outlined_rect(painter, -24.0, -28.0, 48.0, 21.0, barrel);
            painter.fill_rect(-19.0, -23.0, 38.0, 5.0, Rgba::rgb(TRACK));
        }
    }
}
