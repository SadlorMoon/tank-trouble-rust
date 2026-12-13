//! Pure-Rust Canvas 2D mobile touch controls (`main@2af1767` light-4399 arcade aesthetic):
//! - Agile single-stick virtual analog joystick (`Smart` bi-directional with smooth reverse
//!   hysteresis & `Heading` nose-following, inner `0.14..0.36` pure-rotation precision ring,
//!   and automatic `RcMissile` yaw guidance)
//! - Multi-touch independent fire button with 9-tap edge queue (`last_fire` unlatch) & haptic pulse
//! - Visual drag-and-scale layout editor with independent landscape/portrait `TouchAnchorLayout`
//! - Zero-dependency JSON persistence (`to_json_string` / `from_json_str`), safe-area insets,
//!   portrait orientation hint capsule, and CSS `90°` soft-landscape inverse coordinate transform.

use tank_core::{Point, ProjectileKind, RenderSnapshot, TankInput};

use crate::mouse::MouseTickOutput;
use crate::painter::{
    Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};

const DEADZONE_MAG: f32 = 0.14;
const INNER_PRECISION_MAX_MAG: f32 = 0.36;
const STEER_DEADZONE_DEG: f64 = 5.0;
const FORWARD_CONE_DEG: f64 = 55.0;
const REVERSE_ENTER_DEG: f64 = 118.0;
const REVERSE_EXIT_DEG: f64 = 96.0;
const REVERSE_DRIVE_CONE_DEG: f64 = 58.0;
const MAX_PENDING_FIRE_TAPS: usize = 9;

// --- Light-4399 Touch & Editor Palette ---

const COL_CARD_BG: u32 = 0xFFFFFF;
const COL_HEADER_BG: u32 = 0xF4F6F9;
const COL_SUB_BG: u32 = 0xF8FAFC;
const COL_RED_4399: u32 = 0xE61919;
const COL_RED_ACTIVE: u32 = 0xDC2626;
const COL_RED_TINT: u32 = 0xFFF1F2;
const COL_BLUE_ACTION: u32 = 0x1A53FF;
const COL_BLUE_TINT: u32 = 0xEFF6FF;
const COL_ORANGE_REV: u32 = 0xEA580C;
const COL_INK_DARK: u32 = 0x1E2430;
const COL_TEXT_MAIN: u32 = 0x181C24;
const COL_TEXT_SUB: u32 = 0x475569;
const COL_BORDER: u32 = 0xCBD5E1;

const EDITOR_LOGICAL_W: f32 = 540.0;
const EDITOR_LOGICAL_H: f32 = 168.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JoystickMode {
    /// Aligns mobile virtual joystick to original 4399 classic mouse:
    /// 360° unlimited-angular-velocity instant aim (inner ring `0.14..0.36` pure instant aim,
    /// outer ring `>= 0.36` instant aim + full-speed forward drive + instant RC missile steering).
    #[default]
    ClassicMouse,
    /// 5-key smart bi-directional mode (`10°/tick` turn speed + `118°/96°` reverse hysteresis).
    Smart,
    /// 5-key nose-following mode (`10°/tick` turn speed, never reverses).
    Heading,
}

impl JoystickMode {
    pub const fn cycle(self) -> Self {
        match self {
            Self::ClassicMouse => Self::Smart,
            Self::Smart => Self::Heading,
            Self::Heading => Self::ClassicMouse,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ClassicMouse => "原版瞬转(无限角速)",
            Self::Smart => "5键智能(含丝滑倒车)",
            Self::Heading => "5键车头(限角速度)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ClassicMouse => "模式:原版瞬转",
            Self::Smart => "模式:5键智能",
            Self::Heading => "模式:5键车头",
        }
    }

