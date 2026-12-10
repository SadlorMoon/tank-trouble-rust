//! Light-4399 arcade UI shell (`2af1767` aesthetic baseline):
//! - Right-side 9-button quick rail (`RailGeometry`)
//! - Centered `760x540` floating 4-tab modal menu (`ModalGeometry`, zero arena squish)
//! - Opening 59-tick spawn locator pills & round-end victory/draw summary banner
//! - Top-level `ClientApp` input/pointer/render coordinator

use std::borrow::Cow;

use tank_core::{Point, RoundPhase};

use crate::input::KeyCode;
use crate::mouse::MouseMode;
use crate::painter::{
    Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
    ARENA_HEIGHT, STAGE_WIDTH,
};
use crate::render::{arena_origin, arena_view, TankColors};
use crate::session::{
    DuelPreset, FramePacing, GameSession, MatchSetup, RoundOutcome, SlotRole,
};
use crate::{BusyFrameCounts, RawAssetPack};

// --- Authentic Light-4399 Arcade Palette (`main@2af1767` baseline) ---

const COL_CARD_BG: u32 = 0xFFFFFF;
const COL_HEADER_BG: u32 = 0xF4F6F9;
const COL_SUB_BG: u32 = 0xF8FAFC;
const COL_RED_4399: u32 = 0xE61919;
const COL_RED_HOVER: u32 = 0xDC2626;
const COL_RED_TINT: u32 = 0xFFF1F2;
const COL_BLUE_ACTION: u32 = 0x1A53FF;
const COL_BLUE_HOVER: u32 = 0x1D4ED8;
const COL_BLUE_TINT: u32 = 0xEFF6FF;
const COL_ORANGE_BRAWL: u32 = 0xEA580C;
const COL_ORANGE_HOVER: u32 = 0xC2410C;
const COL_ORANGE_TINT: u32 = 0xFFF7ED;
const COL_INK_DARK: u32 = 0x1E2430;
const COL_INK_HOVER: u32 = 0x2D3648;
const COL_TEXT_MAIN: u32 = 0x181C24;
const COL_TEXT_SUB: u32 = 0x475569;
const COL_TEXT_MUTED: u32 = 0x64748B;
const COL_BORDER: u32 = 0xCBD5E1;
const COL_BORDER_SOFT: u32 = 0xE2E8F0;
const COL_DRAW_GRAY: u32 = 0x595959;
const COL_WARM_BG: u32 = 0xFFFBEB;
const COL_WARM_BORDER: u32 = 0xFDE68A;
const COL_WARM_TITLE: u32 = 0x92400E;
const COL_WARM_TEXT: u32 = 0x78350F;

const MODAL_LOGICAL_W: f32 = 760.0;
const MODAL_LOGICAL_H: f32 = 540.0;
const SEED_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuTab {
    #[default]
    Duel,
    Multi,
    Settings,
    Replay,
}

impl MenuTab {
    pub const ALL: [Self; 4] = [Self::Duel, Self::Multi, Self::Settings, Self::Replay];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Duel => "原版 1v1",
            Self::Multi => "多人/联机",
            Self::Settings => "对战设置",
            Self::Replay => "回放工坊",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerCursor {
    Default,
    Pointer,
    Hidden,
}

#[derive(Clone, Copy, Debug)]
struct UiRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl UiRect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RailButton {
    ToggleMenu,
    PickDuel,
    Restart,
    ToggleBrawl,
    SpawnCrate,
    CycleMouse,
    ToggleAudio,
    CyclePacing,
    OpenSettings,
}

const RAIL_BUTTONS: [RailButton; 9] = [
    RailButton::ToggleMenu,
    RailButton::PickDuel,
    RailButton::Restart,
    RailButton::ToggleBrawl,
    RailButton::SpawnCrate,
    RailButton::CycleMouse,
    RailButton::ToggleAudio,
    RailButton::CyclePacing,
    RailButton::OpenSettings,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiHit {
    Rail(RailButton),
    ModalClose,
    ModalTab(MenuTab),
    DuelPresetCard(DuelPreset),
    DuelToggleBrawl,
    DuelToggleLargeMaze,
    DuelCycleMouse,
    DuelStartMatch,
    DuelResumeMatch,
    SettingsCycleMouse,
    SettingsCyclePacing,
    SettingsBulletsDec,
    SettingsBulletsInc,
    SettingsToggleSkin,
    SettingsToggleNameplates,
    SettingsToggleProbes,
    SubPanelGoDuel,
}

struct RailGeometry {
    scale: f32,
    panel_css: UiRect,
    buttons_css: [(RailButton, UiRect); 9],
}

impl RailGeometry {
    fn compute(viewport: Viewport) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        let base_btn_w = 96.0_f32;
        let base_btn_h = 31.0_f32;
        let base_gap = 5.0_f32;
        let base_pad_x = 6.0_f32;
        let base_pad_y = 7.0_f32;
        let base_total_h =
            base_pad_y * 2.0 + (RAIL_BUTTONS.len() as f32) * base_btn_h + 8.0 * base_gap;

        let fit_scale = ((css_h - 14.0).max(140.0) / base_total_h).min(1.15);
        let scale = (css_h / 640.0).clamp(0.72, 1.15).min(fit_scale);

        let panel_w = (base_btn_w + base_pad_x * 2.0) * scale;
        let panel_h = base_total_h * scale;
        let margin_r = (8.0 * scale).max(4.0);
        let panel_x = (css_w - margin_r - panel_w).max(4.0);
        let panel_y = (0.5 * (css_h - panel_h)).max(4.0);

        let btn_x = panel_x + base_pad_x * scale;
        let btn_w = base_btn_w * scale;
        let btn_h = base_btn_h * scale;
        let step_y = (base_btn_h + base_gap) * scale;
        let start_y = panel_y + base_pad_y * scale;

        let buttons_css = std::array::from_fn(|idx| {
            let y = start_y + (idx as f32) * step_y;
            (RAIL_BUTTONS[idx], UiRect::new(btn_x, y, btn_w, btn_h))
        });

        Self {
            scale,
            panel_css: UiRect::new(panel_x, panel_y, panel_w, panel_h),
            buttons_css,
        }
    }

    fn hit_test(&self, css_x: f32, css_y: f32) -> Option<RailButton> {
        if !self.panel_css.contains(css_x, css_y) {
            return None;
        }
        self.buttons_css
            .iter()
            .find_map(|&(btn, rect)| rect.contains(css_x, css_y).then_some(btn))
    }
}

struct ModalGeometry {
    scale: f32,
    card_css: UiRect,
}

impl ModalGeometry {
    fn compute(viewport: Viewport) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        let rail = RailGeometry::compute(viewport);
        let avail_w = (rail.panel_css.x - 20.0).max(200.0);
        let scale = (avail_w / MODAL_LOGICAL_W)
            .min((css_h - 24.0) / MODAL_LOGICAL_H)
            .clamp(0.38, 1.15);
        let w = MODAL_LOGICAL_W * scale;
        let h = MODAL_LOGICAL_H * scale;
        let x = (0.5 * (css_w - w))
            .min(rail.panel_css.x - 10.0 - w)
            .max(10.0);
        let y = (0.5 * (css_h - h)).max(8.0);
        Self {
            scale,
            card_css: UiRect::new(x, y, w, h),
        }
    }

    #[inline]
    fn css_to_local(&self, css_x: f32, css_y: f32) -> (f32, f32) {
        let inv = 1.0 / self.scale.max(1e-4);
        (
            (css_x - self.card_css.x) * inv,
            (css_y - self.card_css.y) * inv,
        )
    }

    #[inline]
    fn local_to_backing(&self, dpr: f32) -> Affine2d {
        let s = self.scale * dpr;
        Affine2d::from_row(
            s,
            0.0,
            0.0,
            s,
            self.card_css.x * dpr,
            self.card_css.y * dpr,
        )
    }
}

// --- Modal Local Layout Constants (`760 x 540` coordinate space) ---

const MODAL_CLOSE_RECT: UiRect = UiRect::new(668.0, 14.0, 74.0, 34.0);
const DUEL_START_RECT: UiRect = UiRect::new(22.0, 426.0, 452.0, 52.0);
const DUEL_RESUME_RECT: UiRect = UiRect::new(490.0, 426.0, 248.0, 52.0);
const DUEL_RULE_BRAWL_RECT: UiRect = UiRect::new(34.0, 365.0, 224.0, 36.0);
const DUEL_RULE_MAZE_RECT: UiRect = UiRect::new(270.0, 365.0, 208.0, 36.0);
const DUEL_RULE_MOUSE_RECT: UiRect = UiRect::new(490.0, 365.0, 236.0, 36.0);

const SUBPANEL_PRIMARY_RECT: UiRect = UiRect::new(176.0, 426.0, 206.0, 48.0);
const SUBPANEL_RESUME_RECT: UiRect = UiRect::new(398.0, 426.0, 186.0, 48.0);
const SETTINGS_RESUME_RECT: UiRect = UiRect::new(266.0, 434.0, 228.0, 44.0);

fn modal_tab_rect(index: usize) -> UiRect {
    let x = 250.0 + (index as f32) * 102.0;
    UiRect::new(x, 14.0, 96.0, 34.0)
}

