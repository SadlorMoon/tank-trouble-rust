//! Pure-4399 `.ttrep` v1 & v2 replay player with 100-tick binary keyframes, red kill markers,
//! five-tier playback speed, instant timeline scrubbing and a light-4399 floating replay
//! control bottom bar. A replay only plays back what was recorded; nobody can step in.

use tank_core::replay::ReplayActionIndex;
use tank_core::{
    Battle, Hit, Point, RenderSnapshot, ReplayActionKind, SimEvent, TankInput, TtrepReplay,
    MAX_TANKS,
};

use crate::interpolate::{Interpolator, RenderFrame};
use crate::painter::{
    Affine2d, Painter, PathCmd, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};
use crate::render::TankColors;

/// Committed 25 Hz replay step output: `(snapshot, authoritative_events, applied_inputs)`.
pub type ReplayStepInfo = (RenderSnapshot, Vec<SimEvent>, Vec<TankInput>);
/// Keyframe snapshot interval in 25 Hz simulation ticks (`100` ticks = 4.0 seconds).
pub const KEYFRAME_INTERVAL: u32 = 100;

const BASE_TICK_MS: f64 = 40.0;
/// Real time a stalled frame may catch up in normal playback: the same 160 ms as
/// live play (`session.rs` `MAX_ACCUM_MS`), so after a hitch a 1× replay drops the
/// same time live play does and never runs ahead of it (T17). Slow tiers whose tick
/// is longer still get one tick.
const MAX_PLAYBACK_CATCHUP_MS: f64 = 160.0;
/// While a replay plays untouched, its control bar folds away after this long and
/// comes back on the next pointer move, tap or pause.
const BAR_AUTOHIDE_MS: f64 = 3000.0;

// --- Light-4399 Replay Bar Palette (`main@2af1767` aesthetic baseline) ---

const COL_BAR_BG: u32 = 0xFFFFFF;
const COL_SUB_BG: u32 = 0xF4F6F9;
const COL_TRACK_BG: u32 = 0xCBD5E1;
const COL_BORDER: u32 = 0xCBD5E1;
const COL_RED_4399: u32 = 0xE61919;
const COL_RED_HOVER: u32 = 0xDC2626;
const COL_RED_TINT: u32 = 0xFFF1F2;
// The main action and the progress line use the menu's black ink.
const COL_BLUE_ACTION: u32 = 0x1F2329;
const COL_BLUE_HOVER: u32 = 0x3A3F47;
const COL_BLUE_TINT: u32 = 0xF3F4F6;
const COL_INK_DARK: u32 = 0x1E2430;
const COL_INK_HOVER: u32 = 0x2D3648;
const COL_TEXT_MAIN: u32 = 0x181C24;
const COL_TEXT_MUTED: u32 = 0x64748B;

const BAR_LOGICAL_W: f32 = 740.0;
const BAR_LOGICAL_H: f32 = 42.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplaySpeed {
    X025,
    X050,
    X075,
    #[default]
    X100,
    X200,
    X400,
}

impl ReplaySpeed {
    pub const ALL: [Self; 6] = [
        Self::X025,
        Self::X050,
        Self::X075,
        Self::X100,
        Self::X200,
        Self::X400,
    ];

    pub const fn cycle(self) -> Self {
        match self {
            Self::X025 => Self::X050,
            Self::X050 => Self::X075,
            Self::X075 => Self::X100,
            Self::X100 => Self::X200,
            Self::X200 => Self::X400,
            Self::X400 => Self::X025,
        }
    }

    pub const fn speed_up(self) -> Self {
        match self {
            Self::X025 => Self::X050,
            Self::X050 => Self::X075,
            Self::X075 => Self::X100,
            Self::X100 => Self::X200,
            Self::X200 | Self::X400 => Self::X400,
        }
    }

    pub const fn speed_down(self) -> Self {
        match self {
            Self::X025 | Self::X050 => Self::X025,
            Self::X075 => Self::X050,
            Self::X100 => Self::X075,
            Self::X200 => Self::X100,
            Self::X400 => Self::X200,
        }
    }