    pub const fn as_id(self) -> &'static str {
        match self {
            Self::ClassicMouse => "classic_mouse",
            Self::Smart => "smart",
            Self::Heading => "heading",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id.trim() {
            "classic_mouse" | "ClassicMouse" | "classic" => Some(Self::ClassicMouse),
            "smart" | "Smart" => Some(Self::Smart),
            "heading" | "Heading" => Some(Self::Heading),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchAnchorLayout {
    pub joy_x_pct: f32,
    pub joy_y_pct: f32,
    pub fire_x_pct: f32,
    pub fire_y_pct: f32,
    pub joy_scale: f32,
    pub fire_scale: f32,
    pub rail_scale: f32,
    pub opacity: f32,
}

impl TouchAnchorLayout {
    pub const fn default_landscape() -> Self {
        Self {
            joy_x_pct: 14.0,
            joy_y_pct: 73.0,
            fire_x_pct: 85.5,
            fire_y_pct: 66.0,
            joy_scale: 1.0,
            fire_scale: 1.0,
            rail_scale: 1.0,
            opacity: 0.85,
        }
    }

    pub const fn default_portrait() -> Self {
        Self {
            joy_x_pct: 24.0,
            joy_y_pct: 82.0,
            fire_x_pct: 80.0,
            fire_y_pct: 82.0,
            joy_scale: 1.0,
            fire_scale: 1.0,
            rail_scale: 1.0,
            opacity: 0.85,
        }
    }

    pub fn clamped(self) -> Self {
        Self {
            joy_x_pct: clamp_finite(self.joy_x_pct, 14.0, 6.0, 94.0),
            joy_y_pct: clamp_finite(self.joy_y_pct, 73.0, 10.0, 92.0),
            fire_x_pct: clamp_finite(self.fire_x_pct, 85.5, 6.0, 94.0),
            fire_y_pct: clamp_finite(self.fire_y_pct, 66.0, 10.0, 92.0),
            joy_scale: clamp_finite(self.joy_scale, 1.0, 0.60, 1.60),
            fire_scale: clamp_finite(self.fire_scale, 1.0, 0.60, 1.60),
            rail_scale: clamp_finite(self.rail_scale, 1.0, 0.65, 1.50),
            opacity: clamp_finite(self.opacity, 0.85, 0.30, 1.00),
        }
    }

    fn write_json(&self, out: &mut String) {
        let c = self.clamped();
        out.push_str(&format!(
            "{{\"joy_x_pct\":{},\"joy_y_pct\":{},\"fire_x_pct\":{},\"fire_y_pct\":{},\
             \"joy_scale\":{},\"fire_scale\":{},\"rail_scale\":{},\"opacity\":{}}}",
            c.joy_x_pct,
            c.joy_y_pct,
            c.fire_x_pct,
            c.fire_y_pct,
            c.joy_scale,
            c.fire_scale,
            c.rail_scale,
            c.opacity,
        ));
    }
}

impl Default for TouchAnchorLayout {
    fn default() -> Self {
        Self::default_landscape()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TouchConfig {
    pub mode: JoystickMode,
    pub floating_joystick: bool,
    pub landscape: TouchAnchorLayout,
    pub portrait: TouchAnchorLayout,
}

impl Default for TouchConfig {
    fn default() -> Self {
        Self {
            mode: JoystickMode::ClassicMouse,
            floating_joystick: true,
            landscape: TouchAnchorLayout::default_landscape(),
            portrait: TouchAnchorLayout::default_portrait(),
        }
    }
}

impl TouchConfig {
    pub fn clamped(self) -> Self {
        Self {
            mode: self.mode,
            floating_joystick: self.floating_joystick,
            landscape: self.landscape.clamped(),
            portrait: self.portrait.clamped(),
        }
    }

    /// Serializes this configuration into a compact, zero-dependency JSON string using
    /// Rust's exact Ryū shortest round-trip `f32` representation.
    pub fn to_json_string(&self) -> String {
        let mut out = String::with_capacity(280);
        out.push_str("{\"mode\":\"");
        out.push_str(self.mode.as_id());
        out.push_str("\",\"floating_joystick\":");
        out.push_str(if self.floating_joystick { "true" } else { "false" });
        out.push_str(",\"landscape\":");
        self.landscape.write_json(&mut out);
        out.push_str(",\"portrait\":");
        self.portrait.write_json(&mut out);
        out.push('}');
        out
    }

    /// Parses a JSON string produced by [`TouchConfig::to_json_string`] (or partial user JSON)
    /// without `serde`, clamping every percentage and scale into its legal range.
    pub fn from_json_str(s: &str) -> Option<Self> {
        let mut cur = JsonCursor::new(s);
        let cfg = cur.parse_touch_config()?;
        cur.skip_ws();
        if !cur.is_eof() {
            return None;
        }
        Some(cfg.clamped())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeAreaInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl SafeAreaInsets {
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    pub fn sanitized(self) -> Self {
        Self {
            top: sanitize_non_neg(self.top),
            right: sanitize_non_neg(self.right),
            bottom: sanitize_non_neg(self.bottom),
            left: sanitize_non_neg(self.left),
        }
    }
}

/// Maps raw browser `clientX / clientY` and physical window `(raw_win_w, raw_win_h)` into
/// logical application `(app_x, app_y, app_w, app_h)`.
///
/// When `force_landscape_90deg == true` and the physical viewport is portrait (`raw_win_h > raw_win_w`),
/// applies the exact inverse of a `90°` clockwise CSS landscape container rotation:
/// `app_w = raw_win_h`, `app_h = raw_win_w`, `app_x = client_y`, `app_y = raw_win_w - client_x`.
pub fn map_client_to_app_css(
    client_x: f32,
    client_y: f32,
    raw_win_w: f32,
    raw_win_h: f32,
    force_landscape_90deg: bool,
) -> (f32, f32, f32, f32) {
    let w = if raw_win_w.is_finite() {
        raw_win_w.max(1.0)
    } else {
        1.0
    };
    let h = if raw_win_h.is_finite() {
        raw_win_h.max(1.0)
    } else {
        1.0
    };
    let cx = if client_x.is_finite() { client_x } else { 0.0 };
    let cy = if client_y.is_finite() { client_y } else { 0.0 };

    if force_landscape_90deg && h > w {
        (cy, w - cx, h, w)
    } else {
        (cx, cy, w, h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchUiAction {
    /// Touch event consumed by joystick, fire button, or layout editor (do not forward to mouse fire).
    Consumed,
    /// User tapped the top portrait hint pill (`"⟳ 切换横屏视野更佳"`).
    ToggleForceLandscape,
    /// User tapped `"完成保存"` in the visual touch layout editor (`config.to_json_string()` ready to persist).
    EditorSaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragTarget {
    Joystick,
    Fire,
}

#[derive(Clone, Copy, Debug)]
struct EditorDrag {
    pointer_id: i32,
    target: DragTarget,
    start_css: (f32, f32),
    orig_pct: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditorBtn {
    JoyDec,
    JoyInc,
    FireDec,
    FireInc,
    RailDec,
    RailInc,
    OpacityDec,
    OpacityInc,
    CycleMode,
    ToggleFloating,
    ResetDefault,
    SaveDone,
}

#[derive(Clone, Copy, Debug)]
struct UiBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl UiBox {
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

struct ClusterMetrics {
    ui_fit: f32,
    joy_center: (f32, f32),
    joy_base_r: f32,
    joy_max_disp: f32,
    joy_knob_r: f32,
    fire_center: (f32, f32),
    fire_r: f32,
}

struct EditorCardGeom {
    scale: f32,
    card_css: UiBox,
}

impl EditorCardGeom {
    fn compute(viewport: Viewport, safe: SafeAreaInsets) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        let avail_w = (css_w - safe.left - safe.right - 16.0).max(200.0);
        let scale = (avail_w / EDITOR_LOGICAL_W)
            .min((css_h * 0.46) / EDITOR_LOGICAL_H)
            .clamp(0.42, 1.05);
        let w = EDITOR_LOGICAL_W * scale;
        let h = EDITOR_LOGICAL_H * scale;
        let x = safe.left + 0.5 * ((css_w - safe.left - safe.right) - w).max(8.0);
        let y = (safe.top + 8.0).max(6.0);
        Self {
            scale,
            card_css: UiBox::new(x, y, w, h),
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

/// Ownership is latched across pointerup. A stale cursor is not new mouse input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveAimSource { Mouse, Joystick }

pub struct TouchController {
    active_aim: ActiveAimSource,
    config: TouchConfig,
    safe_area: SafeAreaInsets,
    force_landscape_active: bool,
    active_from_touch: bool,
    pinned_visible: bool,
    editor_open: bool,
    joy_pointer_id: Option<i32>,
    joy_floating_origin: Option<(f32, f32)>,
    joy_vec: (f32, f32),
    reverse_latched: bool,
    fire_pointers: Vec<i32>,
    pending_fire_taps: usize,
    last_fire: bool,
    haptic_pulse: bool,
    editor_drag: Option<EditorDrag>,
    hovered_editor_btn: Option<EditorBtn>,
}

impl Default for TouchController {
    fn default() -> Self {
        Self::new(TouchConfig::default())
    }
}

impl TouchController {
    pub fn new(config: TouchConfig) -> Self {
        Self {
            active_aim: ActiveAimSource::Mouse,
            config: config.clamped(),
            safe_area: SafeAreaInsets::default(),
            force_landscape_active: false,
            active_from_touch: false,
            pinned_visible: false,
            editor_open: false,
            joy_pointer_id: None,
            joy_floating_origin: None,
            joy_vec: (0.0, 0.0),
            reverse_latched: false,
            fire_pointers: Vec::with_capacity(4),
            pending_fire_taps: 0,
            last_fire: false,
            haptic_pulse: false,
            editor_drag: None,
            hovered_editor_btn: None,
        }
    }

    pub fn config(&self) -> &TouchConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut TouchConfig {
        &mut self.config
    }

    pub fn set_config(&mut self, config: TouchConfig) {
        self.config = config.clamped();
        self.clear_active_touches();
    }

    pub fn safe_area(&self) -> SafeAreaInsets {
        self.safe_area
    }

    pub fn set_safe_area(&mut self, insets: SafeAreaInsets) {
        self.safe_area = insets.sanitized();
    }

    pub fn force_landscape_active(&self) -> bool {
        self.force_landscape_active
    }

    pub fn set_force_landscape_active(&mut self, active: bool) {
        if self.force_landscape_active != active {
            self.force_landscape_active = active;
            self.clear_active_touches();
        }
    }

    pub fn is_visible(&self) -> bool {
        self.editor_open || self.pinned_visible || self.active_from_touch
    }

    /// Whether a finger is steering with the joystick.
    pub fn joystick_active(&self) -> bool {
        self.joy_pointer_id.is_some()
    }

    /// Whether a touch here lands on the fire button, the joystick's fixed zone or the
    /// landscape hint, the same zones `on_pointer_down` checks. The floating joystick
    /// (anywhere on the left half) is not counted, so other things there can take a tap.
    pub fn hits_fixed_control(&self, css_x: f32, css_y: f32, viewport: Viewport) -> bool {
        if !self.is_visible() {
            return false;
        }
        if self.should_show_portrait_hint(viewport) && self.portrait_hint_rect(viewport).contains(css_x, css_y) {
            return true;
        }
        let m = self.cluster_metrics(viewport);
        (css_x - m.fire_center.0).hypot(css_y - m.fire_center.1) <= m.fire_r * 1.22
            || (css_x - m.joy_center.0).hypot(css_y - m.joy_center.1) <= m.joy_base_r * 1.28
    }

    /// Home positions of the joystick and fire button (css centre and outer radius), or
    /// `None` when the controls are hidden. The floating joystick origin is ignored so the
    /// battle layout does not move under the player's thumb.
    pub fn control_circles(&self, viewport: Viewport) -> [Option<(f32, f32, f32)>; 2] {
        if !self.is_visible() {
            return [None, None];
        }
        let m = self.cluster_metrics(viewport);
        let layout = self.active_layout(viewport);
        let css_w = viewport.css_width.max(200.0);
        let css_h = viewport.css_height.max(160.0);
        let safe = self.safe_area;
        let r = m.joy_base_r;
        let jx = (css_w * (layout.joy_x_pct / 100.0))
            .clamp(safe.left + r + 6.0, (css_w - safe.right - r - 6.0).max(safe.left + r + 6.0));
        let jy = (css_h * (layout.joy_y_pct / 100.0))
            .clamp(safe.top + r + 6.0, (css_h - safe.bottom - r - 6.0).max(safe.top + r + 6.0));
        // Labels sit under each control; keep a little room for them.
        [Some((jx, jy, r + 22.0)), Some((m.fire_center.0, m.fire_center.1, m.fire_r + 22.0))]
    }

    pub fn pinned_visible(&self) -> bool {
        self.pinned_visible
    }

    pub fn set_pinned_visible(&mut self, pinned: bool) {
        self.pinned_visible = pinned;
        if !self.is_visible() {
            self.clear_active_touches();
        }
    }

    pub fn toggle_pinned_visible(&mut self) -> bool {
        let next = !self.pinned_visible;
        if !next {
            self.active_from_touch = false;
            self.editor_open = false;
        }
        self.set_pinned_visible(next);
        self.is_visible()
    }

    pub fn editor_open(&self) -> bool {
        self.editor_open
    }

    pub fn set_editor_open(&mut self, open: bool) {
        self.editor_open = open;
        if open {
            self.active_from_touch = true;
        }
        self.editor_drag = None;
        self.hovered_editor_btn = None;
        self.clear_active_touches();
    }

    pub fn toggle_editor_open(&mut self) -> bool {
        let next = !self.editor_open;
        self.set_editor_open(next);
        self.editor_open
    }

    pub fn reverse_latched(&self) -> bool {
        self.reverse_latched
    }

    pub fn joy_vector(&self) -> (f32, f32) {
        self.joy_vec
    }

    pub fn is_fire_pressed(&self) -> bool {
        !self.fire_pointers.is_empty() || self.pending_fire_taps > 0
    }

    #[inline]
    pub fn is_landscape_viewport(&self, viewport: Viewport) -> bool {
        self.force_landscape_active || viewport.css_width >= viewport.css_height
    }

    pub fn active_layout(&self, viewport: Viewport) -> TouchAnchorLayout {
        if self.is_landscape_viewport(viewport) {
            self.config.landscape.clamped()
        } else {
            self.config.portrait.clamped()
        }
    }

    fn active_layout_mut(&mut self, viewport: Viewport) -> &mut TouchAnchorLayout {
        if self.is_landscape_viewport(viewport) {
            &mut self.config.landscape
        } else {
            &mut self.config.portrait
        }
    }

    pub fn rail_scale(&self, viewport: Viewport) -> f32 {
        self.active_layout(viewport).rail_scale
    }

    /// Consumes a queued 12ms haptic pulse flag generated when a finger presses the fire button.
    pub fn take_haptic_pulse(&mut self) -> bool {
        std::mem::take(&mut self.haptic_pulse)
    }

    /// Marks touch controls active on a coarse-pointer touchscreen device (auto-hides on keyboard/mouse input unless pinned).
    pub fn activate_from_touch(&mut self) {
        self.active_from_touch = true;
    }

    /// Automatically hides unpinned touch controls when a physical keyboard or desktop mouse is used.
    pub fn active_aim_source(&self) -> ActiveAimSource { self.active_aim }

    pub fn desktop_aim_allowed(&self) -> bool { self.active_aim == ActiveAimSource::Mouse }

    /// Only called for a physical pointer of type mouse, never touch-generated UI fallback.
    pub fn on_physical_mouse_activity(&mut self) {
        if self.joy_pointer_id.is_none() { self.active_aim = ActiveAimSource::Mouse; }
    }

    pub fn on_keyboard_or_mouse_activity(&mut self) {
        if self.joy_pointer_id.is_none() && !self.pinned_visible && !self.editor_open {
            self.active_from_touch = false;
            self.clear_active_touches();
        }
    }

    pub fn on_blur_or_hidden(&mut self) {
        self.editor_drag = None;
        self.hovered_editor_btn = None;
        self.clear_active_touches();
    }

    pub fn clear_active_touches(&mut self) {
        self.joy_pointer_id = None;
        self.joy_floating_origin = None;
        self.joy_vec = (0.0, 0.0);
        self.reverse_latched = false;
        self.fire_pointers.clear();
        self.pending_fire_taps = 0;
        self.last_fire = false;
        self.haptic_pulse = false;
    }

    fn should_show_portrait_hint(&self, viewport: Viewport) -> bool {
        self.is_visible() && !self.force_landscape_active && viewport.css_height > viewport.css_width
    }

    fn portrait_hint_rect(&self, viewport: Viewport) -> UiBox {
        let css_w = viewport.css_width.max(200.0);
        let w = 182.0_f32.min(css_w - 24.0);
        let h = 28.0_f32;
        let x = 0.5 * (css_w - w);
        let y = (self.safe_area.top + 8.0).max(6.0);
        UiBox::new(x, y, w, h)
    }

    fn cluster_metrics(&self, viewport: Viewport) -> ClusterMetrics {
        let layout = self.active_layout(viewport);
        let css_w = viewport.css_width.max(200.0);
        let css_h = viewport.css_height.max(160.0);
        let short_side = css_w.min(css_h);
        let ui_fit = (short_side / 430.0).clamp(0.72, 1.18);

        let joy_base_r = 56.0 * layout.joy_scale * ui_fit;
        let joy_max_disp = (joy_base_r * 0.62).max(20.0);
        let joy_knob_r = 24.0 * layout.joy_scale * ui_fit;

        let fire_r = 44.0 * layout.fire_scale * ui_fit;

        let safe = self.safe_area;
        let joy_home_x = (css_w * (layout.joy_x_pct / 100.0)).clamp(
            safe.left + joy_base_r + 6.0,
            (css_w - safe.right - joy_base_r - 6.0).max(safe.left + joy_base_r + 6.0),
        );
        let joy_home_y = (css_h * (layout.joy_y_pct / 100.0)).clamp(
            safe.top + joy_base_r + 6.0,
            (css_h - safe.bottom - joy_base_r - 6.0).max(safe.top + joy_base_r + 6.0),
        );
        let joy_center = self.joy_floating_origin.unwrap_or((joy_home_x, joy_home_y));

        let fire_x = (css_w * (layout.fire_x_pct / 100.0)).clamp(
            safe.left + fire_r + 6.0,
            (css_w - safe.right - fire_r - 6.0).max(safe.left + fire_r + 6.0),
        );
        let fire_y = (css_h * (layout.fire_y_pct / 100.0)).clamp(
            safe.top + fire_r + 6.0,
            (css_h - safe.bottom - fire_r - 6.0).max(safe.top + fire_r + 6.0),
        );

        ClusterMetrics {
            ui_fit,
            joy_center,
            joy_base_r,
            joy_max_disp,
            joy_knob_r,
            fire_center: (fire_x, fire_y),
            fire_r,
        }
    }

    pub fn on_pointer_down(
        &mut self,
        pointer_id: i32,
        css_x: f32,
        css_y: f32,
        is_touch: bool,
        viewport: Viewport,
        menu_open: bool,
    ) -> Option<TouchUiAction> {
        if is_touch {
            self.active_from_touch = true;
        }

        // 1. Visual touch layout editor takes exclusive priority when open (blocks driving & firing).
        if self.editor_open {
            let card_geom = EditorCardGeom::compute(viewport, self.safe_area);
            if card_geom.card_css.contains(css_x, css_y) {
                let (lx, ly) = card_geom.css_to_local(css_x, css_y);
                if let Some(btn) = hit_test_editor_btn(lx, ly) {
                    return Some(self.apply_editor_btn(btn, viewport));
                }
                return Some(TouchUiAction::Consumed);
            }

            let metrics = self.cluster_metrics(viewport);
            let dist_fire =
                (css_x - metrics.fire_center.0).hypot(css_y - metrics.fire_center.1);
            let dist_joy =
                (css_x - metrics.joy_center.0).hypot(css_y - metrics.joy_center.1);
            let cur_layout = self.active_layout(viewport);

            if dist_fire <= metrics.fire_r * 1.25 {
                self.editor_drag = Some(EditorDrag {
                    pointer_id,
                    target: DragTarget::Fire,
                    start_css: (css_x, css_y),
                    orig_pct: (cur_layout.fire_x_pct, cur_layout.fire_y_pct),
                });
            } else if dist_joy <= metrics.joy_base_r * 1.25 {
                self.editor_drag = Some(EditorDrag {
                    pointer_id,
                    target: DragTarget::Joystick,
                    start_css: (css_x, css_y),
                    orig_pct: (cur_layout.joy_x_pct, cur_layout.joy_y_pct),
                });
            }
            return Some(TouchUiAction::Consumed);
        }

        if menu_open || !self.is_visible() {
            return None;
        }

        // 2. Portrait narrow-width top hint capsule (`"⟳ 切换横屏视野更佳"`).
        if self.should_show_portrait_hint(viewport)
            && self.portrait_hint_rect(viewport).contains(css_x, css_y)
        {
            return Some(TouchUiAction::ToggleForceLandscape);
        }

        let metrics = self.cluster_metrics(viewport);

        // 3. Multi-touch independent fire button (`pending_fire_taps` up to 9 + haptic pulse).
        let dist_fire = (css_x - metrics.fire_center.0).hypot(css_y - metrics.fire_center.1);
        if dist_fire <= metrics.fire_r * 1.22 {
            if !self.fire_pointers.contains(&pointer_id) {
                self.fire_pointers.push(pointer_id);
            }
            self.pending_fire_taps = (self.pending_fire_taps + 1).min(MAX_PENDING_FIRE_TAPS);
            self.haptic_pulse = true;
            return Some(TouchUiAction::Consumed);
        }

        // 4. Analog joystick (fixed zone OR left-half floating spawn; never steals an active stick finger).
        if self.joy_pointer_id.is_none() {
            let dist_joy = (css_x - metrics.joy_center.0).hypot(css_y - metrics.joy_center.1);
            let in_fixed_zone = dist_joy <= metrics.joy_base_r * 1.28;
            let in_floating_zone = self.config.floating_joystick
                && css_x <= viewport.css_width * 0.48
                && css_y >= viewport.css_height * 0.18;

            if in_fixed_zone || in_floating_zone {
                self.active_aim = ActiveAimSource::Joystick;
                self.joy_pointer_id = Some(pointer_id);
                if !in_fixed_zone && in_floating_zone {
                    let css_w = viewport.css_width.max(200.0);
                    let css_h = viewport.css_height.max(160.0);
                    let ox = css_x.clamp(css_w * 0.09, css_w * 0.46);
                    let oy = css_y.clamp(css_h * 0.22, css_h * 0.90);
                    self.joy_floating_origin = Some((ox, oy));
                } else {
                    self.joy_floating_origin = None;
                }
                self.update_joystick_from_css(css_x, css_y, viewport);
                return Some(TouchUiAction::Consumed);
            }
        }

        None
    }

    pub fn on_pointer_move(
        &mut self,
        pointer_id: i32,
        css_x: f32,
        css_y: f32,
        is_touch: bool,
        viewport: Viewport,
    ) -> bool {
        if self.editor_open {
            if let Some(drag) = self.editor_drag {
                if drag.pointer_id == pointer_id {
                    let vw = viewport.css_width.max(1.0);
                    let vh = viewport.css_height.max(1.0);
                    let dx_pct = ((css_x - drag.start_css.0) / vw) * 100.0;
                    let dy_pct = ((css_y - drag.start_css.1) / vh) * 100.0;
                    let nx = (drag.orig_pct.0 + dx_pct).clamp(6.0, 94.0);
                    let ny = (drag.orig_pct.1 + dy_pct).clamp(10.0, 92.0);
                    let layout = self.active_layout_mut(viewport);
                    match drag.target {
                        DragTarget::Joystick => {
                            layout.joy_x_pct = nx;
                            layout.joy_y_pct = ny;
                        }
                        DragTarget::Fire => {
                            layout.fire_x_pct = nx;
                            layout.fire_y_pct = ny;
                        }
                    }
                    return true;
                }
            }

            let card_geom = EditorCardGeom::compute(viewport, self.safe_area);
            if card_geom.card_css.contains(css_x, css_y) {
                let (lx, ly) = card_geom.css_to_local(css_x, css_y);
                self.hovered_editor_btn = hit_test_editor_btn(lx, ly);
            } else {
                self.hovered_editor_btn = None;
            }
            return false;
        }

        if self.joy_pointer_id == Some(pointer_id) {
            self.update_joystick_from_css(css_x, css_y, viewport);
            return true;
        }

        if self.fire_pointers.contains(&pointer_id) {
            return true;
        }

        if !is_touch {
            self.on_keyboard_or_mouse_activity();
        }
        false
    }

    pub fn on_pointer_up(&mut self, pointer_id: i32) -> bool {
        if self
            .editor_drag
            .as_ref()
            .is_some_and(|d| d.pointer_id == pointer_id)
        {
            self.editor_drag = None;
            return true;
        }
        if self.joy_pointer_id == Some(pointer_id) {
            self.joy_pointer_id = None;
            self.joy_floating_origin = None;
            self.joy_vec = (0.0, 0.0);
            self.reverse_latched = false;
            return true;
        }
        if let Some(idx) = self.fire_pointers.iter().position(|&id| id == pointer_id) {
            self.fire_pointers.swap_remove(idx);
            return true;
        }
        false
    }

    pub fn on_pointer_cancel(&mut self, pointer_id: i32) -> bool {
        self.on_pointer_up(pointer_id)
    }

    fn update_joystick_from_css(&mut self, css_x: f32, css_y: f32, viewport: Viewport) {
        let metrics = self.cluster_metrics(viewport);
        let mut dx = css_x - metrics.joy_center.0;
        let mut dy = css_y - metrics.joy_center.1;
        let dist = dx.hypot(dy);
        let max_r = metrics.joy_max_disp.max(1.0);
        if dist > max_r {
            let scale = max_r / dist;
            dx *= scale;
            dy *= scale;
        }
        self.joy_vec = ((dx / max_r).clamp(-1.0, 1.0), (dy / max_r).clamp(-1.0, 1.0));
    }

    fn apply_editor_btn(&mut self, btn: EditorBtn, viewport: Viewport) -> TouchUiAction {
        match btn {
            EditorBtn::JoyDec => {
                let l = self.active_layout_mut(viewport);
                l.joy_scale = round_step_05(l.joy_scale - 0.05).clamp(0.60, 1.60);
            }
            EditorBtn::JoyInc => {
                let l = self.active_layout_mut(viewport);
                l.joy_scale = round_step_05(l.joy_scale + 0.05).clamp(0.60, 1.60);
            }
            EditorBtn::FireDec => {
                let l = self.active_layout_mut(viewport);
                l.fire_scale = round_step_05(l.fire_scale - 0.05).clamp(0.60, 1.60);
            }
            EditorBtn::FireInc => {
                let l = self.active_layout_mut(viewport);
                l.fire_scale = round_step_05(l.fire_scale + 0.05).clamp(0.60, 1.60);
            }
            EditorBtn::RailDec => {
                let l = self.active_layout_mut(viewport);
                l.rail_scale = round_step_05(l.rail_scale - 0.05).clamp(0.65, 1.50);
            }
            EditorBtn::RailInc => {
                let l = self.active_layout_mut(viewport);
                l.rail_scale = round_step_05(l.rail_scale + 0.05).clamp(0.65, 1.50);
            }
            EditorBtn::OpacityDec => {
                let l = self.active_layout_mut(viewport);
                l.opacity = round_step_05(l.opacity - 0.05).clamp(0.30, 1.00);
            }
            EditorBtn::OpacityInc => {
                let l = self.active_layout_mut(viewport);
                l.opacity = round_step_05(l.opacity + 0.05).clamp(0.30, 1.00);
            }
            EditorBtn::CycleMode => {
                self.config.mode = self.config.mode.cycle();
            }
            EditorBtn::ToggleFloating => {
                self.config.floating_joystick = !self.config.floating_joystick;
            }
            EditorBtn::ResetDefault => {
                let is_land = self.is_landscape_viewport(viewport);
                *self.active_layout_mut(viewport) = if is_land {
                    TouchAnchorLayout::default_landscape()
                } else {
                    TouchAnchorLayout::default_portrait()
                };
            }
            EditorBtn::SaveDone => {
                self.set_editor_open(false);
                return TouchUiAction::EditorSaved;
            }
        }
        TouchUiAction::Consumed
    }

    /// Samples one 25 Hz logical tick from the virtual joystick + 9-tap fire latch, returning
    /// [`MouseTickOutput`] so [`JoystickMode::ClassicMouse`] drives the exact human-only
    /// unlimited-angular-velocity `engine_mouse_aim` / `engine_remote_aim` channel as desktop
    /// original 4399 mouse (inner ring `0.14..0.36` -> `dist = 30 <= 60` pure instant aim;
    /// outer ring `>= 0.36` -> `dist = 120 > 60` instant aim + full-speed forward drive +
    /// instant 360° `RcMissile` compass steering).
    pub fn sample_tick(
        &mut self,
        snapshot: Option<&RenderSnapshot>,
        controlled_slot: usize,
    ) -> MouseTickOutput {
        if self.editor_open || !self.is_visible() {
            self.pending_fire_taps = 0;
            self.last_fire = false;
            self.reverse_latched = false;
            return MouseTickOutput::default();
        }

        if self.config.mode == JoystickMode::ClassicMouse {
            if let Some(snap) = snapshot {
                if snap.frozen() {
                    self.pending_fire_taps = 0;
                    self.last_fire = false;
                    self.reverse_latched = false;
                    return MouseTickOutput::default();
                }
                self.reverse_latched = false;
                let fire = if self.pending_fire_taps == 0 {
                    !self.fire_pointers.is_empty()
                } else if self.last_fire {
                    false
                } else {
                    self.pending_fire_taps -= 1;
                    true
                };
                self.last_fire = fire;

                let (jx, jy) = self.joy_vec;
                let mag = jx.hypot(jy);
                if !mag.is_finite() || mag < DEADZONE_MAG {
                    return MouseTickOutput {
                        input: TankInput {
                            fire,
                            ..TankInput::default()
                        },
                        engine_mouse_aim: None,
                        engine_remote_aim: None,
                    };
                }
                let ux = f64::from(jx / mag);
                let uy = f64::from(jy / mag);

                if let Some(rc) = snap
                    .projectiles()
                    .iter()
                    .find(|p| p.owner == controlled_slot && p.kind == ProjectileKind::RcMissile)
                {
                    let aim = Point::new(rc.position.x + ux * 120.0, rc.position.y + uy * 120.0);
                    return MouseTickOutput {
                        input: TankInput {
                            fire,
                            ..TankInput::default()
                        },
                        engine_mouse_aim: None,
                        engine_remote_aim: Some(aim),
                    };
                }

                let Some(tank) = snap
                    .tanks()
                    .iter()
                    .find(|t| t.id == controlled_slot && t.alive)
                else {
                    return MouseTickOutput::default();
                };
                let dist = if mag < INNER_PRECISION_MAX_MAG {
                    30.0
                } else {
                    120.0
                };
                let aim = Point::new(
                    tank.pose.position.x + ux * dist,
                    tank.pose.position.y + uy * dist,
                );
                return MouseTickOutput {
                    input: TankInput {
                        fire,
                        ..TankInput::default()
                    },
                    engine_mouse_aim: Some(aim),
                    engine_remote_aim: Some(aim),
                };
            }
        }

        MouseTickOutput {
            input: self.sample_tick_input(snapshot, controlled_slot),
            engine_mouse_aim: None,
            engine_remote_aim: None,
        }
    }

    /// Computes live display-rate (60/120 Hz) instant heading for human `slot` when
    /// [`JoystickMode::ClassicMouse`] is actively pushed outside the deadzone.
    pub fn live_classic_aim_deg(
        &self,
        slot: usize,
        snapshot: &RenderSnapshot,
        menu_open: bool,
        use_smooth_collision: bool,
    ) -> Option<f64> {
        if menu_open
            || self.editor_open
            || !self.is_visible()
            || self.config.mode != JoystickMode::ClassicMouse
            || snapshot.frozen()
        {
            return None;
        }
        let tank = snapshot
            .tanks()
            .iter()
            .find(|t| t.id == slot && t.alive && !t.control_locked)?;
        let (jx, jy) = self.joy_vec;
        let mag = jx.hypot(jy);
        if !mag.is_finite() || mag < DEADZONE_MAG {
            return None;
        }
        if !use_smooth_collision {
            return Some(tank.pose.angle_deg.rem_euclid(360.0));
        }
        Some((f64::from(jy).atan2(f64::from(jx)).to_degrees() + 90.0).rem_euclid(360.0))
    }

    /// Samples one 25 Hz logical tick of legal 5-bit `TankInput` from the virtual joystick
    /// and multi-touch 9-tap fire latch. Returns empty input while `editor_open == true`.
    pub fn sample_tick_input(
        &mut self,
        snapshot: Option<&RenderSnapshot>,
        controlled_slot: usize,
    ) -> TankInput {
        if self.editor_open || !self.is_visible() {
            self.pending_fire_taps = 0;
            self.last_fire = false;
            self.reverse_latched = false;
            return TankInput::default();
        }

        let (tank_deg, rc_deg) = extract_controlled_angles(snapshot, controlled_slot);
        let mut out =
            self.translate_joystick_for_angle(self.joy_vec.0, self.joy_vec.1, tank_deg, rc_deg);

        let fire = if self.pending_fire_taps == 0 {
            !self.fire_pointers.is_empty()
        } else if self.last_fire {
            // Insert 1 released tick between rapid taps so `tank_core`'s trigger latch unlocks every shot.
            false
        } else {
            self.pending_fire_taps -= 1;
            true
        };
        self.last_fire = fire;
        out.fire = fire;
        out
    }

    /// Translates normalized joystick displacement `(joy_x, joy_y)` (`+X` right, `+Y` down)
    /// into a legal 4-bit movement `TankInput` according to `self.config.mode` and hysteresis:
    /// - `< 0.14`: deadzone (no movement, clears reverse latch)
    /// - `0.14..0.36`: inner precision ring (pure in-place rotation, zero forward/backward creep)
    /// - `>= 0.36`:
    ///   - Active `RcMissile`: continuous forward + left/right yaw steering (`5°` deadzone)
    ///   - `Smart`: `<= 55°` forward + steer; `55°..118°` sharp in-place pivot;
    ///     `>= 118°` (exit `<= 96°` hysteresis) smooth tail-aligned reverse
    ///   - `Heading`: always steers nose toward stick, drives forward within `<= 55°`, never reverses.
    pub fn translate_joystick_for_angle(
        &mut self,
        joy_x: f32,
        joy_y: f32,
        tank_angle_deg: Option<f64>,
        rc_missile_angle_deg: Option<f64>,
    ) -> TankInput {
        let mag = joy_x.hypot(joy_y);
        if !mag.is_finite() || mag < DEADZONE_MAG {
            self.reverse_latched = false;
            return TankInput::default();
        }

        // 4399 angle convention: 0° = Up (-Y), 90° = Right (+X), 180° = Down (+Y), 270° = Left (-X).
        let desired_deg = (f64::from(joy_x).atan2(f64::from(-joy_y)).to_degrees() + 360.0)
            .rem_euclid(360.0);

        // 1. Remote-controlled missile yaw guidance takes precedence whenever owned RC missile is airborne.
        if let Some(rc_deg) = rc_missile_angle_deg {
            self.reverse_latched = false;
            let delta = normalize_signed_180(desired_deg - rc_deg);
            return TankInput {
                forward: true,
                backward: false,
                left: delta < -STEER_DEADZONE_DEG,
                right: delta > STEER_DEADZONE_DEG,
                fire: false,
            };
        }

        // Fallback 4-way D-pad mapping when tank orientation is unavailable.
        let Some(cur_deg) = tank_angle_deg else {
            self.reverse_latched = false;
            return TankInput {
                forward: joy_y < -0.22,
                backward: joy_y > 0.22,
                left: joy_x < -0.25,
                right: joy_x > 0.25,
                fire: false,
            };
        };

        let delta = normalize_signed_180(desired_deg - cur_deg);
        let abs_delta = delta.abs();

        // 2. Inner precision aim ring (`0.14 <= mag < 0.36`): pure in-place rotation, zero wall creep.
        if mag < INNER_PRECISION_MAX_MAG {
            self.reverse_latched = false;
            return TankInput {
                forward: false,
                backward: false,
                left: delta < -STEER_DEADZONE_DEG,
                right: delta > STEER_DEADZONE_DEG,
                fire: false,
            };
        }

        // 3. `Heading` nose-following mode: never reverses.
        if self.config.mode == JoystickMode::Heading {
            self.reverse_latched = false;
            return TankInput {
                forward: abs_delta <= FORWARD_CONE_DEG,
                backward: false,
                left: delta < -STEER_DEADZONE_DEG,
                right: delta > STEER_DEADZONE_DEG,
                fire: false,
            };
        }

        // 4. `Smart` agile bi-directional mode with `118°` enter / `96°` exit reverse hysteresis.
        if !self.reverse_latched && abs_delta >= REVERSE_ENTER_DEG {
            self.reverse_latched = true;
        } else if self.reverse_latched && abs_delta <= REVERSE_EXIT_DEG {
            self.reverse_latched = false;
        }

        if !self.reverse_latched {
            TankInput {
                forward: abs_delta <= FORWARD_CONE_DEG,
                backward: false,
                left: delta < -STEER_DEADZONE_DEG,
                right: delta > STEER_DEADZONE_DEG,
                fire: false,
            }
        } else {
            let rev_deg = (desired_deg + 180.0).rem_euclid(360.0);
            let rev_delta = normalize_signed_180(rev_deg - cur_deg);
            TankInput {
                forward: false,
                backward: rev_delta.abs() <= REVERSE_DRIVE_CONE_DEG,
                left: rev_delta < -STEER_DEADZONE_DEG,
                right: rev_delta > STEER_DEADZONE_DEG,
                fire: false,
            }
        }
    }

    // --- Pure-Rust Canvas 2D Touch Overlay & Visual Layout Editor Rendering ---

    pub fn draw(&self, painter: &mut dyn Painter, viewport: Viewport, menu_open: bool) {
        if !self.editor_open && (menu_open || !self.is_visible()) {
            return;
        }

        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));

        if !self.editor_open && self.should_show_portrait_hint(viewport) {
            self.draw_portrait_hint_pill(painter, viewport);
        }

        let layout = self.active_layout(viewport);
        let metrics = self.cluster_metrics(viewport);
        let alpha = if self.editor_open {
            1.0
        } else {
            layout.opacity.clamp(0.30, 1.00)
        };

        self.draw_joystick_cluster(painter, &metrics, alpha);
        self.draw_fire_cluster(painter, &metrics, alpha);

        if self.editor_open {
            self.draw_editor_toolbar(painter, viewport);
        }

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_portrait_hint_pill(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let rect = self.portrait_hint_rect(viewport);
        painter.fill_rounded_rect(
            rect.x,
            rect.y + 1.5,
            rect.w,
            rect.h,
            14.0,
            Rgba::rgba(0x0F172A, 28),
        );
        painter.fill_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            14.0,
            Rgba::rgba(COL_CARD_BG, 244),
        );
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            14.0,
            Rgba::rgb(COL_BLUE_ACTION),
            StrokeStyle::solid(1.3),
        );
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            "⟳ 切换横屏视野更佳",
            cx,
            cy,
            rect.w - 16.0,
            TextStyle {
                size_px: 12.0,
                weight_bold: true,
                color: Rgba::rgb(COL_BLUE_ACTION),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    fn draw_joystick_cluster(
        &self,
        painter: &mut dyn Painter,
        m: &ClusterMetrics,
        opacity: f32,
    ) {
        let (cx, cy) = m.joy_center;
        let base_r = m.joy_base_r;
        let active = self.joy_pointer_id.is_some();

        // Outer translucent light-4399 pad disc
        painter.fill_circle(
            cx,
            cy + 2.0,
            base_r,
            Rgba::rgba(0x0F172A, 22).scale_alpha(opacity),
        );
        painter.fill_circle(
            cx,
            cy,
            base_r,
            Rgba::rgba(COL_CARD_BG, if active { 210 } else { 172 }).scale_alpha(opacity),
        );
        let ring_col = if self.editor_open {
            COL_BLUE_ACTION
        } else if self.reverse_latched {
            COL_ORANGE_REV
        } else if active {
            COL_INK_DARK
        } else {
            COL_BORDER
        };
        painter.stroke_circle(
            cx,
            cy,
            base_r,
            Rgba::rgba(ring_col, 225).scale_alpha(opacity),
            StrokeStyle::solid(if self.editor_open || active { 2.2 } else { 1.5 }),
        );

        // Inner precision pure-rotation boundary ring (`0.36 * max_disp`)
        let inner_r = (m.joy_max_disp * INNER_PRECISION_MAX_MAG).max(10.0);
        painter.stroke_circle(
            cx,
            cy,
            inner_r,
            Rgba::rgba(COL_BORDER, 145).scale_alpha(opacity),
            StrokeStyle::solid(1.0),
        );

        // Subtle cardinal ticks
        let tick_in = base_r * 0.78;
        let tick_out = base_r * 0.90;
        let tick_col = Rgba::rgba(COL_TEXT_SUB, 110).scale_alpha(opacity);
        let tick_st = StrokeStyle::round(1.3);
        painter.stroke_line(cx, cy - tick_out, cx, cy - tick_in, tick_col, tick_st);
        painter.stroke_line(cx, cy + tick_in, cx, cy + tick_out, tick_col, tick_st);
        painter.stroke_line(cx - tick_out, cy, cx - tick_in, cy, tick_col, tick_st);
        painter.stroke_line(cx + tick_in, cy, cx + tick_out, cy, tick_col, tick_st);

        // Displaced thumb knob
        let kx = cx + self.joy_vec.0 * m.joy_max_disp;
        let ky = cy + self.joy_vec.1 * m.joy_max_disp;
        let knob_rgb = if self.reverse_latched {
            COL_ORANGE_REV
        } else if active {
            COL_INK_DARK
        } else {
            0x334155
        };
        painter.fill_circle(
            kx,
            ky + 1.5,
            m.joy_knob_r,
            Rgba::rgba(0x0F172A, 42).scale_alpha(opacity),
        );
        painter.fill_circle(
            kx,
            ky,
            m.joy_knob_r,
            Rgba::rgba(knob_rgb, 236).scale_alpha(opacity),
        );
        painter.stroke_circle(
            kx,
            ky,
            m.joy_knob_r,
            Rgba::rgba(COL_CARD_BG, 235).scale_alpha(opacity),
            StrokeStyle::solid(1.8),
        );

        if self.editor_open {
            draw_fitted_text(
                painter,
                "拖拽摇杆",
                cx,
                cy + base_r + 13.0 * m.ui_fit,
                base_r * 2.2,
                TextStyle {
                    size_px: 11.5 * m.ui_fit,
                    weight_bold: true,
                    color: Rgba::rgb(COL_BLUE_ACTION),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }
    }

    fn draw_fire_cluster(
        &self,
        painter: &mut dyn Painter,
        m: &ClusterMetrics,
        opacity: f32,
    ) {
        let (fx, fy) = m.fire_center;
        let r = m.fire_r;
        let pressed = !self.fire_pointers.is_empty();

        if pressed {
            painter.stroke_circle(
                fx,
                fy,
                r + 5.0 * m.ui_fit,
                Rgba::rgba(COL_RED_4399, 130).scale_alpha(opacity),
                StrokeStyle::solid(2.4),
            );
        }

        painter.fill_circle(
            fx,
            fy + 2.2,
            r,
            Rgba::rgba(0x0F172A, 40).scale_alpha(opacity),
        );
        painter.fill_circle(
            fx,
            fy,
            r,
            Rgba::rgba(
                if pressed { COL_RED_ACTIVE } else { COL_RED_4399 },
                if pressed { 248 } else { 224 },
            )
            .scale_alpha(opacity),
        );
        painter.stroke_circle(
            fx,
            fy,
            r,
            Rgba::rgba(
                if self.editor_open {
                    COL_BLUE_ACTION
                } else {
                    COL_CARD_BG
                },
                240,
            )
            .scale_alpha(opacity),
            StrokeStyle::solid(if self.editor_open { 2.6 } else { 2.0 }),
        );

        // Crisp inner reticle ring + "开火" label
        painter.stroke_circle(
            fx,
            fy,
            r * 0.68,
            Rgba::rgba(COL_CARD_BG, 110).scale_alpha(opacity),
            StrokeStyle::solid(1.2),
        );
        draw_fitted_text(
            painter,
            "开火",
            fx,
            fy,
            r * 1.35,
            TextStyle {
                size_px: (15.5 * (r / 44.0)).clamp(11.0, 24.0),
                weight_bold: true,
                color: Rgba::WHITE.scale_alpha(opacity),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        if self.editor_open {
            draw_fitted_text(
                painter,
                "拖拽开火",
                fx,
                fy + r + 13.0 * m.ui_fit,
                r * 2.4,
                TextStyle {
                    size_px: 11.5 * m.ui_fit,
                    weight_bold: true,
                    color: Rgba::rgb(COL_BLUE_ACTION),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }
    }

    fn draw_editor_toolbar(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let geom = EditorCardGeom::compute(viewport, self.safe_area);
        painter.set_transform(geom.local_to_backing(viewport.dpr));

        painter.fill_rounded_rect(
            0.0,
            4.0,
            EDITOR_LOGICAL_W,
            EDITOR_LOGICAL_H,
            12.0,
            Rgba::rgba(0x0F172A, 42),
        );
        painter.fill_rounded_rect(
            0.0,
            0.0,
            EDITOR_LOGICAL_W,
            EDITOR_LOGICAL_H,
            12.0,
            Rgba::rgba(COL_CARD_BG, 250),
        );

        painter.save();
        painter.clip_rect(0.0, 0.0, EDITOR_LOGICAL_W, 34.0);
        painter.fill_rounded_rect(
            0.0,
            0.0,
            EDITOR_LOGICAL_W,
            46.0,
            12.0,
            Rgba::rgb(COL_HEADER_BG),
        );
        painter.restore();
        painter.stroke_rounded_rect(
            0.0,
            0.0,
            EDITOR_LOGICAL_W,
            EDITOR_LOGICAL_H,
            12.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.3),
        );

        let orient_badge = if self.is_landscape_viewport(viewport) {
            "横屏独立布局"
        } else {
            "竖屏独立布局"
        };
        painter.fill_rounded_rect(12.0, 7.0, 84.0, 20.0, 5.0, Rgba::rgb(COL_BLUE_TINT));
        draw_fitted_text(
            painter,
            orient_badge,
            54.0,
            17.0,
            76.0,
            TextStyle {
                size_px: 10.5,
                weight_bold: true,
                color: Rgba::rgb(COL_BLUE_ACTION),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "触屏键位编辑 · 直接按住下方摇杆或开火键可自由拖拽",
            106.0,
            17.0,
            420.0,
            TextStyle {
                size_px: 11.8,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        let layout = self.active_layout(viewport);
        let steppers: [(&str, f32, EditorBtn, EditorBtn, usize); 4] = [
            ("摇杆大小", layout.joy_scale, EditorBtn::JoyDec, EditorBtn::JoyInc, 0),
            ("开火大小", layout.fire_scale, EditorBtn::FireDec, EditorBtn::FireInc, 1),
            ("侧栏大小", layout.rail_scale, EditorBtn::RailDec, EditorBtn::RailInc, 2),
            ("透明度", layout.opacity, EditorBtn::OpacityDec, EditorBtn::OpacityInc, 3),
        ];

        for (label, val, dec_b, inc_b, idx) in steppers {
            let cell = editor_stepper_cell_rect(idx);
            painter.fill_rounded_rect(cell.x, cell.y, cell.w, cell.h, 7.0, Rgba::rgb(COL_SUB_BG));
            painter.stroke_rounded_rect(
                cell.x,
                cell.y,
                cell.w,
                cell.h,
                7.0,
                Rgba::rgb(0xE2E8F0),
                StrokeStyle::solid(1.0),
            );
            let pct_text = format!("{label} {}%", (val * 100.0).round() as i32);
            draw_fitted_text(
                painter,
                &pct_text,
                cell.x + 10.0,
                cell.y + cell.h * 0.5,
                142.0,
                TextStyle {
                    size_px: 11.6,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );

            let (dec_r, inc_r) = editor_stepper_btn_rects(idx);
            self.draw_editor_btn(painter, dec_r, "−", dec_b, false, false);
            self.draw_editor_btn(painter, inc_r, "+", inc_b, false, false);
        }

        // Bottom Action Row (`y = 128, h = 30`)
        let floating_label = if self.config.floating_joystick {
            "悬浮摇杆:开"
        } else {
            "悬浮摇杆:关"
        };
        self.draw_editor_btn(
            painter,
            EDITOR_BTN_MODE,
            self.config.mode.short_label(),
            EditorBtn::CycleMode,
            self.config.mode == JoystickMode::Smart,
            false,
        );
        self.draw_editor_btn(
            painter,
            EDITOR_BTN_FLOATING,
            floating_label,
            EditorBtn::ToggleFloating,
            self.config.floating_joystick,
            false,
        );
        self.draw_editor_btn(
            painter,
            EDITOR_BTN_RESET,
            "重置默认",
            EditorBtn::ResetDefault,
            false,
            false,
        );
        self.draw_editor_btn(
            painter,
            EDITOR_BTN_SAVE,
            "完成保存",
            EditorBtn::SaveDone,
            false,
            true,
        );

        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
    }

    fn draw_editor_btn(
        &self,
        painter: &mut dyn Painter,
        rect: UiBox,
        label: &str,
        btn: EditorBtn,
        active_tint: bool,
        primary_red: bool,
    ) {
        let hov = self.hovered_editor_btn == Some(btn);
        let (bg, fg, border_opt) = if primary_red {
            (
                if hov { COL_RED_ACTIVE } else { COL_RED_4399 },
                COL_CARD_BG,
                None,
            )
        } else if active_tint {
            (
                if hov { 0xFFE4E6 } else { COL_RED_TINT },
                COL_RED_4399,
                Some(COL_RED_4399),
            )
        } else {
            (
                if hov { COL_HEADER_BG } else { COL_CARD_BG },
                COL_TEXT_MAIN,
                Some(if hov { 0x94A3B8 } else { COL_BORDER }),
            )
        };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.5, Rgba::rgb(bg));
        if let Some(border) = border_opt {
            painter.stroke_rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                6.5,
                Rgba::rgb(border),
                StrokeStyle::solid(1.0),
            );
        }
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            label,
            cx,
            cy,
            rect.w - 8.0,
            TextStyle {
                size_px: 11.8,
                weight_bold: true,
                color: Rgba::rgb(fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

// --- Editor Logical Geometry (`540 x 168`) ---

const EDITOR_BTN_MODE: UiBox = UiBox::new(12.0, 128.0, 124.0, 30.0);
const EDITOR_BTN_FLOATING: UiBox = UiBox::new(144.0, 128.0, 132.0, 30.0);
const EDITOR_BTN_RESET: UiBox = UiBox::new(284.0, 128.0, 112.0, 30.0);
const EDITOR_BTN_SAVE: UiBox = UiBox::new(404.0, 128.0, 124.0, 30.0);

fn editor_stepper_cell_rect(index: usize) -> UiBox {
    let col = index % 2;
    let row = index / 2;
    let x = 12.0 + (col as f32) * 262.0;
    let y = 42.0 + (row as f32) * 40.0;
    UiBox::new(x, y, 254.0, 34.0)
}

fn editor_stepper_btn_rects(index: usize) -> (UiBox, UiBox) {
    let c = editor_stepper_cell_rect(index);
    let dec = UiBox::new(c.x + c.w - 78.0, c.y + 4.0, 34.0, 26.0);
    let inc = UiBox::new(c.x + c.w - 39.0, c.y + 4.0, 34.0, 26.0);
    (dec, inc)
}

fn hit_test_editor_btn(lx: f32, ly: f32) -> Option<EditorBtn> {
    let pairs = [
        (0, EditorBtn::JoyDec, EditorBtn::JoyInc),
        (1, EditorBtn::FireDec, EditorBtn::FireInc),
        (2, EditorBtn::RailDec, EditorBtn::RailInc),
        (3, EditorBtn::OpacityDec, EditorBtn::OpacityInc),
    ];
    for (idx, dec_b, inc_b) in pairs {
        let (dec_r, inc_r) = editor_stepper_btn_rects(idx);
        if dec_r.contains(lx, ly) {
            return Some(dec_b);
        }
        if inc_r.contains(lx, ly) {
            return Some(inc_b);
        }
    }
    if EDITOR_BTN_MODE.contains(lx, ly) {
        Some(EditorBtn::CycleMode)
    } else if EDITOR_BTN_FLOATING.contains(lx, ly) {
        Some(EditorBtn::ToggleFloating)
    } else if EDITOR_BTN_RESET.contains(lx, ly) {
        Some(EditorBtn::ResetDefault)
    } else if EDITOR_BTN_SAVE.contains(lx, ly) {
        Some(EditorBtn::SaveDone)
    } else {
        None
    }
}

fn extract_controlled_angles(
    snapshot: Option<&RenderSnapshot>,
    controlled_slot: usize,
) -> (Option<f64>, Option<f64>) {
    let Some(snap) = snapshot else {
        return (None, None);
    };
    let rc_deg = snap
        .projectiles()
        .iter()
        .find(|p| p.owner == controlled_slot && p.kind == ProjectileKind::RcMissile)
        .map(|p| p.angle_deg);
    let tank_deg = snap
        .tanks()
        .iter()
        .find(|t| t.id == controlled_slot && t.alive)
        .map(|t| t.pose.angle_deg);
    (tank_deg, rc_deg)
}

#[inline]
fn normalize_signed_180(deg: f64) -> f64 {
    let mut r = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if r <= -180.0 {
        r += 360.0;
    }
    r
}

#[inline]
fn clamp_finite(val: f32, default: f32, lo: f32, hi: f32) -> f32 {
    if val.is_finite() {
        val.clamp(lo, hi)
    } else {
        default.clamp(lo, hi)
    }
}

#[inline]
fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

#[inline]
fn round_step_05(v: f32) -> f32 {
    (v * 20.0).round() / 20.0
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

// --- Zero-Dependency Handwritten JSON Deserializer for `TouchConfig` ---

struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Option<()> {
        self.skip_ws();
        if self.peek() == Some(expected) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        self.expect_byte(b'"')?;
        let mut raw = Vec::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(raw).ok(),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' => raw.push(esc),
                        b'n' => raw.push(b'\n'),
                        b'r' => raw.push(b'\r'),
                        b't' => raw.push(b'\t'),
                        _ => return None,
                    }
                }
                other => raw.push(other),
            }
        }
        None
    }

    fn parse_bool(&mut self) -> Option<bool> {
        self.skip_ws();
        let rem = &self.bytes[self.pos..];
        if rem.starts_with(b"true") {
            self.pos += 4;
            Some(true)
        } else if rem.starts_with(b"false") {
            self.pos += 5;
            Some(false)
        } else {
            None
        }
    }

    fn parse_f32(&mut self) -> Option<f32> {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let parsed = slice.parse::<f32>().ok()?;
        parsed.is_finite().then_some(parsed)
    }

    fn skip_value(&mut self, depth: u8) -> Option<()> {
        if depth > 16 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => {
                let _ = self.parse_string()?;
                Some(())
            }
            b't' | b'f' => {
                let _ = self.parse_bool()?;
                Some(())
            }
            b'n' => {
                if self.bytes[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect_byte(b':')?;
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            _ => {
                let _ = self.parse_f32()?;
                Some(())
            }
        }
    }

    fn parse_anchor_layout(&mut self, mut layout: TouchAnchorLayout) -> Option<TouchAnchorLayout> {
        self.expect_byte(b'{')?;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(layout.clamped());
        }
        loop {
            let key = self.parse_string()?;
            self.expect_byte(b':')?;
            match key.as_str() {
                "joy_x_pct" => layout.joy_x_pct = self.parse_f32()?,
                "joy_y_pct" => layout.joy_y_pct = self.parse_f32()?,
                "fire_x_pct" => layout.fire_x_pct = self.parse_f32()?,
                "fire_y_pct" => layout.fire_y_pct = self.parse_f32()?,
                "joy_scale" => layout.joy_scale = self.parse_f32()?,
                "fire_scale" => layout.fire_scale = self.parse_f32()?,
                "rail_scale" => layout.rail_scale = self.parse_f32()?,
                "opacity" => layout.opacity = self.parse_f32()?,
                _ => self.skip_value(1)?,
            }
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(layout.clamped());
                }
                _ => return None,
            }
        }
    }

    fn parse_touch_config(&mut self) -> Option<TouchConfig> {
        let mut cfg = TouchConfig::default();
        self.expect_byte(b'{')?;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(cfg);
        }
        loop {
            let key = self.parse_string()?;
            self.expect_byte(b':')?;
            match key.as_str() {
                "mode" => {
                    let s = self.parse_string()?;
                    cfg.mode = JoystickMode::from_id(&s)?;
                }
                "floating_joystick" => cfg.floating_joystick = self.parse_bool()?,
                "landscape" => {
                    cfg.landscape =
                        self.parse_anchor_layout(TouchAnchorLayout::default_landscape())?;
                }
                "portrait" => {
                    cfg.portrait =
                        self.parse_anchor_layout(TouchAnchorLayout::default_portrait())?;
                }
                _ => self.skip_value(0)?,
            }
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(cfg.clamped());
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_at_deg_4399(deg: f64, mag: f32) -> (f32, f32) {
        // 4399 convention: 0° = (0, -1), 90° = (+1, 0), 180° = (0, +1), 270° = (-1, 0)
        let rad = deg.to_radians();
        ((rad.sin() as f32) * mag, (-rad.cos() as f32) * mag)
    }

    #[test]
    fn inner_precision_ring_rotates_cleanly_without_forward_or_reverse_creep() {
        let mut touch = TouchController::default();

        // Deadzone (< 0.14) -> zero movement
        let (dx0, dy0) = vec_at_deg_4399(90.0, 0.10);
        assert_eq!(
            touch.translate_joystick_for_angle(dx0, dy0, Some(0.0), None),
            TankInput::default()
        );

        // Inner precision ring (0.14 <= mag < 0.36) at +45° and -140° -> pure rotation, never creeps!
        let (dx1, dy1) = vec_at_deg_4399(45.0, 0.25);
        let in1 = touch.translate_joystick_for_angle(dx1, dy1, Some(0.0), None);
        assert!(in1.right && !in1.left && !in1.forward && !in1.backward);

        let (dx2, dy2) = vec_at_deg_4399(220.0, 0.30);
        let in2 = touch.translate_joystick_for_angle(dx2, dy2, Some(0.0), None);
        assert!(in2.left && !in2.right && !in2.forward && !in2.backward);
        assert!(!touch.reverse_latched());
    }

    #[test]
    fn smart_outer_ring_drives_forward_pivots_and_reverses_with_hysteresis() {
        let mut touch = TouchController::default();
        touch.config_mut().mode = JoystickMode::Smart;

        // 1. Tank facing 0° (Up), push stick to 30° (within 55° cone) -> forward + right steer.
        let (fx, fy) = vec_at_deg_4399(30.0, 0.90);
        let fwd = touch.translate_joystick_for_angle(fx, fy, Some(0.0), None);
        assert!(fwd.forward && fwd.right && !fwd.backward && !fwd.left);
        assert!(!touch.reverse_latched());

        // 2. Push stick to 85° (55°..118°) -> sharp in-place pivot right, zero forward wall-slam!
        let (px, py) = vec_at_deg_4399(85.0, 0.90);
        let pivot = touch.translate_joystick_for_angle(px, py, Some(0.0), None);
        assert!(pivot.right && !pivot.forward && !pivot.backward);
        assert!(!touch.reverse_latched());

        // 3. Pull stick behind tank to 150° (>= 118°) -> enters smooth reverse (`reverse_latched = true`)!
        // Tail is at 180°, desired is 150° (30° diff <= 58° cone), nose needs to steer toward 330° (-30° -> left).
        let (rx, ry) = vec_at_deg_4399(150.0, 0.95);
        let rev = touch.translate_joystick_for_angle(rx, ry, Some(0.0), None);
        assert!(touch.reverse_latched());
        assert!(rev.backward && rev.left && !rev.forward && !rev.right);

        // 4. Hysteresis band (`96° < 108° < 118°`): stays latched in reverse without flapping!
        let (hx, hy) = vec_at_deg_4399(108.0, 0.95);
        let _ = touch.translate_joystick_for_angle(hx, hy, Some(0.0), None);
        assert!(touch.reverse_latched());

        // 5. Sweep back to `90°` (`<= 96°`) -> cleanly exits reverse latch!
        let (ex, ey) = vec_at_deg_4399(90.0, 0.95);
        let exited = touch.translate_joystick_for_angle(ex, ey, Some(0.0), None);
        assert!(!touch.reverse_latched());
        assert!(!exited.backward && exited.right);

        // 6. `Heading` mode never enters reverse even at 175°, and active RC missile overrides to yaw steering.
        touch.config_mut().mode = JoystickMode::Heading;
        let (bx, by) = vec_at_deg_4399(175.0, 1.0);
        let h_in = touch.translate_joystick_for_angle(bx, by, Some(0.0), None);
        assert!(!h_in.backward && !h_in.forward && h_in.right);

        let rc_in = touch.translate_joystick_for_angle(bx, by, Some(0.0), Some(200.0));
        assert!(rc_in.forward && rc_in.left && !rc_in.right);
    }

    #[test]
    fn multitouch_simultaneous_stick_and_rapid_fire_taps_never_drop_shots() {
        let vp = Viewport::compute(844.0, 390.0, 2.0, 2.0);
        let mut touch = TouchController::default();

        // Finger 1 (`pointer_id = 11`) presses and drags joystick upward on left half.
        let joy_home_x = 844.0 * 0.14;
        let joy_home_y = 390.0 * 0.73;
        assert_eq!(
            touch.on_pointer_down(11, joy_home_x, joy_home_y, true, vp, false),
            Some(TouchUiAction::Consumed)
        );
        assert!(touch.is_visible());
        assert!(touch.on_pointer_move(11, joy_home_x, joy_home_y - 70.0, true, vp));

        // Simultaneously, Finger 2 (`pointer_id = 22`) rapidly taps the fire button 3 times before a tick runs!
        let fire_x = 844.0 * 0.855;
        let fire_y = 390.0 * 0.66;
        for _ in 0..3 {
            assert_eq!(
                touch.on_pointer_down(22, fire_x, fire_y, true, vp, false),
                Some(TouchUiAction::Consumed)
            );
            assert!(touch.take_haptic_pulse());
            assert!(touch.on_pointer_up(22));
        }

        //Joystick finger 11 is still unaffected and pushing straight up (`0°`):
        // Over 6 ticks, all 3 queued fire taps must emit `true, false, true, false, true, false`
        // while `forward` stays continuously `true`!
        let mut fire_edges = Vec::new();
        for _ in 0..6 {
            let inp = touch.sample_tick_input(None, 0);
            assert!(inp.forward, "joystick finger must never lose focus during rapid fire taps");
            fire_edges.push(inp.fire);
        }
        assert_eq!(fire_edges, vec![true, false, true, false, true, false]);

        assert!(touch.on_pointer_up(11));
        assert_eq!(touch.joy_vector(), (0.0, 0.0));
    }

    #[test]
    fn soft_landscape_90deg_inverse_mapping_and_portrait_hint_action() {
        // Physical portrait phone: `390 x 844` with `force_landscape_90deg = true` -> logical `844 x 390`
        let (cx, cy, aw, ah) = map_client_to_app_css(195.0, 422.0, 390.0, 844.0, true);
        assert_eq!((aw, ah), (844.0, 390.0));
        assert!((cx - 422.0).abs() < 1e-4 && (cy - 195.0).abs() < 1e-4);

        // Top-right physical corner `(390, 0)` maps to logical top-left `(0, 0)`
        let (tl_x, tl_y, _, _) = map_client_to_app_css(390.0, 0.0, 390.0, 844.0, true);
        assert!(tl_x.abs() < 1e-4 && tl_y.abs() < 1e-4);

        // Bottom-left physical corner `(0, 844)` maps to logical bottom-right `(844, 390)`
        let (br_x, br_y, _, _) = map_client_to_app_css(0.0, 844.0, 390.0, 844.0, true);
        assert!((br_x - 844.0).abs() < 1e-4 && (br_y - 390.0).abs() < 1e-4);

        // When native landscape (`844 x 390`), `force_landscape_90deg` is a pass-through identity.
        let (nx, ny, nw, nh) = map_client_to_app_css(120.0, 80.0, 844.0, 390.0, true);
        assert_eq!((nx, ny, nw, nh), (120.0, 80.0, 844.0, 390.0));

        // Tapping the top portrait hint capsule returns `TouchUiAction::ToggleForceLandscape`.
        let portrait_vp = Viewport::compute(390.0, 844.0, 2.0, 2.0);
        let mut touch = TouchController::default();
        let hint = touch.portrait_hint_rect(portrait_vp);
        let (hx, hy) = hint.center();
        assert_eq!(
            touch.on_pointer_down(1, hx, hy, true, portrait_vp, false),
            Some(TouchUiAction::ToggleForceLandscape)
        );
    }

    #[test]
    fn touch_config_json_roundtrip_is_lossless_and_clamps_out_of_bounds_values() {
        let custom = TouchConfig {
            mode: JoystickMode::Heading,
            floating_joystick: false,
            landscape: TouchAnchorLayout {
                joy_x_pct: 16.375,
                joy_y_pct: 71.25,
                fire_x_pct: 84.5,
                fire_y_pct: 74.125,
                joy_scale: 1.25,
                fire_scale: 1.35,
                rail_scale: 1.15,
                opacity: 0.75,
            },
            portrait: TouchAnchorLayout {
                joy_x_pct: 22.5,
                joy_y_pct: 81.75,
                fire_x_pct: 78.25,
                fire_y_pct: 80.5,
                joy_scale: 0.95,
                fire_scale: 1.10,
                rail_scale: 0.85,
                opacity: 0.90,
            },
        };

        let json = custom.to_json_string();
        let decoded = TouchConfig::from_json_str(&json).expect("valid TouchConfig JSON");
        assert_eq!(decoded, custom);

        // Verify strict clamping of out-of-range scales/opacity and resilience to unknown extra fields.
        let wild_json = r#"{
            "mode": "smart",
            "floating_joystick": true,
            "extra_future_field": [1, 2, {"ok": true}],
            "landscape": {
                "joy_x_pct": -50.0,
                "joy_y_pct": 999.0,
                "joy_scale": 0.10,
                "fire_scale": 9.90,
                "rail_scale": 3.20,
                "opacity": 0.02
            }
        }"#;
        let clamped = TouchConfig::from_json_str(wild_json).expect("clamped TouchConfig JSON");
        assert_eq!(clamped.landscape.joy_x_pct, 6.0);
        assert_eq!(clamped.landscape.joy_y_pct, 92.0);
        assert_eq!(clamped.landscape.joy_scale, 0.60);
        assert_eq!(clamped.landscape.fire_scale, 1.60);
        assert_eq!(clamped.landscape.rail_scale, 1.50);
        assert_eq!(clamped.landscape.opacity, 0.30);
    }

    #[test]
    fn keyboard_or_mouse_activity_auto_hides_unpinned_touch_overlay() {
        let vp = Viewport::compute(844.0, 390.0, 2.0, 2.0);
        let mut touch = TouchController::default();
        assert!(!touch.is_visible());

        // Touch event activates visibility automatically.
        let _ = touch.on_pointer_down(1, 118.0, 285.0, true, vp, false);
        assert!(touch.is_visible());

        // A held joystick has exclusive physical priority even on hybrid devices.
        touch.on_keyboard_or_mouse_activity();
        assert!(touch.is_visible());
        assert!(!touch.desktop_aim_allowed());
        assert!(touch.on_pointer_up(1));
        // Once released, keyboard may hide the overlay but cannot revive stale aim.
        touch.on_keyboard_or_mouse_activity();
        assert!(!touch.is_visible());
        assert_eq!(touch.joy_vector(), (0.0, 0.0));

        assert!(!touch.desktop_aim_allowed());
        touch.on_physical_mouse_activity();
        assert!(touch.desktop_aim_allowed());

        // When pinned visible or in layout editor mode, keyboard activity does NOT hide it.
        touch.set_pinned_visible(true);
        touch.on_keyboard_or_mouse_activity();
        assert!(touch.is_visible());

        touch.set_pinned_visible(false);
        touch.set_editor_open(true);
        touch.on_keyboard_or_mouse_activity();
        assert!(touch.is_visible());
        assert!(touch.editor_open());
    }

    #[test]
    fn classic_mouse_joystick_turns_180_deg_in_one_tick_with_inner_aim_and_outer_drive() {
        use tank_core::{Battle, BattleSettings, Cell, Maze, TankPose};

        let passages = [
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
        ];
        let maze = Maze::from_passages(4, 1, &passages).unwrap();
        let p0 = maze.cell_center(Cell::new(1, 0)).unwrap();
        let p1 = maze.cell_center(Cell::new(3, 0)).unwrap();
        // Tank 0 starts facing North (0 deg).
        let mut battle = Battle::new(
            maze,
            BattleSettings::default(),
            &[TankPose::new(p0, 0.0), TankPose::new(p1, 270.0)],
        )
        .unwrap();

        let vp = Viewport::compute(844.0, 390.0, 2.0, 2.0);
        let mut touch = TouchController::default();
        assert_eq!(touch.config().mode, JoystickMode::ClassicMouse);

        let joy_home_x = 844.0 * 0.14;
        let joy_home_y = 390.0 * 0.73;
        let max_disp = touch.cluster_metrics(vp).joy_max_disp;

        // 1. Inner precision ring (`0.25 * max_disp`, South = 180 deg):
        // Must snap 0 deg -> 180 deg in ONE single 25 Hz tick without creeping forward!
        let _ = touch.on_pointer_down(1, joy_home_x, joy_home_y, true, vp, false);
        let _ = touch.on_pointer_move(1, joy_home_x, joy_home_y + max_disp * 0.25, true, vp);
        let snap0 = battle.snapshot();
        assert_eq!(
            touch.live_classic_aim_deg(0, &snap0, false, true),
            Some(180.0)
        );
        let out_inner = touch.sample_tick(Some(&snap0), 0);
        assert!(out_inner.engine_mouse_aim.is_some());
        battle.set_mouse_aim(0, out_inner.engine_mouse_aim);
        battle
            .step(&[out_inner.input, TankInput::default()])
            .unwrap();
        let after_inner = battle.snapshot();
        assert!(
            (after_inner.tanks()[0].pose.angle_deg - 180.0).abs() < 1e-3,
            "expected instant 180 deg snap in 1 tick, got {}",
            after_inner.tanks()[0].pose.angle_deg
        );
        assert!(
            (after_inner.tanks()[0].pose.position.x - p0.x).abs() < 1e-6
                && (after_inner.tanks()[0].pose.position.y - p0.y).abs() < 1e-6,
            "inner ring must aim instantaneously in-place without moving"
        );

        // 2. Outer drive ring (`0.90 * max_disp`, East = 90 deg):
        // Must snap 180 deg -> 90 deg AND drive East in ONE single tick!
        let _ = touch.on_pointer_move(1, joy_home_x + max_disp * 0.90, joy_home_y, true, vp);
        let out_outer = touch.sample_tick(Some(&after_inner), 0);
        battle.set_mouse_aim(0, out_outer.engine_mouse_aim);
        battle
            .step(&[out_outer.input, TankInput::default()])
            .unwrap();
        let after_outer = battle.snapshot();
        assert!((after_outer.tanks()[0].pose.angle_deg - 90.0).abs() < 1e-3);
        assert!(after_outer.tanks()[0].pose.position.x > p0.x + 1.0);
    }
}