fn duel_preset_card_rect(index: usize) -> UiRect {
    let col = index % 2;
    let row = index / 2;
    let x = 22.0 + (col as f32) * 232.0;
    let y = 102.0 + (row as f32) * 124.0;
    UiRect::new(x, y, 220.0, 114.0)
}

fn settings_row_rect(row: usize) -> UiRect {
    UiRect::new(28.0, 88.0 + (row as f32) * 55.0, 704.0, 47.0)
}

fn settings_value_pill_rect(row: usize) -> UiRect {
    let r = settings_row_rect(row);
    UiRect::new(r.x + r.w - 222.0, r.y + 7.5, 208.0, 32.0)
}

fn settings_bullet_dec_rect() -> UiRect {
    let r = settings_row_rect(2);
    UiRect::new(r.x + r.w - 222.0, r.y + 7.5, 42.0, 32.0)
}

fn settings_bullet_inc_rect() -> UiRect {
    let r = settings_row_rect(2);
    UiRect::new(r.x + r.w - 56.0, r.y + 7.5, 42.0, 32.0)
}

pub struct ClientApp {
    session: GameSession,
    menu_open: bool,
    active_tab: MenuTab,
    pending_preset: DuelPreset,
    pending_brawl: bool,
    pending_large_maze: bool,
    next_seed: u64,
    pointer_css: (f32, f32),
    pointer_inside: bool,
    last_viewport: Viewport,
    hovered_hit: Option<UiHit>,
    ui_key_down: [bool; KeyCode::COUNT],
}

impl ClientApp {
    /// 默认启动在主菜单打开状态（`menu_open = true`, `active_tab = MenuTab::Duel`，底层已就绪一局 `VsLaika` 浅色战场作为背景）。
    pub fn new(seed: u64, pack: Option<&RawAssetPack>) -> Self {
        let mut session = GameSession::new(seed, pack);
        session.set_menu_paused(true);
        let pending_preset = session.setup().preset;
        let pending_brawl = session.brawl_enabled();
        let pending_large_maze = session.setup().large_maze;
        Self {
            session,
            menu_open: true,
            active_tab: MenuTab::Duel,
            pending_preset,
            pending_brawl,
            pending_large_maze,
            next_seed: seed,
            pointer_css: (0.0, 0.0),
            pointer_inside: false,
            last_viewport: Viewport::compute(1280.0, 720.0, 1.0, 1.0),
            hovered_hit: None,
            ui_key_down: [false; KeyCode::COUNT],
        }
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.session.set_skin_pack(pack);
    }

    pub fn session(&self) -> &GameSession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut GameSession {
        &mut self.session
    }

    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn set_menu_open(&mut self, open: bool) {
        self.menu_open = open;
        self.session.set_menu_paused(open);
        if open {
            self.pending_brawl = self.session.brawl_enabled();
        }
        self.refresh_hover();
    }

    pub fn active_tab(&self) -> MenuTab {
        self.active_tab
    }

    pub fn set_active_tab(&mut self, tab: MenuTab) {
        self.active_tab = tab;
        self.refresh_hover();
    }

    /// 启动待选的预设对局并自动收起主菜单进入战斗！
    pub fn start_selected_duel(&mut self) {
        let seed = self.next_seed;
        self.next_seed = self.next_seed.wrapping_add(SEED_GAMMA);
        let max_bullets = self.session.max_bullets();
        let setup = MatchSetup::from_preset(
            self.pending_preset,
            self.pending_brawl,
            self.pending_large_maze,
            max_bullets,
            seed,
        );
        self.session.start_match(setup);
        self.set_menu_open(false);
    }

    pub fn select_duel_preset(&mut self, preset: DuelPreset) {
        self.pending_preset = preset;
    }

    pub fn set_pending_brawl(&mut self, brawl: bool) {
        self.pending_brawl = brawl;
    }

    pub fn set_pending_large_maze(&mut self, large_maze: bool) {
        self.pending_large_maze = large_maze;
    }

