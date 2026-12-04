//! Wave A0 新机制视觉表现 + 观战/回放专属超级透视叠层（仅读取 `RenderSnapshot`，绝不修改核心物理）。
//!
//! 包含：
//! - 复活无敌双环闪烁与多命生命点（`lives` / `invuln_ticks`）
//! - 高价值空投箱 3 秒预告倒计时圈、奖励徽章与落地金色强力箱（`snapshot.airdrops()`）
//! - 电击护盾跳跃锯齿电弧与充能点（`EquipmentSnapshot::ElectroShield`）
//! - 缩圈毒雾外部渐变暗红/紫遮罩与脉冲安全区边界/预警虚线圆（`snapshot.storm()`）
//! - 观战/回放专属超级叠层：2 次反弹弹道预演、轻量网格危险热力图、AI 思路弹幕气泡

use std::f64::consts::{FRAC_PI_2, TAU};

use tank_core::{
    AirdropReward, EquipmentKind, EquipmentSnapshot, GameRng, Point, ProjectileKind,
    RenderSnapshot, SplitMix64, WallSegment, WeaponKind,
};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Point as SkPoint,
    RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use crate::interpolate::RenderFrame;
use crate::theme::VisualTheme;

use super::hud::{HudCache, ARENA_SIDEBAR_W, ARENA_STAGE_H, ARENA_STAGE_W};
use super::{color, local, paint, polyline, translated, Canvas, TankColors, WHITE};

pub const THOUGHT_DECAY_TICKS: u16 = 75;

