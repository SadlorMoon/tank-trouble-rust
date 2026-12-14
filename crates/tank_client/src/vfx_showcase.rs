//! Pure-Rust interactive 10-stage VFX Showcase (`?vfx=1`, `T6.10`) for frame-accurate dynamic
//! visual inspection and Old (`main@2af1767` desktop) vs Authentic 4399 Flash SWF A/B comparison.
//!
//! Features:
//! - Shows **one isolated VFX at a time** at fixed positions in a deterministic seamless loop:
//!   - `1` [`ShowcaseEffect::DeathRay`]: straight 3-wall corridor + `targetClosestTank` curved arc,
//!     with 20-tick pre-fire idle + sequential 3-bar nose charge (`15` ticks).
//!   - `2` [`ShowcaseEffect::Shield`]: uninterrupted full lifecycle (`没挨打 → 第1下剥离 → 第2下坍塌归零`).
//!   - `3` [`ShowcaseEffect::WallSkid`]: open-air 0-dust check → `48`-tick continuous perpendicular
//!     wall push (rear-tail smoke + `#4D4D4D` dark charcoal rubble) + angled wall scrape → reverse push.
//!   - `4` [`ShowcaseEffect::Laser`]: 100-step stochastic bouncing `Aimer` → `8`-tick bouncing solid
//!     `Laser` → `70`-pt/tick tail retraction & tank destruction.
//!   - `5` [`ShowcaseEffect::Frag`]: 4-frame barrel recoil → bounce → manual airburst `40` spinning
//!     shrapnel + `10` dark smoke + `8` `1px`-outlined `mazebg` tank debris polygons.
//!   - `6` [`ShowcaseEffect::Gatling`]: `10`-tick spinning motor warmup → `20`-round `±5.5°` burst →
//!     `45`-tick spinning motor spin-down → `125`-tick `2*u` expiration `poof` smoke.
//!   - `7` [`ShowcaseEffect::Homing`]: `15` `8*u` 2D launch smoke + `homing_spent` → `50`-tick grey
//!     exhaust → `target.baseColor` (`#00FF00`) lock-on propulsion smoke + corner chase kill.
//!   - `8` [`ShowcaseEffect::Remote`]: `15` `8*u` 2D launch smoke + `remote_spent` + rear-antenna
//!     `90°` 3-wave `rCSignal` radial cone → corner steer kill → `10`-tick cone narrowing fade-out.
//!   - `9` [`ShowcaseEffect::MineAndCrate`]: crate `0 → overshoot → land` (`20` `mazebg` floor dust,
//!     zero rainbow spawn puff) + rear mine lay (`10` dust) → blink → `0%` stealth cloak →
//!     approaching tank uncloak → `6`-tick countdown detonation.
//!   - `0` [`ShowcaseEffect::ElToro`]: `5`-tick bilateral grey nostril snort → `15`-tick `8*u` rush
//!     with `4`-frame solid `baseColor` chassis ribbon + horn bullet deflection (`10` `baseColor`
//!     dots) + head-on wall crash rear skid & uncapped shake.
//! - Interactive controls (mouse/touch tap + keyboard shortcuts):
//!   - `1..9`, `0`: Select effect tab
//!   - `Space`: Pause / Resume
//!   - `.`: Step `+1` 40 ms logical tick
//!   - `/`: Step `+0.25` sub-tick (10 ms interpolation)
//!   - `M`: Toggle `1.0x` normal speed ↔ `0.25x` slow-motion
//!   - `V` / `Tab`: Instantaneous Old (`2af1767`) ↔ Authentic 4399 Flash toggle on the exact same frame
//!   - `S`: Side-by-side synchronized **`左：旧桌面端 (2af1767) | 右：当前默认原版 Flash`** split view
//!   - `R`: Restart loop from tick 1