    pub const fn multiplier(self) -> f64 {
        match self {
            Self::X025 => 0.25,
            Self::X050 => 0.5,
            Self::X075 => 0.75,
            Self::X100 => 1.0,
            Self::X200 => 2.0,
            Self::X400 => 4.0,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::X025 => "0.25x",
            Self::X050 => "0.5x",
            Self::X075 => "0.75x",
            Self::X100 => "1.0x",
            Self::X200 => "2.0x",
            Self::X400 => "4.0x",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayBarAction {
    TogglePlay,
    StepBack,
    StepForward,
    SeekTick(u32),
    CycleSpeed,
    ExitReplay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarHoverTarget {
    Play,
    StepBack,
    StepForward,
    Timeline,
    Speed,
    Exit,
}

#[derive(Clone, Copy, Debug)]
struct BarRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl BarRect {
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

const RECT_PLAY: BarRect = BarRect::new(8.0, 6.0, 34.0, 30.0);
const RECT_STEP_BACK: BarRect = BarRect::new(46.0, 6.0, 28.0, 30.0);
const RECT_STEP_FWD: BarRect = BarRect::new(78.0, 6.0, 28.0, 30.0);
const RECT_TIMELINE_HIT: BarRect = BarRect::new(112.0, 4.0, 396.0, 34.0);
const TRACK_LOCAL_X: f32 = 120.0;
const TRACK_LOCAL_Y: f32 = 18.0;
const TRACK_LOCAL_W: f32 = 380.0;
const TRACK_LOCAL_H: f32 = 6.0;
const RECT_TIME_READOUT: BarRect = BarRect::new(512.0, 5.0, 116.0, 32.0);
const RECT_SPEED: BarRect = BarRect::new(632.0, 6.0, 52.0, 30.0);
const RECT_EXIT: BarRect = BarRect::new(688.0, 6.0, 44.0, 30.0);

struct BarGeometry {
    scale: f32,
    card_css: BarRect,
}

impl BarGeometry {
    /// `arena`: with player columns, the bar sits centred over the maze, and the menu
    /// lives in the column header, so no rail space is kept free.
    fn compute_for(viewport: Viewport, arena: Option<crate::render::layout::CssRect>) -> Self {
        let Some(arena) = arena else {
            return Self::compute(viewport);
        };
        let css_h = viewport.css_height.max(180.0);
        let avail_w = (arena.w - 12.0).max(220.0);
        let scale = (avail_w / BAR_LOGICAL_W)
            .min((css_h * 0.16) / BAR_LOGICAL_H)
            .clamp(0.42, 1.10);
        let w = BAR_LOGICAL_W * scale;
        let h = BAR_LOGICAL_H * scale;
        let x = (arena.x + 0.5 * (arena.w - w)).max(4.0);
        let y = (css_h - h - 6.0).max(4.0);
        Self {
            scale,
            card_css: BarRect::new(x, y, w, h),
        }
    }

    fn compute(viewport: Viewport) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        // Reserve right margin so the floating bottom bar never overlaps the right 9-button rail.
        let rail_scale = (css_h / 640.0).clamp(0.72, 1.15);
        let right_reserve = 116.0 * rail_scale;
        let avail_w = (css_w - right_reserve - 16.0).max(220.0);
        let scale = (avail_w / BAR_LOGICAL_W)
            .min((css_h * 0.16) / BAR_LOGICAL_H)
            .clamp(0.42, 1.10);
        let w = BAR_LOGICAL_W * scale;
        let h = BAR_LOGICAL_H * scale;
        let usable_span = (css_w - right_reserve).max(w + 12.0);
        let x = (0.5 * (usable_span - w))
            .min(css_w - right_reserve - 6.0 - w)
            .max(6.0);
        let y = (css_h - h - 6.0).max(4.0);
        Self {
            scale,
            card_css: BarRect::new(x, y, w, h),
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

    #[inline]
    fn tick_at_local_x(&self, lx: f32, total_ticks: u32) -> u32 {
        if total_ticks == 0 {
            return 0;
        }
        let frac = ((lx - TRACK_LOCAL_X) / TRACK_LOCAL_W).clamp(0.0, 1.0);
        ((frac * (total_ticks as f32)).round() as u32).min(total_ticks)
    }
}

/// A jump to a kill lands this many ticks (2 s) before it.
pub const KILL_LEAD_TICKS: u32 = 50;
/// A timeline click this close to a kill marker (bar pixels) jumps to that kill.
const KILL_MARKER_SNAP_PX: f32 = 5.0;

type ActiveAimSlots = [(Option<Point>, Option<Point>); MAX_TANKS];

struct ReplayKeyframe {
    tick: u32,
    state_bytes: Vec<u8>,
    /// Preserves persistent delta-encoded mouse/remote aim across 100-tick `TTST` keyframes
    /// (`Battle::to_state_bytes` omits transient `mouse_aim`).
    active_aim: ActiveAimSlots,
}

/// Hands out `ReplayPlayer::load_id`s, unique for the life of the program.
static NEXT_LOAD_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct ReplayPlayer {
    /// Unique per loaded replay, so caches keyed on it never mix two replays up.
    load_id: u64,
    replay: TtrepReplay,
    actions: ReplayActionIndex,
    seek_warmup: Vec<RenderSnapshot>,
    raw_bytes: Option<Vec<u8>>,
    player_names: Vec<String>,
    battle: Battle,
    interpolator: Interpolator,
    current_tick: u32,
    keyframes: Vec<ReplayKeyframe>,
    kill_ticks: Vec<u32>,
    /// Who scored each entry of `kill_ticks` (`None` when the tick only had an unowned hit).
    kill_owners: Vec<Option<usize>>,
    speed: ReplaySpeed,
    paused: bool,
    accum_ms: f64,
    hovered: Option<BarHoverTarget>,
    bar_idle_ms: f64,
    inputs_scratch: Vec<TankInput>,
    hits_scratch: Vec<Hit>,
}

impl ReplayPlayer {
    pub fn from_ttrep_bytes(raw: &[u8]) -> Result<Self, String> {
        let replay = TtrepReplay::decode(raw)
            .map_err(|e| format!("无法解码 .ttrep 录像数据: {e}"))?;
        Self::build_internal(replay, Some(raw.to_vec()))
    }

    pub fn from_decoded(replay: TtrepReplay) -> Result<Self, String> {
        let encoded = replay.encode().ok();
        Self::build_internal(replay, encoded)
    }

    fn build_internal(replay: TtrepReplay, raw_bytes: Option<Vec<u8>>) -> Result<Self, String> {
        let mut scan_battle = replay
            .build_battle()
            .map_err(|e| format!("初始化回放对局失败: {e}"))?;
        let tank_count = scan_battle.tanks().len();
        if tank_count == 0 || usize::from(replay.tank_count) != tank_count {
            return Err(format!(
                "回放坦克人数不匹配: header={}, battle={tank_count}",
                replay.tank_count
            ));
        }

        let player_names: Vec<String> = (0..tank_count)
            .map(|idx| {
                replay
                    .names
                    .get(idx)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| format!("玩家 {}", idx + 1))
            })
            .collect();

        // Budget the combined work as well as the format's individual dimension/tick caps.
        let (width,height)=scan_battle.maze().dimensions();
        let keyframes=u64::from(replay.total_ticks / KEYFRAME_INTERVAL) + 2;
        if u64::from(width)*u64::from(height)*u64::from(replay.total_ticks)>32_000_000 ||
            keyframes.saturating_mul(scan_battle.to_state_bytes().len() as u64)>64*1024*1024 {
            return Err("回放预扫描超出格数×帧数或关键帧缓存预算，未开始预扫".into());
        }
        let actions = ReplayActionIndex::new(&replay);
        let mut active_aim: ActiveAimSlots = [(None, None); MAX_TANKS];
        let mut keyframes =
            Vec::with_capacity((replay.total_ticks / KEYFRAME_INTERVAL) as usize + 2);
        let mut kill_ticks = Vec::new();
        let mut kill_owners = Vec::new();
        let mut inputs_scratch = Vec::with_capacity(tank_count);
        let mut hits_scratch = Vec::with_capacity(tank_count);

        keyframes.push(ReplayKeyframe {
            tick: 0,
            state_bytes: scan_battle.to_state_bytes(),
            active_aim,
        });

        for tick_idx in 0..replay.total_ticks {
            if tick_idx > 0 && tick_idx % KEYFRAME_INTERVAL == 0 {
                keyframes.push(ReplayKeyframe {
                    tick: tick_idx,
                    state_bytes: scan_battle.to_state_bytes(),
                    active_aim,
                });
            }

            update_active_aim_for_tick(actions.at(&replay, tick_idx), &mut active_aim);

            if !replay.step_indexed_tick(
                &actions,
                &mut scan_battle,
                tick_idx,
                &mut inputs_scratch,
                &mut hits_scratch,
            ) {
                return Err(format!("回放预扫描在第 {tick_idx} 帧步进失败"));
            }

            let killer = scan_battle.last_events().iter().find_map(|ev| match ev {
                SimEvent::Kill { owner, .. } => Some(*owner),
                _ => None,
            });
            if killer.is_some() || !hits_scratch.is_empty() {
                // One entry per tick, pushed in tick order, so the list stays sorted and unique.
                kill_ticks.push(tick_idx + 1);
                kill_owners.push(killer);
            }
        }

        if replay.total_ticks > 0 && replay.total_ticks.is_multiple_of(KEYFRAME_INTERVAL) {
            keyframes.push(ReplayKeyframe {
                tick: replay.total_ticks,
                state_bytes: scan_battle.to_state_bytes(),
                active_aim,
            });
        }


        let initial_battle = Battle::from_state_bytes(&keyframes[0].state_bytes)
            .map_err(|e| format!("还原回放第 0 帧状态失败: {e}"))?;
        let interpolator = Interpolator::new(&initial_battle);

        Ok(Self {
            load_id: NEXT_LOAD_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            replay,
            actions,
            seek_warmup: Vec::new(),
            raw_bytes,
            player_names,
            battle: initial_battle,
            interpolator,
            current_tick: 0,
            keyframes,
            kill_ticks,
            kill_owners,
            speed: ReplaySpeed::X100,
            paused: false,
            accum_ms: 0.0,
            hovered: None,
            bar_idle_ms: 0.0,
            inputs_scratch,
            hits_scratch,
        })
    }

    /// T7 data only: rebuild from recorded changes even after a backward seek. No UI or Bot access.
    pub fn display_at_current_tick(&self)->tank_core::DisplayBoard{
        self.replay.display_at(self.current_tick())
    }

    /// Keys each seat held on the tick just played, as recorded. Empty at tick 0.
    pub fn recorded_inputs_at_current_tick(&self) -> Vec<tank_core::TankInput> {
        if self.current_tick == 0 {
            return Vec::new();
        }
        let count = usize::from(self.replay.tank_count);
        let start = (self.current_tick as usize - 1) * count;
        self.replay
            .inputs
            .get(start..start + count)
            .map(|row| row.iter().map(|&b| tank_core::decode_input(b)).collect())
            .unwrap_or_default()
    }

    pub fn replay(&self) -> &TtrepReplay {
        &self.replay
    }

    /// Different for every loaded replay, even two with the same size and length.
    pub fn load_id(&self) -> u64 {
        self.load_id
    }

    pub fn raw_bytes(&self) -> Option<&[u8]> {
        self.raw_bytes.as_deref()
    }

    pub fn player_names(&self) -> &[String] {
        &self.player_names
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    pub fn snapshot(&self) -> &RenderSnapshot {
        self.interpolator.current()
    }

    /// Display-only seat colors from the recorded `bot.json` profiles.
    pub fn set_seat_palette(&mut self, palette: Option<[u8; tank_core::MAX_TANKS]>) {
        if self.interpolator.current().seat_palette_all() != palette {
            self.interpolator.set_seat_palette(palette);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused {
            self.accum_ms = 0.0;
        }
    }

    pub fn current_tick(&self) -> u32 {
        self.current_tick
    }

    pub fn total_ticks(&self) -> u32 {
        self.replay.total_ticks
    }

    pub fn kill_ticks(&self) -> &[u32] {
        &self.kill_ticks
    }

    /// Where a jump to a kill lands: two seconds before it, so the run-up is on screen.
    fn kill_jump_target(kill_tick: u32) -> u32 {
        kill_tick.saturating_sub(KILL_LEAD_TICKS)
    }

    /// Jumps to the run-up of the next (or previous) kill and pauses there. Returns the tick it
    /// landed on, or `None` when there is no kill that way.
    pub fn jump_to_kill(&mut self, forward: bool) -> Option<u32> {
        let now = self.current_tick;
        let target = if forward {
            self.kill_ticks.iter().map(|&k| Self::kill_jump_target(k)).find(|&t| t > now)?
        } else {
            // Skip the run-up we are already watching, so a second press goes one kill further back.
            let floor = now.saturating_sub(KILL_LEAD_TICKS / 2);
            self.kill_ticks.iter().rev().map(|&k| Self::kill_jump_target(k)).find(|&t| t < floor)?
        };
        self.paused = true;
        self.seek_to_tick(target);
        Some(target)
    }

    /// The kill marker under a timeline click, if any (within a few pixels of the bar).
    fn kill_marker_near(&self, lx: f32) -> Option<u32> {
        let total = self.replay.total_ticks.max(1) as f32;
        self.kill_ticks
            .iter()
            .map(|&k| (k, (TRACK_LOCAL_X + (k as f32 / total).clamp(0.0, 1.0) * TRACK_LOCAL_W - lx).abs()))
            .filter(|&(_, d)| d <= KILL_MARKER_SNAP_PX)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    fn kill_marker_rgb(&self, index: usize) -> u32 {
        let snap = self.snapshot();
        match self.kill_owners.get(index).copied().flatten() {
            Some(owner) if owner < snap.tanks().len() => {
                let laika = owner == 1 && self.is_laika_1v1_look();
                TankColors::player_for_snapshot(owner, snap, laika).turret
            }
            _ => COL_RED_4399,
        }
    }

    fn is_laika_1v1_look(&self) -> bool {
        self.snapshot().tanks().len() == 2
            && self
                .player_names
                .get(1)
                .is_some_and(|n| crate::assets::is_builtin_laika_name(n))
    }

    pub fn keyframe_count(&self) -> usize {
        self.keyframes.len()
    }

    pub fn speed(&self) -> ReplaySpeed {
        self.speed
    }

    pub fn set_speed(&mut self, speed: ReplaySpeed) {
        self.speed = speed;
        self.accum_ms = 0.0;
    }

    pub fn cycle_speed(&mut self) -> ReplaySpeed {
        self.speed = self.speed.cycle();
        self.accum_ms = 0.0;
        self.speed
    }

    pub fn interpolation_alpha(&self) -> f32 {
        if self.paused {
            return 1.0;
        }
        let step_ms = BASE_TICK_MS / self.speed.multiplier();
        ((self.accum_ms / step_ms.max(1e-3)) as f32).clamp(0.0, 1.0)
    }

    pub fn interpolated_frame(&self) -> RenderFrame<'_> {
        self.interpolator.frame_f32(self.interpolation_alpha())
    }

    /// Seeks to `target_tick` (`0..=total_ticks`) in at most 111 replay steps (including VFX prewarm) using the nearest
    /// preceding 100-tick keyframe, resetting `Interpolator` cleanly.
    pub fn seek_to_tick(&mut self, target_tick: u32) {
        let clamped = target_tick.min(self.replay.total_ticks);
        let warm_start = clamped.saturating_sub(12);
        self.seek_warmup.clear();
        let kf_idx = self
            .keyframes
            .partition_point(|kf| kf.tick <= warm_start)
            .saturating_sub(1);
        let kf = &self.keyframes[kf_idx];

        let Ok(mut restored) = Battle::from_state_bytes(&kf.state_bytes) else {
            return;
        };
        let tank_count = restored.tanks().len().min(MAX_TANKS);
        for slot in 0..tank_count {
            restored.set_mouse_aim(slot, kf.active_aim[slot].0);
            // TTST already contains the authoritative remote aim (including mid-round anchors).
        }

        for tick_idx in kf.tick..clamped {
            if tick_idx == warm_start { self.seek_warmup.push(restored.snapshot()); }
            if !self.replay.step_indexed_tick(
                &self.actions,
                &mut restored,
                tick_idx,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                break;
            }
            if tick_idx >= warm_start { self.seek_warmup.push(restored.snapshot()); }
        }

        self.battle = restored;
        self.current_tick = clamped;
        self.accum_ms = 0.0;
        self.interpolator = Interpolator::new(&self.battle);
    }

    /// Baseline snapshot plus at most 12 visual-only steps; no audio or gameplay events are replayed.
    pub fn take_seek_warmup(&mut self) -> Vec<RenderSnapshot> {
        std::mem::take(&mut self.seek_warmup)
    }

    pub fn step_forward_one(&mut self) {
        self.paused = true;
        self.accum_ms = 0.0;
        if self.current_tick < self.replay.total_ticks {
            let tick_idx = self.current_tick;
            if self.replay.step_indexed_tick(
                &self.actions,
                &mut self.battle,
                tick_idx,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                self.current_tick += 1;
                self.interpolator = Interpolator::new(&self.battle);
            }
        }
    }

    pub fn step_backward_one(&mut self) {
        self.paused = true;
        self.accum_ms = 0.0;
        let prev = self.current_tick.saturating_sub(1);
        self.seek_to_tick(prev);
    }

    pub fn toggle_play_pause(&mut self) {
        if self.current_tick >= self.replay.total_ticks {
            self.seek_to_tick(0);
            self.paused = false;
            return;
        }
        self.paused = !self.paused;
        self.accum_ms = 0.0;
    }

    /// Advances replay playback (`40.0 / speed.multiplier()` ms per tick), returning every
    /// committed tick's `(snapshot, authoritative_events, applied_inputs)` for VFX, audio,
    /// and kill-feed consumers.
    pub fn advance_playback_ms(&mut self, dt_ms: f64) -> Vec<ReplayStepInfo> {
        if self.paused || !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Vec::new();
        }
        self.bar_idle_ms = (self.bar_idle_ms + dt_ms).min(BAR_AUTOHIDE_MS * 2.0);

        if self.current_tick >= self.replay.total_ticks {
            self.paused = true;
            self.accum_ms = 0.0;
            return Vec::new();
        }

        let step_ms = BASE_TICK_MS / self.speed.multiplier();
        self.accum_ms = (self.accum_ms + dt_ms).min(MAX_PLAYBACK_CATCHUP_MS.max(step_ms));
        let mut committed = Vec::new();

        while self.accum_ms >= step_ms && self.current_tick < self.replay.total_ticks {
            self.accum_ms -= step_ms;
            let tick_idx = self.current_tick;
            if !self.replay.step_indexed_tick(
                &self.actions,
                &mut self.battle,
                tick_idx,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                self.paused = true;
                self.accum_ms = 0.0;
                break;
            }
            self.current_tick += 1;
            self.interpolator.advance(&self.battle);
            committed.push((
                self.interpolator.current().clone(),
                self.battle.last_events().to_vec(),
                self.inputs_scratch.clone(),
            ));
        }

        if self.current_tick >= self.replay.total_ticks {
            self.paused = true;
            self.accum_ms = 0.0;
        }

        committed
    }

    // --- Light-4399 Floating Replay Control Bottom Bar & Pointer Hit-Testing ---

    fn bar_geom(&self, viewport: Viewport) -> BarGeometry {
        let arena = crate::render::layout::side_layout(viewport, self.snapshot()).map(|l| l.arena);
        BarGeometry::compute_for(viewport, arena)
    }

    /// The control bar shows while paused, under the pointer, and for a few seconds after
    /// any pointer activity.
    pub fn bar_visible(&self) -> bool {
        self.paused || self.hovered.is_some() || self.bar_idle_ms < BAR_AUTOHIDE_MS
    }

    /// Brings the folded control bar back (pointer move, tap, key press).
    pub fn note_activity(&mut self) {
        self.bar_idle_ms = 0.0;
    }

    pub fn bar_contains(&self, css_x: f32, css_y: f32, viewport: Viewport) -> bool {
        self.bar_visible() && self.bar_geom(viewport).card_css.contains(css_x, css_y)
    }

    /// Hit-tests the floating replay control bar, immediately applies playback/seek/speed
    /// state transitions to `self` (except [`ReplayBarAction::ExitReplay`], which is handled by
    /// the outer session/UI coordinator), and returns the triggered [`ReplayBarAction`].
    pub fn on_bar_pointer_down(
        &mut self,
        css_x: f32,
        css_y: f32,
        viewport: Viewport,
    ) -> Option<ReplayBarAction> {
        let was_visible = self.bar_visible();
        self.note_activity();
        let geom = self.bar_geom(viewport);
        if !was_visible || !geom.card_css.contains(css_x, css_y) {
            return None;
        }
        let (lx, ly) = geom.css_to_local(css_x, css_y);
        self.hovered = hit_test_hover_target(lx, ly);

        let action = match self.hovered? {
            BarHoverTarget::Play => {
                self.toggle_play_pause();
                ReplayBarAction::TogglePlay
            }
            BarHoverTarget::StepBack => {
                self.step_backward_one();
                ReplayBarAction::StepBack
            }
            BarHoverTarget::StepForward => {
                self.step_forward_one();
                ReplayBarAction::StepForward
            }
            BarHoverTarget::Timeline => {
                let tick = match self.kill_marker_near(lx) {
                    Some(kill) => Self::kill_jump_target(kill),
                    _ => geom.tick_at_local_x(lx, self.replay.total_ticks),
                };
                self.paused = true;
                self.seek_to_tick(tick);
                ReplayBarAction::SeekTick(tick)
            }
            BarHoverTarget::Speed => {
                self.cycle_speed();
                ReplayBarAction::CycleSpeed
            }
            BarHoverTarget::Exit => ReplayBarAction::ExitReplay,
        };
        Some(action)
    }

    /// Updates bar hover highlight and, when `dragging_timeline == true`, scrubs the replay to
    /// the pointer's timeline X coordinate and returns `Some(new_tick)`.
    pub fn on_bar_pointer_move(
        &mut self,
        css_x: f32,
        css_y: f32,
        dragging_timeline: bool,
        viewport: Viewport,
    ) -> Option<u32> {
        self.note_activity();
        let geom = self.bar_geom(viewport);
        let (lx, ly) = geom.css_to_local(css_x, css_y);
        self.hovered = if geom.card_css.contains(css_x, css_y) {
            hit_test_hover_target(lx, ly)
        } else {
            None
        };

        if dragging_timeline {
            let tick = geom.tick_at_local_x(lx, self.replay.total_ticks);
            self.paused = true;
            if tick != self.current_tick {
                self.seek_to_tick(tick);
            }
            return Some(tick);
        }
        None
    }

    pub fn draw_replay_bar(&self, painter: &mut dyn Painter, viewport: Viewport) {
        // Bottom floating light-4399 control bar in logical `740x42` coordinates.
        let geom = self.bar_geom(viewport);
        if !self.bar_visible() {
            // Folded: a thin progress line where the bar's timeline would be.
            let total = self.replay.total_ticks.max(1) as f32;
            let frac = (self.current_tick as f32 / total).clamp(0.0, 1.0);
            let r = geom.card_css;
            let y = r.y + r.h - 3.0;
            painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
            painter.fill_rounded_rect(r.x, y, r.w, 3.0, 1.5, Rgba::rgb(COL_TRACK_BG).with_alpha(150));
            painter.fill_rounded_rect(r.x, y, r.w * frac, 3.0, 1.5, Rgba::rgb(COL_BLUE_ACTION).with_alpha(200));
            for (i, &kt) in self.kill_ticks.iter().enumerate() {
                let kx = r.x + r.w * (kt as f32 / total).clamp(0.0, 1.0);
                painter.fill_rect(kx - 1.0, y - 2.0, 2.0, 5.0, Rgba::rgb(self.kill_marker_rgb(i)).with_alpha(220));
            }
            painter.set_transform(Affine2d::IDENTITY);
            return;
        }
        painter.set_transform(geom.local_to_backing(viewport.dpr));

        // Soft drop shadow + crisp white rounded card + slate border
        painter.fill_rounded_rect(
            0.0,
            2.5,
            BAR_LOGICAL_W,
            BAR_LOGICAL_H,
            10.0,
            Rgba::rgba(0x0F172A, 34),
        );
        painter.fill_rounded_rect(
            0.0,
            0.0,
            BAR_LOGICAL_W,
            BAR_LOGICAL_H,
            10.0,
            Rgba::rgb(COL_BAR_BG),
        );
        painter.stroke_rounded_rect(
            0.0,
            0.0,
            BAR_LOGICAL_W,
            BAR_LOGICAL_H,
            10.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.1),
        );

        // Button 1: Play / Pause
        self.draw_play_button(painter);

        // Buttons 2 & 3: Vector Step Back `|<` & Step Forward `>|`
        for (rect, is_back, hover_target) in [
            (RECT_STEP_BACK, true, BarHoverTarget::StepBack),
            (RECT_STEP_FWD, false, BarHoverTarget::StepForward),
        ] {
            let (bg, fg, border) = if self.hovered == Some(hover_target) {
                (COL_SUB_BG, COL_TEXT_MAIN, 0x94A3B8)
            } else {
                (COL_BAR_BG, COL_TEXT_MAIN, COL_BORDER)
            };
            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.0, Rgba::rgb(bg));
            painter.stroke_rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                6.0,
                Rgba::rgb(border),
                StrokeStyle::solid(1.0),
            );
            let (cx, cy) = rect.center();
            let icon_col = Rgba::rgb(fg);
            if is_back {
                painter.fill_rounded_rect(cx - 5.2, cy - 4.6, 1.8, 9.2, 0.6, icon_col);
                let tri = [
                    PathCmd::MoveTo(cx + 4.8, cy - 4.6),
                    PathCmd::LineTo(cx - 2.4, cy),
                    PathCmd::LineTo(cx + 4.8, cy + 4.6),
                    PathCmd::Close,
                ];
                painter.fill_path(&tri, icon_col);
            } else {
                painter.fill_rounded_rect(cx + 3.4, cy - 4.6, 1.8, 9.2, 0.6, icon_col);
                let tri = [
                    PathCmd::MoveTo(cx - 4.8, cy - 4.6),
                    PathCmd::LineTo(cx + 2.4, cy),
                    PathCmd::LineTo(cx - 4.8, cy + 4.6),
                    PathCmd::Close,
                ];
                painter.fill_path(&tri, icon_col);
            }
        }

        // Timeline track + progress fill + red `kill_ticks` markers + playhead knob
        self.draw_timeline_track(painter);

        // Time & Tick readout (`04.8s / 12.0s` + `120 / 300 帧`)
        self.draw_time_readout(painter);

        // Speed capsule
        let (speed_label, speed_colors) = {
            let hov = self.hovered == Some(BarHoverTarget::Speed);
            let active_non_1x = self.speed != ReplaySpeed::X100;
            let colors = if active_non_1x {
                (
                    if hov { 0xE8EAED } else { COL_BLUE_TINT },
                    COL_BLUE_HOVER,
                    Some(COL_BLUE_ACTION),
                )
            } else if hov {
                (COL_SUB_BG, COL_TEXT_MAIN, Some(0x94A3B8))
            } else {
                (COL_SUB_BG, COL_TEXT_MAIN, Some(COL_BORDER))
            };
            (self.speed.label(), colors)
        };
        draw_bar_pill(painter, RECT_SPEED, speed_label, 11.8, speed_colors);

        // Exit button
        let exit_hov = self.hovered == Some(BarHoverTarget::Exit);
        draw_bar_pill(
            painter,
            RECT_EXIT,
            "退出",
            11.8,
            if exit_hov {
                (COL_RED_TINT, COL_RED_4399, Some(COL_RED_4399))
            } else {
                (COL_BAR_BG, COL_TEXT_MAIN, Some(COL_BORDER))
            },
        );

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_play_button(&self, painter: &mut dyn Painter) {
        let hov = self.hovered == Some(BarHoverTarget::Play);
        let bg = if self.paused {
            if hov { COL_RED_HOVER } else { COL_RED_4399 }
        } else if hov {
            COL_INK_HOVER
        } else {
            COL_INK_DARK
        };
        painter.fill_rounded_rect(
            RECT_PLAY.x,
            RECT_PLAY.y,
            RECT_PLAY.w,
            RECT_PLAY.h,
            6.5,
            Rgba::rgb(bg),
        );
        let (cx, cy) = RECT_PLAY.center();
        if self.paused {
            let tri = [
                PathCmd::MoveTo(cx - 4.0, cy - 5.5),
                PathCmd::LineTo(cx + 6.0, cy),
                PathCmd::LineTo(cx - 4.0, cy + 5.5),
                PathCmd::Close,
            ];
            painter.fill_path(&tri, Rgba::WHITE);
        } else {
            painter.fill_rounded_rect(cx - 5.2, cy - 5.5, 3.4, 11.0, 1.0, Rgba::WHITE);
            painter.fill_rounded_rect(cx + 1.8, cy - 5.5, 3.4, 11.0, 1.0, Rgba::WHITE);
        }
    }

    fn draw_timeline_track(&self, painter: &mut dyn Painter) {
        painter.fill_rounded_rect(
            TRACK_LOCAL_X,
            TRACK_LOCAL_Y,
            TRACK_LOCAL_W,
            TRACK_LOCAL_H,
            3.0,
            Rgba::rgb(COL_TRACK_BG),
        );

        let total = self.replay.total_ticks.max(1) as f32;
        let frac = (self.current_tick.min(self.replay.total_ticks) as f32 / total).clamp(0.0, 1.0);
        let fill_w = TRACK_LOCAL_W * frac;
        if fill_w > 0.5 {
            let fill_rgb = COL_BLUE_ACTION;
            painter.fill_rounded_rect(
                TRACK_LOCAL_X,
                TRACK_LOCAL_Y,
                fill_w,
                TRACK_LOCAL_H,
                3.0,
                Rgba::rgb(fill_rgb),
            );
        }

        // Kill markers along the scrubber timeline, in the killer's color (red when unknown).
        for (i, &kt) in self.kill_ticks.iter().enumerate() {
            let k_frac = (kt as f32 / total).clamp(0.0, 1.0);
            let mx = TRACK_LOCAL_X + k_frac * TRACK_LOCAL_W;
            let rgb = self.kill_marker_rgb(i);
            painter.fill_rounded_rect(
                mx - 1.1,
                TRACK_LOCAL_Y - 4.0,
                2.2,
                TRACK_LOCAL_H + 8.0,
                1.0,
                Rgba::rgba(rgb, 236),
            );
            painter.fill_circle(mx, TRACK_LOCAL_Y - 5.0, 2.2, Rgba::rgba(rgb, 236));
        }

        // Playhead knob
        let knob_x = TRACK_LOCAL_X + frac * TRACK_LOCAL_W;
        let knob_y = TRACK_LOCAL_Y + TRACK_LOCAL_H * 0.5;
        let knob_r = if self.hovered == Some(BarHoverTarget::Timeline) {
            6.5
        } else {
            5.6
        };
        let ring_rgb = COL_INK_DARK;
        painter.fill_circle(knob_x, knob_y, knob_r, Rgba::rgb(ring_rgb));
        painter.fill_circle(knob_x, knob_y, knob_r * 0.5, Rgba::WHITE);
    }

    fn draw_time_readout(&self, painter: &mut dyn Painter) {
        let cur_time = format_ticks_duration(self.current_tick);
        let tot_time = format_ticks_duration(self.replay.total_ticks);
        let top_line = format!("{cur_time} / {tot_time}");
        let bot_line = format!("{}/{}帧", self.current_tick, self.replay.total_ticks);
        let cx = RECT_TIME_READOUT.x + RECT_TIME_READOUT.w * 0.5;
        draw_fitted_text(
            painter,
            &top_line,
            cx,
            RECT_TIME_READOUT.y + 10.0,
            RECT_TIME_READOUT.w - 4.0,
            TextStyle {
                size_px: 10.8,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            &bot_line,
            cx,
            RECT_TIME_READOUT.y + 23.5,
            RECT_TIME_READOUT.w - 4.0,
            TextStyle {
                size_px: 9.6,
                weight_bold: false,
                color: Rgba::rgb(COL_TEXT_MUTED),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

fn update_active_aim_for_tick<'a>(
    actions: impl Iterator<Item = &'a tank_core::ReplayTickAction>,
    active_aim: &mut ActiveAimSlots,
) {
    for act in actions {
        match &act.kind {
            ReplayActionKind::ClearAim { slot } => {
                let s = usize::from(*slot);
                if s < MAX_TANKS {
                    active_aim[s] = (None, None);
                }
            }
            ReplayActionKind::MouseAim { slot, x, y } => {
                let s = usize::from(*slot);
                if s < MAX_TANKS {
                    let pt = Point::new(f64::from(*x), f64::from(*y));
                    active_aim[s] = (Some(pt), Some(pt));
                }
            }
            ReplayActionKind::RemoteAim { slot, x, y } => {
                let s = usize::from(*slot);
                if s < MAX_TANKS {
                    let pt = Point::new(f64::from(*x), f64::from(*y));
                    active_aim[s] = (None, Some(pt));
                }
            }
            _ => {}
        }
    }
}

fn hit_test_hover_target(lx: f32, ly: f32) -> Option<BarHoverTarget> {
    if RECT_PLAY.contains(lx, ly) {
        Some(BarHoverTarget::Play)
    } else if RECT_STEP_BACK.contains(lx, ly) {
        Some(BarHoverTarget::StepBack)
    } else if RECT_STEP_FWD.contains(lx, ly) {
        Some(BarHoverTarget::StepForward)
    } else if RECT_TIMELINE_HIT.contains(lx, ly) {
        Some(BarHoverTarget::Timeline)
    } else if RECT_SPEED.contains(lx, ly) {
        Some(BarHoverTarget::Speed)
    } else if RECT_EXIT.contains(lx, ly) {
        Some(BarHoverTarget::Exit)
    } else {
        None
    }
}

fn format_ticks_duration(ticks: u32) -> String {
    let total_sec = (ticks as f64) / 25.0;
    if total_sec < 60.0 {
        format!("{total_sec:04.1}s")
    } else {
        let mins = (total_sec / 60.0).floor() as u32;
        let secs = (total_sec % 60.0).floor() as u32;
        format!("{mins}:{secs:02}")
    }
}

fn draw_bar_pill(
    painter: &mut dyn Painter,
    rect: BarRect,
    label: &str,
    font_px: f32,
    colors: (u32, u32, Option<u32>),
) {
    let (bg, fg, border_opt) = colors;
    painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.5, Rgba::rgb(bg));
    if let Some(border_rgb) = border_opt {
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            6.5,
            Rgba::rgb(border_rgb),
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
            size_px: font_px,
            weight_bold: true,
            color: Rgba::rgb(fg),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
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
        style.size_px = (style.size_px * (max_width / measured)).max(7.2);
    }
    painter.draw_text(text, x, y, style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{
        encode_input, BattleSettings, Cell, Maze, RoundRecorder, TankPose, WeaponKind,
    };

    /// Records a >130-tick `.ttrep` v2 replay featuring stationary & moving Classic Mouse aim
    /// across the tick-100 keyframe boundary, `TeamSay` team messages, sandbox weapon switch,
    /// and a confirmed tank kill.
    fn record_v2_replay_with_kill_mouse_and_teamsay() -> (Vec<u8>, Vec<(u32, Vec<u8>)>) {
        // Open 6x3 arena so P0 and P1 have clear sightlines and room to maneuver >130 ticks.
        let mut passages = Vec::new();
        for x in 0..6u32 {
            for y in 0..3u32 {
                if x + 1 < 6 {
                    passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < 3 {
                    passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        let maze = Maze::from_passages(6, 3, &passages).expect("open test maze");
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(0, 1)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(5, 1)).unwrap(), 270.0),
        ];
        let mut battle =
            Battle::new(maze, BattleSettings::default(), &spawns).expect("valid battle");
        let mut recorder = RoundRecorder::start(
            &battle,
            0x4399_2026,
            None,
            vec!["红方车长".to_owned(), "Laika 靶车".to_owned()],
        );

        let target_pos = battle.tanks()[1].pose().position;
        let mut state_by_tick: Vec<(u32, Vec<u8>)> = Vec::with_capacity(145);
        state_by_tick.push((0, battle.to_state_bytes()));

        let mut hits = Vec::new();
        for tick in 0..140u32 {
            // Stationary Classic Mouse aim set at tick 70 and held across keyframe tick 100!
            if tick == 10 {
                recorder.record_team_say(0, "准备侧翼包抄！");
            }
            if tick == 70 {
                let aim = Point::new(target_pos.x, target_pos.y);
                battle.set_mouse_aim(0, Some(aim));
                battle.set_remote_aim(0, Some(aim));
                recorder.record_mouse_aim(0, 1, aim.x as f32, aim.y as f32);
            }
            if tick == 112 {
                recorder.record_team_say(1, "收到，开火击毁！");
                let _ = battle.debug_set_weapon(0, WeaponKind::Laser);
                recorder.record_pre_action(ReplayActionKind::SetWeapon {
                    slot: 0,
                    weapon_id: 1,
                });
            }

            let p0 = TankInput {
                forward: (70..95).contains(&tick),
                left: tick < 30,
                fire: tick == 113,
                ..TankInput::default()
            };
            let p1 = TankInput {
                right: tick % 9 < 3 && tick < 60,
                ..TankInput::default()
            };

            let bytes = [encode_input(p0), encode_input(p1)];
            recorder.record_tick_inputs(&bytes);
            battle.step_into(&[p0, p1], &mut hits).expect("step battle");
            state_by_tick.push((tick + 1, battle.to_state_bytes()));
        }

        let replay = recorder.build_replay(1).expect("build v2 replay");
        assert_eq!(replay.team_messages().len(), 2);
        let raw = replay.encode().expect("encode v2 replay");
        (raw, state_by_tick)
    }

    #[test]
    fn v2_replay_keyframes_kills_seek_and_steps_match_the_recording() {
        let (raw, ground_truth_states) = record_v2_replay_with_kill_mouse_and_teamsay();
        let mut player = ReplayPlayer::from_ttrep_bytes(&raw).expect("decode v2 replay");

        assert_eq!(player.current_tick(), 0);
        assert_eq!(player.total_ticks(), 140);
        assert_eq!(player.keyframe_count(), 2); // tick 0 and tick 100
        assert!(!player.kill_ticks().is_empty(), "must extract kill_ticks");
        assert_eq!(
            player.player_names(),
            &["红方车长".to_owned(), "Laika 靶车".to_owned()]
        );
        assert_eq!(player.raw_bytes().map(<[u8]>::len), Some(raw.len()));
        assert_eq!(player.replay().team_messages().len(), 2);

        // 1. Seek across the 100-tick keyframe boundary (where stationary MouseAim from tick 70 is active!)
        // and verify 100% byte-for-byte match against continuous ground truth!
        for check_tick in [0u32, 42, 85, 100, 108, 114, 139, 140, 75] {
            player.seek_to_tick(check_tick);
            assert_eq!(player.current_tick(), check_tick);
            let warm = player.take_seek_warmup();
            if check_tick > 0 {
                assert_eq!(warm.len(), check_tick.min(12) as usize + 1);
                assert_eq!(warm.last().unwrap().tick(), player.snapshot().tick());
                assert!(warm.windows(2).all(|w| w[0].tick() + 1 == w[1].tick()));
            }
            let expected = &ground_truth_states[check_tick as usize].1;
            assert_eq!(
                &player.battle().to_state_bytes(),
                expected,
                "seek_to_tick({check_tick}) must match ground-truth state bytes bit-for-bit"
            );
        }

        // 2. Single-step forward and backward around a kill tick.
        let kill_tick = player.kill_ticks()[0];
        player.seek_to_tick(kill_tick - 1);
        player.step_forward_one();
        assert!(player.is_paused());
        assert_eq!(player.current_tick(), kill_tick);
        assert_eq!(
            player.battle().to_state_bytes(),
            ground_truth_states[kill_tick as usize].1
        );

        player.step_backward_one();
        assert_eq!(player.current_tick(), kill_tick - 1);
        assert_eq!(
            player.battle().to_state_bytes(),
            ground_truth_states[(kill_tick - 1) as usize].1
        );

        // 4. Playing to end and pressing play/Space automatically rewinds to tick 0.
        player.seek_to_tick(player.total_ticks());
        player.set_paused(true);
        player.toggle_play_pause();
        assert_eq!(player.current_tick(), 0);
        assert!(!player.is_paused());

        // 5. Exercise floating control bar hit-testing, scrubbing, speed cycle and exit.
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let geom = player.bar_geom(vp);
        let local_to_css = |lx: f32, ly: f32| -> (f32, f32) {
            (
                geom.card_css.x + lx * geom.scale,
                geom.card_css.y + ly * geom.scale,
            )
        };

        let (tx, ty) = local_to_css(TRACK_LOCAL_X + TRACK_LOCAL_W * 0.5, TRACK_LOCAL_Y);
        assert!(player.bar_contains(tx, ty, vp));
        assert_eq!(
            player.on_bar_pointer_down(tx, ty, vp),
            Some(ReplayBarAction::SeekTick(70))
        );
        assert_eq!(player.current_tick(), 70);

        let (tx2, ty2) = local_to_css(TRACK_LOCAL_X + TRACK_LOCAL_W * 0.75, TRACK_LOCAL_Y);
        assert_eq!(player.on_bar_pointer_move(tx2, ty2, true, vp), Some(105));
        assert_eq!(player.current_tick(), 105);

        let (sx, sy) = RECT_SPEED.center();
        let (sx_css, sy_css) = local_to_css(sx, sy);
        assert_eq!(
            player.on_bar_pointer_down(sx_css, sy_css, vp),
            Some(ReplayBarAction::CycleSpeed)
        );
        assert_eq!(player.speed(), ReplaySpeed::X200);

        let (ex, ey) = RECT_EXIT.center();
        let (ex_css, ey_css) = local_to_css(ex, ey);
        assert_eq!(
            player.on_bar_pointer_down(ex_css, ey_css, vp),
            Some(ReplayBarAction::ExitReplay)
        );
    }

    #[test]
    fn kill_markers_know_the_killer_and_arrows_jump_to_the_run_up() {
        let (raw, _) = record_v2_replay_with_kill_mouse_and_teamsay();
        let mut player = ReplayPlayer::from_ttrep_bytes(&raw).expect("decode v2 replay");
        let kills = player.kill_ticks().to_vec();
        assert_eq!(player.kill_owners.len(), kills.len());
        assert!(kills.windows(2).all(|w| w[0] < w[1]), "one sorted entry per tick");
        let first = kills[0];
        let owner = player.kill_owners[0].expect("the first kill has a killer");
        assert!(owner < 2);

        let landing = ReplayPlayer::kill_jump_target(first);
        assert_eq!(player.jump_to_kill(true), Some(landing));
        assert!(player.is_paused());
        assert_eq!(player.current_tick(), landing);
        // Pressing back while watching that run-up goes further back, and there is nothing earlier.
        assert_eq!(player.jump_to_kill(false), None);
        player.seek_to_tick(player.total_ticks());
        assert_eq!(player.jump_to_kill(true), None);
        assert_eq!(
            player.jump_to_kill(false),
            Some(ReplayPlayer::kill_jump_target(*kills.last().unwrap()))
        );

        // A click right on a marker lands on its run-up instead of the raw spot.
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let geom = player.bar_geom(vp);
        let total = player.total_ticks() as f32;
        let lx = TRACK_LOCAL_X + first as f32 / total * TRACK_LOCAL_W + 2.0;
        assert_eq!(player.kill_marker_near(lx), Some(first));
        let cx = geom.card_css.x + lx * geom.scale;
        let cy = geom.card_css.y + (TRACK_LOCAL_Y + TRACK_LOCAL_H * 0.5) * geom.scale;
        player.note_activity();
        assert_eq!(
            player.on_bar_pointer_down(cx, cy, vp),
            Some(ReplayBarAction::SeekTick(landing))
        );
        assert_eq!(player.current_tick(), landing);
    }
}

#[cfg(test)]
mod t8_anchor_tests {
    use super::*;
    use tank_core::{RoundRecorder,BattleOptions,WeaponKind};
    #[test]
    fn remote_latch_is_consistent_across_reset_reanchor_and_seek() {
        let mut b=Battle::new_configured_round(2,BattleOptions::default(),None,78,false,false).unwrap();
        let p=Point::new(317.,191.);
        b.set_remote_aim(0,Some(p));
        let mut rec=RoundRecorder::start(&b,78,None,vec![]);
        let mut expected=vec![b.to_state_bytes()];
        for t in 0..135 {
            if t==2 {b.set_remote_aim(0,None);rec.record_mouse_aim(0,0,0.,0.);}
            if t==5 || t==8 {
                if t==8 { b.debug_set_weapon(0,WeaponKind::RcMissile);
                    rec.record_pre_action(ReplayActionKind::SetWeapon{slot:0,weapon_id:5});}
                b.set_remote_aim(0,Some(p)); rec.record_mouse_aim(0,2,p.x as f32,p.y as f32);
            }
            rec.record_tick_inputs(&[0,0]); b.step(&[TankInput::default();2]).unwrap();
            expected.push(b.to_state_bytes());
        }
        let rep=rec.build_replay(1).unwrap();
        let mut seq=rep.build_battle().unwrap();let(mut inputs,mut hits)=(vec![],vec![]);
        for i in 0..135 {assert!(rep.step_replay_tick(&mut seq,i,&mut inputs,&mut hits));assert_eq!(seq.to_state_bytes(),expected[i as usize+1]);}
        let mut player=ReplayPlayer::from_decoded(rep).unwrap();
        for i in [135,0,1,3,9,120,8,135] {player.seek_to_tick(i); assert_eq!(player.battle().to_state_bytes(),expected[i as usize]);}
    }
}