impl Canvas<'_> {
    /// 绘制主题可选迷宫网格线（经典 4399 主题 `grid_line == None` 零开销跳过）。
    pub(super) fn draw_theme_grid(
        &mut self,
        snapshot: &RenderSnapshot,
        origin: Point,
        theme: &VisualTheme,
    ) {
        let Some(grid_rgb) = theme.grid_line else {
            return;
        };
        if theme.grid_alpha == 0 {
            return;
        }
        let (gw, gh) = snapshot.dimensions();
        let scale = snapshot.scale();
        let x0 = origin.x as f32;
        let y0 = origin.y as f32;
        let maze_w = (f64::from(gw) * scale).floor() as f32;
        let maze_h = (f64::from(gh) * scale).floor() as f32;

        let mut pb = PathBuilder::new();
        for cx in 1..gw {
            let x = x0 + (f64::from(cx) * scale) as f32;
            pb.move_to(x, y0);
            pb.line_to(x, y0 + maze_h);
        }
        for cy in 1..gh {
            let y = y0 + (f64::from(cy) * scale) as f32;
            pb.move_to(x0, y);
            pb.line_to(x0 + maze_w, y);
        }
        if let Some(path) = pb.finish() {
            self.stroke(
                &path,
                grid_rgb,
                theme.grid_alpha,
                &Stroke {
                    width: 1.0,
                    ..Stroke::default()
                },
            );
        }

        // 蓝图主题额外绘制半格细十字准星
        if theme.id == "tactical_blueprint" {
            let mut sub = PathBuilder::new();
            let arm = (scale * 0.08).clamp(2.0, 6.0) as f32;
            for cy in 0..gh {
                let my = y0 + ((f64::from(cy) + 0.5) * scale) as f32;
                for cx in 0..gw {
                    let mx = x0 + ((f64::from(cx) + 0.5) * scale) as f32;
                    sub.move_to(mx - arm, my);
                    sub.line_to(mx + arm, my);
                    sub.move_to(mx, my - arm);
                    sub.line_to(mx, my + arm);
                }
            }
            if let Some(path) = sub.finish() {
                self.stroke(
                    &path,
                    grid_rgb,
                    theme.grid_alpha / 2,
                    &Stroke {
                        width: 0.75,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    /// 高价值空投箱渲染：预告期画脉冲金色目标环 + 收缩倒计时弧 + 奖励徽章；落地期画发光金色高价值箱。
    pub(super) fn draw_airdrops(
        &mut self,
        snapshot: &RenderSnapshot,
        origin: Point,
        theme: &VisualTheme,
    ) {
        if snapshot.airdrops().is_empty() {
            return;
        }
        let unit = snapshot.scale() / 50.0;
        let tick = snapshot.tick();
        for drop in snapshot.airdrops() {
            let center = translated(drop.position, origin);
            let pulse = 0.5 + 0.5 * ((tick as f64) * 0.28).sin();
            if drop.ticks_left > 0 {
                let total = drop.total_ticks.max(1) as f64;
                let frac = (f64::from(drop.ticks_left) / total).clamp(0.0, 1.0);
                let outer_r = (19.5 + 1.5 * pulse) * unit;
                self.radial_glow_disc(
                    center,
                    outer_r * 1.25,
                    theme.airdrop_ring,
                    (55.0 + 35.0 * pulse) as u8,
                );
                // 外圈脉冲目标环
                self.ring(
                    center,
                    outer_r,
                    theme.airdrop_ring,
                    (170.0 + 75.0 * pulse) as u8,
                    (1.6 * unit).max(1.2),
                );
                // 随剩余时间收缩的落点圈
                let shrink_r = (6.5 + 13.0 * frac) * unit;
                self.ring(
                    center,
                    shrink_r,
                    theme.airdrop_crate,
                    215,
                    (1.1 * unit).max(0.9),
                );
                // 顺时针倒计时弧
                let sweep = frac * TAU;
                if let Some(arc) = sweep_arc(center, outer_r * 0.84, -FRAC_PI_2, sweep, 28) {
                    self.stroke(
                        &arc,
                        theme.airdrop_crate,
                        245,
                        &Stroke {
                            width: (2.4 * unit).max(1.8) as f32,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        },
                    );
                }
                // 四向十字刻度线
                let mut ticks = PathBuilder::new();
                for k in 0..4 {
                    let a = f64::from(k) * FRAC_PI_2;
                    let r0 = outer_r * 0.68;
                    let r1 = outer_r * 1.08;
                    ticks.move_to(
                        (center.x + a.cos() * r0) as f32,
                        (center.y + a.sin() * r0) as f32,
                    );
                    ticks.line_to(
                        (center.x + a.cos() * r1) as f32,
                        (center.y + a.sin() * r1) as f32,
                    );
                }
                if let Some(path) = ticks.finish() {
                    self.stroke(
                        &path,
                        theme.airdrop_crate,
                        210,
                        &Stroke {
                            width: (1.2 * unit).max(1.0) as f32,
                            ..Stroke::default()
                        },
                    );
                }
                // 中央奖励徽章底盘 + 几何字标
                let badge_r = 6.2 * unit;
                self.circle(center, badge_r, 0x0F172A, 225);
                self.ring(center, badge_r, theme.airdrop_crate, 250, (1.1 * unit).max(0.9));
                self.draw_reward_emblem(center, badge_r * 0.56, drop.reward, theme.airdrop_crate);
            } else {
                // 已落地的高价值金色空投箱
                let halo_r = (21.0 + 3.0 * pulse) * unit;
                self.radial_glow_disc(
                    center,
                    halo_r,
                    theme.airdrop_crate,
                    (95.0 + 55.0 * pulse) as u8,
                );
                let ring_r = (15.5 + 1.8 * pulse) * unit;
                self.ring(
                    center,
                    ring_r,
                    theme.airdrop_ring,
                    (155.0 + 80.0 * pulse) as u8,
                    (1.4 * unit).max(1.1),
                );
                let box_scale = 1.18 * unit;
                let rot = ((tick as f64) * 1.4).sin() * 6.0;
                let t = |(x, y)| local(center, rot, box_scale, x, y);
                self.silhouette(
                    &[(-9.5, -9.5), (9.5, -9.5), (9.5, 9.5), (-9.5, 9.5)].map(t),
                    theme.airdrop_crate,
                    255,
                    (1.4 * unit).max(1.1) as f32,
                );
                // 深金内框与高光菱形
                self.silhouette(
                    &[(-6.8, -6.8), (6.8, -6.8), (6.8, 6.8), (-6.8, 6.8)].map(t),
                    0xB45309,
                    255,
                    (0.7 * unit).max(0.6) as f32,
                );
                self.silhouette(
                    &[(0.0, -5.2), (5.2, 0.0), (0.0, 5.2), (-5.2, 0.0)].map(t),
                    0xFEF08A,
                    255,
                    0.0,
                );
                self.draw_reward_emblem(center, 4.0 * unit, drop.reward, 0x0F172A);
            }
        }
    }

    fn draw_reward_emblem(&mut self, center: Point, r: f64, reward: AirdropReward, rgb: u32) {
        let mut pb = PathBuilder::new();
        let p = |dx: f64, dy: f64| ((center.x + dx * r) as f32, (center.y + dy * r) as f32);
        match reward {
            AirdropReward::Equipment(EquipmentKind::ElectroShield) => {
                // 闪电徽章 ⚡
                let pts = [(0.15, -0.95), (-0.45, 0.05), (0.08, 0.05), (-0.18, 0.95), (0.48, -0.10), (-0.05, -0.10)];
                let (x0, y0) = p(pts[0].0, pts[0].1);
                pb.move_to(x0, y0);
                for &(dx, dy) in &pts[1..] {
                    let (x, y) = p(dx, dy);
                    pb.line_to(x, y);
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    self.fill(&path, rgb, 255);
                }
                return;
            }
            AirdropReward::Weapon(WeaponKind::Laser) => {
                // 字母 L
                let (x0, y0) = p(-0.45, -0.75);
                let (x1, y1) = p(-0.45, 0.72);
                let (x2, y2) = p(0.55, 0.72);
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
                pb.line_to(x2, y2);
            }
            AirdropReward::Weapon(WeaponKind::DeathRay) => {
                // 字母 D
                let (x0, y0) = p(-0.5, -0.75);
                let (x1, y1) = p(-0.5, 0.75);
                let (x2, y2) = p(0.15, 0.75);
                let (x3, y3) = p(0.55, 0.35);
                let (x4, y4) = p(0.55, -0.35);
                let (x5, y5) = p(0.15, -0.75);
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
                pb.line_to(x2, y2);
                pb.line_to(x3, y3);
                pb.line_to(x4, y4);
                pb.line_to(x5, y5);
                pb.close();
            }
            AirdropReward::Weapon(WeaponKind::Homing) => {
                // 字母 H
                let (a0, a1) = p(-0.5, -0.75);
                let (b0, b1) = p(-0.5, 0.75);
                let (c0, c1) = p(0.5, -0.75);
                let (d0, d1) = p(0.5, 0.75);
                let (m0, m1) = p(-0.5, 0.0);
                let (n0, n1) = p(0.5, 0.0);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.move_to(c0, c1);
                pb.line_to(d0, d1);
                pb.move_to(m0, m1);
                pb.line_to(n0, n1);
            }
            AirdropReward::Weapon(WeaponKind::RcMissile) => {
                // 字母 R
                let (a0, a1) = p(-0.5, 0.75);
                let (b0, b1) = p(-0.5, -0.75);
                let (c0, c1) = p(0.35, -0.75);
                let (d0, d1) = p(0.45, -0.1);
                let (e0, e1) = p(-0.5, -0.05);
                let (f0, f1) = p(0.5, 0.75);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.line_to(c0, c1);
                pb.line_to(d0, d1);
                pb.line_to(e0, e1);
                pb.move_to(0.0_f32 * r as f32 + center.x as f32, center.y as f32);
                pb.line_to(f0, f1);
            }
            AirdropReward::Weapon(WeaponKind::Gatling) => {
                // 字母 G
                let (a0, a1) = p(0.45, -0.55);
                let (b0, b1) = p(-0.25, -0.75);
                let (c0, c1) = p(-0.55, 0.0);
                let (d0, d1) = p(-0.2, 0.75);
                let (e0, e1) = p(0.5, 0.55);
                let (f0, f1) = p(0.5, 0.05);
                let (g0, g1) = p(0.0, 0.05);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.line_to(c0, c1);
                pb.line_to(d0, d1);
                pb.line_to(e0, e1);
                pb.line_to(f0, f1);
                pb.line_to(g0, g1);
            }
            AirdropReward::Equipment(EquipmentKind::Shield) => {
                // 盾牌轮廓
                let (a0, a1) = p(0.0, -0.8);
                let (b0, b1) = p(0.65, -0.45);
                let (c0, c1) = p(0.5, 0.35);
                let (d0, d1) = p(0.0, 0.85);
                let (e0, e1) = p(-0.5, 0.35);
                let (f0, f1) = p(-0.65, -0.45);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.line_to(c0, c1);
                pb.line_to(d0, d1);
                pb.line_to(e0, e1);
                pb.line_to(f0, f1);
                pb.close();
            }
            AirdropReward::Equipment(EquipmentKind::ElToro) => {
                // 字母 T / 蛮牛角
                let (a0, a1) = p(-0.65, -0.65);
                let (b0, b1) = p(0.65, -0.65);
                let (c0, c1) = p(0.0, -0.65);
                let (d0, d1) = p(0.0, 0.78);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.move_to(c0, c1);
                pb.line_to(d0, d1);
            }
            AirdropReward::Weapon(_) => {
                // 通用星标
                let (a0, a1) = p(-0.6, 0.0);
                let (b0, b1) = p(0.6, 0.0);
                let (c0, c1) = p(0.0, -0.6);
                let (d0, d1) = p(0.0, 0.6);
                pb.move_to(a0, a1);
                pb.line_to(b0, b1);
                pb.move_to(c0, c1);
                pb.line_to(d0, d1);
            }
        }
        if let Some(path) = pb.finish() {
            self.stroke(
                &path,
                rgb,
                250,
                &Stroke {
                    width: (r * 0.34).max(1.1) as f32,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
            );
        }
    }

    /// 复活无敌金/青脉冲双环。
    pub(super) fn draw_invuln_ring(
        &mut self,
        center: Point,
        unit: f64,
        invuln_ticks: u16,
        tick: u64,
        theme: &VisualTheme,
    ) {
        if invuln_ticks == 0 {
            return;
        }
        let pulse = 0.5 + 0.5 * ((tick as f64) * 0.55).sin();
        let outer_r = (18.5 + 2.0 * pulse) * unit;
        let inner_r = (14.5 + 1.0 * (1.0 - pulse)) * unit;
        self.radial_glow_disc(
            center,
            outer_r * 1.2,
            theme.invuln_ring,
            (48.0 + 36.0 * pulse) as u8,
        );
        self.ring(
            center,
            outer_r,
            theme.invuln_ring,
            (185.0 + 65.0 * pulse) as u8,
            (1.9 * unit).max(1.4),
        );
        self.ring(
            center,
            inner_r,
            theme.invuln_inner,
            (165.0 + 65.0 * (1.0 - pulse)) as u8,
            (1.2 * unit).max(1.0),
        );
        // 4 个旋转高光刻度点
        let spin = (tick as f64) * 0.22;
        for k in 0..4 {
            let a = spin + f64::from(k) * FRAC_PI_2;
            let pt = Point::new(center.x + a.cos() * outer_r, center.y + a.sin() * outer_r);
            self.circle(pt, (1.9 * unit).max(1.3), WHITE, 235);
        }
    }

    /// 多命模式在坦克上方绘制紧凑生命点（`●●●`）。
    pub(super) fn draw_tank_life_pips(&mut self, center: Point, unit: f64, lives: u8) {
        if lives == 0 {
            return;
        }
        let count = usize::from(lives.min(5));
        let spacing = 5.4 * unit;
        let start_x = center.x - spacing * (count.saturating_sub(1) as f64) * 0.5;
        let y = center.y - 21.5 * unit;
        let r = (2.1 * unit).max(1.6);
        for i in 0..count {
            let pt = Point::new(start_x + spacing * i as f64, y);
            self.circle(pt, r + 0.7 * unit, 0x0F172A, 220);
            self.circle(pt, r, 0xFACC15, 248);
            self.circle(
                Point::new(pt.x - 0.45 * unit, pt.y - 0.45 * unit),
                r * 0.38,
                WHITE,
                215,
            );
        }
    }

    /// 电击护盾（`EquipmentSnapshot::ElectroShield`）：青紫能量场 + 跳跃锯齿闪电弧 + 1..=3 充能点。
    pub(super) fn draw_electro_shields(
        &mut self,
        frame: RenderFrame<'_>,
        origin: Point,
        theme: &VisualTheme,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let tick = snapshot.tick();
        for &eq in snapshot.equipment() {
            let EquipmentSnapshot::ElectroShield {
                owner,
                center,
                radius,
                charges_left,
                ticks_left,
                pulse_phase,
            } = eq
            else {
                continue;
            };
            if radius <= 0.0 {
                continue;
            }
            let pos = snapshot
                .tanks()
                .iter()
                .find(|t| t.id == owner)
                .map_or(center, |t| frame.tank_pose(owner, t.pose).position);
            let center = translated(pos, origin);
            let expiring_blink = if ticks_left < 50 && (tick / 2) % 2 == 0 {
                0.55_f64
            } else {
                1.0
            };
            let pulse = 0.5 + 0.5 * (f64::from(pulse_phase) / 30.0 * TAU).sin();

            // 1) 青紫径向电场底晕
            if let Some(path) = PathBuilder::from_circle(center.x as f32, center.y as f32, radius as f32) {
                let sk_c = SkPoint::from_xy(center.x as f32, center.y as f32);
                if let Some(shader) = RadialGradient::new(
                    sk_c,
                    sk_c,
                    radius as f32,
                    vec![
                        GradientStop::new(0.0, color(theme.electro_primary, (20.0 * expiring_blink) as u8)),
                        GradientStop::new(0.68, color(theme.electro_secondary, (48.0 * expiring_blink) as u8)),
                        GradientStop::new(0.92, color(theme.electro_primary, (118.0 * expiring_blink) as u8)),
                        GradientStop::new(1.0, color(theme.electro_primary, 0)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let p = Paint {
                        shader,
                        anti_alias: true,
                        ..Paint::default()
                    };
                    self.scene
                        .fill_path(&path, &p, FillRule::Winding, self.transform, None);
                }
            }

            // 2) 青/紫双能量环
            self.ring(
                center,
                radius,
                theme.electro_primary,
                ((205.0 + 40.0 * pulse) * expiring_blink) as u8,
                (1.7 * unit).max(1.3),
            );
            self.ring(
                center,
                radius * 0.88,
                theme.electro_secondary,
                ((140.0 + 45.0 * (1.0 - pulse)) * expiring_blink) as u8,
                (1.0 * unit).max(0.8),
            );

            // 3) 动态锯齿环绕电弧（确定性伪随机）
            let mut rng = SplitMix64::new(
                tick ^ ((owner as u64).wrapping_mul(0x9E37_79B9)) ^ u64::from(pulse_phase) ^ 0xE1EC_7001,
            );
            let arc_count = 4 + usize::from(charges_left.min(3));
            for i in 0..arc_count {
                let base_a = (i as f64 / arc_count as f64) * TAU + (tick as f64) * 0.17;
                let span = 0.55 + rng.rand_01() * 0.45;
                let steps = 6usize;
                let mut pts = Vec::with_capacity(steps + 1);
                for s in 0..=steps {
                    let t = s as f64 / steps as f64;
                    let a = base_a + span * t;
                    let jitter = if s == 0 || s == steps {
                        0.0
                    } else {
                        (rng.rand_01() * 2.0 - 1.0) * 0.14 * radius
                    };
                    let rr = radius + jitter;
                    pts.push(Point::new(center.x + a.cos() * rr, center.y + a.sin() * rr));
                }
                if let Some(bolt) = polyline(&pts, false) {
                    self.stroke(
                        &bolt,
                        theme.electro_secondary,
                        (155.0 * expiring_blink) as u8,
                        &Stroke {
                            width: (2.6 * unit).max(2.0) as f32,
                            line_cap: LineCap::Round,
                            line_join: LineJoin::Round,
                            ..Stroke::default()
                        },
                    );
                    self.stroke(
                        &bolt,
                        theme.electro_primary,
                        (235.0 * expiring_blink) as u8,
                        &Stroke {
                            width: (1.4 * unit).max(1.1) as f32,
                            line_cap: LineCap::Round,
                            line_join: LineJoin::Round,
                            ..Stroke::default()
                        },
                    );
                    self.stroke(
                        &bolt,
                        WHITE,
                        (220.0 * expiring_blink) as u8,
                        &Stroke {
                            width: (0.65 * unit).max(0.55) as f32,
                            line_cap: LineCap::Round,
                            line_join: LineJoin::Round,
                            ..Stroke::default()
                        },
                    );
                }
            }

            // 4) 充能点（1..=3）
            let max_charges = 3usize;
            let spacing = 6.0 * unit;
            let start_x = center.x - spacing;
            let py = center.y - radius - 4.2 * unit;
            let pip_r = (2.1 * unit).max(1.6);
            for slot in 0..max_charges {
                let pt = Point::new(start_x + spacing * slot as f64, py);
                self.circle(pt, pip_r + 0.8 * unit, 0x0F172A, 225);
                if slot < usize::from(charges_left) {
                    self.circle(pt, pip_r, theme.electro_primary, 255);
                    self.circle(pt, pip_r * 0.45, WHITE, 240);
                } else {
                    self.ring(pt, pip_r * 0.85, 0x64748B, 175, (0.8 * unit).max(0.65));
                }
            }
        }
    }

    /// 缩圈毒雾（`snapshot.storm()`）：激活时在安全圈外绘半透明绯红/紫毒雾 + 脉冲边界；启动前 5 秒绘虚线预警圈。
    pub(super) fn draw_storm_zone(
        &mut self,
        snapshot: &RenderSnapshot,
        origin: Point,
        theme: &VisualTheme,
    ) {
        let Some(storm) = snapshot.storm() else {
            return;
        };
        let unit = snapshot.scale() / 50.0;
        let tick = snapshot.tick();
        let center = translated(storm.center, origin);
        let pulse = 0.5 + 0.5 * ((tick as f64) * 0.25).sin();

        if storm.active {
            let (gw, gh) = snapshot.dimensions();
            let maze_w = (f64::from(gw) * snapshot.scale()).floor();
            let maze_h = (f64::from(gh) * snapshot.scale()).floor();
            let pad = snapshot.scale() * 0.6;
            let x0 = (origin.x - pad) as f32;
            let y0 = (origin.y - pad) as f32;
            let x1 = (origin.x + maze_w + pad) as f32;
            let y1 = (origin.y + maze_h + pad) as f32;

            let mut pb = PathBuilder::new();
            pb.move_to(x0, y0);
            pb.line_to(x1, y0);
            pb.line_to(x1, y1);
            pb.line_to(x0, y1);
            pb.close();
            if storm.radius > 1.0 {
                pb.push_circle(center.x as f32, center.y as f32, storm.radius as f32);
            }
            if let Some(path) = pb.finish() {
                self.scene.fill_path(
                    &path,
                    &paint(theme.storm_tint, (84.0 + 18.0 * pulse) as u8),
                    FillRule::EvenOdd,
                    self.transform,
                    None,
                );
            }
            if storm.radius > 0.5 {
                // 毒雾边界外发光 + 脉冲锐利安全圈
                self.ring(
                    center,
                    storm.radius,
                    theme.storm_tint,
                    (95.0 + 35.0 * pulse) as u8,
                    (6.5 * unit).max(4.5),
                );
                self.ring(
                    center,
                    storm.radius,
                    theme.storm_border,
                    (210.0 + 45.0 * pulse) as u8,
                    (2.3 * unit).max(1.7),
                );
                self.ring(
                    center,
                    storm.radius,
                    0xFFE4E6,
                    (130.0 + 50.0 * pulse) as u8,
                    (0.85 * unit).max(0.7),
                );
            }
        } else if storm.ticks_until_start <= 125 && storm.radius > 1.0 {
            // 开缩前 5 秒预警虚线圆
            let dashes = 36usize;
            let rot = (tick as f64) * 0.02;
            let alpha = (115.0 + 115.0 * pulse) as u8;
            let stroke = Stroke {
                width: (2.0 * unit).max(1.5) as f32,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            for i in 0..dashes {
                let a0 = rot + (i as f64 / dashes as f64) * TAU;
                let sweep = (0.52 / dashes as f64) * TAU;
                if let Some(seg) = sweep_arc(center, storm.radius, a0, sweep, 4) {
                    self.stroke(&seg, theme.storm_border, alpha, &stroke);
                }
            }
        }
    }

    /// 观战/回放专属：轻量网格战术危险热力图（子弹/特武弹体/地雷/射线/毒雾叠加）。
    pub(super) fn draw_danger_heatmap(&mut self, snapshot: &RenderSnapshot, origin: Point) {
        let (gw_u32, gh_u32) = snapshot.dimensions();
        let gw = gw_u32 as usize;
        let gh = gh_u32 as usize;
        if gw == 0 || gh == 0 {
            return;
        }
        let scale = snapshot.scale();
        if scale <= 1.0 {
            return;
        }
        let inv_scale = 1.0 / scale;
        let mut heat = vec![0.0_f32; gw * gh];
        let mut add_at = |pt: Point, amount: f32| {
            let cx = (pt.x * inv_scale).floor() as isize;
            let cy = (pt.y * inv_scale).floor() as isize;
            if cx >= 0 && cy >= 0 && (cx as usize) < gw && (cy as usize) < gh {
                let idx = cy as usize * gw + cx as usize;
                heat[idx] = (heat[idx] + amount).min(1.0);
            }
        };

        for b in snapshot.bullets() {
            add_at(b.position, 0.34);
            add_at(
                Point::new(b.position.x + b.velocity.x * 4.0, b.position.y + b.velocity.y * 4.0),
                0.22,
            );
            add_at(
                Point::new(b.position.x + b.velocity.x * 8.0, b.position.y + b.velocity.y * 8.0),
                0.12,
            );
        }
        for p in snapshot.projectiles() {
            let base = match p.kind {
                ProjectileKind::FragBomb => 0.55,
                ProjectileKind::Homing | ProjectileKind::RcMissile => 0.45,
                ProjectileKind::Fragment => 0.25,
                ProjectileKind::Gatling => 0.22,
            };
            add_at(p.position, base);
            add_at(
                Point::new(p.position.x + p.velocity.x * 3.5, p.position.y + p.velocity.y * 3.5),
                base * 0.55,
            );
        }
        for m in snapshot.mines() {
            add_at(m.position, 0.52);
            let r = m.trigger_radius * 0.7;
            for (dx, dy) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
                add_at(Point::new(m.position.x + dx, m.position.y + dy), 0.22);
            }
        }
        for beam in snapshot.lasers() {
            for pair in beam.points.windows(2) {
                let dist = (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
                let steps = ((dist * inv_scale * 2.0).ceil() as usize).clamp(1, 24);
                for s in 0..=steps {
                    let t = s as f64 / steps as f64;
                    add_at(
                        Point::new(
                            pair[0].x + (pair[1].x - pair[0].x) * t,
                            pair[0].y + (pair[1].y - pair[0].y) * t,
                        ),
                        0.45,
                    );
                }
            }
        }
        for ray in snapshot.death_rays() {
            if ray.active_left > 0 {
                for pair in ray.points.windows(2) {
                    let dist = (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
                    let steps = ((dist * inv_scale * 2.0).ceil() as usize).clamp(1, 24);
                    for s in 0..=steps {
                        let t = s as f64 / steps as f64;
                        add_at(
                            Point::new(
                                pair[0].x + (pair[1].x - pair[0].x) * t,
                                pair[0].y + (pair[1].y - pair[0].y) * t,
                            ),
                            0.65,
                        );
                    }
                }
            }
        }
        if let Some(storm) = snapshot.storm().filter(|s| s.active) {
            let r2 = storm.radius * storm.radius;
            for cy in 0..gh {
                for cx in 0..gw {
                    let wx = (cx as f64 + 0.5) * scale;
                    let wy = (cy as f64 + 0.5) * scale;
                    let d2 = (wx - storm.center.x).powi(2) + (wy - storm.center.y).powi(2);
                    if d2 > r2 {
                        let idx = cy * gw + cx;
                        heat[idx] = (heat[idx] + 0.35).min(1.0);
                    }
                }
            }
        }

        let cell_sz = scale as f32;
        for cy in 0..gh {
            for cx in 0..gw {
                let h = heat[cy * gw + cx];
                if h <= 0.08 {
                    continue;
                }
                let rgb = if h >= 0.48 { 0xEF4444 } else { 0xF59E0B };
                let alpha = (h * 78.0).clamp(10.0, 82.0) as u8;
                let rx = origin.x as f32 + cx as f32 * cell_sz;
                let ry = origin.y as f32 + cy as f32 * cell_sz;
                if let Some(rect) = Rect::from_xywh(rx + 1.0, ry + 1.0, (cell_sz - 2.0).max(1.0), (cell_sz - 2.0).max(1.0)) {
                    self.scene
                        .fill_rect(rect, &paint(rgb, alpha), self.transform, None);
                }
            }
        }
    }

    /// 观战/回放专属：每辆存活坦克炮口 2 次墙面反弹弹道预演虚线。
    pub(super) fn draw_bounce_trajectories(
        &mut self,
        frame: RenderFrame<'_>,
        origin: Point,
        laika: bool,
        arena_mode: bool,
        theme: &VisualTheme,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let max_len = snapshot.scale() * 6.5;
        let half_wall = snapshot.wall_thickness() * 0.5;
        let walls = snapshot.wall_segments();
        if walls.is_empty() {
            return;
        }
        for tank in snapshot.tanks().iter().filter(|t| t.alive) {
            let pose = frame.tank_pose(tank.id, tank.pose);
            let rad = pose.angle_deg.to_radians();
            let dir = Point::new(rad.sin(), -rad.cos());
            let muzzle = Point::new(
                pose.position.x + dir.x * (snapshot.scale() * 0.36),
                pose.position.y + dir.y * (snapshot.scale() * 0.36),
            );
            let pts = raycast_bounces(muzzle, dir, walls, half_wall, max_len, 2);
            if pts.len() < 2 {
                continue;
            }
            let base = TankColors::for_tank(snapshot, tank.id, laika, arena_mode);
            let accent = if theme.tank_accent_boost {
                base.boosted().energy
            } else {
                base.energy
            };
            let alphas: [u8; 3] = [135, 90, 55];
            let dot_step = (4.8 * unit).max(3.5);
            let dash_len = (2.2 * unit).max(1.6);
            for (seg_idx, pair) in pts.windows(2).enumerate() {
                let a = translated(pair[0], origin);
                let b = translated(pair[1], origin);
                let alpha = alphas[seg_idx.min(alphas.len() - 1)];
                draw_dashed_segment(
                    self,
                    a,
                    b,
                    dot_step,
                    dash_len,
                    accent,
                    alpha,
                    (1.25 * unit).max(1.0) as f32,
                );
                if seg_idx + 1 < pts.len() - 1 {
                    self.circle(b, (2.2 * unit).max(1.6), accent, alpha.saturating_add(45));
                    self.circle(b, (1.0 * unit).max(0.8), WHITE, alpha.saturating_add(30));
                }
            }
        }
    }

    fn radial_glow_disc(&mut self, center: Point, radius: f64, rgb: u32, center_alpha: u8) {
        if radius <= 0.5 || center_alpha == 0 {
            return;
        }
        let sk_c = SkPoint::from_xy(center.x as f32, center.y as f32);
        let Some(path) = PathBuilder::from_circle(sk_c.x, sk_c.y, radius as f32) else {
            return;
        };
        if let Some(shader) = RadialGradient::new(
            sk_c,
            sk_c,
            radius as f32,
            vec![
                GradientStop::new(0.0, color(rgb, center_alpha)),
                GradientStop::new(0.55, color(rgb, center_alpha / 2)),
                GradientStop::new(1.0, color(rgb, 0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let p = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.scene
                .fill_path(&path, &p, FillRule::Winding, self.transform, None);
        }
    }
}

/// 在竞技场舞台坐标绘制观战 AI 思路气泡（75-tick 衰减）以及顶部状态横幅（残局接管 / 主题切换 / 超级透视）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_super_overlay_stage_ui(
    scene: &mut Pixmap,
    world_transform: Transform,
    stage_transform: Transform,
    hud: &HudCache,
    frame: RenderFrame<'_>,
    origin: Point,
    super_overlay: bool,
    thoughts: &[Option<(String, u16)>],
    takeover_banner: Option<&str>,
    theme_toast: Option<&str>,
    arena_mode: bool,
) {
    let snapshot = frame.snapshot;
    let stage_inv = stage_transform.invert().unwrap_or_default();
    let mut stage_canvas = Canvas {
        scene,
        transform: stage_transform,
    };

    // 1) AI 思路弹幕气泡（仅超级透视开启时显示）
    if super_overlay && arena_mode {
        for tank in snapshot.tanks().iter().filter(|t| t.alive) {
            let Some(Some((text, ttl))) = thoughts.get(tank.id) else {
                continue;
            };
            if *ttl == 0 || text.is_empty() {
                continue;
            }
            let fade = if *ttl >= 15 {
                1.0_f32
            } else {
                f32::from(*ttl) / 15.0
            };
            let pose = frame.tank_pose(tank.id, tank.pose);
            let mut p = tiny_skia::Point::from_xy(
                (origin.x + pose.position.x) as f32,
                (origin.y + pose.position.y) as f32,
            );
            world_transform.map_point(&mut p);
            stage_inv.map_point(&mut p);
            if p.x < ARENA_SIDEBAR_W + 6.0
                || p.x > ARENA_STAGE_W - ARENA_SIDEBAR_W - 6.0
                || p.y < 24.0
                || p.y > ARENA_STAGE_H - 16.0
            {
                continue;
            }
            let short: String = text.chars().take(16).collect();
            let accent = TankColors::for_tank(snapshot, tank.id, false, true).turret;
            let tw = hud.measure_text(&short, 8.2);
            let pw = (tw + 14.0).clamp(44.0, 152.0);
            let ph = 14.5;
            let bx = (p.x - pw * 0.5).clamp(
                ARENA_SIDEBAR_W + 6.0,
                ARENA_STAGE_W - ARENA_SIDEBAR_W - pw - 6.0,
            );
            let by = (p.y - 42.0).max(8.0);
            if let Some(rect) = Rect::from_xywh(bx, by, pw, ph) {
                stage_canvas.scene.fill_rect(
                    rect,
                    &paint(0x0B1220, (215.0 * fade) as u8),
                    stage_canvas.transform,
                    None,
                );
            }
            if let Some(top) = Rect::from_xywh(bx, by, pw, 1.5) {
                stage_canvas.scene.fill_rect(
                    top,
                    &paint(0x38BDF8, (185.0 * fade) as u8),
                    stage_canvas.transform,
                    None,
                );
            }
            if let Some(bar) = Rect::from_xywh(bx, by, 3.0, ph) {
                stage_canvas.scene.fill_rect(
                    bar,
                    &paint(accent, (240.0 * fade) as u8),
                    stage_canvas.transform,
                    None,
                );
            }
            stage_canvas.text_alpha(
                hud.glyphs(),
                (bx + 6.5, by + 10.6),
                8.2,
                &short,
                0xF8FAFC,
                (245.0 * fade) as u8,
            );
        }

        // 观战透视状态徽章（竞技场右上角）
        let badge = "观战透视 ON (V)";
        let bw = hud.measure_text(badge, 8.5) + 14.0;
        let bx = ARENA_STAGE_W - ARENA_SIDEBAR_W - bw - 10.0;
        let by = 8.0;
        if let Some(rect) = Rect::from_xywh(bx, by, bw, 17.0) {
            stage_canvas
                .scene
                .fill_rect(rect, &paint(0x0C4A6E, 220), stage_canvas.transform, None);
        }
        if let Some(edge) = Rect::from_xywh(bx, by, 3.0, 17.0) {
            stage_canvas
                .scene
                .fill_rect(edge, &paint(0x38BDF8, 255), stage_canvas.transform, None);
        }
        stage_canvas.text_alpha(
            hud.glyphs(),
            (bx + 7.0, by + 11.8),
            8.5,
            badge,
            0xE0F2FE,
            250,
        );
    }

    // 2) 残局接管顶部横幅
    if let Some(banner) = takeover_banner {
        let cx = if arena_mode {
            ARENA_STAGE_W * 0.5
        } else {
            super::WIDTH as f32 * 0.5
        };
        let bw = (hud.measure_text(banner, 9.8) + 26.0).clamp(240.0, 620.0);
        let bx = cx - bw * 0.5;
        let by = 8.0;
        if let Some(rect) = Rect::from_xywh(bx, by, bw, 22.0) {
            stage_canvas
                .scene
                .fill_rect(rect, &paint(0x7C2D12, 232), stage_canvas.transform, None);
        }
        if let Some(top) = Rect::from_xywh(bx, by, bw, 2.0) {
            stage_canvas
                .scene
                .fill_rect(top, &paint(0xF59E0B, 255), stage_canvas.transform, None);
        }
        let tw = hud.measure_text(banner, 9.8);
        stage_canvas.text_alpha(
            hud.glyphs(),
            (bx + (bw - tw) * 0.5, by + 15.0),
            9.8,
            banner,
            0xFEF3C7,
            255,
        );
    }

    // 3) 主题切换临时提示条（F6 切换时短暂浮现）
    if let Some(toast) = theme_toast {
        let cx = if arena_mode {
            ARENA_STAGE_W * 0.5
        } else {
            super::WIDTH as f32 * 0.5
        };
        let by = if takeover_banner.is_some() { 34.0 } else { 8.0 };
        let bw = (hud.measure_text(toast, 9.2) + 20.0).clamp(130.0, 320.0);
        let bx = cx - bw * 0.5;
        if let Some(rect) = Rect::from_xywh(bx, by, bw, 19.0) {
            stage_canvas
                .scene
                .fill_rect(rect, &paint(0x0F172A, 225), stage_canvas.transform, None);
        }
        if let Some(bar) = Rect::from_xywh(bx, by, 3.0, 19.0) {
            stage_canvas
                .scene
                .fill_rect(bar, &paint(0x38BDF8, 255), stage_canvas.transform, None);
        }
        let tw = hud.measure_text(toast, 9.2);
        stage_canvas.text_alpha(
            hud.glyphs(),
            (bx + (bw - tw) * 0.5 + 1.5, by + 13.0),
            9.2,
            toast,
            0xF8FAFC,
            250,
        );
    }
}

fn sweep_arc(
    center: Point,
    radius: f64,
    start_angle: f64,
    sweep: f64,
    segments: usize,
) -> Option<tiny_skia::Path> {
    if radius <= 0.1 || sweep.abs() <= 1e-4 || segments == 0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    for i in 0..=segments {
        let a = start_angle + sweep * (i as f64 / segments as f64);
        let x = (center.x + a.cos() * radius) as f32;
        let y = (center.y + a.sin() * radius) as f32;
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.finish()
}

#[allow(clippy::too_many_arguments)]
fn draw_dashed_segment(
    canvas: &mut Canvas<'_>,
    a: Point,
    b: Point,
    step: f64,
    dash: f64,
    rgb: u32,
    alpha: u8,
    width: f32,
) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx.hypot(dy);
    if len <= 1e-3 || step <= 1e-3 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let mut pb = PathBuilder::new();
    let mut dist = 0.0;
    while dist < len {
        let end = (dist + dash).min(len);
        pb.move_to((a.x + ux * dist) as f32, (a.y + uy * dist) as f32);
        pb.line_to((a.x + ux * end) as f32, (a.y + uy * end) as f32);
        dist += step;
    }
    if let Some(path) = pb.finish() {
        canvas.stroke(
            &path,
            rgb,
            alpha,
            &Stroke {
                width,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
        );
    }
}

/// 沿单位方向 `dir` 从 `start` 发射射线，最多反弹 `max_bounces` 次，返回折线顶点序列。
pub(super) fn raycast_bounces(
    start: Point,
    mut dir: Point,
    walls: &[WallSegment],
    half_wall: f64,
    mut remaining: f64,
    max_bounces: usize,
) -> Vec<Point> {
    let mut points = Vec::with_capacity(max_bounces + 2);
    let mut origin = start;
    points.push(origin);

    for _ in 0..=max_bounces {
        if remaining <= 1e-3 {
            break;
        }
        let delta = Point::new(dir.x * remaining, dir.y * remaining);
        let mut best_t = 1.0_f64;
        let mut hit_x = false;
        let mut hit_y = false;
        let mut any_hit = false;

        for wall in walls {
            let s = wall.start();
            let e = wall.end();
            let min_x = s.x.min(e.x) - half_wall;
            let max_x = s.x.max(e.x) + half_wall;
            let min_y = s.y.min(e.y) - half_wall;
            let max_y = s.y.max(e.y) + half_wall;
            if let Some((t, nx, ny)) = ray_aabb_entry(origin, delta, min_x, max_x, min_y, max_y) {
                if t > 1e-5 && t < best_t {
                    best_t = t;
                    hit_x = nx;
                    hit_y = ny;
                    any_hit = true;
                }
            }
        }

        let end = Point::new(origin.x + delta.x * best_t, origin.y + delta.y * best_t);
        points.push(end);
        if !any_hit {
            break;
        }
        remaining *= 1.0 - best_t;
        if hit_x {
            dir.x = -dir.x;
        }
        if hit_y {
            dir.y = -dir.y;
        }
        origin = Point::new(end.x + dir.x * 0.05, end.y + dir.y * 0.05);
    }
    points
}

fn ray_aabb_entry(
    origin: Point,
    delta: Point,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
) -> Option<(f64, bool, bool)> {
    let interval = |start: f64, d: f64, min: f64, max: f64| -> Option<(f64, f64)> {
        if d.abs() <= 1e-12 {
            return (min..=max)
                .contains(&start)
                .then_some((f64::NEG_INFINITY, f64::INFINITY));
        }
        let t0 = (min - start) / d;
        let t1 = (max - start) / d;
        Some((t0.min(t1), t0.max(t1)))
    };
    let (near_x, far_x) = interval(origin.x, delta.x, min_x, max_x)?;
    let (near_y, far_y) = interval(origin.y, delta.y, min_y, max_y)?;
    let entry = near_x.max(near_y);
    let exit = far_x.min(far_y);
    if entry <= exit && exit >= 0.0 && (0.0..=1.0).contains(&entry) {
        Some((
            entry,
            (entry - near_x).abs() <= 1e-9,
            (entry - near_y).abs() <= 1e-9,
        ))
    } else {
        None
    }
}

/// 根据快照和可选战术信息生成轻量观战思路短语（仅用于观战/回放超级透视）。
pub fn infer_tactical_thought(snapshot: &RenderSnapshot, tank_id: usize) -> Option<&'static str> {
    let tank = snapshot.tanks().get(tank_id)?;
    if !tank.alive {
        return None;
    }
    let scale = snapshot.scale();
    // 1) 附近有空投箱
    if snapshot.airdrops().iter().any(|d| {
        (d.position.x - tank.pose.position.x).hypot(d.position.y - tank.pose.position.y)
            < scale * 2.8
    }) {
        return Some("绕后抢空投...");
    }
    // 2) 缩圈外急需进圈
    if let Some(storm) = snapshot.storm().filter(|s| s.active) {
        let d = (tank.pose.position.x - storm.center.x).hypot(tank.pose.position.y - storm.center.y);
        if d > storm.radius * 0.92 {
            return Some("急撤进安全区!");
        }
    }
    // 3) 复活无敌突进
    if tank.invuln_ticks > 0 {
        return Some("无敌窗口突进");
    }
    // 4) 电击护盾激活
    if snapshot.equipment().iter().any(|e| {
        matches!(
            e,
            EquipmentSnapshot::ElectroShield { owner, .. } if *owner == tank_id
        )
    }) {
        return Some("电盾近身压制");
    }
    // 5) 附近来弹危险
    let bullet_near = snapshot.bullets().iter().any(|b| {
        (b.position.x - tank.pose.position.x).hypot(b.position.y - tank.pose.position.y)
            < scale * 1.15
    });
    if bullet_near {
        return Some("规避来弹中...");
    }
    // 6) 持有特殊武器
    if tank.weapon != WeaponKind::Bullet {
        return match tank.weapon {
            WeaponKind::Laser => Some("寻找反弹激光角"),
            WeaponKind::DeathRay => Some("蓄力死光锁敌"),
            WeaponKind::Homing => Some("释放追踪导弹"),
            WeaponKind::RcMissile => Some("遥控绕墙狙击"),
            WeaponKind::Mine => Some("路口潜伏埋雷"),
            _ => Some("火力压制中"),
        };
    }
    None
}