use tank_core::{
    Battle, BattleSettings, Cell, CrateSettings, EquipmentKind, KillWeapon, Maze, Point, SimEvent, TankInput, TankPose,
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
const BAR_HEIGHT_CSS: f32 = 104.0;
const DEATH_RAY_PRE_FIRE_TICKS: u32 = 20;
const DEATH_RAY_STRAIGHT_TICKS: u32 = 74;
const DEATH_RAY_CURVED_TICKS: u32 = 76;
const DEATH_RAY_TOTAL_TICKS: u32 = DEATH_RAY_STRAIGHT_TICKS + DEATH_RAY_CURVED_TICKS;
const SHIELD_TOTAL_TICKS: u32 = 80;
const WALL_SKID_TOTAL_TICKS: u32 = 110;
const LASER_TOTAL_TICKS: u32 = 80;
const FRAG_FIRST_TICKS: u32 = 44;
const FRAG_TOTAL_TICKS: u32 = 90;
const GATLING_TOTAL_TICKS: u32 = 168;
const HOMING_TOTAL_TICKS: u32 = 115;
const REMOTE_TOTAL_TICKS: u32 = 96;
const MINE_CRATE_TOTAL_TICKS: u32 = 116;
const TORO_FIRST_TICKS: u32 = 36;
const EL_TORO_TOTAL_TICKS: u32 = 86;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowcaseEffect {
    #[default]
    DeathRay,
    Shield,
    WallSkid,
    Laser,
    Frag,
    Gatling,
    Homing,
    Remote,
    MineAndCrate,
    ElToro,
}

impl ShowcaseEffect {
    pub const ALL: [Self; 10] = [
        Self::DeathRay,
        Self::Shield,
        Self::WallSkid,
        Self::Laser,
        Self::Frag,
        Self::Gatling,
        Self::Homing,
        Self::Remote,
        Self::MineAndCrate,
        Self::ElToro,
    ];

    pub fn from_query_param(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("death_ray") || s.eq_ignore_ascii_case("deathray") {
            Some(Self::DeathRay)
        } else if s == "2" || s.eq_ignore_ascii_case("shield") {
            Some(Self::Shield)
        } else if s == "3"
            || s.eq_ignore_ascii_case("wall")
            || s.eq_ignore_ascii_case("skid")
            || s.eq_ignore_ascii_case("wall_skid")
        {
            Some(Self::WallSkid)
        } else if s == "4" || s.eq_ignore_ascii_case("laser") {
            Some(Self::Laser)
        } else if s == "5" || s.eq_ignore_ascii_case("frag") {
            Some(Self::Frag)
        } else if s == "6" || s.eq_ignore_ascii_case("gatling") {
            Some(Self::Gatling)
        } else if s == "7" || s.eq_ignore_ascii_case("homing") {
            Some(Self::Homing)
        } else if s == "8" || s.eq_ignore_ascii_case("remote") || s.eq_ignore_ascii_case("rc") {
            Some(Self::Remote)
        } else if s == "9"
            || s.eq_ignore_ascii_case("mine")
            || s.eq_ignore_ascii_case("crate")
            || s.eq_ignore_ascii_case("mine_crate")
        {
            Some(Self::MineAndCrate)
        } else if s == "0"
            || s == "10"
            || s.eq_ignore_ascii_case("toro")
            || s.eq_ignore_ascii_case("el_toro")
            || s.eq_ignore_ascii_case("eltoro")
        {
            Some(Self::ElToro)
        } else {
            None
        }
    }

    pub const fn total_ticks(self) -> u32 {
        match self {
            Self::DeathRay => DEATH_RAY_TOTAL_TICKS,
            Self::Shield => SHIELD_TOTAL_TICKS,
            Self::WallSkid => WALL_SKID_TOTAL_TICKS,
            Self::Laser => LASER_TOTAL_TICKS,
            Self::Frag => FRAG_TOTAL_TICKS,
            Self::Gatling => GATLING_TOTAL_TICKS,
            Self::Homing => HOMING_TOTAL_TICKS,
            Self::Remote => REMOTE_TOTAL_TICKS,
            Self::MineAndCrate => MINE_CRATE_TOTAL_TICKS,
            Self::ElToro => EL_TORO_TOTAL_TICKS,
        }
    }

    pub const fn tab_label(self) -> &'static str {
        match self {
            Self::DeathRay => "1 死光",
            Self::Shield => "2 护盾",
            Self::WallSkid => "3 撞墙尾烟",
            Self::Laser => "4 激光",
            Self::Frag => "5 破片弹",
            Self::Gatling => "6 加特林",
            Self::Homing => "7 追踪弹",
            Self::Remote => "8 遥控弹",
            Self::MineAndCrate => "9 雷与箱",
            Self::ElToro => "0 蛮牛",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::DeathRay => "1 死光 (Death Ray)",
            Self::Shield => "2 护盾 (Shield)",
            Self::WallSkid => "3 撞墙车尾烟尘与碎石 (Wall Skid)",
            Self::Laser => "4 激光预瞄与光束 (Laser)",
            Self::Frag => "5 破片弹与毁车残片 (Frag & Debris)",
            Self::Gatling => "6 加特林预热旋转与散烟 (Gatling)",
            Self::Homing => "7 追踪导弹发射浓烟与变色尾烟 (Homing)",
            Self::Remote => "8 遥控导弹与车尾天线扇波 (RC Missile)",
            Self::MineAndCrate => "9 潜伏地雷与刷箱落尘 (Mine & Crate)",
            Self::ElToro => "0 蛮牛喷鼻气、色带与弹反 (El Toro)",
        }
    }

    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::DeathRay => 0xE11D48,
            Self::Shield => 0x2563EB,
            Self::WallSkid => 0xD97706,
            Self::Laser => 0xDC2626,
            Self::Frag => 0x475569,
            Self::Gatling => 0x0284C7,
            Self::Homing => 0x16A34A,
            Self::Remote => 0x9333EA,
            Self::MineAndCrate => 0xCA8A04,
            Self::ElToro => 0xEA580C,
        }
    }

    const fn right_badge(self) -> &'static str {
        match self {
            Self::DeathRay => "右：当前原版 Flash 风格复刻 (原版 Flash 墙下死光 + 3格蓄力)",
            Self::Shield => "右：当前原版 Flash 风格复刻 (原版 Flash 双层剥离护盾)",
            Self::WallSkid => "右：当前原版 Flash 风格复刻 (平地0烟 + 持续撞墙车尾浓烟与#4D4D4D深灰碎石)",
            Self::Laser => "右：当前原版 Flash 风格复刻 (100步30%随机虚线预瞄 + 黑底彩芯 + 70点/帧收尾)",
            Self::Frag => "右：当前原版 Flash 风格复刻 (40枚自旋黑片 + 10朵深炭黑烟 + 墙下1px黑边残骸)",
            Self::Gatling => "右：当前原版 Flash 风格复刻 (按下即转10帧预热 + 零枪口橙星 + 125帧2u消散烟)",
            Self::Homing => "右：当前原版 Flash 风格复刻 (15朵8u二维发射烟 + 空弹架 + 锁定喷目标底盘绿烟)",
            Self::Remote => "右：当前原版 Flash 风格复刻 (车尾天线90°三波径向扇形 + 命中后10帧收窄渐隐)",
            Self::MineAndCrate => "右：当前原版 Flash 风格复刻 (刷箱0彩雾落尘20朵 + 地雷无红圈潜伏0%近身现形)",
            Self::ElToro => "右：当前原版 Flash 风格复刻 (5帧灰鼻气 + 4帧底盘纯色拖带 + 双角弹反 + 撞墙尾烟)",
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
    SelectEffect(ShowcaseEffect),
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
    frag_airburst_this_tick: bool,
    accum_ms: f64,
    battle: Battle,
    interpolator: Interpolator,
    renderer: SceneRenderer,
    legacy_renderer: SceneRenderer,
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

        let mut legacy_renderer = SceneRenderer::new(pack.as_ref());
        legacy_renderer.set_death_ray_style(DeathRayRenderStyle::Desktop2af1767);
        legacy_renderer.update_vfx(interpolator.current());

        let mut s = Self {
            effect,
            style: DeathRayRenderStyle::T69FlashCode,
            split_compare: false,
            paused: false,
            slow_mo: false,
            loop_tick: 0,
            frag_airburst_this_tick: false,
            accum_ms: 0.0,
            battle,
            interpolator,
            renderer,
            legacy_renderer,
            skin_pack: pack,
            buttons_css: Vec::with_capacity(20),
        };
        s.step_one_logical_tick();
        s
    }

    pub fn set_skin_pack(&mut self, pack: Option<RawAssetPack>) {
        self.renderer.set_skin_pack(pack.as_ref());
        self.legacy_renderer.set_skin_pack(pack.as_ref());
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
            "3" => {
                self.set_effect(ShowcaseEffect::WallSkid);
                true
            }
            "4" => {
                self.set_effect(ShowcaseEffect::Laser);
                true
            }
            "5" => {
                self.set_effect(ShowcaseEffect::Frag);
                true
            }
            "6" => {
                self.set_effect(ShowcaseEffect::Gatling);
                true
            }
            "7" => {
                self.set_effect(ShowcaseEffect::Homing);
                true
            }
            "8" => {
                self.set_effect(ShowcaseEffect::Remote);
                true
            }
            "9" => {
                self.set_effect(ShowcaseEffect::MineAndCrate);
                true
            }
            "0" => {
                self.set_effect(ShowcaseEffect::ElToro);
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
            BtnId::SelectEffect(eff) => self.set_effect(eff),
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

    fn reset_stage_battle(&mut self, second_phase: bool) {
        self.battle = build_stage_battle(self.effect, second_phase);
        self.interpolator = Interpolator::new(&self.battle);

        self.renderer = SceneRenderer::new(self.skin_pack.as_ref());
        self.renderer
            .set_death_ray_style(DeathRayRenderStyle::T69FlashCode);
        self.renderer.update_vfx(self.interpolator.current());

        self.legacy_renderer = SceneRenderer::new(self.skin_pack.as_ref());
        self.legacy_renderer
            .set_death_ray_style(DeathRayRenderStyle::Desktop2af1767);
        self.legacy_renderer.update_vfx(self.interpolator.current());
    }

    fn step_one_logical_tick(&mut self) {
        let total = self.effect.total_ticks();
        if self.loop_tick >= total {
            self.loop_tick = 0;
            self.reset_stage_battle(false);
        }
        if matches!((self.effect, self.loop_tick),
            (ShowcaseEffect::DeathRay, DEATH_RAY_STRAIGHT_TICKS)
            | (ShowcaseEffect::Frag, FRAG_FIRST_TICKS)
            | (ShowcaseEffect::ElToro, TORO_FIRST_TICKS)) {
            self.reset_stage_battle(true);
        }

        let next_tick = self.loop_tick + 1;
        if self.effect == ShowcaseEffect::MineAndCrate && next_tick == 4 {
            let _ = self.battle.debug_spawn_crate();
            self.interpolator.refresh_sandbox(&self.battle);
            self.renderer.update_vfx(self.interpolator.current());
            self.legacy_renderer.update_vfx(self.interpolator.current());
        }

        if self.effect == ShowcaseEffect::WallSkid {
            let s = self.battle.maze().scale();
            if next_tick <= 70 {
                let _ = self
                    .battle
                    .set_mouse_aim(0, Some(Point::new(3.85 * s, 0.50 * s)));
            } else {
                let _ = self.battle.set_mouse_aim(0, None);
            }
        }

        let inputs = stage_inputs_for_tick(self.effect, next_tick);
        let armed_frag_pressed = self.effect == ShowcaseEffect::Frag
            && inputs[0].fire
            && self.interpolator.current().projectiles().iter().any(|p|
                p.owner == 0 && p.kind == tank_core::ProjectileKind::FragBomb);
        self.battle.step(&inputs).expect("showcase inputs match stage seats");
        self.frag_airburst_this_tick = armed_frag_pressed && self.battle.last_events().iter().any(|e|
            matches!(e, SimEvent::Detonated { owner: 0, weapon: KillWeapon::Frag, .. }));
        self.interpolator.advance(&self.battle);
        self.renderer.update_vfx(self.interpolator.current());
        self.legacy_renderer.update_vfx(self.interpolator.current());
        self.loop_tick = next_tick;
    }

    fn killed_target(&self, weapon: KillWeapon) -> bool {
        self.battle.last_events().iter().any(|e|
            matches!(e, SimEvent::Kill { owner: 0, victim: 1, weapon: w } if *w == weapon))
    }

    fn phase_caption(&self) -> &'static str {
        let t = self.loop_tick;
        let snap = self.interpolator.current();
        let events = self.battle.last_events();
        if snap.tanks().is_empty() {
            return "重置场地";
        }
        let shots = |kind| snap.projectiles().iter().find(|p| p.owner == 0 && p.kind == kind);
        let fired = |kind| events.iter().any(|e| matches!(e,
            SimEvent::WeaponFired { owner: 0, weapon, .. } if *weapon == kind));
        match self.effect {
            ShowcaseEffect::DeathRay => {
                let b = t > DEATH_RAY_STRAIGHT_TICKS;
                if b && self.killed_target(KillWeapon::DeathRay) {
                    "阶段B 诱导拐弯 · 当拍弯折死光击毁靶车"
                } else if b && !snap.tanks()[1].alive {
                    "阶段B 诱导拐弯 · 靶车已毁"
                } else if let Some(ray) = snap.death_rays().first() {
                    if !ray.points.is_empty() {
                        if b { "阶段B 诱导拐弯 · 光束展开" } else { "阶段A 直长走廊 · 穿墙光束" }
                    } else {
                        match crate::render::tank::death_ray_charge_bars(snap, 0) {
                            0 => "开始蓄力 · 尚未亮格",
                            1 => "车头第 1/3 条充能",
                            2 => "车头第 2/3 条充能",
                            _ => "车头第 3/3 条满格蓄力",
                        }
                    }
                } else if snap.tanks()[0].weapon == WeaponKind::DeathRay {
                    if b { "阶段B 诱导拐弯 · 待发" } else { "阶段A 直长走廊 · 待发" }
                } else { "光束结束" }
            }
            ShowcaseEffect::Shield => {
                match snap.equipment().iter().find_map(|e| match e {
                    tank_core::EquipmentSnapshot::Shield { owner: 0, impacts_left, .. } => Some(*impacts_left),
                    _ => None,
                }) {
                    Some(2) => "护盾展开 · 未挨打",
                    Some(1) => "护盾已挨一发 · 第一层剥离",
                    Some(_) => "护盾已挨两发 · 收缩归零",
                    None => "护盾已消失",
                }
            }
            ShowcaseEffect::WallSkid => {
                if snap.tanks().iter().any(|t| t.skid_move_step.is_some_and(|s| s < 0.0)) {
                    "倒车碰墙 · 反向烟尘与碎石"
                } else if snap.tanks().iter().any(|t| t.skid_move_step.is_some()) {
                    "当拍实际撞墙 · 车尾烟尘与碎石"
                } else { "当拍未撞墙 · 不产生新的刮擦烟尘" }
            }
            ShowcaseEffect::Laser => {
                if self.killed_target(KillWeapon::Laser) { "当拍折射激光击毁靶车" }
                else if !snap.lasers().is_empty() { "实线激光 · 黑底彩芯" }
                else if !snap.aimers().is_empty() { "虚线激光预瞄" }
                else if !snap.tanks()[1].alive { "靶车已毁 · 激光余韵" }
                else { "激光收束" }
            }
            ShowcaseEffect::Frag => {
                let det = self.battle.last_events().iter().any(|e|
                    matches!(e, SimEvent::Detonated { owner: 0, weapon: KillWeapon::Frag, .. }));
                let airborne = self.interpolator.current().projectiles().iter().any(|p|
                    p.kind == tank_core::ProjectileKind::FragBomb);
                if t <= FRAG_FIRST_TICKS {
                    if self.frag_airburst_this_tick {
                        "阶段A 当拍二次开火 · 飞行中空爆"
                    } else if airborne {
                        "阶段A 母弹飞行 · 等待第二次开火"
                    } else if self.battle.tanks()[0].weapon() == WeaponKind::Frag {
                        "阶段A 破片炮待发"
                    } else {
                        "阶段A 空爆后续"
                    }
                } else if det && self.killed_target(KillWeapon::Frag) {
                    "阶段B 当拍母弹直击靶车 · 碰爆"
                } else if airborne {
                    "阶段B 母弹飞行 · 不再按键"
                } else if !self.battle.tanks()[1].is_alive() {
                    "阶段B 靶车已毁"
                } else {
                    "阶段B 破片炮待发"
                }
            }
            ShowcaseEffect::Gatling => {
                if fired(WeaponKind::Gatling) { "当拍加特林射击" }
                else if shots(tank_core::ProjectileKind::Gatling).is_some() { "加特林弹丸在空中" }
                else if snap.tanks()[0].gatling_spinning { "电机旋转 · 暂无在飞弹丸" }
                else if snap.tanks()[0].weapon == WeaponKind::Gatling { "加特林待发" }
                else { "加特林展示收尾" }
            }
            ShowcaseEffect::Homing => {
                if self.killed_target(KillWeapon::Homing) { "当拍追踪弹击毁靶车" }
                else if let Some(p) = shots(tank_core::ProjectileKind::Homing) {
                    if p.homing_active && p.homing_target == Some(1) {
                        "追踪弹已锁定绿车 · 目标底盘色尾烟"
                    } else { "导弹飞行 · 尚未锁定靶车" }
                } else if !snap.tanks()[1].alive { "靶车已毁" }
                else { "追踪导弹待发" }
            }
            ShowcaseEffect::Remote => {
                if self.killed_target(KillWeapon::RcMissile) { "当拍遥控弹击毁靶车" }
                else if !snap.remote_signals().is_empty() { "遥控弹飞行 · 车尾天线扇波" }
                else if !snap.tanks()[1].alive { "靶车已毁 · 扇波收尾" }
                else { "遥控导弹待发" }
            }
            ShowcaseEffect::MineAndCrate => {
                if events.iter().any(|e| matches!(e, SimEvent::Detonated { weapon: KillWeapon::Mine, .. })) {
                    "当拍地雷引爆 · 破片与黑烟"
                } else if events.iter().any(|e| matches!(e, SimEvent::CrateLanded { .. })) {
                    "当拍木箱落地 · 扬尘"
                } else if let Some(m) = snap.mines().first() {
                    if m.detonation_left.is_some() { "地雷已进入引爆倒数" }
                    else if m.opacity == 0.0 { "地雷完全潜伏" }
                    else if m.armed { "地雷感应中" }
                    else if m.settled { "地雷已停稳 · 等待感应" }
                    else { "地雷滑行中" }
                } else if shots(tank_core::ProjectileKind::Fragment).is_some() { "地雷破片在场" }
                else if snap.crates().iter().any(|c| !c.landed) { "木箱原地弹出" }
                else { "地雷与木箱 · 场地静置" }
            }
            ShowcaseEffect::ElToro => {
                let tank = &self.interpolator.current().tanks()[0];
                if t <= TORO_FIRST_TICKS {
                    if !tank.toro_hits.is_empty() {
                        "阶段A 当拍车头迎面弹反 · 触点喷十颗底盘色圆点"
                    } else {
                        "阶段A 迎面来弹演示"
                    }
                } else if tank.toro_wall_crash {
                    "阶段B 当拍撞墙震屏 · 存活切回普通炮"
                } else if self.battle.tanks()[0].equipment().is_none() && tank.alive {
                    "阶段B 撞墙余韵 · 普通炮"
                } else if self.interpolator.current().toro_trails().is_empty() {
                    "阶段B 无来弹 · 双角待发或蓄力"
                } else {
                    "阶段B 无来弹 · 蛮牛向墙冲锋"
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
            ShowcaseEffect::Shield => &["红车(护盾)", "绿车(第1枪)", "蓝车(第2枪)"],
            ShowcaseEffect::WallSkid => &["红车(正面顶墙)", "绿车(斜角擦墙)"],
            _ => &["红车(展示)", "绿车(靶车)"],
        };
        let opts = RenderOptions {
            player_names: names,
            show_nameplates: false,
            show_probes: false,
            laika_status: None,
            laika_1v1_appearance: false,
            use_skin: self.renderer.has_skin(),
            max_bullets: 8,
            seat_extras: None,
            portraits: None,
            bullet_trails: false,
            replay: false,
        };

        if self.split_compare {
            let total_w_px = viewport.backing_width.max(2);
            let gap_px = ((2.0 * dpr).round() as u32).max(2);
            let left_w_px = (total_w_px.saturating_sub(gap_px)) / 2;
            let right_w_px = total_w_px.saturating_sub(left_w_px + gap_px).max(1);
            let left_vp = make_sub_viewport(left_w_px, dpr, body_h_css);
            let right_vp = make_sub_viewport(right_w_px, dpr, body_h_css);
            let right_x_px = (left_w_px + gap_px) as f32;

            let _ = self.legacy_renderer.render_in_panel(
                painter, left_vp, 0.0, body_y_px, 0, true, frame, &opts,
            );
            let _ = self.renderer.render_in_panel(
                painter, right_vp, right_x_px, body_y_px, 8, true, frame, &opts,
            );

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
            draw_panel_badge(
                painter,
                right_x_css + 12.0_f32.min(left_w_css * 0.1),
                badge_y_css,
                self.effect.right_badge(),
                0x059669,
            );
        } else {
            let panel_vp = make_sub_viewport(viewport.backing_width, dpr, body_h_css);
            let active_renderer = match self.style {
                DeathRayRenderStyle::Desktop2af1767 => &mut self.legacy_renderer,
                DeathRayRenderStyle::T69FlashCode => &mut self.renderer,
            };
            let _ = active_renderer.render_in_panel(
                painter, panel_vp, 0.0, body_y_px, 0, true, frame, &opts,
            );
        }

        self.draw_top_bar(painter, viewport);
        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_top_bar(&mut self, painter: &mut dyn Painter, viewport: Viewport) {
        let dpr = viewport.dpr.max(1.0);
        let css_w = viewport.css_width.max(360.0);
        painter.set_transform(Affine2d::scale(dpr, dpr));

        painter.fill_rect(0.0, 0.0, css_w, BAR_HEIGHT_CSS, Rgba::rgb(0x0F172A));
        painter.fill_rect(
            0.0,
            BAR_HEIGHT_CSS - 1.0,
            css_w,
            1.0,
            Rgba::rgb(0x334155),
        );

        self.buttons_css.clear();

        // Row 1 (`y = 6..32`): 10 single-effect tabs (`1`..`9`, `0`).
        let tab_gap = 5.0_f32;
        let tab_count = ShowcaseEffect::ALL.len() as f32;
        let avail_w = (css_w - 20.0 - tab_gap * (tab_count - 1.0)).max(300.0);
        let tab_w = (avail_w / tab_count).clamp(58.0, 108.0);
        let mut tx = 10.0_f32;
        for eff in ShowcaseEffect::ALL {
            let btn = ControlBtn {
                id: BtnId::SelectEffect(eff),
                x: tx,
                y: 6.0,
                w: tab_w,
                h: 26.0,
                label: eff.tab_label(),
                active: self.effect == eff,
                accent_rgb: eff.accent_rgb(),
            };
            draw_btn(painter, btn, 11.5);
            self.buttons_css.push(btn);
            tx += tab_w + tab_gap;
        }

        // Row 2 (`y = 38..64`): A/B comparison & frame-step playback controls.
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

        let controls: &[(BtnId, &'static str, f32, bool, u32)] = &[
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
                122.0,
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
            (BtnId::StepTick, "单步+1帧 (.)", 92.0, false, 0x334155),
            (BtnId::StepQuarter, "子帧+1/4 (/)", 92.0, false, 0x334155),
            (
                BtnId::ToggleSlowMo,
                speed_label,
                136.0,
                self.slow_mo,
                0x059669,
            ),
            (BtnId::Restart, "重播 (R)", 72.0, false, 0x334155),
        ];

        let mut cx = 10.0_f32;
        for &(id, label, w, active, accent_rgb) in controls {
            let btn = ControlBtn {
                id,
                x: cx,
                y: 38.0,
                w,
                h: 26.0,
                label,
                active,
                accent_rgb,
            };
            draw_btn(painter, btn, 11.5);
            self.buttons_css.push(btn);
            cx += w + 6.0;
        }

        // Row 3 (`y = 84`): Live status summary.
        let status = format!(
            "T6.10 特效展台 · {} · 节拍 {:03}/{:03} (alpha={:.2}) · {} · {}",
            self.effect.title(),
            self.loop_tick,
            self.effect.total_ticks(),
            self.alpha(),
            self.phase_caption(),
            if self.split_compare {
                "同屏对比：左 旧桌面端(2af1767) | 右 当前原版 Flash 风格复刻"
            } else if self.style == DeathRayRenderStyle::Desktop2af1767 {
                "当前全屏：旧桌面端画法 (main@2af1767)"
            } else {
                "当前全屏：当前原版 Flash 风格复刻"
            }
        );
        painter.draw_text(
            &status,
            12.0,
            84.0,
            TextStyle {
                size_px: 12.5,
                weight_bold: true,
                color: Rgba::rgb(0xE2E8F0),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

fn draw_btn(painter: &mut dyn Painter, btn: ControlBtn, font_px: f32) {
    let bg = if btn.active { btn.accent_rgb } else { 0x1E293B };
    let border = if btn.active { 0x93C5FD } else { 0x475569 };
    painter.fill_rounded_rect(btn.x, btn.y, btn.w, btn.h, 5.5, Rgba::rgb(bg));
    painter.stroke_rounded_rect(
        btn.x,
        btn.y,
        btn.w,
        btn.h,
        5.5,
        Rgba::rgb(border),
        StrokeStyle::solid(1.0),
    );
    painter.draw_text(
        btn.label,
        btn.x + btn.w * 0.5,
        btn.y + btn.h * 0.5,
        TextStyle {
            size_px: font_px,
            weight_bold: true,
            color: Rgba::WHITE,
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn make_sub_viewport(width_px: u32, dpr: f32, css_h: f32) -> Viewport {
    let w_px = width_px.max(1);
    let css_w = (w_px as f32) / dpr.max(1.0);
    Viewport::compute(css_w, css_h.max(64.0), dpr, dpr).classic()
}

fn draw_panel_badge(painter: &mut dyn Painter, x: f32, y: f32, text: &str, bg_rgb: u32) {
    let w = (painter.measure_text(text, 12.0, true) + 20.0).max(150.0);
    let h = 23.0;
    painter.fill_rounded_rect(x, y, w, h, 5.0, Rgba::rgba(bg_rgb, 232));
    painter.draw_text(
        text,
        x + w * 0.5,
        y + h * 0.5,
        TextStyle {
            size_px: 12.0,
            weight_bold: true,
            color: Rgba::WHITE,
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn build_stage_battle(effect: ShowcaseEffect, second_phase: bool) -> Battle {
    let settings = BattleSettings {
        max_bullets: 8,
        use_smooth_collision: true,
    }
    .with_crates(CrateSettings::new(0, 1.0));

    match effect {
        ShowcaseEffect::DeathRay => {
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
            let p1 = if second_phase {
                TankPose::new(Point::new(7.50 * s, 2.50 * s), 270.0)
            } else {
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
        ShowcaseEffect::WallSkid => {
            // 5x2 showcase: Row 0 has a closed vertical wall at `x = 3` (`(2,0) | (3,0)`),
            // so Red tank drives across open air (`(0,0)->(2,0)` with 0 dust) and then keeps pushing
            // straight into the `x = 3` inner wall for ~48 ticks while Green tank scrapes Row 1's south wall!
            let mut passages = Vec::new();
            for x in 0..4u32 {
                if x != 2 {
                    passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                }
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(0, 0), Cell::new(0, 1)));
            passages.push((Cell::new(4, 0), Cell::new(4, 1)));
            let maze = Maze::from_passages(5, 2, &passages).expect("wall_skid showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(0.75 * s, 0.50 * s), 90.0),
                TankPose::new(Point::new(0.75 * s, 1.55 * s), 105.0),
            ];
            Battle::new_with_options(maze, settings, &spawns).expect("wall_skid showcase battle")
        }
        ShowcaseEffect::Laser => {
            // 5x2 L-bounce arena: Red tank at `(1.2, 0.5)` aimed diagonally (`60°`) so the 100-step
            // bouncing aimer and 8-tick solid laser bounce off the top wall down onto Green tank at `(3.5, 1.45)`.
            let mut passages = Vec::new();
            for x in 0..4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            for x in 2..=4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x, 1)));
            }
            let maze = Maze::from_passages(5, 2, &passages).expect("laser showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(1.20 * s, 0.55 * s), 65.5),
                TankPose::new(Point::new(3.05 * s, 1.45 * s), 270.0),
            ];
            let mut battle =
                Battle::new_with_options(maze, settings, &spawns).expect("laser showcase battle");
            battle.debug_set_weapon(0, WeaponKind::Laser);
            battle
        }
        ShowcaseEffect::Frag => {
            let mut passages = Vec::new();
            for x in 0..4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(3, 0), Cell::new(3, 1)));
            passages.push((Cell::new(4, 0), Cell::new(4, 1)));
            let maze = Maze::from_passages(5, 2, &passages).expect("frag showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(1.40 * s, 0.50 * s), 100.0),
                if second_phase {
                    TankPose::new(Point::new(3.55 * s, 0.72 * s), 270.0)
                } else {
                    TankPose::new(Point::new(4.35 * s, 1.45 * s), 270.0)
                },
            ];
            let mut battle =
                Battle::new_with_options(maze, settings, &spawns).expect("frag showcase battle");
            battle.debug_set_weapon(0, WeaponKind::Frag);
            battle
        }
        ShowcaseEffect::Gatling => {
            // 9x2 wide hall (`125 * 0.11 = 13.75` cells max flight < `2 * 8.2 = 16.4` cells round-trip!)
            // so all 20 Gatling bullets bounce off the East wall and expire cleanly right in the center
            // of the hall (`x ≈ 3..5`) into `10` crisp `2*u` `poof` puffs without ever reaching Red tank!
            let mut passages = Vec::new();
            for x in 0..8u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                if x >= 2 {
                    passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
                }
            }
            for x in 2..=8u32 {
                passages.push((Cell::new(x, 0), Cell::new(x, 1)));
            }
            let maze = Maze::from_passages(9, 2, &passages).expect("gatling showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(0.75 * s, 0.50 * s), 94.0),
                TankPose::new(Point::new(0.55 * s, 1.50 * s), 90.0),
            ];
            let mut battle = Battle::new_with_options(maze, settings, &spawns)
                .expect("gatling showcase battle");
            battle.debug_set_weapon(0, WeaponKind::Gatling);
            battle
        }
        ShowcaseEffect::Homing => {
            // 7x2 L-corridor: Red fires due East (`90°`) along Row 0 (`50` ticks = `4.50*s` blind grey exhaust
            // reaching `x ≈ 5.33*s` cleanly without pre-bouncing), then locks onto Green in Row 1 at `(6.25, 1.48)`
            // (`50%` `#00FF00` green target-chassis exhaust!) and curves smoothly down-right to destroy Green!
            let mut passages = Vec::new();
            for x in 0..6u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(5, 0), Cell::new(5, 1)));
            passages.push((Cell::new(6, 0), Cell::new(6, 1)));
            let maze = Maze::from_passages(7, 2, &passages).expect("homing showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(0.55 * s, 0.50 * s), 90.0),
                TankPose::new(Point::new(6.25 * s, 1.48 * s), 270.0),
            ];
            let mut battle =
                Battle::new_with_options(maze, settings, &spawns).expect("homing showcase battle");
            battle.debug_set_weapon(0, WeaponKind::Homing);
            battle
        }
        ShowcaseEffect::Remote => {
            let mut passages = Vec::new();
            for x in 0..4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(3, 0), Cell::new(3, 1)));
            passages.push((Cell::new(4, 0), Cell::new(4, 1)));
            let maze = Maze::from_passages(5, 2, &passages).expect("remote showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(1.10 * s, 0.50 * s), 90.0),
                TankPose::new(Point::new(3.67 * s, 1.42 * s), 270.0),
            ];
            let mut battle =
                Battle::new_with_options(maze, settings, &spawns).expect("remote showcase battle");
            battle.debug_set_weapon(0, WeaponKind::RcMissile);
            battle
        }
        ShowcaseEffect::MineAndCrate => {
            // 6x2 arena with reachable crates (`CrateSettings::new(2, 1.0)` with huge timer so only our
            // deterministic `debug_spawn_crate()` on tick 4 spawns a crate!).
            let crate_opts = BattleSettings {
                max_bullets: 8,
                use_smooth_collision: true,
            }
            .with_crates(CrateSettings::new(2, 100.0));
            let mut passages = Vec::new();
            for x in 0..5u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            passages.push((Cell::new(0, 0), Cell::new(0, 1)));
            passages.push((Cell::new(5, 0), Cell::new(5, 1)));
            let maze = Maze::from_passages(6, 2, &passages).expect("mine_crate showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(2.25 * s, 0.50 * s), 270.0),
                TankPose::new(Point::new(5.15 * s, 0.50 * s), 270.0),
            ];
            let mut battle = Battle::new_with_options(maze, crate_opts, &spawns)
                .expect("mine_crate showcase battle");
            battle.debug_set_weapon(0, WeaponKind::Mine);
            battle
        }
        ShowcaseEffect::ElToro => {
            let mut passages = Vec::new();
            for x in 0..4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
                passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
            }
            for x in 2..=4u32 {
                passages.push((Cell::new(x, 0), Cell::new(x, 1)));
            }
            let maze = Maze::from_passages(5, 2, &passages).expect("el_toro showcase maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(2.75 * s, 0.50 * s), 90.0),
                if second_phase {
                    TankPose::new(Point::new(4.55 * s, 1.42 * s), 270.0)
                } else {
                    TankPose::new(Point::new(4.40 * s, 0.50 * s), 270.0)
                },
            ];
            let mut battle = Battle::new_with_options(maze, settings, &spawns)
                .expect("el_toro showcase battle");
            battle.set_equipment(0, Some(EquipmentKind::ElToro));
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
        ShowcaseEffect::WallSkid => {
            let p0 = if loop_tick <= 70 {
                TankInput {
                    forward: true,
                    ..idle
                }
            } else {
                TankInput {
                    backward: true,
                    ..idle
                }
            };
            let p1 = if (16..=72).contains(&loop_tick) {
                TankInput {
                    forward: true,
                    right: loop_tick <= 26,
                    ..idle
                }
            } else {
                idle
            };
            vec![p0, p1]
        }
        ShowcaseEffect::Laser => {
            let p0 = if (5..=8).contains(&loop_tick) {
                TankInput { left: true, ..idle }
            } else if (9..=12).contains(&loop_tick) {
                TankInput {
                    right: true,
                    ..idle
                }
            } else if loop_tick == 25 {
                fire
            } else {
                idle
            };
            vec![p0, idle]
        }
        ShowcaseEffect::Frag => {
            let p0 = if loop_tick == 7 || loop_tick == 17 || loop_tick == FRAG_FIRST_TICKS + 7 {
                fire
            } else {
                idle
            };
            vec![p0, idle]
        }
        ShowcaseEffect::Gatling => {
            let p0 = if (9..=78).contains(&loop_tick) {
                fire
            } else {
                idle
            };
            vec![p0, idle]
        }
        ShowcaseEffect::Homing => {
            let p0 = if loop_tick == 9 { fire } else { idle };
            vec![p0, idle]
        }
        ShowcaseEffect::Remote => {
            let p0 = if loop_tick == 9 {
                fire
            } else if (29..=34).contains(&loop_tick) {
                TankInput {
                    right: true,
                    ..idle
                }
            } else {
                idle
            };
            vec![p0, idle]
        }
        ShowcaseEffect::MineAndCrate => {
            let p0 = TankInput {
                fire: loop_tick == 6,
                forward: (6..=22).contains(&loop_tick),
                ..idle
            };
            let p1 = TankInput {
                forward: (40..=88).contains(&loop_tick),
                ..idle
            };
            vec![p0, p1]
        }
        ShowcaseEffect::ElToro => {
            let p0 = if loop_tick == TORO_FIRST_TICKS + 7 { fire } else { idle };
            let p1 = if loop_tick == 6 {
                fire
            } else {
                idle
            };
            vec![p0, p1]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{EquipmentSnapshot, ProjectileKind};

    #[test]
    fn death_ray_showcase_loops_straight_then_curved_and_toggles_old_new_on_same_tick() {
        use crate::render::tank::{death_ray_charge_bars, turret_variant};

        let mut show = VfxShowcase::new(None);
        assert_eq!(show.effect(), ShowcaseEffect::DeathRay);
        assert_eq!(show.death_ray_style(), DeathRayRenderStyle::T69FlashCode);
        assert_eq!(show.loop_tick(), 1);
        assert_eq!(death_ray_charge_bars(show.interpolator.current(), 0), 0);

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

        show.step_quarter_tick();
        let tick_before = show.loop_tick();
        let alpha_before = show.alpha();
        assert_eq!(show.toggle_old_new(), DeathRayRenderStyle::Desktop2af1767);
        assert_eq!(show.loop_tick(), tick_before);
        assert!((show.alpha() - alpha_before).abs() < 1e-6);
        assert_eq!(show.toggle_old_new(), DeathRayRenderStyle::T69FlashCode);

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
    fn three_stages_show_actual_events_not_predicted_captions() {
        let mut show = VfxShowcase::new(None);
        let mut bent_kill = None;
        for _ in 1..DEATH_RAY_TOTAL_TICKS {
            show.step_single_tick();
            if show.killed_target(KillWeapon::DeathRay) {
                assert!(show.loop_tick > DEATH_RAY_STRAIGHT_TICKS);
                let beam = &show.interpolator.current().death_rays()[0].points;
                let (a, b, c) = (beam[0], beam[beam.len()/2], beam[beam.len()-1]);
                // A diagonal straight line must not satisfy the bending test.
                let cross = (b.x-a.x)*(c.y-a.y) - (b.y-a.y)*(c.x-a.x);
                assert!(cross.abs() > 1.0);
                assert!(show.phase_caption().contains("当拍弯折死光击毁"));
                bent_kill = Some(show.loop_tick);
            }
        }
        assert!(bent_kill.is_some(), "curved ray must really kill its target");
        show.set_effect(ShowcaseEffect::Frag);
        let (mut air, mut contact) = (None, None);
        for _ in 1..FRAG_TOTAL_TICKS {
            let previously_flying = show.interpolator.current().projectiles().iter().find(|p|
                p.owner == 0 && p.kind == ProjectileKind::FragBomb).map(|p| p.position);
            show.step_single_tick();
            let t = show.loop_tick;
            let det_pos = show.battle.last_events().iter().find_map(|e| match e {
                SimEvent::Detonated { owner: 0, weapon: KillWeapon::Frag, position } => Some(*position),
                _ => None,
            });
            if let Some(pos) = det_pos {
                let keys = stage_inputs_for_tick(show.effect, t);
                if t <= FRAG_FIRST_TICKS {
                    assert!(keys[0].fire && !stage_inputs_for_tick(show.effect, t-1)[0].fire);
                    assert_eq!(Some(pos), previously_flying);
                    assert!(show.battle.tanks()[1].is_alive());
                    assert!(show.phase_caption().contains("当拍二次开火"));
                    assert!(air.replace(t).is_none());
                } else {
                    assert!(!keys[0].fire && previously_flying.is_some());
                    assert!(show.killed_target(KillWeapon::Frag));
                    assert!(show.phase_caption().contains("当拍母弹直击"));
                    assert!(contact.replace(t).is_none());
                }
            }
        }
        assert!(air.is_some() && contact.is_some());
        show.set_effect(ShowcaseEffect::ElToro);
        let (mut reflect, mut crash) = (None, None);
        for _ in 1..EL_TORO_TOTAL_TICKS {
            show.step_single_tick();
            let snap = show.interpolator.current();
            let bull = &snap.tanks()[0];
            if !bull.toro_hits.is_empty() {
                assert!(show.loop_tick <= TORO_FIRST_TICKS && bull.alive);
                assert_eq!(bull.toro_hits.len(), 1);
                let (pt, vel) = bull.toro_hits[0];
                assert!(pt.x > bull.pose.position.x && vel.x > 0.0);
                assert!(show.phase_caption().contains("当拍车头迎面弹反"));
                // Restoring the canonical archive cannot restore these visual-only markers.
                let bytes = show.battle.to_state_bytes();
                let restored = Battle::from_state_bytes(&bytes).unwrap();
                assert_eq!(bytes, restored.to_state_bytes());
                assert_eq!(show.battle.state_checksum(), restored.state_checksum());
                assert!(restored.snapshot().tanks()[0].toro_hits.is_empty());
                reflect = Some(show.loop_tick);
            }
            if show.loop_tick > TORO_FIRST_TICKS {
                assert!(snap.bullets().is_empty());
            }
            if bull.toro_wall_crash {
                assert!(show.loop_tick > TORO_FIRST_TICKS && bull.alive);
                assert_eq!(bull.weapon, WeaponKind::Bullet);
                assert!(show.battle.tanks()[0].equipment().is_none());
                assert!(show.phase_caption().contains("当拍撞墙震屏"));
                assert_ne!(show.renderer.vfx().screen_offset(8.0), (0.0, 0.0));
                assert!(crash.replace(show.loop_tick).is_none());
            }
        }
        assert!(reflect.is_some() && crash.is_some(), "reflection {reflect:?} crash {crash:?}");
        eprintln!("stage ticks: curved kill {bent_kill:?}, manual airburst {air:?}, contact {contact:?}, deflection {reflect:?}, wall crash {crash:?}");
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

    #[test]
    fn all_remaining_showcase_stages_execute_full_4399_lifecycles_deterministically() {
        let mut show = VfxShowcase::new(None);

        // 3. WallSkid: open-air 0 clouds -> stationary wall-push stacks >=35 clouds & >=8 rubble!
        assert!(show.handle_key("3"));
        assert_eq!(show.effect(), ShowcaseEffect::WallSkid);
        for _ in 0..8 {
            show.step_single_tick();
        }
        assert_eq!(
            show.renderer.vfx().cloud_count(),
            0,
            "authentic Flash must emit 0 clouds during open-air driving"
        );
        assert!(
            show.legacy_renderer.vfx().cloud_count() > 0,
            "legacy 2af1767 comparison panel must show old open-air dust"
        );
        while show.loop_tick() < 60 {
            show.step_single_tick();
        }
        assert!(
            show.renderer.vfx().cloud_count() >= 35,
            "wall-pushing must stack dense rear smoke clouds (got {})",
            show.renderer.vfx().cloud_count()
        );
        assert!(
            show.renderer.vfx().spark_count() >= 8,
            "wall-pushing must emit #4D4D4D dark rubble marks (got {})",
            show.renderer.vfx().spark_count()
        );

        // 4. Laser: aimer -> active bouncing beam -> retraction
        assert!(show.handle_key("4"));
        assert!(!show.interpolator.current().aimers().is_empty());
        let mut saw_laser = false;
        let mut laser_killed = false;
        for _ in 1..LASER_TOTAL_TICKS {
            show.step_single_tick();
            if !show.interpolator.current().lasers().is_empty() {
                saw_laser = true;
            }
            if !show.interpolator.current().tanks()[1].alive {
                laser_killed = true;
            }
        }
        assert!(saw_laser, "Laser stage must fire bouncing solid laser");
        assert!(laser_killed, "Laser stage bounced ray must destroy Green tank");

        // 5. Frag: mother bomb -> 40 fragments + dark smoke
        assert!(show.handle_key("5"));
        let mut saw_frag_burst = false;
        for _ in 1..FRAG_TOTAL_TICKS {
            show.step_single_tick();
            let frags = show
                .interpolator
                .current()
                .projectiles()
                .iter()
                .filter(|p| p.kind == ProjectileKind::Fragment)
                .count();
            if frags >= 30 {
                saw_frag_burst = true;
            }
        }
        assert!(saw_frag_burst, "Frag stage must detonate into 40 spinning shrapnel");

        // 6. Gatling: warmup spin before 1st shot -> 20 shots -> expiration poofs
        assert!(show.handle_key("6"));
        let mut saw_warmup_spin_without_bullets = false;
        let mut max_gatling_in_air = 0usize;
        for _ in 1..GATLING_TOTAL_TICKS {
            show.step_single_tick();
            let in_air = show
                .interpolator
                .current()
                .projectiles()
                .iter()
                .filter(|p| p.kind == ProjectileKind::Gatling)
                .count();
            if in_air == 0 && show.renderer.vfx().gatling_spin_phase(0).unwrap_or(0) >= 2 {
                saw_warmup_spin_without_bullets = true;
            }
            max_gatling_in_air = max_gatling_in_air.max(in_air);
        }
        assert!(
            saw_warmup_spin_without_bullets,
            "Gatling barrel must spin during 10-tick warmup before 1st bullet"
        );
        assert!(max_gatling_in_air >= 15);
        assert!(
            show.interpolator.current().tanks()[0].alive,
            "Gatling shooter must stay alive through 125-tick bullet timeout poofs"
        );
        assert!(
            show.renderer.vfx().cloud_count() > 0,
            "Gatling 125-tick lifetime timeout must emit 2u poof smoke"
        );

        // 7. Homing: 15 launch clouds -> lock-on onto target 1 -> target destroyed
        assert!(show.handle_key("7"));
        let mut saw_homing_lock = false;
        let mut target_killed = false;
        for _ in 1..HOMING_TOTAL_TICKS {
            show.step_single_tick();
            if show
                .interpolator
                .current()
                .projectiles()
                .iter()
                .any(|p| p.kind == ProjectileKind::Homing && p.homing_active && p.homing_target == Some(1))
            {
                saw_homing_lock = true;
            }
            if !show.interpolator.current().tanks()[1].alive {
                target_killed = true;
            }
        }
        assert!(saw_homing_lock, "Homing stage must lock onto Green tank after 50 ticks");
        assert!(target_killed, "Homing stage must curve around corner and destroy Green tank");

        // 8. Remote: rear-antenna radar cone -> steered hit -> cone fade
        assert!(show.handle_key("8"));
        let mut saw_remote_signal = false;
        let mut remote_killed = false;
        for _ in 1..REMOTE_TOTAL_TICKS {
            show.step_single_tick();
            if !show.interpolator.current().remote_signals().is_empty() {
                saw_remote_signal = true;
            }
            if !show.interpolator.current().tanks()[1].alive {
                remote_killed = true;
            }
        }
        assert!(saw_remote_signal, "Remote stage must emit rCSignal radar cone");
        assert!(remote_killed, "Remote stage steered missile must destroy Green tank");

        // 9. Mine & Crate: crate lands + mine cloaks to 0% + proximity detonation!
        assert!(show.handle_key("9"));
        let mut saw_landed_crate = false;
        let mut saw_cloaked_mine = false;
        let mut saw_mine_detonation = false;
        for _ in 1..MINE_CRATE_TOTAL_TICKS {
            show.step_single_tick();
            let snap = show.interpolator.current();
            if snap.crates().iter().any(|c| c.landed) {
                saw_landed_crate = true;
            }
            if snap.mines().iter().any(|m| m.opacity <= 0.001) {
                saw_cloaked_mine = true;
            }
            if saw_cloaked_mine
                && snap
                    .projectiles()
                    .iter()
                    .filter(|p| p.kind == ProjectileKind::Fragment)
                    .count()
                    >= 25
            {
                saw_mine_detonation = true;
            }
        }
        assert!(saw_landed_crate, "MineAndCrate stage must spawn and land a crate");
        assert!(saw_cloaked_mine, "MineAndCrate stage must cloak mine to 0% opacity");
        assert!(
            saw_mine_detonation,
            "MineAndCrate stage must uncloak on approaching tank and detonate"
        );

        // 0. El Toro: charging snort -> ribbon trails + bullet deflection -> wall crash
        assert!(show.handle_key("0"));
        let mut saw_ribbon = false;
        let mut saw_horn_deflection = false;
        for _ in 1..EL_TORO_TOTAL_TICKS {
            show.step_single_tick();
            if !show.interpolator.current().toro_trails().is_empty() {
                saw_ribbon = true;
            }
            if show.renderer.vfx().spark_count() >= 10 {
                saw_horn_deflection = true;
            }
        }
        assert!(saw_ribbon, "ElToro stage must render 4-frame solid chassis ribbon quads");
        assert!(
            saw_horn_deflection,
            "ElToro stage must deflect incoming bullet off horns with 10 baseColor dots"
        );
    }
}
