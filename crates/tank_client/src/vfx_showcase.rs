//! Pure-Rust interactive VFX Showcase (`?vfx=1`, `T6.10`) for frame-accurate dynamic visual
//! inspection and Old (`main@2af1767` desktop) vs New (`T6.9`) A/B comparison.
//!
//! Features:
//! - Shows **one VFX at a time** at fixed positions in a deterministic seamless loop:
//!   1. [`ShowcaseEffect::DeathRay`]: long straight corridor piercing 3 inner walls (`t = 1..=54`),
//!      followed by `targetClosestTank` curved arc bending across inner walls (`t = 55..=114`).
//!   2. [`ShowcaseEffect::Shield`]: uninterrupted full lifecycle (`没挨打 → 第 1 下剥离 → 第 2 下收缩归零`,
//!      `t = 1..=80`), never overwritten mid-collapse.
//! - Interactive playback controls (mouse/touch tap + keyboard shortcuts):
//!   - Pause / Resume (`Space`)
//!   - Step `+1` 40 ms logical tick (`.`) and `+0.25` sub-tick (`/`)
//!   - `1.0x` normal speed ↔ `0.25x` slow-motion (`M`)
//!   - Instantaneous **Old (`2af1767`) ↔ New (`T6.9`)** toggle on the exact same frame (`V` / `Tab`)
//!   - Side-by-side synchronized **`旧桌面端 (2af1767) | 当前 T6.9 画法`** split view (`S`)
//!   - Restart loop from tick 0 (`R`)

use tank_core::{
    Battle, BattleSettings, Cell, CrateSettings, EquipmentKind, Maze, Point, TankInput, TankPose,
    WeaponKind,
};

use crate::interpolate::Interpolator;
use crate::painter::{
    Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};
use crate::render::{RenderOptions, SceneRenderer};
use crate::vfx::DeathRayRenderStyle;
use crate::RawAssetPack;

const SIM_STEP_MS: f64 = 40.0;
const BAR_HEIGHT_CSS: f32 = 76.0;
const DEATH_RAY_PRE_FIRE_TICKS: u32 = 20;
const DEATH_RAY_STRAIGHT_TICKS: u32 = 74;
const DEATH_RAY_CURVED_TICKS: u32 = 76;
const DEATH_RAY_TOTAL_TICKS: u32 = DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_CURVED_TICKS;
const SHIELD_TOTAL_TICKS: u32 = 80;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowcaseEffect {
    #[default]
    DeathRay,
    Shield,
}