    /// 处理 DOM `KeyboardEvent.code`（`down = true/false`）。返回 `true` 表示属于游戏/菜单识别按键（网页壳应 `preventDefault`）。
    pub fn on_key_event(&mut self, dom_code: &str, down: bool) -> bool {
        let Some(key) = KeyCode::from_dom_code(dom_code) else {
            return false;
        };
        let idx = key as usize;
        let was_down = self.ui_key_down[idx];
        self.ui_key_down[idx] = down;

        if !down {
            let _ = self.session.keyboard_mut().set_dom_key(dom_code, false);
            return true;
        }

        let is_press_edge = !was_down;
        if key == KeyCode::Escape {
            if is_press_edge {
                self.set_menu_open(!self.menu_open);
            }
            return true;
        }

        if self.menu_open {
            match key {
                KeyCode::Enter => {
                    if is_press_edge {
                        self.start_selected_duel();
                    }
                    return true;
                }
                KeyCode::Digit1 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Duel);
                    }
                    return true;
                }
                KeyCode::Digit2 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Multi);
                    }
                    return true;
                }
                KeyCode::Digit3 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Settings);
                    }
                    return true;
                }
                KeyCode::Digit4 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Replay);
                    }
                    return true;
                }
                _ => {}
            }
        } else {
            match key {
                KeyCode::KeyR => {
                    if is_press_edge {
                        self.session.restart_round();
                    }
                    return true;
                }
                KeyCode::KeyB => {
                    if is_press_edge {
                        let enabled = self.session.toggle_brawl();
                        self.pending_brawl = enabled;
                    }
                    return true;
                }
                KeyCode::KeyV => {
                    if is_press_edge {
                        self.session.toggle_use_skin();
                    }
                    return true;
                }
                KeyCode::KeyP | KeyCode::Tab => {
                    if is_press_edge {
                        self.session.toggle_show_probes();
                    }
                    return true;
                }
                KeyCode::F4 | KeyCode::KeyF => {
                    if is_press_edge {
                        self.session.cycle_pacing();
                    }
                    return true;
                }
                KeyCode::KeyU => {
                    if is_press_edge {
                        self.session.toggle_audio_muted();
                    }
                    return true;
                }
                KeyCode::KeyN if self.session.setup().preset != DuelPreset::LocalThree => {
                    if is_press_edge {
                        self.session.toggle_show_nameplates();
                    }
                    return true;
                }
                _ => {}
            }
        }

        // Forward movement, fire, and sandbox keys to Keyboard (so held keys while opening/closing
        // menu properly latch into `blocked` and release events cleanly unblock them).
        let _ = self.session.keyboard_mut().set_dom_key(dom_code, true);
        true
    }

    pub fn on_pointer_move(&mut self, css_x: f32, css_y: f32, inside: bool, viewport: Viewport) {
        self.last_viewport = viewport;
        self.pointer_css = (css_x, css_y);
        self.pointer_inside = inside;
        self.session.mouse_mut().on_pointer_move(css_x, css_y, inside);
        self.refresh_hover();
    }

    pub fn on_pointer_down(&mut self, css_x: f32, css_y: f32, button: i16, viewport: Viewport) {
        self.last_viewport = viewport;
        self.pointer_css = (css_x, css_y);
        self.pointer_inside = true;
        self.session.mouse_mut().on_pointer_move(css_x, css_y, true);

        if button != 0 {
            self.refresh_hover();
            return;
        }

        // 1. Floating 4-Tab Modal takes top priority when open.
        if self.menu_open {
            let modal = ModalGeometry::compute(viewport);
            if modal.card_css.contains(css_x, css_y) {
                let (lx, ly) = modal.css_to_local(css_x, css_y);
                if let Some(hit) = self.hit_test_modal_local(lx, ly) {
                    self.apply_ui_hit(hit);
                }
                self.refresh_hover();
                return;
            }
        }

        // 2. Right 9-button quick rail (never leaks clicks to battlefield fire).
        let rail = RailGeometry::compute(viewport);
        if let Some(btn) = rail.hit_test(css_x, css_y) {
            self.apply_ui_hit(UiHit::Rail(btn));
            self.refresh_hover();
            return;
        }
        if rail.panel_css.contains(css_x, css_y) {
            self.refresh_hover();
            return;
        }

        // 3. Clicking the dark veil outside both modal card and right rail closes the modal.
        if self.menu_open {
            self.set_menu_open(false);
            return;
        }

        // 4. Battlefield mouse fire.
        self.session.mouse_mut().on_mouse_down(css_x, css_y);
        self.refresh_hover();
    }

    pub fn on_pointer_up(&mut self, button: i16) {
        if button == 0 {
            self.session.mouse_mut().on_mouse_up();
        }
    }

    pub fn on_pointer_leave(&mut self) {
        self.pointer_inside = false;
        self.hovered_hit = None;
        self.session.mouse_mut().on_leave();
    }

    pub fn on_blur_or_hidden(&mut self) {
        self.pointer_inside = false;
        self.hovered_hit = None;
        self.ui_key_down.fill(false);
        self.session.on_blur_or_hidden();
    }

    pub fn desired_cursor(&self) -> PointerCursor {
        if self.pointer_inside && self.hovered_hit.is_some() {
            PointerCursor::Pointer
        } else if self.session.mouse().should_hide_os_cursor(
            self.menu_open,
            self.session.primary_mouse_human_slot().is_some(),
        ) {
            PointerCursor::Hidden
        } else {
            PointerCursor::Default
        }
    }

    /// 若 `dt_ms` 为 `Some(dt)` 则先按 40ms 定步长推进逻辑帧，然后绘制完整战场 + 出生/结算横幅 + 右侧 9 钮快捷栏 +（若打开）4-Tab 悬浮主菜单。
    pub fn render_frame(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        dt_ms: Option<f64>,
    ) -> BusyFrameCounts {
        self.last_viewport = viewport;
        if let Some(dt) = dt_ms {
            let _ = self.session.step_frame_ms(dt, viewport);
        }
        self.refresh_hover();

        let counts = self.session.render_world(painter, viewport);

        if !self.menu_open {
            self.draw_spawn_locator_tags(painter, viewport);
            self.draw_round_summary(painter, viewport);
            self.draw_right_rail(painter, viewport);
        } else {
            // Dim veil over battlefield, then crisp right rail + top-centered 760x540 modal card.
            painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
            painter.fill_rect(
                0.0,
                0.0,
                viewport.css_width,
                viewport.css_height,
                Rgba::rgba(0x0F172A, 108),
            );
            painter.set_transform(Affine2d::IDENTITY);

            self.draw_right_rail(painter, viewport);
            self.draw_modal(painter, viewport);
        }

        painter.set_transform(Affine2d::IDENTITY);
        counts
    }

    fn refresh_hover(&mut self) {
        if !self.pointer_inside {
            self.hovered_hit = None;
            return;
        }
        let (cx, cy) = self.pointer_css;
        let vp = self.last_viewport;
        if self.menu_open {
            let modal = ModalGeometry::compute(vp);
            if modal.card_css.contains(cx, cy) {
                let (lx, ly) = modal.css_to_local(cx, cy);
                self.hovered_hit = self.hit_test_modal_local(lx, ly);
                return;
            }
        }
        let rail = RailGeometry::compute(vp);
        if let Some(btn) = rail.hit_test(cx, cy) {
            self.hovered_hit = Some(UiHit::Rail(btn));
            return;
        }
        self.hovered_hit = None;
    }

    fn hit_test_modal_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        if MODAL_CLOSE_RECT.contains(lx, ly) {
            return Some(UiHit::ModalClose);
        }
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            if modal_tab_rect(idx).contains(lx, ly) {
                return Some(UiHit::ModalTab(tab));
            }
        }
        match self.active_tab {
            MenuTab::Duel => {
                for (idx, &preset) in DuelPreset::ALL.iter().enumerate() {
                    if duel_preset_card_rect(idx).contains(lx, ly) {
                        return Some(UiHit::DuelPresetCard(preset));
                    }
                }
                if DUEL_RULE_BRAWL_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelToggleBrawl);
                }
                if DUEL_RULE_MAZE_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelToggleLargeMaze);
                }
                if DUEL_RULE_MOUSE_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelCycleMouse);
                }
                if DUEL_START_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelStartMatch);
                }
                if DUEL_RESUME_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelResumeMatch);
                }
                None
            }
            MenuTab::Settings => {
                if settings_value_pill_rect(0).contains(lx, ly) {
                    return Some(UiHit::SettingsCycleMouse);
                }
                if settings_value_pill_rect(1).contains(lx, ly) {
                    return Some(UiHit::SettingsCyclePacing);
                }
                if settings_bullet_dec_rect().contains(lx, ly) {
                    return Some(UiHit::SettingsBulletsDec);
                }
                if settings_bullet_inc_rect().contains(lx, ly) {
                    return Some(UiHit::SettingsBulletsInc);
                }
                if settings_value_pill_rect(3).contains(lx, ly) {
                    return Some(UiHit::SettingsToggleSkin);
                }
                if settings_value_pill_rect(4).contains(lx, ly) {
                    return Some(UiHit::SettingsToggleNameplates);
                }
                if settings_value_pill_rect(5).contains(lx, ly) {
                    return Some(UiHit::SettingsToggleProbes);
                }
                if SETTINGS_RESUME_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelResumeMatch);
                }
                None
            }
            MenuTab::Multi | MenuTab::Replay => {
                if SUBPANEL_PRIMARY_RECT.contains(lx, ly) {
                    return Some(UiHit::SubPanelGoDuel);
                }
                if SUBPANEL_RESUME_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelResumeMatch);
                }
                None
            }
        }
    }

    fn apply_ui_hit(&mut self, hit: UiHit) {
        match hit {
            UiHit::Rail(btn) => match btn {
                RailButton::ToggleMenu => self.set_menu_open(!self.menu_open),
                RailButton::PickDuel => {
                    self.active_tab = MenuTab::Duel;
                    self.set_menu_open(true);
                }
                RailButton::Restart => {
                    self.session.restart_round();
                    if self.menu_open {
                        self.set_menu_open(false);
                    }
                }
                RailButton::ToggleBrawl => {
                    let enabled = self.session.toggle_brawl();
                    self.pending_brawl = enabled;
                }
                RailButton::SpawnCrate => {
                    let _ = self.session.spawn_debug_crate();
                }
                RailButton::CycleMouse => {
                    let _ = self.session.mouse_mut().cycle_mode();
                }
                RailButton::ToggleAudio => {
                    let _ = self.session.toggle_audio_muted();
                }
                RailButton::CyclePacing => {
                    let _ = self.session.cycle_pacing();
                }
                RailButton::OpenSettings => {
                    self.active_tab = MenuTab::Settings;
                    self.set_menu_open(true);
                }
            },
            UiHit::ModalClose | UiHit::DuelResumeMatch => self.set_menu_open(false),
            UiHit::ModalTab(tab) => self.set_active_tab(tab),
            UiHit::DuelPresetCard(preset) => self.select_duel_preset(preset),
            UiHit::DuelToggleBrawl => self.pending_brawl = !self.pending_brawl,
            UiHit::DuelToggleLargeMaze => self.pending_large_maze = !self.pending_large_maze,
            UiHit::DuelCycleMouse | UiHit::SettingsCycleMouse => {
                let _ = self.session.mouse_mut().cycle_mode();
            }
            UiHit::DuelStartMatch => self.start_selected_duel(),
            UiHit::SettingsCyclePacing => {
                let _ = self.session.cycle_pacing();
            }
            UiHit::SettingsBulletsDec => {
                let next = self.session.max_bullets().saturating_sub(1).max(1);
                self.session.set_max_bullets(next);
            }
            UiHit::SettingsBulletsInc => {
                let next = (self.session.max_bullets() + 1).min(10);
                self.session.set_max_bullets(next);
            }
            UiHit::SettingsToggleSkin => {
                let _ = self.session.toggle_use_skin();
            }
            UiHit::SettingsToggleNameplates => {
                let _ = self.session.toggle_show_nameplates();
            }
            UiHit::SettingsToggleProbes => {
                let _ = self.session.toggle_show_probes();
            }
            UiHit::SubPanelGoDuel => self.set_active_tab(MenuTab::Duel),
        }
    }

    // --- Layer 2: Opening 59-Tick Spawn Locator Tags (only when constant nameplates are OFF) ---

    fn draw_spawn_locator_tags(&self, painter: &mut dyn Painter, viewport: Viewport) {
        if self.session.show_nameplates() {
            return;
        }
        let opacity = self.session.spawn_tag_opacity();
        if opacity <= 0.005 {
            return;
        }
        let snapshot = self.session.snapshot();
        if matches!(snapshot.phase(), RoundPhase::Reset { .. }) || snapshot.tanks().is_empty() {
            return;
        }

        let stage_xf = viewport.stage_to_backing();
        let origin = arena_origin(snapshot);
        let arena_xf = arena_view(snapshot, origin);
        let (shake_bx, shake_by) = self
            .session
            .renderer()
            .vfx()
            .screen_offset(arena_xf.post_concat(stage_xf).a);
        let inv_stage = 1.0 / viewport.stage_scale.max(1e-4);
        let shake_sx = shake_bx * inv_stage;
        let shake_sy = shake_by * inv_stage;

        let laika = self.session.is_laika_1v1();
        let setup = self.session.setup();
        let font_size = 10.5_f32;
        let pill_h = 16.0_f32;
        let dot_r = 2.4_f32;
        let pad_x = 5.5_f32;
        let gap = 3.5_f32;

        painter.set_transform(stage_xf);
        for tank in snapshot.tanks().iter().filter(|t| t.alive) {
            let arena_pt = Point::new(
                tank.pose.position.x + origin.x,
                tank.pose.position.y + origin.y,
            );
            let (sx, sy) = arena_xf.apply(arena_pt.x as f32, arena_pt.y as f32);
            let tx = sx + shake_sx;
            let ty = sy + shake_sy;

            let raw_name = setup
                .player_names
                .get(tank.id)
                .map(String::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if laika && tank.id == 1 {
                    "Laika AI"
                } else {
                    "玩家"
                });
            let tag_text: Cow<'_, str> = match setup.slots.get(tank.id) {
                Some(SlotRole::Human(p_idx)) if !raw_name.starts_with('P') => {
                    Cow::Owned(format!("P{} {}", p_idx + 1, raw_name))
                }
                _ => Cow::Borrowed(raw_name),
            };

            let tw = painter.measure_text(&tag_text, font_size, true).max(18.0);
            let pill_w = pad_x * 2.0 + dot_r * 2.0 + gap + tw;
            let offset_up =
                (tank.tank_scale as f32 * 44.0 * arena_xf.a).max(12.0) + pill_h * 0.5 + 3.0;
            let cx = tx.clamp(4.0 + pill_w * 0.5, STAGE_WIDTH - 4.0 - pill_w * 0.5);
            let cy = (ty - offset_up).clamp(4.0 + pill_h * 0.5, ARENA_HEIGHT - 4.0 - pill_h * 0.5);
            let px = cx - pill_w * 0.5;
            let py = cy - pill_h * 0.5;

            let accent = TankColors::player_for_snapshot(tank.id, snapshot, laika).turret;
            painter.fill_rounded_rect(
                px,
                py + 1.2,
                pill_w,
                pill_h,
                4.5,
                Rgba::rgba(0x0F172A, 32).scale_alpha(opacity),
            );
            painter.fill_rounded_rect(
                px,
                py,
                pill_w,
                pill_h,
                4.5,
                Rgba::rgba(COL_CARD_BG, 238).scale_alpha(opacity),
            );
            painter.stroke_rounded_rect(
                px,
                py,
                pill_w,
                pill_h,
                4.5,
                Rgba::rgba(accent, 198).scale_alpha(opacity),
                StrokeStyle::solid(1.1),
            );
            painter.fill_circle(
                px + pad_x + dot_r,
                cy,
                dot_r,
                Rgba::rgb(accent).scale_alpha(opacity),
            );
            painter.draw_text(
                &tag_text,
                px + pad_x + dot_r * 2.0 + gap,
                cy,
                TextStyle {
                    size_px: font_size,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN).scale_alpha(opacity),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }
        painter.set_transform(Affine2d::IDENTITY);
    }

    // --- Layer 3: Round-End Victory / Draw Summary Banner (`2af1767:menus.rs:2265-2295`) ---

    fn draw_round_summary(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let Some(outcome) = self.session.round_outcome() else {
            return;
        };
        let (label, highlight_rgb, is_draw): (Cow<'_, str>, u32, bool) = match outcome {
            RoundOutcome::Winner { label, color_rgb } => {
                if label.ends_with("获胜") {
                    (Cow::Owned(label), color_rgb, false)
                } else {
                    (Cow::Owned(format!("{label} 获胜")), color_rgb, false)
                }
            }
            RoundOutcome::Draw => (Cow::Borrowed("平局"), COL_DRAW_GRAY, true),
        };

        painter.set_transform(viewport.stage_to_backing());
        let font_px = 17.0_f32;
        let badge_size = 28.0_f32;
        let banner_h = 44.0_f32;
        let text_w = painter.measure_text(&label, font_px, true);
        let banner_w = (text_w + badge_size + 46.0)
            .ceil()
            .clamp(240.0, STAGE_WIDTH - 28.0);
        let bx = 0.5 * (STAGE_WIDTH - banner_w);
        let by = 44.0_f32;

        // Soft drop shadow + crisp white card + 2px winner-colored outline
        painter.fill_rounded_rect(
            bx,
            by + 3.0,
            banner_w,
            banner_h,
            9.0,
            Rgba::rgba(0x0F172A, 38),
        );
        painter.fill_rounded_rect(
            bx,
            by,
            banner_w,
            banner_h,
            9.0,
            Rgba::rgba(COL_CARD_BG, 248),
        );
        painter.stroke_rounded_rect(
            bx,
            by,
            banner_w,
            banner_h,
            9.0,
            Rgba::rgb(highlight_rgb),
            StrokeStyle::solid(2.0),
        );

        // Left 28x28 colored badge with white checkmark (`✓`) or draw (`=`)
        let badge_x = bx + 10.0;
        let badge_y = by + 0.5 * (banner_h - badge_size);
        painter.fill_rounded_rect(
            badge_x,
            badge_y,
            badge_size,
            badge_size,
            6.0,
            Rgba::rgb(highlight_rgb),
        );
        let cx = badge_x + badge_size * 0.5;
        let cy = badge_y + badge_size * 0.5;
        let mark_stroke = StrokeStyle::round(2.5);
        if is_draw {
            painter.stroke_line(cx - 5.5, cy - 2.8, cx + 5.5, cy - 2.8, Rgba::WHITE, mark_stroke);
            painter.stroke_line(cx - 5.5, cy + 2.8, cx + 5.5, cy + 2.8, Rgba::WHITE, mark_stroke);
        } else {
            painter.stroke_polyline(
                &[(cx - 5.8, cy + 0.2), (cx - 1.5, cy + 4.5), (cx + 6.2, cy - 4.8)],
                false,
                Rgba::WHITE,
                mark_stroke,
            );
        }

        let text_area_x = badge_x + badge_size + 6.0;
        let text_area_w = (bx + banner_w - 8.0 - text_area_x).max(40.0);
        draw_fitted_text(
            painter,
            &label,
            text_area_x + text_area_w * 0.5,
            by + banner_h * 0.5,
            text_area_w,
            TextStyle {
                size_px: font_px,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        painter.set_transform(Affine2d::IDENTITY);
    }

    // --- Layer 4: Right Light-4399 9-Button Quick Rail ---

    fn draw_right_rail(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let rail = RailGeometry::compute(viewport);
        let s = rail.scale;
        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));

        // Translucent light arcade dock container
        painter.fill_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y + 2.0 * s,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgba(0x0F172A, 24),
        );
        painter.fill_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgba(COL_SUB_BG, 238),
        );
        painter.stroke_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid((1.1 * s).max(0.9)),
        );

        for &(btn, rect) in &rail.buttons_css {
            let hovered = self.hovered_hit == Some(UiHit::Rail(btn));
            let (label, bg_rgb, fg_rgb, border_opt) = self.rail_button_visual(btn, hovered);
            let r = 6.5 * s;

            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, r, Rgba::rgb(bg_rgb));
            if let Some(border_rgb) = border_opt {
                painter.stroke_rounded_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    r,
                    Rgba::rgb(border_rgb),
                    StrokeStyle::solid((1.1 * s).max(0.85)),
                );
            }
            let (cx, cy) = rect.center();
            draw_fitted_text(
                painter,
                &label,
                cx,
                cy,
                rect.w - 10.0 * s,
                TextStyle {
                    size_px: 12.2 * s,
                    weight_bold: true,
                    color: Rgba::rgb(fg_rgb),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn rail_button_visual(
        &self,
        btn: RailButton,
        hovered: bool,
    ) -> (Cow<'static, str>, u32, u32, Option<u32>) {
        let white_btn = |text: Cow<'static, str>| {
            let bg = if hovered { COL_HEADER_BG } else { COL_CARD_BG };
            let border = if hovered { 0x94A3B8 } else { COL_BORDER };
            (text, bg, COL_TEXT_MAIN, Some(border))
        };

        match btn {
            RailButton::ToggleMenu => {
                if self.menu_open {
                    let bg = if hovered { COL_INK_HOVER } else { COL_INK_DARK };
                    (Cow::Borrowed("关闭"), bg, COL_CARD_BG, None)
                } else {
                    let bg = if hovered { COL_RED_HOVER } else { COL_RED_4399 };
                    (Cow::Borrowed("菜单"), bg, COL_CARD_BG, None)
                }
            }
            RailButton::PickDuel => {
                if self.menu_open && self.active_tab == MenuTab::Duel {
                    (
                        Cow::Borrowed("1v1选敌"),
                        COL_RED_TINT,
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    )
                } else {
                    white_btn(Cow::Borrowed("1v1选敌"))
                }
            }
            RailButton::Restart => {
                let bg = if hovered {
                    COL_BLUE_HOVER
                } else {
                    COL_BLUE_ACTION
                };
                (Cow::Borrowed("重开 (R)"), bg, COL_CARD_BG, None)
            }
            RailButton::ToggleBrawl => {
                if self.session.brawl_enabled() {
                    let bg = if hovered {
                        COL_ORANGE_HOVER
                    } else {
                        COL_ORANGE_BRAWL
                    };
                    (Cow::Borrowed("乱斗:开"), bg, COL_CARD_BG, None)
                } else {
                    white_btn(Cow::Borrowed("乱斗"))
                }
            }
            RailButton::SpawnCrate => white_btn(Cow::Borrowed("刷箱 (C)")),
            RailButton::CycleMouse => {
                let mode = self.session.mouse().mode();
                let label = Cow::Borrowed(mode.short_label());
                match mode {
                    MouseMode::Off => white_btn(label),
                    MouseMode::Classic => (
                        label,
                        if hovered { 0xFFE4E6 } else { COL_RED_TINT },
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    ),
                    MouseMode::New => (
                        label,
                        if hovered { 0xDBEAFE } else { COL_BLUE_TINT },
                        COL_BLUE_HOVER,
                        Some(COL_BLUE_ACTION),
                    ),
                }
            }
            RailButton::ToggleAudio => {
                if self.session.audio_muted() {
                    (
                        Cow::Borrowed("音效:静音"),
                        if hovered { 0xE2E8F0 } else { COL_HEADER_BG },
                        COL_TEXT_SUB,
                        Some(COL_BORDER),
                    )
                } else {
                    white_btn(Cow::Borrowed("音效:开"))
                }
            }
            RailButton::CyclePacing => {
                let raw = self.session.pacing().short_label();
                let text = if raw.contains(':') {
                    Cow::Borrowed(raw)
                } else {
                    Cow::Owned(format!("帧率:{raw}"))
                };
                white_btn(text)
            }
            RailButton::OpenSettings => {
                if self.menu_open && self.active_tab == MenuTab::Settings {
                    (
                        Cow::Borrowed("设置"),
                        COL_RED_TINT,
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    )
                } else {
                    white_btn(Cow::Borrowed("设置"))
                }
            }
        }
    }

    // --- Layer 5: Centered 760x540 Light-4399 4-Tab Floating Modal ---

    fn draw_modal(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let modal = ModalGeometry::compute(viewport);
        painter.set_transform(modal.local_to_backing(viewport.dpr));

        // Card drop shadow + pure white surface
        painter.fill_rounded_rect(
            0.0,
            7.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgba(0x0F172A, 56),
        );
        painter.fill_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgb(COL_CARD_BG),
        );

        // Light gray top bar (`0xF4F6F9`) clipped cleanly to rounded top corners
        painter.save();
        painter.clip_rect(0.0, 0.0, MODAL_LOGICAL_W, 62.0);
        painter.fill_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            80.0,
            14.0,
            Rgba::rgb(COL_HEADER_BG),
        );
        painter.restore();
        painter.stroke_line(
            0.0,
            62.0,
            MODAL_LOGICAL_W,
            62.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );
        painter.stroke_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.5),
        );

        // Top Bar Left: "4399" Red Badge + Brand Title
        painter.fill_rounded_rect(16.0, 16.0, 48.0, 30.0, 7.0, Rgba::rgb(COL_RED_4399));
        draw_fitted_text(
            painter,
            "4399",
            40.0,
            31.0,
            42.0,
            TextStyle {
                size_px: 14.5,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "坦克动荡 · 纯 Rust 网页版",
            72.0,
            31.0,
            170.0,
            TextStyle {
                size_px: 13.8,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        // Top Bar Middle: 4 Tab Capsules
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            let rect = modal_tab_rect(idx);
            let active = self.active_tab == tab;
            let hovered = self.hovered_hit == Some(UiHit::ModalTab(tab));
            let (bg, fg, border_opt) = if active {
                (COL_INK_DARK, COL_CARD_BG, None)
            } else if hovered {
                (0xE8EEF5, COL_TEXT_MAIN, Some(0x94A3B8))
            } else {
                (COL_CARD_BG, COL_TEXT_SUB, Some(COL_BORDER))
            };
            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 8.0, Rgba::rgb(bg));
            if let Some(b_col) = border_opt {
                painter.stroke_rounded_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0,
                    Rgba::rgb(b_col),
                    StrokeStyle::solid(1.0),
                );
            } else {
                // Crisp 4399 red active indicator bar along bottom of selected tab pill
                painter.fill_rounded_rect(
                    rect.x + 18.0,
                    rect.y + rect.h - 3.5,
                    rect.w - 36.0,
                    2.5,
                    1.2,
                    Rgba::rgb(COL_RED_4399),
                );
            }
            let (cx, cy) = rect.center();
            draw_fitted_text(
                painter,
                tab.label(),
                cx,
                cy,
                rect.w - 12.0,
                TextStyle {
                    size_px: 13.0,
                    weight_bold: true,
                    color: Rgba::rgb(fg),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Top Bar Right: "× 关闭" Button
        let close_hovered = self.hovered_hit == Some(UiHit::ModalClose);
        let close_bg = if close_hovered { COL_RED_TINT } else { COL_CARD_BG };
        let close_fg = if close_hovered { COL_RED_4399 } else { COL_TEXT_MAIN };
        let close_border = if close_hovered { COL_RED_4399 } else { COL_BORDER };
        painter.fill_rounded_rect(
            MODAL_CLOSE_RECT.x,
            MODAL_CLOSE_RECT.y,
            MODAL_CLOSE_RECT.w,
            MODAL_CLOSE_RECT.h,
            8.0,
            Rgba::rgb(close_bg),
        );
        painter.stroke_rounded_rect(
            MODAL_CLOSE_RECT.x,
            MODAL_CLOSE_RECT.y,
            MODAL_CLOSE_RECT.w,
            MODAL_CLOSE_RECT.h,
            8.0,
            Rgba::rgb(close_border),
            StrokeStyle::solid(1.1),
        );
        let (ccx, ccy) = MODAL_CLOSE_RECT.center();
        draw_fitted_text(
            painter,
            "× 关闭",
            ccx,
            ccy,
            MODAL_CLOSE_RECT.w - 10.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(close_fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        // Active Tab Body
        match self.active_tab {
            MenuTab::Duel => self.draw_tab_duel(painter),
            MenuTab::Multi => self.draw_tab_multi(painter),
            MenuTab::Settings => self.draw_tab_settings(painter),
            MenuTab::Replay => self.draw_tab_replay(painter),
        }

        // Unified Footer Shortcut Strip
        painter.stroke_line(
            22.0,
            496.0,
            MODAL_LOGICAL_W - 22.0,
            496.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );
        draw_fitted_text(
            painter,
            "快捷键: 1~4 切换页签 · R 重开回合 · B 乱斗开关 · V 贴图/矢量 · P 碰撞探针 · F4 帧率 · U 静音",
            MODAL_LOGICAL_W * 0.5,
            517.0,
            MODAL_LOGICAL_W - 44.0,
            TextStyle {
                size_px: 11.6,
                weight_bold: false,
                color: Rgba::rgb(COL_TEXT_MUTED),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_tab_duel(&self, painter: &mut dyn Painter) {
        draw_fitted_text(
            painter,
            "选择原版单机 / 同屏对战模式",
            24.0,
            82.0,
            440.0,
            TextStyle {
                size_px: 13.5,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "操作指南与扩展预告",
            492.0,
            82.0,
            240.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        // Left 2x2 Preset Cards
        for (idx, &preset) in DuelPreset::ALL.iter().enumerate() {
            let rect = duel_preset_card_rect(idx);
            let selected = self.pending_preset == preset;
            let hovered = self.hovered_hit == Some(UiHit::DuelPresetCard(preset));

            let bg = if selected {
                COL_RED_TINT
            } else if hovered {
                COL_SUB_BG
            } else {
                COL_CARD_BG
            };
            let border = if selected {
                COL_RED_4399
            } else if hovered {
                0x94A3B8
            } else {
                COL_BORDER
            };
            let bw = if selected { 2.0 } else { 1.2 };

            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 10.0, Rgba::rgb(bg));
            painter.stroke_rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                10.0,
                Rgba::rgb(border),
                StrokeStyle::solid(bw),
            );
            if selected {
                painter.fill_rounded_rect(
                    rect.x + 1.0,
                    rect.y + 10.0,
                    4.0,
                    rect.h - 20.0,
                    2.0,
                    Rgba::rgb(COL_RED_4399),
                );
            }

            // Top-left badge pill
            let badge_text = preset.badge();
            let badge_w = (painter.measure_text(badge_text, 10.8, true) + 14.0).clamp(52.0, 124.0);
            let (badge_bg, badge_fg) = if selected {
                (COL_RED_4399, COL_CARD_BG)
            } else {
                (COL_HEADER_BG, COL_TEXT_SUB)
            };
            painter.fill_rounded_rect(
                rect.x + 14.0,
                rect.y + 12.0,
                badge_w,
                20.0,
                5.0,
                Rgba::rgb(badge_bg),
            );
            draw_fitted_text(
                painter,
                badge_text,
                rect.x + 14.0 + badge_w * 0.5,
                rect.y + 22.0,
                badge_w - 8.0,
                TextStyle {
                    size_px: 10.8,
                    weight_bold: true,
                    color: Rgba::rgb(badge_fg),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );

            // Title & subtitle
            draw_fitted_text(
                painter,
                preset.title(),
                rect.x + 14.0,
                rect.y + 52.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 15.5,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
            draw_fitted_text(
                painter,
                preset.subtitle(),
                rect.x + 14.0,
                rect.y + 76.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 12.2,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );

            let status_note = if selected {
                "● 已选模式 (按 Enter 开战)"
            } else {
                "点击选择此模式"
            };
            draw_fitted_text(
                painter,
                status_note,
                rect.x + 14.0,
                rect.y + 98.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 11.0,
                    weight_bold: selected,
                    color: Rgba::rgb(if selected { COL_RED_4399 } else { COL_TEXT_MUTED }),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Right Controls Guide Card (`490, 102, 248, 162`)
        painter.fill_rounded_rect(490.0, 102.0, 248.0, 162.0, 10.0, Rgba::rgb(COL_SUB_BG));
        painter.stroke_rounded_rect(
            490.0,
            102.0,
            248.0,
            162.0,
            10.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.2),
        );
        draw_fitted_text(
            painter,
            "键鼠操控与沙盒试枪",
            504.0,
            122.0,
            220.0,
            TextStyle {
                size_px: 13.2,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        let guide_lines = [
            "1P: WASD+空格/Q (单人兼容方向键+M)",
            "2P: 方向键 + M   |   3P: IJKL + O",
            "鼠标: 可选 4399 经典 360° 瞬转直行",
            "沙盒试枪: 数字键 1-8 切换全部武器",
            "装备与道具: 9 蛮牛 · 0 护盾 · C 刷箱",
        ];
        for (i, line) in guide_lines.iter().enumerate() {
            draw_fitted_text(
                painter,
                line,
                504.0,
                148.0 + (i as f32) * 23.0,
                222.0,
                TextStyle {
                    size_px: 11.5,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Right Elite AI Preview Banner (`490, 274, 248, 66`)
        painter.fill_rounded_rect(490.0, 274.0, 248.0, 66.0, 10.0, Rgba::rgb(COL_WARM_BG));
        painter.stroke_rounded_rect(
            490.0,
            274.0,
            248.0,
            66.0,
            10.0,
            Rgba::rgb(COL_WARM_BORDER),
            StrokeStyle::solid(1.2),
        );
        draw_fitted_text(
            painter,
            "高阶 AI 性格预告",
            504.0,
            292.0,
            220.0,
            TextStyle {
                size_px: 12.2,
                weight_bold: true,
                color: Rgba::rgb(COL_WARM_TITLE),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "Master4399 / Sniper / Rusher / Trapper",
            504.0,
            310.0,
            222.0,
            TextStyle {
                size_px: 11.0,
                weight_bold: true,
                color: Rgba::rgb(COL_WARM_TEXT),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "将在 T6.5 联机 AI 房接入",
            504.0,
            326.0,
            222.0,
            TextStyle {
                size_px: 11.0,
                weight_bold: false,
                color: Rgba::rgb(COL_WARM_TEXT),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        // Bottom Rules Bar (`22, 356, 716, 54`)
        painter.fill_rounded_rect(22.0, 356.0, 716.0, 54.0, 10.0, Rgba::rgb(COL_HEADER_BG));
        painter.stroke_rounded_rect(
            22.0,
            356.0,
            716.0,
            54.0,
            10.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );

        // Capsule 1: Classic vs Brawl
        let brawl_text = if self.pending_brawl {
            "★ 多刷道具乱斗"
        } else {
            "原版经典规则"
        };
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_BRAWL_RECT,
            brawl_text,
            self.pending_brawl,
            COL_ORANGE_TINT,
            COL_ORANGE_BRAWL,
            self.hovered_hit == Some(UiHit::DuelToggleBrawl),
        );

        // Capsule 2: 10x7 Large Maze
        let maze_text = if self.pending_large_maze {
            "✓ 10×7 大迷宫"
        } else {
            "□ 10×7 大迷宫"
        };
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_MAZE_RECT,
            maze_text,
            self.pending_large_maze,
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            self.hovered_hit == Some(UiHit::DuelToggleLargeMaze),
        );

        // Capsule 3: Quick Mouse Mode Toggle
        let mouse_mode = self.session.mouse().mode();
        let mouse_label = match mouse_mode {
            MouseMode::Off => "鼠标: 关 (纯键盘)",
            MouseMode::Classic => "鼠标: 4399经典瞬转",
            MouseMode::New => "鼠标: 4399新版智能",
        };
        let (m_tint, m_accent) = match mouse_mode {
            MouseMode::Off => (COL_CARD_BG, COL_BORDER),
            MouseMode::Classic => (COL_RED_TINT, COL_RED_4399),
            MouseMode::New => (COL_BLUE_TINT, COL_BLUE_ACTION),
        };
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_MOUSE_RECT,
            mouse_label,
            mouse_mode != MouseMode::Off,
            m_tint,
            m_accent,
            self.hovered_hit == Some(UiHit::DuelCycleMouse),
        );

        // Primary Action Buttons Row
        let start_hov = self.hovered_hit == Some(UiHit::DuelStartMatch);
        painter.fill_rounded_rect(
            DUEL_START_RECT.x,
            DUEL_START_RECT.y + 2.0,
            DUEL_START_RECT.w,
            DUEL_START_RECT.h,
            10.0,
            Rgba::rgba(COL_RED_4399, 55),
        );
        painter.fill_rounded_rect(
            DUEL_START_RECT.x,
            DUEL_START_RECT.y,
            DUEL_START_RECT.w,
            DUEL_START_RECT.h,
            10.0,
            Rgba::rgb(if start_hov { COL_RED_HOVER } else { COL_RED_4399 }),
        );
        let (scx, scy) = DUEL_START_RECT.center();
        draw_fitted_text(
            painter,
            "开始对局 (Enter)",
            scx,
            scy,
            DUEL_START_RECT.w - 24.0,
            TextStyle {
                size_px: 17.0,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        let resume_hov = self.hovered_hit == Some(UiHit::DuelResumeMatch);
        painter.fill_rounded_rect(
            DUEL_RESUME_RECT.x,
            DUEL_RESUME_RECT.y,
            DUEL_RESUME_RECT.w,
            DUEL_RESUME_RECT.h,
            10.0,
            Rgba::rgb(if resume_hov { COL_HEADER_BG } else { COL_CARD_BG }),
        );
        painter.stroke_rounded_rect(
            DUEL_RESUME_RECT.x,
            DUEL_RESUME_RECT.y,
            DUEL_RESUME_RECT.w,
            DUEL_RESUME_RECT.h,
            10.0,
            Rgba::rgb(if resume_hov { COL_INK_DARK } else { 0x94A3B8 }),
            StrokeStyle::solid(1.5),
        );
        let (rcx, rcy) = DUEL_RESUME_RECT.center();
        draw_fitted_text(
            painter,
            "继续当前对局 (Esc)",
            rcx,
            rcy,
            DUEL_RESUME_RECT.w - 20.0,
            TextStyle {
                size_px: 14.2,
                weight_bold: true,
                color: Rgba::rgb(COL_INK_DARK),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rule_capsule(
        &self,
        painter: &mut dyn Painter,
        rect: UiRect,
        text: &str,
        active: bool,
        active_bg: u32,
        accent_rgb: u32,
        hovered: bool,
    ) {
        let bg = if active {
            active_bg
        } else if hovered {
            COL_SUB_BG
        } else {
            COL_CARD_BG
        };
        let border = if active {
            accent_rgb
        } else if hovered {
            0x94A3B8
        } else {
            COL_BORDER
        };
        let fg = if active { accent_rgb } else { COL_TEXT_MAIN };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 8.0, Rgba::rgb(bg));
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            8.0,
            Rgba::rgb(border),
            StrokeStyle::solid(if active { 1.6 } else { 1.1 }),
        );
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            text,
            cx,
            cy,
            rect.w - 16.0,
            TextStyle {
                size_px: 12.8,
                weight_bold: true,
                color: Rgba::rgb(fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    fn draw_tab_settings(&self, painter: &mut dyn Painter) {
        let mouse_mode = self.session.mouse().mode();
        let pacing_text = format_pacing_setting(self.session.pacing());
        let skin_text = if self.session.use_skin() {
            "4399 原版贴图"
        } else {
            "纯矢量几何 (V)"
        };
        let nameplate_text = if self.session.show_nameplates() {
            "开启"
        } else {
            "关闭"
        };
        let probe_text = if self.session.show_probes() {
            "开启 (P)"
        } else {
            "关闭"
        };

        let rows: [(&str, &str); 6] = [
            ("鼠标瞄准模式", "切换纯键盘 / 4399 原版 360° 瞬转 / 新版 120px 智能倒车"),
            ("画面刷新率档位", "25Hz 固定物理步长 + 高刷显示器平滑帧间插值"),
            ("普通弹连发上限", "单辆坦克同时在场普通炮弹上限 (1 ~ 10 发，原版默认 5 发)"),
            ("画面渲染风格", "实时切换 4399 原版 19 色染色贴图与纯矢量几何模式"),
            ("头顶常驻名字牌", "关闭常驻名牌时仍保留每回合开局前 59 帧出生定位名牌"),
            ("碰撞探针与雷圈调试", "显示车体精确碰撞采样点与隐形地雷触发半径圈"),
        ];

        for (idx, &(title, desc)) in rows.iter().enumerate() {
            let r = settings_row_rect(idx);
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 9.0, Rgba::rgb(COL_SUB_BG));
            painter.stroke_rounded_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                9.0,
                Rgba::rgb(COL_BORDER_SOFT),
                StrokeStyle::solid(1.0),
            );
            draw_fitted_text(
                painter,
                title,
                r.x + 16.0,
                r.y + 16.0,
                440.0,
                TextStyle {
                    size_px: 13.5,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
            draw_fitted_text(
                painter,
                desc,
                r.x + 16.0,
                r.y + 34.0,
                450.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_MUTED),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );

            match idx {
                0 => self.draw_setting_pill(
                    painter,
                    settings_value_pill_rect(0),
                    mouse_mode.label(),
                    mouse_mode != MouseMode::Off,
                    self.hovered_hit == Some(UiHit::SettingsCycleMouse),
                ),
                1 => self.draw_setting_pill(
                    painter,
                    settings_value_pill_rect(1),
                    pacing_text,
                    false,
                    self.hovered_hit == Some(UiHit::SettingsCyclePacing),
                ),
                2 => {
                    let dec = settings_bullet_dec_rect();
                    let inc = settings_bullet_inc_rect();
                    let cur = self.session.max_bullets();
                    let dec_hov = self.hovered_hit == Some(UiHit::SettingsBulletsDec);
                    let inc_hov = self.hovered_hit == Some(UiHit::SettingsBulletsInc);

                    for (btn_r, sym, enabled, hov) in [
                        (dec, "−", cur > 1, dec_hov),
                        (inc, "+", cur < 10, inc_hov),
                    ] {
                        let bg = if !enabled {
                            COL_HEADER_BG
                        } else if hov {
                            COL_INK_DARK
                        } else {
                            COL_CARD_BG
                        };
                        let fg = if !enabled {
                            COL_TEXT_MUTED
                        } else if hov {
                            COL_CARD_BG
                        } else {
                            COL_TEXT_MAIN
                        };
                        painter.fill_rounded_rect(
                            btn_r.x,
                            btn_r.y,
                            btn_r.w,
                            btn_r.h,
                            7.0,
                            Rgba::rgb(bg),
                        );
                        painter.stroke_rounded_rect(
                            btn_r.x,
                            btn_r.y,
                            btn_r.w,
                            btn_r.h,
                            7.0,
                            Rgba::rgb(COL_BORDER),
                            StrokeStyle::solid(1.0),
                        );
                        let (bx, by) = btn_r.center();
                        painter.draw_text(
                            sym,
                            bx,
                            by,
                            TextStyle {
                                size_px: 16.0,
                                weight_bold: true,
                                color: Rgba::rgb(fg),
                                align: TextAlign::Center,
                                baseline: TextBaseline::Middle,
                            },
                        );
                    }

                    let val_x = 0.5 * (dec.x + dec.w + inc.x);
                    let val_y = dec.y + dec.h * 0.5;
                    let val_str = format!("{cur} 发");
                    draw_fitted_text(
                        painter,
                        &val_str,
                        val_x,
                        val_y,
                        110.0,
                        TextStyle {
                            size_px: 14.0,
                            weight_bold: true,
                            color: Rgba::rgb(COL_TEXT_MAIN),
                            align: TextAlign::Center,
                            baseline: TextBaseline::Middle,
                        },
                    );
                }
                3 => self.draw_setting_pill(
                    painter,
                    settings_value_pill_rect(3),
                    skin_text,
                    self.session.use_skin(),
                    self.hovered_hit == Some(UiHit::SettingsToggleSkin),
                ),
                4 => self.draw_setting_pill(
                    painter,
                    settings_value_pill_rect(4),
                    nameplate_text,
                    self.session.show_nameplates(),
                    self.hovered_hit == Some(UiHit::SettingsToggleNameplates),
                ),
                _ => self.draw_setting_pill(
                    painter,
                    settings_value_pill_rect(5),
                    probe_text,
                    self.session.show_probes(),
                    self.hovered_hit == Some(UiHit::SettingsToggleProbes),
                ),
            }
        }

        let res_hov = self.hovered_hit == Some(UiHit::DuelResumeMatch);
        painter.fill_rounded_rect(
            SETTINGS_RESUME_RECT.x,
            SETTINGS_RESUME_RECT.y,
            SETTINGS_RESUME_RECT.w,
            SETTINGS_RESUME_RECT.h,
            9.0,
            Rgba::rgb(if res_hov { COL_INK_HOVER } else { COL_INK_DARK }),
        );
        let (rcx, rcy) = SETTINGS_RESUME_RECT.center();
        draw_fitted_text(
            painter,
            "完成并返回对局 (Esc)",
            rcx,
            rcy,
            SETTINGS_RESUME_RECT.w - 20.0,
            TextStyle {
                size_px: 13.8,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    fn draw_setting_pill(
        &self,
        painter: &mut dyn Painter,
        rect: UiRect,
        label: &str,
        highlighted: bool,
        hovered: bool,
    ) {
        let (bg, fg, border) = if highlighted {
            (
                if hovered { 0xFFE4E6 } else { COL_RED_TINT },
                COL_RED_4399,
                COL_RED_4399,
            )
        } else {
            (
                if hovered { COL_HEADER_BG } else { COL_CARD_BG },
                COL_TEXT_MAIN,
                if hovered { 0x94A3B8 } else { COL_BORDER },
            )
        };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 7.5, Rgba::rgb(bg));
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            7.5,
            Rgba::rgb(border),
            StrokeStyle::solid(if highlighted { 1.4 } else { 1.0 }),
        );
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            label,
            cx,
            cy,
            rect.w - 16.0,
            TextStyle {
                size_px: 12.6,
                weight_bold: true,
                color: Rgba::rgb(fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    fn draw_tab_multi(&self, painter: &mut dyn Painter) {
        let lines = [
            "• 2～8 人自由编队（红/蓝/绿/金/紫/青/粉/碧 & 独立混战）与全友伤规则",
            "• 在线 WebSocket 锁步联机大厅、一键复制房间邀请链接与断线令牌重连",
            "• T0.5 入座回显 → 按在座顺序 SetTeams 回显核对 → StartMatch 开局状态机",
            "• Master4399 / Sniper / Rusher / Trapper 联机 AI 房与外部 BotBridge 同房对战",
        ];
        self.draw_info_subpanel(
            painter,
            "2～8 人自由编队与在线联机大厅",
            "完整多人编队构建器与联机大厅将在 T6.3 / T6.5 接通纯 Rust 前端",
            &lines,
            "当前 T6.2 阶段可前往「原版 1v1」畅玩单机挑战 Laika 与双人/三人同屏对战",
        );
    }

    fn draw_tab_replay(&self, painter: &mut dyn Painter) {
        let count = self.session.completed_replays().len();
        let total_kb: usize = self
            .session
            .completed_replays()
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            / 1024;
        let recorded_summary = if count == 0 {
            "• 本会话已自动录制回放：0 局（打完任意一局后自动生成 .ttrep v2 存入内存）".to_owned()
        } else {
            format!(
                "• 本会话已自动录制回放：{count} 局（共 {} KB .ttrep v2 数据已在内存就绪）",
                total_kb.max(1)
            )
        };
        let lines_borrowed = [
            recorded_summary.as_str(),
            "• 百帧关键帧（每 100 tick）毫秒级拖拽跳帧、击杀红点刻度与 0.25x~4.0x 五档变速",
            "• G 键任意时刻残局接管（其余存活坦克由实时 Laika AI 接手）与 Backspace 比特级退回",
            "• 本地最近 100 局滚动保存、拖拽 .ttrep 文件导入导出与皮肤/音效 Mod 热切换",
        ];
        self.draw_info_subpanel(
            painter,
            ".ttrep v2 回放播放器与模组工坊",
            "完整回放控制底栏、残局接管与 Mod 热切换将在 T6.6 接通纯 Rust 前端",
            &lines_borrowed,
            "底层 RoundRecorder 已实时运行，每局结算自动保存比特精确的 .ttrep v2 录像",
        );
    }

    fn draw_info_subpanel(
        &self,
        painter: &mut dyn Painter,
        heading: &str,
        badge_note: &str,
        bullets: &[&str],
        footer_note: &str,
    ) {
        painter.fill_rounded_rect(42.0, 96.0, 676.0, 306.0, 12.0, Rgba::rgb(COL_SUB_BG));
        painter.stroke_rounded_rect(
            42.0,
            96.0,
            676.0,
            306.0,
            12.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.2),
        );

        painter.fill_rounded_rect(68.0, 120.0, 74.0, 24.0, 6.0, Rgba::rgb(COL_RED_TINT));
        painter.stroke_rounded_rect(
            68.0,
            120.0,
            74.0,
            24.0,
            6.0,
            Rgba::rgb(COL_RED_4399),
            StrokeStyle::solid(1.0),
        );
        draw_fitted_text(
            painter,
            "路线图就绪",
            105.0,
            132.0,
            64.0,
            TextStyle {
                size_px: 11.2,
                weight_bold: true,
                color: Rgba::rgb(COL_RED_4399),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        draw_fitted_text(
            painter,
            heading,
            154.0,
            132.0,
            540.0,
            TextStyle {
                size_px: 17.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            badge_note,
            68.0,
            166.0,
            624.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_BLUE_HOVER),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        for (i, line) in bullets.iter().enumerate() {
            draw_fitted_text(
                painter,
                line,
                68.0,
                206.0 + (i as f32) * 34.0,
                624.0,
                TextStyle {
                    size_px: 12.8,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        draw_fitted_text(
            painter,
            footer_note,
            68.0,
            368.0,
            624.0,
            TextStyle {
                size_px: 12.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MUTED),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        let go_hov = self.hovered_hit == Some(UiHit::SubPanelGoDuel);
        painter.fill_rounded_rect(
            SUBPANEL_PRIMARY_RECT.x,
            SUBPANEL_PRIMARY_RECT.y,
            SUBPANEL_PRIMARY_RECT.w,
            SUBPANEL_PRIMARY_RECT.h,
            9.0,
            Rgba::rgb(if go_hov { COL_RED_HOVER } else { COL_RED_4399 }),
        );
        let (gx, gy) = SUBPANEL_PRIMARY_RECT.center();
        draw_fitted_text(
            painter,
            "前往原版 1v1 开战",
            gx,
            gy,
            SUBPANEL_PRIMARY_RECT.w - 20.0,
            TextStyle {
                size_px: 14.0,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        let res_hov = self.hovered_hit == Some(UiHit::DuelResumeMatch);
        painter.fill_rounded_rect(
            SUBPANEL_RESUME_RECT.x,
            SUBPANEL_RESUME_RECT.y,
            SUBPANEL_RESUME_RECT.w,
            SUBPANEL_RESUME_RECT.h,
            9.0,
            Rgba::rgb(if res_hov { COL_HEADER_BG } else { COL_CARD_BG }),
        );
        painter.stroke_rounded_rect(
            SUBPANEL_RESUME_RECT.x,
            SUBPANEL_RESUME_RECT.y,
            SUBPANEL_RESUME_RECT.w,
            SUBPANEL_RESUME_RECT.h,
            9.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.3),
        );
        let (rx, ry) = SUBPANEL_RESUME_RECT.center();
        draw_fitted_text(
            painter,
            "继续当前对局 (Esc)",
            rx,
            ry,
            SUBPANEL_RESUME_RECT.w - 20.0,
            TextStyle {
                size_px: 13.5,
                weight_bold: true,
                color: Rgba::rgb(COL_INK_DARK),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

const fn format_pacing_setting(pacing: FramePacing) -> &'static str {
    match pacing {
        FramePacing::Auto => "自适应高刷 (Auto)",
        FramePacing::Hz120 => "120 Hz 插值",
        FramePacing::Hz90 => "90 Hz 插值",
        FramePacing::Hz60 => "60 Hz 标准",
        FramePacing::Hz25 => "25 Hz 原生帧",
    }
}

fn draw_fitted_text(
    painter: &mut dyn Painter,
    text: &str,
    x: f32,
    y: f32,
    max_width: f32,
    mut style: TextStyle,
) {
    if text.is_empty() || max_width <= 2.0 {
        return;
    }
    let measured = painter.measure_text(text, style.size_px, style.weight_bold);
    if measured > max_width && measured > 1e-3 {
        style.size_px = (style.size_px * (max_width / measured)).max(7.5);
    }
    painter.draw_text(text, x, y, style);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::painter::{BitmapRgba, GradientStop, LayerKey, PathCmd, SpriteId};

    #[derive(Default)]
    struct TestPainter {
        size: (u32, u32),
        sprites: HashMap<SpriteId, (u32, u32)>,
        layers: HashMap<u8, LayerKey>,
        texts: Vec<String>,
    }

    impl TestPainter {
        fn new(w: u32, h: u32) -> Self {
            Self {
                size: (w, h),
                ..Self::default()
            }
        }
    }

    impl Painter for TestPainter {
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
        }
        fn draw_cached_layer(
            &mut self,
            key: LayerKey,
            _dst_x: f32,
            _dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            if self.layers.get(&key.slot) != Some(&key) {
                self.layers.insert(key.slot, key);
                let mut sub = TestPainter::new(key.width, key.height);
                build(&mut sub);
                self.texts.extend(sub.texts);
            }
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.85
        }
        fn draw_text(&mut self, text: &str, _x: f32, _y: f32, _style: TextStyle) {
            self.texts.push(text.to_owned());
        }
    }

    #[test]
    fn menu_defaults_open_and_enter_or_modal_button_starts_1v1_match() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399, None);
        assert!(app.menu_open());
        assert_eq!(app.active_tab(), MenuTab::Duel);
        assert!(app.session().menu_paused());

        // Digit keys 1..4 switch tabs while menu is open.
        assert!(app.on_key_event("Digit3", true));
        assert!(app.on_key_event("Digit3", false));
        assert_eq!(app.active_tab(), MenuTab::Settings);
        assert!(app.on_key_event("Digit1", true));
        assert!(app.on_key_event("Digit1", false));
        assert_eq!(app.active_tab(), MenuTab::Duel);

        // Pressing Enter starts the 1v1 match and closes the modal.
        assert!(app.on_key_event("Enter", true));
        assert!(app.on_key_event("Enter", false));
        assert!(!app.menu_open());
        assert!(!app.session().menu_paused());
        assert_eq!(app.session().setup().preset, DuelPreset::VsLaika);

        // Reopen menu, select LocalTwo + brawl + large maze, and click "开始对局 (Enter)" button.
        app.set_menu_open(true);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.set_pending_brawl(true);
        app.set_pending_large_maze(true);

        let modal = ModalGeometry::compute(vp);
        let (lx, ly) = DUEL_START_RECT.center();
        let click_x = modal.card_css.x + lx * modal.scale;
        let click_y = modal.card_css.y + ly * modal.scale;
        app.on_pointer_down(click_x, click_y, 0, vp);
        app.on_pointer_up(0);

        assert!(!app.menu_open());
        assert_eq!(app.session().setup().preset, DuelPreset::LocalTwo);
        assert!(app.session().brawl_enabled());
        assert!(app.session().setup().large_maze);
    }

    #[test]
    fn right_rail_buttons_hit_accurately_and_never_leak_mouse_shots() {
        let vp = Viewport::compute(1384.0, 960.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399, None);
        app.start_selected_duel();
        assert!(!app.menu_open());

        // Turn on Classic mouse control so any leaked click on the arena would fire a bullet!
        app.session_mut().mouse_mut().set_mode(MouseMode::Classic);

        let rail = RailGeometry::compute(vp);
        let click_rail = |app: &mut ClientApp, index: usize| {
            let (_, rect) = rail.buttons_css[index];
            let (cx, cy) = rect.center();
            app.on_pointer_move(cx, cy, true, vp);
            assert_eq!(app.desired_cursor(), PointerCursor::Pointer);
            app.on_pointer_down(cx, cy, 0, vp);
            app.on_pointer_up(0);
        };

        // Button 3 (index 3): Toggle Brawl
        assert!(!app.session().brawl_enabled());
        click_rail(&mut app, 3);
        assert!(app.session().brawl_enabled());
        app.session_mut().step_ticks_exact(1, vp);
        assert!(
            app.session().snapshot().bullets().is_empty(),
            "clicking right rail brawl button must never fire a mouse shot"
        );

        // Button 5 (index 5): Cycle Mouse Mode (Classic -> New -> Off -> Classic)
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::New);
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::Off);
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::Classic);
        app.session_mut().step_ticks_exact(1, vp);
        assert!(app.session().snapshot().bullets().is_empty());

        // Button 2 (index 2): Restart Round
        let round_before = app.session().snapshot().round_number();
        click_rail(&mut app, 2);
        assert_eq!(app.session().snapshot().round_number(), round_before + 1);
        app.session_mut().step_ticks_exact(1, vp);
        assert!(app.session().snapshot().bullets().is_empty());

        // Button 0 (index 0): Open & Close Menu
        click_rail(&mut app, 0);
        assert!(app.menu_open());
        click_rail(&mut app, 0);
        assert!(!app.menu_open());

        // Moving pointer back onto open arena with Classic mouse hides OS cursor.
        app.on_pointer_move(420.0, 300.0, true, vp);
        assert_eq!(app.desired_cursor(), PointerCursor::Hidden);
    }

    #[test]
    fn escape_menu_toggle_latches_held_keys_with_zero_ghost_movement() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399_7777, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();

        let p0_initial = app.session().snapshot().tanks()[0].pose;

        // Hold KeyA (pure rotation, guaranteed never blocked by maze walls) and step 2 ticks.
        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(2, vp);
        let p0_turned = app.session().snapshot().tanks()[0].pose;
        assert_ne!(p0_turned.angle_deg, p0_initial.angle_deg);

        // While KeyA is still physically held, press Escape to open menu and Escape again to close.
        assert!(app.on_key_event("Escape", true));
        assert!(app.on_key_event("Escape", false));
        assert!(app.menu_open());

        assert!(app.on_key_event("Escape", true));
        assert!(app.on_key_event("Escape", false));
        assert!(!app.menu_open());

        // Simulate OS key-repeat while KeyA remains physically depressed: tank must NOT ghost-turn!
        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(4, vp);
        let p0_after_resume = app.session().snapshot().tanks()[0].pose;
        assert_eq!(
            p0_after_resume, p0_turned,
            "held movement key across Esc open/close must stay blocked until physically released"
        );

        // Once released and pressed fresh, movement resumes immediately.
        assert!(app.on_key_event("KeyA", false));
        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(2, vp);
        assert_ne!(
            app.session().snapshot().tanks()[0].pose.angle_deg,
            p0_after_resume.angle_deg
        );
    }

    #[test]
    fn render_frame_covers_all_tabs_and_spawn_locator_tags() {
        let vp = Viewport::compute(1384.0, 960.0, 1.0, 1.0);
        let mut painter = TestPainter::new(1384, 960);
        let mut app = ClientApp::new(0x4399, None);

        for tab in MenuTab::ALL {
            app.set_active_tab(tab);
            let _ = app.render_frame(&mut painter, vp, None);
        }
        assert!(painter.texts.iter().any(|t| t == "开始对局 (Enter)"));
        assert!(painter.texts.iter().any(|t| t == "鼠标瞄准模式"));

        // Close menu and disable constant nameplates to exercise 59-tick spawn locator pills.
        app.start_selected_duel();
        if app.session().show_nameplates() {
            app.session_mut().toggle_show_nameplates();
        }
        painter.texts.clear();
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        assert!(painter.texts.iter().any(|t| t == "重开 (R)"));
    }
}