impl ShowcaseEffect {
    pub const fn total_ticks(self) -> u32 {
        match self {
            Self::DeathRay => DEATH_RAY_TOTAL_TICKS,
            Self::Shield => SHIELD_TOTAL_TICKS,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::DeathRay => "死光 (Death Ray)",
            Self::Shield => "护盾 (Shield)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ControlBtn {
    id: BtnId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &'static str,
    active: bool,
    accent_rgb: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BtnId {
    EffectDeathRay,
    EffectShield,
    ToggleOldNew,
    ToggleSplitCompare,
    PlayPause,
    StepTick,
    StepQuarter,
    ToggleSlowMo,
    Restart,
}

pub struct VfxShowcase {
    effect: ShowcaseEffect,
    style: DeathRayRenderStyle,
    split_compare: bool,
    paused: bool,
    slow_mo: bool,
    loop_tick: u32,
    accum_ms: f64,
    battle: Battle,
    interpolator: Interpolator,
    renderer: SceneRenderer,
    skin_pack: Option<RawAssetPack>,
    buttons_css: Vec<ControlBtn>,
}

impl VfxShowcase {
    pub fn new(pack: Option<RawAssetPack>) -> Self {
        let effect = ShowcaseEffect::DeathRay;
        let battle = build_stage_battle(effect, false);
        let interpolator = Interpolator::new(&battle);
        let mut renderer = SceneRenderer::new(pack.as_ref());
        renderer.set_death_ray_style(DeathRayRenderStyle::T69FlashCode);
        renderer.update_vfx(interpolator.current());

        let mut s = Self {
            effect,
            style: DeathRayRenderStyle::T69FlashCode,
            split_compare: false,
            paused: false,
            slow_mo: false,
            loop_tick: 0,
            accum_ms: 0.0,
            battle,
            interpolator,
            renderer,
            skin_pack: pack,
            buttons_css: Vec::with_capacity(10),
        };
        // Step onto tick 1 so the showcase immediately starts active on frame 0.
        s.step_one_logical_tick();
        s
    }

    pub fn set_skin_pack(&mut self, pack: Option<RawAssetPack>) {
        self.renderer.set_skin_pack(pack.as_ref());
        self.skin_pack = pack;
    }

    pub const fn effect(&self) -> ShowcaseEffect {
        self.effect
    }

    pub fn set_effect(&mut self, effect: ShowcaseEffect) {
        if self.effect != effect {
            self.effect = effect;
            self.restart_loop();
        }
    }

    pub const fn death_ray_style(&self) -> DeathRayRenderStyle {
        self.style
    }

    pub fn set_death_ray_style(&mut self, style: DeathRayRenderStyle) {
        self.style = style;
        self.renderer.set_death_ray_style(style);
    }

    pub fn toggle_old_new(&mut self) -> DeathRayRenderStyle {
        let next = match self.style {
            DeathRayRenderStyle::Desktop2af1767 => DeathRayRenderStyle::T69FlashCode,
            DeathRayRenderStyle::T69FlashCode => DeathRayRenderStyle::Desktop2af1767,
        };
        self.set_death_ray_style(next);
        next
    }

    pub const fn split_compare(&self) -> bool {
        self.split_compare
    }

    pub fn set_split_compare(&mut self, enable: bool) {
        self.split_compare = enable;
    }

    pub fn toggle_split_compare(&mut self) -> bool {
        self.split_compare = !self.split_compare;
        self.split_compare
    }

    pub const fn paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn toggle_paused(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    pub const fn slow_mo(&self) -> bool {
        self.slow_mo
    }

    pub fn set_slow_mo(&mut self, slow: bool) {
        self.slow_mo = slow;
    }

    pub fn toggle_slow_mo(&mut self) -> bool {
        self.slow_mo = !self.slow_mo;
        self.slow_mo
    }

    pub const fn loop_tick(&self) -> u32 {
        self.loop_tick
    }

    pub fn alpha(&self) -> f32 {
        ((self.accum_ms / SIM_STEP_MS).clamp(0.0, 1.0)) as f32
    }

    pub fn restart_loop(&mut self) {
        self.loop_tick = 0;
        self.accum_ms = 0.0;
        self.reset_stage_battle(false);
        self.step_one_logical_tick();
    }

    /// Pauses playback and advances strictly `+1` 40 ms game tick (`alpha = 0.0`).
    pub fn step_single_tick(&mut self) {
        self.paused = true;
        self.accum_ms = 0.0;
        self.step_one_logical_tick();
    }

    /// Pauses playback and advances `+10 ms` (`+0.25` sub-tick) to inspect sub-frame interpolation.
    pub fn step_quarter_tick(&mut self) {
        self.paused = true;
        self.accum_ms += 0.25 * SIM_STEP_MS;
        while self.accum_ms >= SIM_STEP_MS - 1e-6 {
            self.accum_ms = (self.accum_ms - SIM_STEP_MS).max(0.0);
            self.step_one_logical_tick();
        }
    }

    /// Advances real-time elapsed milliseconds (scaled by `0.25x` when `slow_mo` is active).
    pub fn advance_ms(&mut self, dt_ms: f64) {
        if self.paused || !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let speed = if self.slow_mo { 0.25 } else { 1.0 };
        let clamped_dt = dt_ms.min(200.0) * speed;
        self.accum_ms += clamped_dt;
        let mut guard = 0u32;
        while self.accum_ms >= SIM_STEP_MS && guard < 8 {
            self.accum_ms -= SIM_STEP_MS;
            self.step_one_logical_tick();
            guard += 1;
        }
        if self.accum_ms >= SIM_STEP_MS {
            self.accum_ms %= SIM_STEP_MS;
        }
    }

    pub fn handle_key(&mut self, key: &str) -> bool {
        match key {
            "1" => {
                self.set_effect(ShowcaseEffect::DeathRay);
                true
            }
            "2" => {
                self.set_effect(ShowcaseEffect::Shield);
                true
            }
            " " | "Spacebar" => {
                self.toggle_paused();
                true
            }
            "." | ">" | "ArrowRight" => {
                self.step_single_tick();
                true
            }
            "/" | "?" => {
                self.step_quarter_tick();
                true
            }
            "m" | "M" => {
                self.toggle_slow_mo();
                true
            }
            "v" | "V" | "Tab" => {
                self.toggle_old_new();
                true
            }
            "s" | "S" => {
                self.toggle_split_compare();
                true
            }
            "r" | "R" => {
                self.restart_loop();
                true
            }
            _ => false,
        }
    }

    pub fn handle_pointer_down(&mut self, css_x: f32, css_y: f32) -> bool {
        let hit = self
            .buttons_css
            .iter()
            .copied()
            .find(|b| css_x >= b.x && css_x <= b.x + b.w && css_y >= b.y && css_y <= b.y + b.h);
        let Some(btn) = hit else {
            return false;
        };
        match btn.id {
            BtnId::EffectDeathRay => self.set_effect(ShowcaseEffect::DeathRay),
            BtnId::EffectShield => self.set_effect(ShowcaseEffect::Shield),
            BtnId::ToggleOldNew => {
                self.toggle_old_new();
            }
            BtnId::ToggleSplitCompare => {
                self.toggle_split_compare();
            }
            BtnId::PlayPause => {
                self.toggle_paused();
            }
            BtnId::StepTick => self.step_single_tick(),
            BtnId::StepQuarter => self.step_quarter_tick(),
            BtnId::ToggleSlowMo => {
                self.toggle_slow_mo();
            }
            BtnId::Restart => self.restart_loop(),
        }
        true
    }

    fn reset_stage_battle(&mut self, curved_death_ray_subphase: bool) {
        self.battle = build_stage_battle(self.effect, curved_death_ray_subphase);
        self.interpolator = Interpolator::new(&self.battle);
        self.renderer = SceneRenderer::new(self.skin_pack.as_ref());
        self.renderer.set_death_ray_style(self.style);
        self.renderer.update_vfx(self.interpolator.current());
    }

    fn step_one_logical_tick(&mut self) {
        let total = self.effect.total_ticks();
        if self.loop_tick >= total {
            self.loop_tick = 0;
            self.reset_stage_battle(false);
        }
        if self.effect == ShowcaseEffect::DeathRay && self.loop_tick == DEATH_RAY_STRAIGHT_TICKS {
            self.reset_stage_battle(true);
        }

        let next_tick = self.loop_tick + 1;
        let inputs = stage_inputs_for_tick(self.effect, next_tick);
        let _ = self.battle.step(&inputs);
        self.interpolator.advance(&self.battle);
        self.renderer.update_vfx(self.interpolator.current());
        self.loop_tick = next_tick;
    }

    fn phase_caption(&self) -> &'static str {
        match self.effect {
            ShowcaseEffect::DeathRay => {
                let t = self.loop_tick;
                if t < DEATH_RAY_PRE_FIRE_TICKS {
                    "阶段A 直长走廊 · 待发静置(车头3格未充能)"
                } else if t < DEATH_RAY_PRE_FIRE_TICKS + 15 {
                    let bars = crate::render::tank::death_ray_charge_bars(
                        self.interpolator.current(),
                        0,
                    );
                    match bars {
                        0 => "阶段A 直长走廊 · 按下开火(开始蓄力)",
                        1 => "阶段A 直长走廊 · 车头第 1/3 条充能",
                        2 => "阶段A 直长走廊 · 车头第 2/3 条充能",
                        _ => "阶段A 直长走廊 · 车头第 3/3 条满格蓄力",
                    }
                } else if t <= DEATH_RAY_PRE_FIRE_TICKS + 45 {
                    "阶段A 直长走廊 · 穿3道内墙喷发"
                } else if t <= DEATH_RAY_STRAIGHT_TICKS {
                    "阶段A 直长走廊 · 收束余韵"
                } else if t < DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_PRE_FIRE_TICKS {
                    "阶段B 诱导拐弯 · 待发静置(车头3格未充能)"
                } else if t < DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_PRE_FIRE_TICKS + 15 {
                    let bars = crate::render::tank::death_ray_charge_bars(
                        self.interpolator.current(),
                        0,
                    );
                    match bars {
                        0 => "阶段B 诱导拐弯 · 按下开火(开始蓄力)",
                        1 => "阶段B 诱导拐弯 · 车头第 1/3 条充能",
                        2 => "阶段B 诱导拐弯 · 车头第 2/3 条充能",
                        _ => "阶段B 诱导拐弯 · 车头第 3/3 条满格蓄力",
                    }
                } else if t <= DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_PRE_FIRE_TICKS + 45 {
                    "阶段B 诱导拐弯 · 圆弧弯折穿墙击毁"
                } else {
                    "阶段B 诱导拐弯 · 收束与残骸定格"
                }
            }
            ShowcaseEffect::Shield => {
                let t = self.loop_tick;
                if t <= 27 {
                    "阶段1 没挨打 · 展开至满尺寸 35u"
                } else if t <= 44 {
                    "阶段2 挨第1发 · 第1层剥离缩至 30u"
                } else if t <= 63 {
                    "阶段3 挨第2发 · 快速收缩坍塌归零"
                } else {
                    "阶段4 完全消失 · 静置等待下一轮循环"
                }
            }
        }
    }

    pub fn render(&mut self, painter: &mut dyn Painter, viewport: Viewport) {
        let dpr = viewport.dpr.max(1.0);
        let bar_h_px = ((BAR_HEIGHT_CSS * dpr).round() as u32)
            .min(viewport.backing_height.saturating_sub(64));
        let body_y_px = bar_h_px as f32;
        let body_h_px = viewport.backing_height.saturating_sub(bar_h_px).max(64);
        let body_h_css = (body_h_px as f32) / dpr;

        painter.set_transform(Affine2d::IDENTITY);
        painter.clear(Rgba::rgb(0xFFFFFF));

        let alpha = self.alpha();
        let frame = self.interpolator.frame_f32(alpha);
        let names: &[&str] = match self.effect {
            ShowcaseEffect::DeathRay => &["红车(展示)", "绿车(靶车)"],
            ShowcaseEffect::Shield => &["红车(护盾)", "绿车(第1枪)", "蓝车(第2枪)"],
        };
        let opts = RenderOptions {
            player_names: names,
            show_nameplates: false,
            show_probes: false,
            laika_status: None,
            laika_1v1_appearance: false,
            use_skin: self.renderer.has_skin(),
            max_bullets: 8,
        };

        if self.split_compare {
            let total_w_px = viewport.backing_width.max(2);
            let gap_px = ((2.0 * dpr).round() as u32).max(2);
            let left_w_px = (total_w_px.saturating_sub(gap_px)) / 2;
            let right_w_px = total_w_px.saturating_sub(left_w_px + gap_px).max(1);
            let left_vp = make_sub_viewport(left_w_px, dpr, body_h_css);
            let right_vp = make_sub_viewport(right_w_px, dpr, body_h_css);
            let right_x_px = (left_w_px + gap_px) as f32;

            let saved_style = self.style;
            self.renderer
                .set_death_ray_style(DeathRayRenderStyle::Desktop2af1767);
            let _ = self.renderer.render_in_panel(
                painter, left_vp, 0.0, body_y_px, 0, true, frame, &opts,
            );

            self.renderer
                .set_death_ray_style(DeathRayRenderStyle::T69FlashCode);
            let _ = self.renderer.render_in_panel(
                painter, right_vp, right_x_px, body_y_px, 8, true, frame, &opts,
            );
            self.renderer.set_death_ray_style(saved_style);

            // Divider + clear badges at top of each half so video viewers immediately tell Left vs Right.
            painter.set_transform(Affine2d::IDENTITY);
            painter.fill_rect(
                left_w_px as f32,
                body_y_px,
                gap_px as f32,
                body_h_px as f32,
                Rgba::rgb(0x1E293B),
            );

            painter.set_transform(Affine2d::scale(dpr, dpr));
            let left_w_css = (left_w_px as f32) / dpr;
            let right_x_css = right_x_px / dpr;
            let badge_y_css = BAR_HEIGHT_CSS + 8.0;
            draw_panel_badge(
                painter,
                12.0,
                badge_y_css,
                "左：旧桌面端画法 (main@2af1767)",
                0x1D4ED8,
            );
            if self.effect == ShowcaseEffect::DeathRay {
                draw_panel_badge(
                    painter,
                    right_x_css + 12.0_f32.min(left_w_css * 0.1),
                    badge_y_css,
                    "右：当前默认画法 (原版 Flash 墙下死光 + 3格蓄力)",
                    0x059669,
                );
            } else {
                draw_panel_badge(
                    painter,
                    right_x_css + 12.0_f32.min(left_w_css * 0.1),
                    badge_y_css,
                    "右：当前默认画法 (原版 Flash 双层剥离护盾)",
                    0x059669,
                );
            }
        } else {
            let panel_vp = make_sub_viewport(viewport.backing_width, dpr, body_h_css);
            self.renderer.set_death_ray_style(self.style);
            let _ = self.renderer.render_in_panel(
                painter, panel_vp, 0.0, body_y_px, 0, true, frame, &opts,
            );
        }

        self.draw_top_bar(painter, viewport);
        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_top_bar(&mut self, painter: &mut dyn Painter, viewport: Viewport) {
        let dpr = viewport.dpr.max(1.0);
        let css_w = viewport.css_width.max(320.0);
        painter.set_transform(Affine2d::scale(dpr, dpr));

        painter.fill_rect(0.0, 0.0, css_w, BAR_HEIGHT_CSS, Rgba::rgb(0x0F172A));
        painter.fill_rect(
            0.0,
            BAR_HEIGHT_CSS - 1.0,
            css_w,
            1.0,
            Rgba::rgb(0x334155),
        );

        let style_label = match self.style {
            DeathRayRenderStyle::Desktop2af1767 => "画法: 旧桌面端 2af1767 (V)",
            DeathRayRenderStyle::T69FlashCode => "画法: 原版 Flash 默认 (V)",
        };
        let split_label = if self.split_compare {
            "并排旧|新: 开 (S)"
        } else {
            "并排旧|新: 关 (S)"
        };
        let play_label = if self.paused {
            "▶ 播放 (Space)"
        } else {
            "⏸ 暂停 (Space)"
        };
        let speed_label = if self.slow_mo {
            "速度: 0.25x慢放 (M)"
        } else {
            "速度: 1.0x正常 (M)"
        };

        let specs: &[(BtnId, &'static str, f32, bool, u32)] = &[
            (
                BtnId::EffectDeathRay,
                "1 死光",
                64.0,
                self.effect == ShowcaseEffect::DeathRay,
                0xE11D48,
            ),
            (
                BtnId::EffectShield,
                "2 护盾",
                64.0,
                self.effect == ShowcaseEffect::Shield,
                0x2563EB,
            ),
            (
                BtnId::ToggleOldNew,
                style_label,
                168.0,
                self.style == DeathRayRenderStyle::T69FlashCode,
                0x059669,
            ),
            (
                BtnId::ToggleSplitCompare,
                split_label,
                124.0,
                self.split_compare,
                0x7C3AED,
            ),
            (
                BtnId::PlayPause,
                play_label,
                108.0,
                self.paused,
                0xD97706,
            ),
            (BtnId::StepTick, "单步+1帧 (.)", 94.0, false, 0x334155),
            (BtnId::StepQuarter, "子帧+1/4 (/)", 94.0, false, 0x334155),
            (
                BtnId::ToggleSlowMo,
                speed_label,
                138.0,
                self.slow_mo,
                0x059669,
            ),
            (BtnId::Restart, "重播 (R)", 72.0, false, 0x334155),
        ];

        self.buttons_css.clear();
        let mut x = 10.0_f32;
        let y = 8.0_f32;
        let h = 30.0_f32;
        let gap = 6.0_f32;
        for &(id, label, w, active, accent_rgb) in specs {
            let btn = ControlBtn {
                id,
                x,
                y,
                w,
                h,
                label,
                active,
                accent_rgb,
            };
            let bg = if active { accent_rgb } else { 0x1E293B };
            let border = if active { 0x93C5FD } else { 0x475569 };
            painter.fill_rounded_rect(btn.x, btn.y, btn.w, btn.h, 6.0, Rgba::rgb(bg));
            painter.stroke_rounded_rect(
                btn.x,
                btn.y,
                btn.w,
                btn.h,
                6.0,
                Rgba::rgb(border),
                StrokeStyle::solid(1.0),
            );
            painter.draw_text(
                btn.label,
                btn.x + btn.w * 0.5,
                btn.y + btn.h * 0.5,
                TextStyle {
                    size_px: 12.0,
                    weight_bold: true,
                    color: Rgba::WHITE,
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
            self.buttons_css.push(btn);
            x += w + gap;
        }

        let status = format!(
            "T6.10 特效展台 · {} · 节拍 {:03}/{:03} (插值 alpha={:.2}) · {} · {}",
            self.effect.title(),
            self.loop_tick,
            self.effect.total_ticks(),
            self.alpha(),
            self.phase_caption(),
            if self.split_compare {
                "同屏对比：左 旧桌面端(2af1767) | 右 T6.9"
            } else if self.style == DeathRayRenderStyle::Desktop2af1767 {
                "当前全屏：旧桌面端画法 (main@2af1767)"
            } else {
                "当前全屏：T6.9 代码重画画法"
            }
        );
        painter.draw_text(
            &status,
            12.0,
            56.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(0xE2E8F0),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

fn make_sub_viewport(width_px: u32, dpr: f32, css_h: f32) -> Viewport {
    let w_px = width_px.max(1);
    let css_w = (w_px as f32) / dpr.max(1.0);
    Viewport::compute(css_w, css_h.max(64.0), dpr, dpr)
}

fn draw_panel_badge(painter: &mut dyn Painter, x: f32, y: f32, text: &str, bg_rgb: u32) {
    let w = (painter.measure_text(text, 12.5, true) + 22.0).max(160.0);
    let h = 24.0;
    painter.fill_rounded_rect(x, y, w, h, 5.0, Rgba::rgba(bg_rgb, 232));
    painter.draw_text(
        text,
        x + w * 0.5,
        y + h * 0.5,
        TextStyle {
            size_px: 12.5,
            weight_bold: true,
            color: Rgba::WHITE,
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn build_stage_battle(effect: ShowcaseEffect, curved_death_ray_subphase: bool) -> Battle {
    let settings = BattleSettings {
        max_bullets: 8,
        use_smooth_collision: true,
    }
    .with_crates(CrateSettings::new(0, 1.0));

    match effect {
        ShowcaseEffect::DeathRay => {
            // 9x4 fixed showcase arena:
            // Row 1 (`y = 1`) has 3 vertical inner walls (`x = 3, 5, 7`) along a long horizontal corridor,
            // plus horizontal inner walls between Row 1 and Row 2 so both straight multi-wall pierce
            // and `targetClosestTank` curved-arc multi-wall pierce are clearly visible!
            let mut passages = Vec::new();
            for x in 0..8u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                if x != 2 && x != 4 && x != 6 {
                    passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
                }
                if x != 4 {
                    passages.push((Cell::new(x, 2), Cell::new(x + 1, 2)));
                }
                passages.push((Cell::new(x, 3), Cell::new(x + 1, 3)));
            }
            for y in 0..3u32 {
                passages.push((Cell::new(0, y), Cell::new(0, y + 1)));
                passages.push((Cell::new(8, y), Cell::new(8, y + 1)));
            }
            let maze = Maze::from_passages(9, 4, &passages).expect("death_ray showcase maze");
            let s = maze.scale();
            let p0 = TankPose::new(Point::new(1.42 * s, 1.50 * s), 90.0);
            let p1 = if curved_death_ray_subphase {
                // Ahead & below-right behind inner walls -> induces smooth curved Death Ray arc across walls!
                TankPose::new(Point::new(7.50 * s, 3.50 * s), 270.0)
            } else {
                // Behind P0's muzzle (`x < muzzle_x`) -> `d · (enemy - muzzle) < 0` -> pure straight long beam!
                TankPose::new(Point::new(0.50 * s, 3.50 * s), 90.0)
            };
            let mut battle = Battle::new_with_options(maze, settings, &[p0, p1])
                .expect("death_ray showcase battle");
            battle.debug_set_weapon(0, WeaponKind::DeathRay);
            battle
        }
        ShowcaseEffect::Shield => {
            let mut passages = Vec::new();
            for x in 0..4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(0, 0), Cell::new(0, 1)));
            passages.push((Cell::new(4, 0), Cell::new(4, 1)));
            let maze = Maze::from_passages(5, 2, &passages).expect("shield showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(2.25 * s, 0.56 * s), 90.0),
                TankPose::new(Point::new(4.35 * s, 0.42 * s), 256.0),
                TankPose::new(Point::new(0.45 * s, 0.42 * s), 104.0),
            ];
            let mut battle = Battle::new_with_options(maze, settings, &spawns)
                .expect("shield showcase battle");
            battle.set_equipment(0, Some(EquipmentKind::Shield));
            battle
        }
    }
}

fn stage_inputs_for_tick(effect: ShowcaseEffect, loop_tick: u32) -> Vec<TankInput> {
    let idle = TankInput::default();
    let fire = TankInput { fire: true, ..idle };
    match effect {
        ShowcaseEffect::DeathRay => {
            let should_fire = loop_tick == DEATH_RAY_PRE_FIRE_TICKS
                || loop_tick == DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_PRE_FIRE_TICKS;
            vec![if should_fire { fire } else { idle }, idle]
        }
        ShowcaseEffect::Shield => {
            let p1 = if loop_tick == 20 { fire } else { idle };
            let p2 = if loop_tick == 38 { fire } else { idle };
            vec![idle, p1, p2]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::EquipmentSnapshot;

    #[test]
    fn death_ray_showcase_loops_straight_then_curved_and_toggles_old_new_on_same_tick() {
        use crate::render::tank::{death_ray_charge_bars, turret_variant};

        let mut show = VfxShowcase::new(None);
        assert_eq!(show.effect(), ShowcaseEffect::DeathRay);
        assert_eq!(show.death_ray_style(), DeathRayRenderStyle::T69FlashCode);
        assert_eq!(show.loop_tick(), 1);
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 0);

        // Verify 3-bar sequential nose charge across the 15-tick warmup:
        // Tick 20 (trigger pull) -> 0 bars (`None`), Tick 21..25 -> 1 bar, Tick 26..30 -> 2 bars, Tick 31..34 -> 3 bars, Tick 35 -> beam erupts!
        while show.loop_tick() < DEATH_RAY_PRE_FIRE_TICKS {
            show.step_single_tick();
        }
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 0);
        assert_eq!(
            turret_variant(
                show.interpolator.current(),
                &show.interpolator.current().tanks()[0],
                None
            ),
            None
        );

        show.step_single_tick(); // tick 21 (`warmup_left = 14`) -> 1st bar
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 1);
        assert_eq!(
            turret_variant(
                show.interpolator.current(),
                &show.interpolator.current().tanks()[0],
                None
            ),
            Some("death_ray_fire_01")
        );

        while show.loop_tick() < DEATH_RAY_PRE_FIRE_TICKS + 6 {
            show.step_single_tick(); // tick 26 (`warmup_left = 9`) -> 2nd bar
        }
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 2);
        assert_eq!(
            turret_variant(
                show.interpolator.current(),
                &show.interpolator.current().tanks()[0],
                None
            ),
            Some("death_ray_fire_06")
        );

        while show.loop_tick() < DEATH_RAY_PRE_FIRE_TICKS + 11 {
            show.step_single_tick(); // tick 31 (`warmup_left = 4`) -> 3rd bar
        }
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 3);
        assert_eq!(
            turret_variant(
                show.interpolator.current(),
                &show.interpolator.current().tanks()[0],
                None
            ),
            Some("death_ray_fire_11")
        );
        assert!(show.interpolator.current().death_rays()[0].points.is_empty());

        // Advance to tick 42 (active straight beam).
        while show.loop_tick() < 42 {
            show.step_single_tick();
        }
        let straight_rays = show.interpolator.current().death_rays();
        assert_eq!(straight_rays.len(), 1);
        assert!(straight_rays[0].points.len() > 10);
        let y0 = straight_rays[0].points.first().unwrap().y;
        let y1 = straight_rays[0].points.last().unwrap().y;
        assert!(
            (y1 - y0).abs() < 1e-4,
            "Phase A must be a straight corridor beam (y0={y0}, y1={y1})"
        );

        // Toggling Old <-> New while paused must NOT advance or mutate `loop_tick` or `alpha`.
        show.step_quarter_tick();
        let tick_before = show.loop_tick();
        let alpha_before = show.alpha();
        assert_eq!(show.toggle_old_new(), DeathRayRenderStyle::Desktop2af1767);
        assert_eq!(show.loop_tick(), tick_before);
        assert!((show.alpha() - alpha_before).abs() < 1e-6);
        assert_eq!(show.toggle_old_new(), DeathRayRenderStyle::T69FlashCode);

        // Advance to tick 115 (Phase B active curved beam).
        while show.loop_tick() < 115 {
            show.step_single_tick();
        }
        let curved_rays = show.interpolator.current().death_rays();
        assert_eq!(curved_rays.len(), 1);
        let cy0 = curved_rays[0].points.first().unwrap().y;
        let cy1 = curved_rays[0].points.last().unwrap().y;
        assert!(
            (cy1 - cy0).abs() > 12.0,
            "Phase B must curve across inner walls toward offset target (cy0={cy0}, cy1={cy1})"
        );
    }

    #[test]
    fn shield_showcase_completes_unhit_hit1_hit2_and_full_zero_collapse_before_looping() {
        let mut show = VfxShowcase::new(None);
        show.set_effect(ShowcaseEffect::Shield);

        let mut saw_two_left = false;
        let mut saw_one_left = false;
        let mut saw_zero_left_shrinking = false;
        let mut saw_fully_gone = false;

        for _ in 1..SHIELD_TOTAL_TICKS {
            let eq = show.interpolator.current().equipment();
            let shield_opt = eq.iter().find_map(|e| match *e {
                EquipmentSnapshot::Shield {
                    owner: 0,
                    radius,
                    impacts_left,
                    ..
                } => Some((impacts_left, radius)),
                _ => None,
            });
            match shield_opt {
                Some((2, r)) if r > 20.0 => saw_two_left = true,
                Some((1, _)) => saw_one_left = true,
                Some((0, r)) if r > 0.0 => saw_zero_left_shrinking = true,
                None if saw_one_left => saw_fully_gone = true,
                _ => {}
            }
            show.step_single_tick();
        }

        assert!(saw_two_left, "must show unhit full shield");
        assert!(saw_one_left, "must show 1st hit peel");
        assert!(
            saw_zero_left_shrinking,
            "must show 2nd hit shrinking collapse without premature overwrite"
        );
        assert!(
            saw_fully_gone,
            "shield must completely vanish to 0 before restarting loop"
        );
    }
}
