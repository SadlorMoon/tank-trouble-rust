//! Pure-Rust local match session kernel (`GameSession`) driving 25 Hz fixed-step simulation,
//! high-refresh interpolation, 2～8P free-team formation (`teams: Vec<Option<u8>>`, zero implicit
//! 6P 3v3, full friendly fire), dual-keyzone + touch human input merging, fair `visible_for(None)`
//! `LaikaBot` AI decisions, `SpectatorHud` overhead labels & kill feed (no tank trails),
//! `SoundTracker` cues, brawl crate pacing, round outcome banners, and `.ttrep` v2 auto-archiving.

use tank_ai::{LaikaBot, LaikaStatus, WorldThreats};
use tank_core::{
    encode_input, Battle, BattleSettings, CrateSettings, EquipmentKind, Hit, MazeOptions,
    RenderSnapshot, ReplayActionKind, RoundPhase, RoundRecorder, TankInput, WeaponKind,
    MAX_PLAYABLE_TANKS,
};

use crate::audio::{SoundCue, SoundTracker};
use crate::input::Keyboard;
use crate::interpolate::Interpolator;
use crate::mouse::{MouseController, MouseMode, MouseTickOutput};
use crate::painter::{Painter, Viewport};
use crate::render::{arena_origin, ArenaCamera, RenderOptions, SceneRenderer, TankColors};
use crate::spectator_hud::{LabelMode, SpectatorHud};
use crate::touch::TouchController;
use crate::{BusyFrameCounts, RawAssetPack};

const TICK_MS: f64 = 40.0;
const MAX_ACCUM_MS: f64 = 160.0;
const MIN_PARTIAL_REPLAY_TICKS: u32 = 25;
const MAX_COMPLETED_REPLAYS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuelPreset {
    #[default]
    VsLaika,
    LocalTwo,
    LocalThree,
    LaikaWatch,
}

impl DuelPreset {
    pub const ALL: [Self; 4] = [
        Self::VsLaika,
        Self::LocalTwo,
        Self::LocalThree,
        Self::LaikaWatch,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::VsLaika => "单机挑战 AI",
            Self::LocalTwo => "双人同屏对战",
            Self::LocalThree => "三人同屏混战",
            Self::LaikaWatch => "双 AI 观战演练",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::VsLaika => "1P vs AI",
            Self::LocalTwo => "1P vs 2P",
            Self::LocalThree => "3P 同屏",
            Self::LaikaWatch => "AI 观战",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::VsLaika => "WASD/方向键/触屏 或 4399 经典鼠标直面对决 AI",
            Self::LocalTwo => "P1 WASD+空格/Q · P2 方向键+M 同屏零延迟对抗",
            Self::LocalThree => "P1 WASD · P2 方向键 · P3 IJKL+O（开启鼠标时 P3 由鼠标操控）",
            Self::LaikaWatch => "两台原版 Laika AI 自动走位博弈与道具争夺演练",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotRole {
    Human(u8), // 0 = P1, 1 = P2, 2 = P3
    Laika,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FramePacing {
    #[default]
    Auto,
    Hz120,
    Hz90,
    Hz60,
    Hz25,
}

impl FramePacing {
    pub const fn cycle(self) -> Self {
        match self {
            Self::Auto => Self::Hz120,
            Self::Hz120 => Self::Hz90,
            Self::Hz90 => Self::Hz60,
            Self::Hz60 => Self::Hz25,
            Self::Hz25 => Self::Auto,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Auto => "高刷:自适应",
            Self::Hz120 => "帧率:120Hz",
            Self::Hz90 => "帧率:90Hz",
            Self::Hz60 => "帧率:60Hz",
            Self::Hz25 => "原版:25Hz",
        }
    }

    pub const fn as_id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Hz120 => "120",
            Self::Hz90 => "90",
            Self::Hz60 => "60",
            Self::Hz25 => "25",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "auto" | "Auto" => Some(Self::Auto),
            "120" | "Hz120" => Some(Self::Hz120),
            "90" | "Hz90" => Some(Self::Hz90),
            "60" | "Hz60" => Some(Self::Hz60),
            "25" | "Hz25" => Some(Self::Hz25),
            _ => None,
        }
    }

    pub const fn min_frame_interval_ms(self) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Hz120 => Some(1000.0 / 125.0),
            Self::Hz90 => Some(1000.0 / 94.0),
            Self::Hz60 => Some(1000.0 / 63.0),
            Self::Hz25 => Some(40.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchSetup {
    pub preset: DuelPreset,
    pub slots: Vec<SlotRole>,
    pub player_names: Vec<String>,
    /// Per-slot team assignment:
    ///
    /// - `None` = independent free-for-all tank
    /// - `Some(0..=7)` = Red / Blue / Green / Yellow / Purple / Cyan / Pink / Teal
    ///
    /// When all entries are `None`, `custom_teams` is NOT set on `Battle` (pure FFA even at 6 tanks).
    /// When at least one entry is `Some(t)`, every `None` slot receives a unique non-conflicting team ID.
    pub teams: Vec<Option<u8>>,
    /// Old additive timer only; true exclusively for old tag-8 compatibility.
    pub brawl: bool,
    pub mode: tank_core::MatchMode,
    pub large_maze: bool,
    pub max_bullets: usize,
    pub crate_max: usize,
    pub crate_interval_mult: f64,
    pub use_smooth_collision: bool,
    pub seed: u64,
}

impl MatchSetup {
    pub fn from_preset(
        preset: DuelPreset,
        brawl: bool,
        large_maze: bool,
        max_bullets: usize,
        seed: u64,
    ) -> Self {
        let (slots, player_names) = match preset {
            DuelPreset::VsLaika => (
                vec![SlotRole::Human(0), SlotRole::Laika],
                vec!["玩家 1".to_owned(), "Laika AI".to_owned()],
            ),
            DuelPreset::LocalTwo => (
                vec![SlotRole::Human(0), SlotRole::Human(1)],
                vec!["玩家 1".to_owned(), "玩家 2".to_owned()],
            ),
            DuelPreset::LocalThree => (
                vec![SlotRole::Human(0), SlotRole::Human(1), SlotRole::Human(2)],
                vec![
                    "玩家 1".to_owned(),
                    "玩家 2".to_owned(),
                    "玩家 3".to_owned(),
                ],
            ),
            DuelPreset::LaikaWatch => (
                vec![SlotRole::Laika, SlotRole::Laika],
                vec!["Laika 1".to_owned(), "Laika 2".to_owned()],
            ),
        };
        let count = slots.len();
        Self {
            preset,
            slots,
            player_names,
            teams: vec![None; count],
            mode: if brawl {tank_core::MatchMode::Brawl} else {tank_core::MatchMode::Classic},
            brawl:false,
            large_maze,
            max_bullets: max_bullets.clamp(1, 10),
            crate_max: 3,
            crate_interval_mult: 1.0,
            use_smooth_collision: true,
            seed,
        }
    }
}

/// Counts how many distinct factions exist among `teams[..count]`, where each `None`
/// counts as its own independent 1-tank faction and each `Some(t % 8)` groups teammates.
pub fn count_distinct_factions(teams: &[Option<u8>], count: usize) -> usize {
    let n = count.min(teams.len());
    let mut explicit_mask = 0u8;
    let mut solo_count = 0usize;
    for item in teams.iter().take(n) {
        match *item {
            Some(tid) => explicit_mask |= 1u8 << (tid % 8),
            None => solo_count += 1,
        }
    }
    (explicit_mask.count_ones() as usize) + solo_count
}

/// Resolves `teams[..count]` into an explicit `Battle::set_custom_teams` slice when at least
/// one slot has `Some(0..=7)`. Returns `None` when all slots are `None` (pure FFA).
pub fn resolve_custom_teams(teams: &[Option<u8>], count: usize) -> Option<Vec<u8>> {
    if count < 2 {
        return None;
    }
    let any_explicit = (0..count).any(|i| teams.get(i).copied().flatten().is_some());
    if !any_explicit {
        return None;
    }

    let mut used = [false; 16];
    for i in 0..count {
        if let Some(tid) = teams.get(i).copied().flatten() {
            used[usize::from(tid % 8)] = true;
        }
    }

    let mut resolved = Vec::with_capacity(count);
    let mut next_cand = 0usize;
    for i in 0..count {
        if let Some(tid) = teams.get(i).copied().flatten() {
            resolved.push(tid % 8);
        } else {
            while next_cand < used.len() && used[next_cand] {
                next_cand += 1;
            }
            let assigned = if next_cand < used.len() {
                used[next_cand] = true;
                next_cand as u8
            } else {
                (8 + i) as u8
            };
            resolved.push(assigned);
        }
    }

    // `Battle::set_custom_teams` requires >= 2 distinct team numbers.
    let first = resolved[0];
    if resolved.iter().all(|&t| t == first) {
        return None;
    }
    Some(resolved)
}

pub const fn team_cn_name(tid: u8) -> &'static str {
    match tid % 8 {
        0 => "红队",
        1 => "蓝队",
        2 => "绿队",
        3 => "黄队",
        4 => "紫队",
        5 => "青队",
        6 => "粉队",
        _ => "碧队",
    }
}

pub const fn team_short_label(team: Option<u8>) -> &'static str {
    match team {
        None => "独立",
        Some(tid) => match tid % 8 {
            0 => "红队",
            1 => "蓝队",
            2 => "绿队",
            3 => "黄队",
            4 => "紫队",
            5 => "青队",
            6 => "粉队",
            _ => "碧队",
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoundOutcome {
    Winner { label: String, color_rgb: u32 },
    Draw,
}

#[derive(Clone, Debug)]
pub struct RecordedLocalReplay {
    pub seq: u32,
    pub tag: String,
    pub title: String,
    pub subtitle: String,
    pub total_ticks: u32,
    pub tank_count: u8,
    pub bytes: std::sync::Arc<[u8]>,
}

pub struct GameSession {
    setup: MatchSetup,
    battle: Battle,
    interpolator: Interpolator,
    renderer: SceneRenderer,
    spectator_hud: SpectatorHud,
    sound_tracker: SoundTracker,
    sound_cues: Vec<SoundCue>,
    keyboard: Keyboard,
    mouse: MouseController,
    touch_override: Option<TankInput>,
    bots: Vec<Option<LaikaBot>>,
    threats_scratch: WorldThreats,
    hits_scratch: Vec<Hit>,
    inputs_scratch: Vec<TankInput>,
    input_bytes_scratch: Vec<u8>,
    recorder: RoundRecorder,
    replay_overflow_notice: bool,
    replay_seq: u32,
    completed_replays: Vec<std::sync::Arc<[u8]>>,
    recorded_entries: Vec<RecordedLocalReplay>,
    pending_upload_replays: Vec<(String, std::sync::Arc<[u8]>)>,
    next_brawl_crate_tick: Option<u64>,
    round_start_tick: u64,
    accum_ms: f64,
    pacing: FramePacing,
    audio_muted: bool,
    use_skin: bool,
    show_probes: bool,
    /// Display-only fading line behind bullets (settings → 子弹轨迹). Off by default.
    bullet_trails: bool,
    /// Side-card pictures for the local seats, set by the app.
    pub(crate) portraits: Vec<Option<crate::portraits::PortraitPicture>>,
    /// The same pictures as files, saved into this game's replays.
    portrait_files: Vec<Option<std::sync::Arc<[u8]>>>,
    menu_paused: bool,
}

impl GameSession {
    pub fn new(seed: u64, pack: Option<&RawAssetPack>) -> Self {
        let mut setup = MatchSetup::from_preset(DuelPreset::VsLaika, false, false, 5, seed);
        normalize_setup(&mut setup);
        let (battle, fixed_maze) = build_battle_from_setup(&setup);
        let bots = build_bots_for_round(&setup, &battle);
        let recorder =
            RoundRecorder::start(&battle, setup.seed, fixed_maze, setup.player_names.clone());
        let interpolator = Interpolator::new(&battle);
        let mut renderer = SceneRenderer::new(pack);
        renderer.update_vfx(interpolator.current());
        let round_start_tick = battle.tick();

        let mut keyboard = Keyboard::new();
        // Keep `p2_human_active = true` so `ArrowKeys + KeyM` feeds `fire_presses[1]` in 1P mode too.
        keyboard.set_p2_human_active(true);

        let mut spectator_hud = SpectatorHud::new();
        sync_bot_thoughts(&mut spectator_hud, &bots, &battle, &setup.slots);

        Self {
            setup,
            battle,
            interpolator,
            renderer,
            spectator_hud,
            sound_tracker: SoundTracker::new(),
            sound_cues: Vec::with_capacity(32),
            keyboard,
            mouse: MouseController::new(),
            touch_override: None,
            bots,
            threats_scratch: WorldThreats::new(),
            hits_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            inputs_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            input_bytes_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            recorder,
            replay_seq: 0,
            completed_replays: Vec::new(),
            recorded_entries: Vec::new(),
            pending_upload_replays: Vec::new(),
            replay_overflow_notice:false,
            next_brawl_crate_tick: None,
            round_start_tick,
            accum_ms: 0.0,
            pacing: FramePacing::Auto,
            audio_muted: false,
            use_skin: true,
            show_probes: false,
            bullet_trails: false,
            portraits: Vec::new(),
            portrait_files: Vec::new(),
            menu_paused: false,
        }
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.renderer.set_skin_pack(pack);
    }

    pub fn set_skin(&mut self, skin: Option<std::sync::Arc<crate::assets::Skin>>) {
        self.renderer.set_skin(skin);
    }

    pub fn start_match(&mut self, mut setup: MatchSetup) {
        self.flush_recorder_if_at_least(MIN_PARTIAL_REPLAY_TICKS);
        normalize_setup(&mut setup);

        let (battle, fixed_maze) = build_battle_from_setup(&setup);
        let bots = build_bots_for_round(&setup, &battle);
        let recorder =
            RoundRecorder::start(&battle, setup.seed, fixed_maze, setup.player_names.clone());

        self.battle = battle;
        self.bots = bots;
        self.recorder = recorder;
        self.setup = setup;
        self.next_brawl_crate_tick = None;
        self.round_start_tick = self.battle.tick();
        self.accum_ms = 0.0;

        self.interpolator = Interpolator::new(&self.battle);
        self.renderer.forget_camera();
        self.renderer.update_vfx(self.interpolator.current());
        self.spectator_hud.clear();
        sync_bot_thoughts(&mut self.spectator_hud, &self.bots, &self.battle, &self.setup.slots);
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.sound_tracker.reset();
        self.keyboard.reset();
        self.keyboard.set_p2_human_active(true);
        self.keyboard
            .set_round_frozen(self.interpolator.current().frozen());
        self.mouse.clear_trigger_state();
    }

    pub fn restart_round(&mut self) {
        self.flush_recorder_if_at_least(MIN_PARTIAL_REPLAY_TICKS);
        if self.battle.restart_round().is_err() {
            return;
        }
        apply_teams_to_battle(&self.setup, &mut self.battle);
        self.bots = build_bots_for_round(&self.setup, &self.battle);
        self.recorder = RoundRecorder::start(
            &self.battle,
            self.setup.seed,
            fixed_maze_for(&self.setup),
            self.setup.player_names.clone(),
        );
        self.next_brawl_crate_tick = None;
        self.round_start_tick = self.battle.tick();
        self.accum_ms = 0.0;

        self.interpolator = Interpolator::new(&self.battle);
        self.renderer.forget_camera();
        self.renderer.update_vfx(self.interpolator.current());
        self.spectator_hud.clear();
        sync_bot_thoughts(&mut self.spectator_hud, &self.bots, &self.battle, &self.setup.slots);
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.sound_tracker.reset();
        self.keyboard.reset();
        self.keyboard
            .set_round_frozen(self.interpolator.current().frozen());
        self.mouse.clear_trigger_state();
    }

    /// Seals the in-progress local round if `>= 25` ticks have elapsed and re-arms `RoundRecorder`
    /// so unloading the tab or switching to Online/Replay mode never loses or duplicates a match.
    pub fn flush_partial_replay(&mut self) -> Option<(String, Vec<u8>)> {
        let entry = self.seal_recorder_entry(MIN_PARTIAL_REPLAY_TICKS)?;
        let out = (entry.tag.clone(), entry.bytes.to_vec());
        self.record_completed_entry(entry, false);
        self.recorder = RoundRecorder::start(
            &self.battle,
            self.setup.seed,
            fixed_maze_for(&self.setup),
            self.setup.player_names.clone(),
        );
        Some(out)
    }

    /// Flushes `>= 25` ticks into both memory replay list and `pending_upload_replays` before mode switches.
    pub fn flush_for_mode_switch(&mut self) {
        if let Some(entry) = self.seal_recorder_entry(MIN_PARTIAL_REPLAY_TICKS) {
            self.record_completed_entry(entry, true);
            self.recorder = RoundRecorder::start(
                &self.battle,
                self.setup.seed,
                fixed_maze_for(&self.setup),
                self.setup.player_names.clone(),
            );
        }
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.sound_tracker.reset();
    }

    pub fn setup(&self) -> &MatchSetup {
        &self.setup
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    pub fn snapshot(&self) -> &RenderSnapshot {
        self.interpolator.current()
    }

    pub fn renderer(&self) -> &SceneRenderer {
        &self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut SceneRenderer {
        &mut self.renderer
    }

    pub fn spectator_hud(&self) -> &SpectatorHud {
        &self.spectator_hud
    }

    pub fn spectator_hud_mut(&mut self) -> &mut SpectatorHud {
        &mut self.spectator_hud
    }

    pub fn label_mode(&self) -> LabelMode {
        self.spectator_hud.label_mode
    }

    pub fn set_label_mode(&mut self, mode: LabelMode) {
        self.spectator_hud.label_mode = mode;
    }

    pub fn cycle_label_mode(&mut self) -> LabelMode {
        self.spectator_hud.cycle_label_mode()
    }

    pub fn drain_sound_cues(&mut self) -> Vec<SoundCue> {
        std::mem::take(&mut self.sound_cues)
    }

    pub fn take_replay_overflow(&mut self)->bool {std::mem::take(&mut self.replay_overflow_notice)}

    pub fn drain_pending_upload_replays(&mut self) -> Vec<(String, std::sync::Arc<[u8]>)> {
        std::mem::take(&mut self.pending_upload_replays)
    }

    pub fn recorded_entries(&self) -> &[RecordedLocalReplay] {
        &self.recorded_entries
    }

    /// Sets an explicit per-tick 5-bit touch input override (useful for headless unit tests).
    /// When `None`, `step_frame_ms_with_touch` samples the live [`TouchController`] instead.
    pub fn set_touch_override(&mut self, input: Option<TankInput>) {
        self.touch_override = input;
    }

    pub fn keyboard(&self) -> &Keyboard {
        &self.keyboard
    }

    pub fn keyboard_mut(&mut self) -> &mut Keyboard {
        &mut self.keyboard
    }

    pub fn mouse(&self) -> &MouseController {
        &self.mouse
    }

    pub fn mouse_mut(&mut self) -> &mut MouseController {
        &mut self.mouse
    }

    pub fn pacing(&self) -> FramePacing {
        self.pacing
    }

    pub fn set_pacing(&mut self, pacing: FramePacing) {
        self.pacing = pacing;
    }

    pub fn cycle_pacing(&mut self) -> FramePacing {
        self.pacing = self.pacing.cycle();
        self.pacing
    }

    pub fn audio_muted(&self) -> bool {
        self.audio_muted
    }

    pub fn set_audio_muted(&mut self, muted: bool) {
        self.audio_muted = muted;
    }

    pub fn toggle_audio_muted(&mut self) -> bool {
        self.audio_muted = !self.audio_muted;
        self.audio_muted
    }

    pub fn use_skin(&self) -> bool {
        self.use_skin
    }

    pub fn set_use_skin(&mut self, use_skin: bool) {
        self.use_skin = use_skin;
    }

    pub fn toggle_use_skin(&mut self) -> bool {
        self.use_skin = !self.use_skin;
        self.use_skin
    }

    pub fn show_probes(&self) -> bool {
        self.show_probes
    }

    pub fn set_show_probes(&mut self, show_probes: bool) {
        self.show_probes = show_probes;
    }

    pub fn toggle_show_probes(&mut self) -> bool {
        self.show_probes = !self.show_probes;
        self.show_probes
    }

    pub fn bullet_trails(&self) -> bool {
        self.bullet_trails
    }

    pub fn set_bullet_trails(&mut self, on: bool) {
        self.bullet_trails = on;
    }

    pub fn show_nameplates(&self) -> bool {
        self.spectator_hud.label_mode != LabelMode::Hidden
    }

    pub fn toggle_show_nameplates(&mut self) -> bool {
        if self.spectator_hud.label_mode == LabelMode::Hidden {
            self.spectator_hud.label_mode = LabelMode::FloatingTranslucent;
            true
        } else {
            self.spectator_hud.label_mode = LabelMode::Hidden;
            false
        }
    }

    pub fn max_bullets(&self) -> usize {
        self.setup.max_bullets
    }

    pub fn set_max_bullets(&mut self, max_bullets: usize) {
        let clamped = max_bullets.clamp(1, 10);
        if self.setup.max_bullets != clamped {
            let mut updated = self.setup.clone();
            updated.max_bullets = clamped;
            self.start_match(updated);
        }
    }

    pub fn crate_max(&self) -> usize {
        self.setup.crate_max
    }

    pub fn set_crate_max(&mut self, crate_max: usize) {
        let clamped = crate_max.min(6);
        if self.setup.crate_max != clamped {
            let mut updated = self.setup.clone();
            updated.crate_max = clamped;
            self.start_match(updated);
        }
    }

    pub fn crate_interval_mult(&self) -> f64 {
        self.setup.crate_interval_mult
    }

    pub fn set_crate_interval_mult(&mut self, mult: f64) {
        let sanitized = sanitize_crate_mult(mult);
        if (self.setup.crate_interval_mult - sanitized).abs() > 1e-6 {
            let mut updated = self.setup.clone();
            updated.crate_interval_mult = sanitized;
            self.start_match(updated);
        }
    }

    pub fn use_smooth_collision(&self) -> bool {
        self.setup.use_smooth_collision
    }

    pub fn set_use_smooth_collision(&mut self, smooth: bool) {
        if self.setup.use_smooth_collision != smooth {
            let mut updated = self.setup.clone();
            updated.use_smooth_collision = smooth;
            self.start_match(updated);
        }
    }

    pub fn toggle_use_smooth_collision(&mut self) -> bool {
        let next = !self.setup.use_smooth_collision;
        self.set_use_smooth_collision(next);
        next
    }

    pub fn brawl_enabled(&self) -> bool {
        self.setup.brawl || self.battle.next_mode()==tank_core::MatchMode::Brawl
    }

    pub fn queue_mode(&mut self, mode:tank_core::MatchMode) {
        if self.battle.next_mode()!=mode {
            self.setup.mode=mode;
            self.battle.queue_mode(mode,self.setup.seed);
            self.recorder.record_next_mode(mode,self.setup.seed);
        }
    }

    /// Pre-T12 tag-8 replay compatibility. Interactive controls use queue_mode only.
    pub fn toggle_brawl(&mut self) -> bool {
        self.setup.brawl = !self.setup.brawl;
        let count = self.battle.tanks().len();
        let spread = self.setup.brawl || self.setup.large_maze || count >= 4;
        self.battle.set_spread_spawns(spread);
        self.recorder.record_brawl_mode(self.setup.brawl);
        self.next_brawl_crate_tick = None;
        self.setup.brawl
    }

    pub fn spawn_debug_crate(&mut self) -> bool {
        if self.battle.phase().frozen() {
            return false;
        }
        let spawned = self.battle.debug_spawn_crate();
        // Record unconditionally because `debug_spawn_crate` may advance `Battle`'s RNG even on `false`.
        self.recorder.record_boundary_crate();
        if spawned {
            self.interpolator.refresh_sandbox(&self.battle);
        }
        spawned
    }

    /// Bitmask of all local human tank slots (`1 << slot`).
    pub fn human_slot_mask(&self) -> u16 {
        let mut mask = 0u16;
        for (idx, role) in self.setup.slots.iter().enumerate().take(16) {
            if matches!(role, SlotRole::Human(_)) {
                mask |= 1u16 << idx;
            }
        }
        mask
    }

    /// Returns the local P1 human slot eligible for mobile touch joystick + fire merging (`None` in all-AI mode).
    pub fn primary_touch_human_slot(&self) -> Option<usize> {
        self.setup
            .slots
            .iter()
            .position(|&role| role == SlotRole::Human(0))
            .or_else(|| {
                self.setup
                    .slots
                    .iter()
                    .position(|role| matches!(role, SlotRole::Human(_)))
            })
    }

    /// Returns the human tank slot eligible for mouse control:
    /// - `LocalThree` (or any setup containing `SlotRole::Human(2)`): P3's slot (`Some(2)`).
    /// - `VsLaika` / `LocalTwo` (1P / 2P): P1's slot (`Some(0)`).
    /// - `LaikaWatch` (all-AI): `None` (AI never receives mouse aiming).
    pub fn primary_mouse_human_slot(&self) -> Option<usize> {
        if let Some(p3_slot) = self
            .setup
            .slots
            .iter()
            .position(|&role| role == SlotRole::Human(2))
        {
            return Some(p3_slot);
        }
        self.primary_touch_human_slot()
    }

    pub fn is_laika_1v1(&self) -> bool {
        self.setup.slots.len() == 2
            && matches!(self.setup.slots[0], SlotRole::Human(_))
            && self.setup.slots[1] == SlotRole::Laika
            && self.setup.teams.iter().all(Option::is_none)
    }

    pub fn laika_status(&self) -> Option<LaikaStatus> {
        if self.is_laika_1v1() {
            return self.bots.get(1).and_then(Option::as_ref).map(LaikaBot::status);
        }
        let tanks = self.battle.tanks();
        self.bots
            .iter()
            .enumerate()
            .find_map(|(id, slot)| {
                let bot = slot.as_ref()?;
                tanks.get(id).is_some_and(|t| t.is_alive()).then_some(bot.status())
            })
            .or_else(|| self.bots.iter().flatten().next().map(LaikaBot::status))
    }

    pub fn on_blur_or_hidden(&mut self) {
        self.keyboard.clear_on_blur();
        self.mouse.on_blur();
    }

    pub fn set_menu_paused(&mut self, paused: bool) {
        if self.menu_paused != paused {
            self.menu_paused = paused;
            self.keyboard.set_menu_open(paused);
            self.mouse.clear_trigger_state();
            if paused {
                self.accum_ms = 0.0;
            }
        }
    }

    pub fn menu_paused(&self) -> bool {
        self.menu_paused
    }

    pub fn step_frame_ms(&mut self, dt_ms: f64, viewport: Viewport) -> u32 {
        self.step_frame_ms_with_touch(dt_ms, viewport, None)
    }

    pub fn step_frame_ms_with_touch(
        &mut self,
        dt_ms: f64,
        viewport: Viewport,
        mut touch: Option<&mut TouchController>,
    ) -> u32 {
        if self.menu_paused || !dt_ms.is_finite() || dt_ms <= 0.0 {
            return 0;
        }
        self.spectator_hud.advance_time_ms(dt_ms);
        self.accum_ms = (self.accum_ms + dt_ms).min(MAX_ACCUM_MS);
        let mut stepped = 0u32;
        while self.accum_ms >= TICK_MS {
            self.accum_ms -= TICK_MS;
            self.step_one_tick(viewport, touch.as_deref_mut());
            stepped += 1;
        }
        stepped
    }

    pub fn step_ticks_exact(&mut self, ticks: u32, viewport: Viewport) {
        for _ in 0..ticks {
            self.spectator_hud.advance_time_ms(TICK_MS);
            self.step_one_tick(viewport, None);
        }
    }

    pub fn step_ticks_exact_with_touch(
        &mut self,
        ticks: u32,
        viewport: Viewport,
        mut touch: Option<&mut TouchController>,
    ) {
        for _ in 0..ticks {
            self.spectator_hud.advance_time_ms(TICK_MS);
            self.step_one_tick(viewport, touch.as_deref_mut());
        }
    }

    pub fn interpolation_alpha(&self) -> f32 {
        if self.pacing == FramePacing::Hz25 {
            1.0
        } else {
            ((self.accum_ms / TICK_MS) as f32).clamp(0.0, 1.0)
        }
    }

    pub fn spawn_tag_opacity(&self) -> f32 {
        let elapsed = self.battle.tick().saturating_sub(self.round_start_tick);
        if elapsed < 49 {
            1.0
        } else if elapsed < 59 {
            1.0 - (elapsed - 49) as f32 / 10.0
        } else {
            0.0
        }
    }

    pub fn round_outcome(&self) -> Option<RoundOutcome> {
        let snap = self.interpolator.current();
        if !matches!(
            snap.phase(),
            RoundPhase::Frozen { .. } | RoundPhase::Reset { .. }
        ) {
            return None;
        }

        // During `RoundPhase::Frozen`, derive team/player victory strictly from `RenderSnapshot`
        // (ROADMAP §六.4 Constraint ③). During `RoundPhase::Reset` (`snap.tanks()` cleared),
        // fall back to `Battle::tanks()` until `restart_round()` completes.
        if !snap.tanks().is_empty() {
            let has_teams =
                snap.is_team_2v2() || snap.tanks().iter().any(|t| snap.team_of(t.id).is_some());
            if has_teams {
                let mut surviving_teams: Vec<u8> = snap
                    .tanks()
                    .iter()
                    .filter(|t| t.alive)
                    .filter_map(|t| snap.team_of(t.id))
                    .collect();
                surviving_teams.sort_unstable();
                surviving_teams.dedup();
                if surviving_teams.len() == 1 {
                    let win_team = surviving_teams[0];
                    let survivors: Vec<usize> = snap
                        .tanks()
                        .iter()
                        .filter(|t| t.alive && snap.team_of(t.id) == Some(win_team))
                        .map(|t| t.id)
                        .collect();
                    if survivors.len() == 1
                        && self.setup.teams.get(survivors[0]).copied().flatten().is_none()
                        && !snap.is_team_2v2()
                    {
                        let wid = survivors[0];
                        let name = self.resolve_slot_name(wid);
                        let color_rgb =
                            TankColors::player_for_snapshot(wid, snap, self.is_laika_1v1()).turret;
                        return Some(RoundOutcome::Winner {
                            label: format!("{name} 获胜"),
                            color_rgb,
                        });
                    }
                    return Some(RoundOutcome::Winner {
                        label: format!("{} 获胜", team_cn_name(win_team)),
                        color_rgb: TankColors::for_team(win_team).turret,
                    });
                }
                return Some(RoundOutcome::Draw);
            }

            let mut alive_tanks = snap.tanks().iter().filter(|t| t.alive);
            let Some(winner) = alive_tanks.next() else {
                return Some(RoundOutcome::Draw);
            };
            if alive_tanks.next().is_some() {
                return Some(RoundOutcome::Draw);
            }
            let name = self.resolve_slot_name(winner.id);
            let color_rgb =
                TankColors::player_for_snapshot(winner.id, snap, self.is_laika_1v1()).turret;
            return Some(RoundOutcome::Winner {
                label: format!("{name} 获胜"),
                color_rgb,
            });
        }

        let count = self.battle.tanks().len();
        let has_teams =
            self.battle.is_team_2v2() || (0..count).any(|id| self.battle.team_of(id).is_some());

        if has_teams {
            let mut surviving_teams: Vec<u8> = (0..count)
                .filter(|&id| self.battle.tanks()[id].is_alive())
                .filter_map(|id| self.battle.team_of(id))
                .collect();
            surviving_teams.sort_unstable();
            surviving_teams.dedup();
            if surviving_teams.len() == 1 {
                let win_team = surviving_teams[0];
                let survivors: Vec<usize> = (0..count)
                    .filter(|&id| {
                        self.battle.tanks()[id].is_alive()
                            && self.battle.team_of(id) == Some(win_team)
                    })
                    .collect();
                if survivors.len() == 1
                    && self.setup.teams.get(survivors[0]).copied().flatten().is_none()
                    && !self.battle.is_team_2v2()
                {
                    let wid = survivors[0];
                    let name = self.resolve_slot_name(wid);
                    let color_rgb = TankColors::for_team(win_team).turret;
                    return Some(RoundOutcome::Winner {
                        label: format!("{name} 获胜"),
                        color_rgb,
                    });
                }
                return Some(RoundOutcome::Winner {
                    label: format!("{} 获胜", team_cn_name(win_team)),
                    color_rgb: TankColors::for_team(win_team).turret,
                });
            }
            return Some(RoundOutcome::Draw);
        }

        let mut alive_ids = (0..count).filter(|&id| self.battle.tanks()[id].is_alive());
        let Some(winner_id) = alive_ids.next() else {
            return Some(RoundOutcome::Draw);
        };
        if alive_ids.next().is_some() {
            return Some(RoundOutcome::Draw);
        }

        let name = self.resolve_slot_name(winner_id);
        let color_rgb = TankColors::player(winner_id, self.is_laika_1v1()).turret;
        Some(RoundOutcome::Winner {
            label: format!("{name} 获胜"),
            color_rgb,
        })
    }

    pub fn completed_replays(&self) -> &[std::sync::Arc<[u8]>] {
        &self.completed_replays
    }

    /// Renders the arena, tanks, VFX, `SpectatorHud` overhead nameplates, bottom HUD,
    /// Laika portrait, and (when active) the 4399 mouse reticle — without mutating input queues.
    pub fn render_world(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
    ) -> BusyFrameCounts {
        self.render_world_with_touch(painter, viewport, None)
    }

    fn local_instant_aim(&self, camera: ArenaCamera, raw_frame: crate::interpolate::RenderFrame<'_>, touch: Option<&TouchController>) -> Option<(usize, f64)> {
        let smooth = self.setup.use_smooth_collision;
        self
            .primary_mouse_human_slot()
            .filter(|s| Some(*s) != self.primary_touch_human_slot() || touch.is_none_or(TouchController::desktop_aim_allowed))
            .and_then(|s| {
                self.mouse
                    .live_classic_aim_deg(s, camera, raw_frame, self.menu_paused, smooth)
                    .map(|deg| (s, deg))
            })
            .or_else(|| {
                let tc = touch?;
                let s = self.primary_touch_human_slot()?;
                tc.live_classic_aim_deg(s, raw_frame.snapshot, self.menu_paused, smooth)
                    .map(|deg| (s, deg))
            })
    }

    /// Pictures shown on the side cards of local seats.
    pub fn set_portrait_files(&mut self, files: Vec<Option<std::sync::Arc<[u8]>>>) {
        self.portrait_files = files;
    }

    pub fn set_portraits(&mut self, portraits: &[Option<crate::portraits::PortraitPicture>]) {
        self.portraits.clear();
        self.portraits.extend_from_slice(portraits);
    }

    pub fn render_world_with_touch(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        touch: Option<&TouchController>,
    ) -> BusyFrameCounts {
        let alpha = self.interpolation_alpha();
        let raw_frame = self.interpolator.frame_f32(alpha);
        let camera = self.renderer.prepare_camera(viewport, raw_frame.snapshot);
        let instant_aim = self.local_instant_aim(camera, raw_frame, touch);
        let frame = raw_frame.with_instant_aim_opt(instant_aim);
        let name_refs: Vec<&str> = self.setup.player_names.iter().map(String::as_str).collect();
        let laika_1v1 = self.is_laika_1v1();
        let opts = RenderOptions {
            player_names: &name_refs,
            // Overhead nameplates are drawn exclusively by `SpectatorHud` (3-state `LabelMode`,
            // anti-overlap push-apart, and combat auto-fade) so labels never double-render.
            show_nameplates: false,
            show_probes: self.show_probes,
            laika_status: if laika_1v1 { self.laika_status() } else { None },
            laika_1v1_appearance: laika_1v1,
            use_skin: self.use_skin,
            max_bullets: self.setup.max_bullets,
            seat_extras: None,
            portraits: Some(&self.portraits),
            bullet_trails: self.bullet_trails,
            replay: false,
        };
        let counts = self.renderer.render_prepared(painter, camera, frame, &opts);

        let frame_after = self
            .interpolator
            .frame_f32(alpha)
            .with_instant_aim_opt(instant_aim);
        let snapshot = frame_after.snapshot;
        if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
            let origin = arena_origin(snapshot);
            let shake_backing = camera.shake;

            self.spectator_hud.draw_overhead_labels(
                painter,
                viewport,
                shake_backing,
                frame_after,
                origin,
                &self.setup.player_names,
                self.human_slot_mask(),
                self.setup.max_bullets,
                laika_1v1,
            );

            if !self.menu_paused && self.mouse.mode() != MouseMode::Off && (self.primary_mouse_human_slot() != self.primary_touch_human_slot() || touch.is_none_or(TouchController::desktop_aim_allowed)) {
                if let Some(controlled_slot) = self.primary_mouse_human_slot() {
                    let active_skin = self.renderer.skin().filter(|_| self.use_skin);
                    self.mouse.draw_reticle(
                        painter,
                        camera,
                        frame_after,
                        controlled_slot,
                        laika_1v1,
                        active_skin,
                    );
                }
            }
        }
        counts
    }

    pub fn draw_kill_feed(
        &self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        right_rail_left_css: f32,
        tanks_css: &[(f32, f32)],
        max_entries: usize,
    ) {
        self.spectator_hud
            .draw_kill_feed_over(painter, viewport, right_rail_left_css, tanks_css, max_entries);
    }

    fn resolve_slot_name(&self, id: usize) -> String {
        self.setup
            .player_names
            .get(id)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| format!("玩家 {}", id + 1))
    }

    pub(crate) fn seal_recorder_entry(&mut self, min_ticks: u32) -> Option<RecordedLocalReplay> {
        if self.recorder.overflowed(){self.replay_overflow_notice=true;}
        let mut rep = self.recorder.build_replay(min_ticks)?;
        rep.portraits = crate::portraits::replay_portrait_files(&self.portrait_files, usize::from(rep.tank_count));
        let bytes = rep.encode().ok()?;
        self.replay_seq = self.replay_seq.saturating_add(1);
        let seq = self.replay_seq;
        let round_no = self.recorder.round_number();
        let mode_slug = if self.is_laika_1v1() {
            "local_1v1_laika".to_owned()
        } else if self.setup.teams.iter().any(Option::is_some) {
            format!("local_{}p_team", rep.tank_count)
        } else {
            format!("local_{}p_ffa", rep.tank_count)
        };
        let tag = format!("{mode_slug}_r{round_no}");
        let secs = rep.total_ticks as f64 / 25.0;
        let title = if self.is_laika_1v1() {
            format!("本会话 #{seq} · 单机挑战 Laika ({secs:.1}s)")
        } else if self.setup.teams.iter().any(Option::is_some) {
            format!("本会话 #{seq} · {}人自由编队 ({secs:.1}s)", rep.tank_count)
        } else {
            format!("本会话 #{seq} · {}人混战 ({secs:.1}s)", rep.tank_count)
        };
        let subtitle = format!("第 {round_no} 回合 · {} 帧 .ttrep v2", rep.total_ticks);
        Some(RecordedLocalReplay {
            seq,
            tag,
            title,
            subtitle,
            total_ticks: rep.total_ticks,
            tank_count: rep.tank_count,
            bytes: bytes.into(),
        })
    }

    fn record_completed_entry(&mut self, entry: RecordedLocalReplay, enqueue_upload: bool) {
        if enqueue_upload {
            self.pending_upload_replays
                .push((entry.tag.clone(), entry.bytes.clone()));
        }
        if self.completed_replays.len() >= MAX_COMPLETED_REPLAYS {
            self.completed_replays.remove(0);
        }
        self.completed_replays.push(entry.bytes.clone());

        if self.recorded_entries.len() >= MAX_COMPLETED_REPLAYS {
            self.recorded_entries.remove(0);
        }
        self.recorded_entries.push(entry);
    }

    fn flush_recorder_if_at_least(&mut self, min_ticks: u32) {
        if let Some(entry) = self.seal_recorder_entry(min_ticks) {
            self.record_completed_entry(entry, true);
        }
    }

    fn apply_sandbox_and_record(&mut self) {
        if self.battle.phase().frozen() {
            self.keyboard.clear_sandbox();
            return;
        }
        use crate::input::SandboxCall;
        let players = self.setup.slots.iter().filter(|r| matches!(r, SlotRole::Human(_))).count();
        if players == 0 {
            self.keyboard.clear_sandbox();
            return;
        }
        let (loadout, spawned) = self.keyboard.apply_sandbox_to(
            &mut self.battle, players.min(2), |call| {
                let action = match call {
                    SandboxCall::Weapon(id, weapon) => {
                        if let Some(Some(bot)) = self.bots.get_mut(id) { bot.reset_loadout(); }
                        ReplayActionKind::SetWeapon { slot: id as u8, weapon_id: weapon_to_replay_id(weapon) }
                    }
                    SandboxCall::Equipment(id, equipment) => ReplayActionKind::ApplyEquipment {
                        slot: id as u8, equip_id: equip_to_replay_id(equipment),
                    },
                    SandboxCall::Crate => ReplayActionKind::SpawnCrate,
                };
                self.recorder.record_pre_action(action);
            });
        if loadout || spawned { self.interpolator.refresh_sandbox(&self.battle); }
    }

    fn step_one_tick(&mut self, viewport: Viewport, touch: Option<&mut TouchController>) {
        if self.recorder.needs_segment() {
            self.flush_recorder_if_at_least(1);
            self.recorder = RoundRecorder::start(&self.battle,self.setup.seed,
                fixed_maze_for(&self.setup),self.setup.player_names.clone());
        }
        self.apply_sandbox_and_record();

        let prev_snapshot = self.interpolator.current().clone();
        let count = self.battle.tanks().len();
        let human_slots_count = self
            .setup
            .slots
            .iter()
            .filter(|r| matches!(r, SlotRole::Human(_)))
            .count();

        // 1. Sample 3 physical keyboard zones + optional mobile touch joystick/fire for P1.
        let kb_ticks = self.keyboard.next_tick_3p();
        let single_human_merged = or_inputs(kb_ticks[0], kb_ticks[1]);
        let touch_slot = self.primary_touch_human_slot();
        let mouse_allowed = self.primary_mouse_human_slot() != touch_slot
            || touch.as_deref().is_none_or(TouchController::desktop_aim_allowed);
        let touch_sample = touch_slot.map(|t_slot| {
            let mut from_controller = match touch {
                Some(tc) => tc.sample_tick(Some(&prev_snapshot), t_slot),
                None => MouseTickOutput::default(),
            };
            if let Some(ov) = self.touch_override {
                from_controller.input = or_inputs(from_controller.input, ov);
            }
            (t_slot, from_controller)
        });

        // 2. Sample human-only mouse control (never given to any AI slot).
        let mouse_slot = self.primary_mouse_human_slot();
        let mouse_sample = if self.mouse.mode() != MouseMode::Off {
            mouse_slot.map(|slot| {
                let out = self
                    .mouse
                    .sample_owned_tick(mouse_allowed, slot, self.renderer.input_camera(viewport, &prev_snapshot), &prev_snapshot);
                (slot, out)
            })
        } else {
            None
        };

        for slot in 0..count {
            let desktop_aim = mouse_sample.filter(|(s, o)| {
                *s == slot && (o.engine_mouse_aim.is_some() || o.engine_remote_aim.is_some())
            });
            let touch_aim = touch_sample.filter(|(s, o)| {
                *s == slot && (o.engine_mouse_aim.is_some() || o.engine_remote_aim.is_some())
            });
            if let Some((a_slot, a_out)) = desktop_aim.or(touch_aim) {
                if let Some(pt) = a_out.engine_mouse_aim {
                    self.battle.set_mouse_aim(a_slot, Some(pt));
                    self.battle.set_remote_aim(a_slot, Some(pt));
                    self.recorder
                        .record_mouse_aim(a_slot, 1, pt.x as f32, pt.y as f32);
                } else if let Some(pt) = a_out.engine_remote_aim {
                    self.battle.set_mouse_aim(a_slot, None);
                    self.battle.set_remote_aim(a_slot, Some(pt));
                    self.recorder
                        .record_mouse_aim(a_slot, 2, pt.x as f32, pt.y as f32);
                } else {
                    self.battle.set_mouse_aim(a_slot, None);
                    self.battle.set_remote_aim(a_slot, None);
                    self.recorder.record_mouse_aim(a_slot, 0, 0.0, 0.0);
                }
            } else {
                self.battle.set_mouse_aim(slot, None);
                self.battle.set_remote_aim(slot, None);
                self.recorder.record_mouse_aim(slot, 0, 0.0, 0.0);
            }
        }

        // 3. Fair AI vision (`visible_for(None)` hides cloaked mines with `opacity <= 0.0`).
        let has_ai = self.bots.iter().any(Option::is_some);
        let vis_snapshot = if has_ai {
            let vis = prev_snapshot.visible_for(None);
            self.threats_scratch.update(self.battle.maze(), &vis);
            Some(vis)
        } else {
            None
        };

        // 4. Assemble per-slot `TankInput` and record into `RoundRecorder` before stepping `Battle`.
        self.inputs_scratch.clear();
        self.input_bytes_scratch.clear();
        for slot in 0..count {
            let role = self.setup.slots.get(slot).copied().unwrap_or(SlotRole::Laika);
            let mut input = match role {
                SlotRole::Human(ord) => {
                    if human_slots_count == 1 {
                        single_human_merged
                    } else {
                        kb_ticks.get(usize::from(ord)).copied().unwrap_or_default()
                    }
                }
                SlotRole::Laika => {
                    if let (Some(bot), Some(vis)) = (
                        self.bots.get_mut(slot).and_then(Option::as_mut),
                        vis_snapshot.as_ref(),
                    ) {
                        bot.decide_snapshot_with_threats(
                            self.battle.maze(),
                            vis,
                            &self.threats_scratch,
                        )
                    } else {
                        TankInput::default()
                    }
                }
            };
            if let Some((_, t_out)) = touch_sample.filter(|(s, _)| *s == slot) {
                input = or_inputs(input, t_out.input);
            }
            if let Some((_, m_out)) = mouse_sample.filter(|(s, _)| *s == slot) {
                input = or_inputs(input, m_out.input);
            }
            self.input_bytes_scratch.push(encode_input(input));
            self.inputs_scratch.push(input);
        }

        let prev_round = self.battle.round_number();
        self.recorder.record_tick_inputs(&self.input_bytes_scratch);
        let _ = self
            .battle
            .step_into(&self.inputs_scratch, &mut self.hits_scratch);
        let mut step_events = self.battle.last_events().to_vec();

        if self.battle.round_number() != prev_round {
            // Seal the completed round into `.ttrep` v2 and re-arm for the new round.
            apply_teams_to_battle(&self.setup, &mut self.battle);
            self.flush_recorder_if_at_least(1);
            self.recorder = RoundRecorder::start(
                &self.battle,
                self.setup.seed,
                fixed_maze_for(&self.setup),
                self.setup.player_names.clone(),
            );
            self.bots = build_bots_for_round(&self.setup, &self.battle);
            self.next_brawl_crate_tick = None;
            self.round_start_tick = self.battle.tick();
        } else if self.setup.brawl {
            let before = self.battle.last_events().len();
            if self.battle.finish_legacy_brawl_tick(&mut self.next_brawl_crate_tick) {
                step_events.extend_from_slice(&self.battle.last_events()[before..]);
                self.recorder.record_post_brawl_crate();
            }
        }

        self.interpolator.advance(&self.battle);
        let laika_1v1 = self.is_laika_1v1();
        let curr_ref = self.interpolator.current();
        self.spectator_hud.observe_tick(
            Some(&prev_snapshot),
            curr_ref,
            &step_events,
            &self.setup.player_names,
            laika_1v1,
        );
        sync_bot_thoughts(&mut self.spectator_hud, &self.bots, &self.battle, &self.setup.slots);
        self.sound_tracker.observe_tick(
            Some(self.battle.maze()),
            &prev_snapshot,
            curr_ref,
            &step_events,
            &self.inputs_scratch,
            &mut self.sound_cues,
        );

        let frozen = curr_ref.frozen();
        self.renderer.update_vfx(curr_ref);
        self.keyboard.set_round_frozen(frozen);
        if frozen {
            self.mouse.clear_trigger_state();
        }
    }
}

pub(crate) fn or_inputs(a: TankInput, b: TankInput) -> TankInput {
    TankInput {
        forward: a.forward || b.forward,
        backward: a.backward || b.backward,
        left: a.left || b.left,
        right: a.right || b.right,
        fire: a.fire || b.fire,
    }
}

fn sanitize_crate_mult(mult: f64) -> f64 {
    if mult.is_finite() && mult > 0.0 {
        mult.clamp(
            CrateSettings::MIN_INTERVAL_MULTIPLIER,
            CrateSettings::MAX_INTERVAL_MULTIPLIER,
        )
    } else {
        1.0
    }
}

/// A bot's short state goes to its own side only. With a person at the keyboard,
/// an opposing bot's thought would tell them what it is about to do; with nobody
/// playing, the screen is a spectator's and shows everyone.
fn thought_shown_locally(slots: &[SlotRole], battle: &Battle, slot: usize) -> bool {
    let mut humans = slots
        .iter()
        .enumerate()
        .filter(|(_, role)| matches!(role, SlotRole::Human(_)))
        .map(|(i, _)| i)
        .peekable();
    if humans.peek().is_none() {
        return true;
    }
    let team = battle.team_of(slot);
    humans.any(|h| team.is_some() && battle.team_of(h) == team)
}

#[allow(clippy::needless_range_loop)]
fn sync_bot_thoughts(hud: &mut SpectatorHud, bots: &[Option<LaikaBot>], battle: &Battle, slots: &[SlotRole]) {
    let tanks = battle.tanks();
    for slot in 0..tanks.len() {
        let thought = match bots.get(slot).and_then(Option::as_ref) {
            Some(bot) if tanks[slot].is_alive() && thought_shown_locally(slots, battle, slot) => {
                Some(bot.thought().to_owned())
            }
            _ => None,
        };
        hud.set_thought(slot, thought);
    }
}

fn normalize_setup(setup: &mut MatchSetup) {
    setup.max_bullets = setup.max_bullets.clamp(1, 10);
    setup.crate_max = setup.crate_max.min(6);
    setup.crate_interval_mult = sanitize_crate_mult(setup.crate_interval_mult);
    if setup.slots.len() < 2 {
        setup.slots = vec![SlotRole::Human(0), SlotRole::Laika];
    } else if setup.slots.len() > MAX_PLAYABLE_TANKS {
        setup.slots.truncate(MAX_PLAYABLE_TANKS);
    }
    let count = setup.slots.len();
    while setup.player_names.len() < count {
        let idx = setup.player_names.len();
        let default_name = match setup.slots[idx] {
            SlotRole::Human(_) => format!("玩家 {}", idx + 1),
            SlotRole::Laika => format!("Laika {}", idx + 1),
        };
        setup.player_names.push(default_name);
    }
    setup.player_names.truncate(count);

    for t in &mut setup.teams {
        if let Some(tid) = *t {
            *t = Some(tid % 8);
        }
    }
    if setup.teams.len() < count {
        setup.teams.resize(count, None);
    } else if setup.teams.len() > count {
        setup.teams.truncate(count);
    }
}

fn fixed_maze_for(setup: &MatchSetup) -> Option<MazeOptions> {
    let count = setup.slots.len().clamp(2, MAX_PLAYABLE_TANKS);
    MazeOptions::resolve(count, setup.large_maze)
}

fn apply_teams_to_battle(setup: &MatchSetup, battle: &mut Battle) {
    let count = battle.tanks().len();
    if let Some(resolved) = resolve_custom_teams(&setup.teams, count) {
        let is_classic_2v2 = count == 4 && resolved.as_slice() == [0, 0, 1, 1];
        battle.set_team_2v2(is_classic_2v2);
        let _ = battle.set_custom_teams(&resolved);
    } else {
        battle.set_team_2v2(false);
        battle.clear_custom_teams();
    }
}

fn build_battle_from_setup(setup: &MatchSetup) -> (Battle, Option<MazeOptions>) {
    let count = setup.slots.len().clamp(2, MAX_PLAYABLE_TANKS);
    let settings = BattleSettings {
        max_bullets: setup.max_bullets.clamp(1, 10),
        use_smooth_collision: setup.use_smooth_collision,
    };
    let crates = CrateSettings::new(
        setup.crate_max.min(6),
        sanitize_crate_mult(setup.crate_interval_mult),
    );
    let options = settings.with_crates(crates);
    let fixed_maze = fixed_maze_for(setup);
    let resolved = resolve_custom_teams(&setup.teams, count);
    let is_classic_2v2 = count == 4 && resolved.as_deref() == Some(&[0, 0, 1, 1][..]);
    let spread_spawns = setup.brawl || setup.large_maze || count >= 4;
    let mut battle = Battle::new_configured_round(
        count,
        options,
        fixed_maze,
        setup.seed,
        spread_spawns,
        is_classic_2v2,
    )
    .expect("valid configured local match battle");
    if let Some(ref teams) = resolved {
        let _ = battle.set_custom_teams(teams);
    }
    battle.start_mode(setup.mode,setup.seed,0);
    (battle, fixed_maze)
}

fn build_bots_for_round(setup: &MatchSetup, battle: &Battle) -> Vec<Option<LaikaBot>> {
    let settings = battle.settings();
    let ai_seed = setup.seed.wrapping_add(battle.round_number());
    setup
        .slots
        .iter()
        .take(battle.tanks().len())
        .enumerate()
        .map(|(id, &role)| match role {
            SlotRole::Laika => Some(LaikaBot::new(id, settings).with_round_start_seed(ai_seed)),
            SlotRole::Human(_) => None,
        })
        .collect()
}

fn weapon_to_replay_id(w: WeaponKind) -> u8 {
    match w {
        WeaponKind::Bullet => 0,
        WeaponKind::Laser => 1,
        WeaponKind::Frag => 2,
        WeaponKind::Gatling => 3,
        WeaponKind::Homing => 4,
        WeaponKind::RcMissile => 5,
        WeaponKind::DeathRay => 6,
        WeaponKind::Mine => 7,
    }
}

fn equip_to_replay_id(eq: Option<EquipmentKind>) -> u8 {
    match eq {
        None => 0,
        Some(EquipmentKind::Shield) => 1,
        Some(EquipmentKind::ElToro) => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SoundClip;
    use crate::input::KeyCode;
    use tank_core::TtrepReplay;

    #[test]
    fn a_player_never_sees_the_opposing_bots_thoughts() {
        let mut s = GameSession::new(4399, None);
        s.start_match(MatchSetup::from_preset(DuelPreset::VsLaika, false, false, 5, 4399));
        assert_eq!(s.spectator_hud().thought(1), None, "the human's opponent stays silent");

        s.start_match(MatchSetup::from_preset(DuelPreset::LaikaWatch, false, false, 5, 4399));
        assert!(s.spectator_hud().thought(0).is_some() && s.spectator_hud().thought(1).is_some(),
            "with nobody playing the screen is a spectator's");

        let mut setup = MatchSetup::from_preset(DuelPreset::VsLaika, false, false, 5, 4399);
        setup.slots = vec![SlotRole::Human(0), SlotRole::Laika, SlotRole::Laika, SlotRole::Laika];
        setup.player_names = Vec::new();
        setup.teams = vec![Some(0), Some(0), Some(1), Some(1)];
        s.start_match(setup);
        let hud = s.spectator_hud();
        assert!(hud.thought(1).is_some(), "a bot on my team shares its state with me");
        assert_eq!((hud.thought(2), hud.thought(3)), (None, None));
    }

    #[test]
    fn seed4399_hybrid_aim_same_owner_at_display_logic_and_reacquisition() {
        let vp = Viewport::from_backing_pixels(692,480);
        let mut headings = vec![];
        for (mouse, stick) in [(false,false), (true,false), (false,true), (true,true)] {
            let mut s = GameSession::new(4399,None);
            s.start_match(MatchSetup::from_preset(DuelPreset::LocalTwo,false,false,5,4399));
            s.mouse_mut().set_mode(MouseMode::Classic);
            let mut touch = TouchController::default();
            let snap = s.snapshot();
            let origin = arena_origin(snap);
            let pos = snap.tanks()[0].pose.position;
            let theta = (328.265_f64 - 90.0).to_radians();
            // World-space fixture, so an unrelated viewport/maze anchor change cannot change the target.
            let (sx, sy) = crate::render::arena_stage_view(snap, origin, vp).apply(
                (pos.x + theta.cos() * 30.0 + origin.x) as f32,
                (pos.y + theta.sin() * 30.0 + origin.y) as f32);
            let (bx, by) = vp.stage_to_backing().apply(sx,sy);
            if mouse { s.mouse_mut().on_pointer_move(bx/vp.dpr,by/vp.dpr,true); }
            if stick {
                touch.activate_from_touch();
                assert!(touch.on_pointer_down(7,170.0,260.0,true,vp,false).is_some());
                assert!(touch.on_pointer_move(7,275.0,260.0,true,vp));
                touch.on_physical_mouse_activity(); // physical movement cannot steal a held stick.
                assert!(!touch.desktop_aim_allowed());
            }
            let initial = s.battle().tanks()[0].pose().angle_deg;
            let expected = if stick { 90.0 } else if mouse { 328.265 } else { initial };
            let shown = s.local_instant_aim(s.renderer.input_camera(vp,s.snapshot()), s.interpolator.frame_f32(0.2), Some(&touch))
                .map_or(initial, |(_,a)| a);
            assert!((shown - expected).abs() < 0.01, "display: {mouse}/{stick}: {shown} vs {expected}");
            s.step_ticks_exact_with_touch(1,vp,Some(&mut touch));
            let actual = s.battle().tanks()[0].pose().angle_deg;
            assert!((actual - expected).abs() < 0.01, "logic: {mouse}/{stick}: {actual} vs {expected}");
            headings.push(actual);
            if mouse && stick {
                assert!(touch.on_pointer_up(7));
                assert!(s.local_instant_aim(s.renderer.input_camera(vp,s.snapshot()),s.interpolator.frame_f32(0.2),Some(&touch)).is_none());
                s.step_ticks_exact_with_touch(1,vp,Some(&mut touch));
                assert!((s.battle().tanks()[0].pose().angle_deg-90.0).abs()<0.01);
                touch.on_physical_mouse_activity();
                assert!(s.local_instant_aim(s.renderer.input_camera(vp,s.snapshot()),s.interpolator.frame_f32(0.2),Some(&touch)).is_some());
            }
        }
        assert!((headings[1]-headings[3]).abs() > 200.0);
    }

    #[test]
    fn remote_missile_stick_override_ignores_stale_desktop_target() {
        let vp = Viewport::from_backing_pixels(692,480);
        let mut s = GameSession::new(4399,None);
        s.start_match(MatchSetup::from_preset(DuelPreset::LocalTwo,false,false,5,4399));
        assert!(s.battle.debug_set_weapon(0, WeaponKind::RcMissile));
        s.interpolator.refresh_sandbox(&s.battle);
        s.mouse_mut().set_mode(MouseMode::Classic);
        s.mouse_mut().on_pointer_move(360.,75.,true);
        let mut touch = TouchController::default();
        touch.activate_from_touch();
        assert!(touch.on_pointer_down(9,170.,260.,true,vp,false).is_some());
        assert!(touch.on_pointer_move(9,275.,260.,true,vp));
        s.set_touch_override(Some(TankInput {fire:true,..TankInput::default()}));
        s.step_ticks_exact_with_touch(1,vp,Some(&mut touch));
        s.set_touch_override(None);
        let before = s.snapshot().projectiles().iter().find(|p| p.kind == tank_core::ProjectileKind::RcMissile).unwrap().position;
        s.step_ticks_exact_with_touch(1,vp,Some(&mut touch));
        let replay = s.recorder.build_replay(1).unwrap();
        assert!(replay.tick_actions.iter().any(|a| matches!(a.kind,
            ReplayActionKind::RemoteAim{slot:0,x,y} if a.tick == 1 && (f64::from(x)-before.x-120.).abs() < 0.001 && (f64::from(y)-before.y).abs() < 0.001)));
    }

    #[test]
    fn sandbox_records_executed_calls_including_repeats_rng_and_sealed_boundary() {
        use crate::replay_player::ReplayPlayer;
        let vp = Viewport::from_backing_pixels(712, 490);
        for (seed, case) in [(1,0), (1,1), (78,2), (1,3), (1,4), (1,5), (78,6)] {
            let mut s = GameSession::new(seed, None);
            s.start_match(MatchSetup::from_preset(DuelPreset::LocalTwo, false, false, 5, seed));
            s.step_ticks_exact(25, vp);
            let press = |s: &mut GameSession, k| {
                s.keyboard_mut().set_key(k, true);
                s.keyboard_mut().set_key(k, false);
            };
            match case {
                0 => for k in [KeyCode::Digit8, KeyCode::KeyM, KeyCode::Digit8] {
                    press(&mut s,k);
                    s.step_ticks_exact(1,vp);
                },
                1 | 2 => {
                    for _ in 0..if case == 1 { 2 } else { 1 } { press(&mut s, KeyCode::KeyC); }
                    s.step_ticks_exact(1,vp);
                    assert_eq!(s.snapshot().crates().len(), if case == 1 { 2 } else { 0 });
                }
                3 | 6 => assert_eq!(s.spawn_debug_crate(), case==3),
                4 => { s.toggle_brawl(); s.step_ticks_exact(12,vp); }
                _ => {
                    for k in [KeyCode::Digit8, KeyCode::Digit9, KeyCode::Digit0, KeyCode::Digit9] {
                        press(&mut s,k);
                    }
                    s.step_ticks_exact(1,vp);
                    s.spawn_debug_crate();
                    s.toggle_brawl();
                    s.spawn_debug_crate();
                    s.step_ticks_exact(1,vp);
                }
            }
            let live = s.battle().to_state_bytes();
            let (_, bytes) = s.flush_partial_replay().unwrap();
            let replay = TtrepReplay::decode(&bytes).unwrap();
            let end = replay.total_ticks;
            let mut rb = replay.build_battle().unwrap();
            for n in 0..end {
                assert!(replay.step_replay_tick(&mut rb,n,&mut Vec::new(),&mut Vec::new()));
            }
            assert_eq!(rb.to_state_bytes(),live,"sequential case {case}");
            let mut player = ReplayPlayer::from_decoded(replay).unwrap();
            player.seek_to_tick(end);
            assert_eq!(player.battle().to_state_bytes(),live,"seek case {case}");
            player.seek_to_tick(end-1);
            player.advance_playback_ms(40.,|_,_|unreachable!());
            assert_eq!(player.battle().to_state_bytes(),live,"re-entry case {case}");
            // Simulate a segment starting exactly here, then continue on the live timeline.
            let mut seg = RoundRecorder::start(s.battle(),seed,None,s.setup.player_names.clone());
            seg.record_tick_inputs(&[0,0]);
            let replay = seg.build_replay(1).unwrap();
            let mut after = replay.build_battle().unwrap();
            assert!(replay.step_replay_tick(&mut after,0,&mut Vec::new(),&mut Vec::new()));
            s.step_ticks_exact(1,vp);
            assert_eq!(after.to_state_bytes(),s.battle().to_state_bytes(),"continued case {case}");
        }
    }

    #[test]
    fn brawl_switch_at_seal_is_visible_to_seek_play_takeover_without_a_phantom_tick() {
        use crate::replay_player::ReplayPlayer;
        use tank_core::ReplayTickAction;
        let vp = Viewport::from_backing_pixels(712,490);
        for (end, start_on, toggles) in [(30,false,1), (30,true,1), (30,false,2), (100,true,3)] {
            let mut s = GameSession::new(4399,None);
            s.start_match(MatchSetup::from_preset(DuelPreset::LocalTwo,false,false,5,4399));
            if start_on { assert!(s.toggle_brawl()); }
            let initial = s.battle().to_state_bytes();
            s.step_ticks_exact(end,vp);
            let tick = s.battle().tick();
            for _ in 0..toggles { s.toggle_brawl(); }
            let live = s.battle().to_state_bytes();
            let (_, bytes) = s.flush_partial_replay().expect("real hide/flush path");
            let mut replay = TtrepReplay::decode(&bytes).unwrap();
            assert_eq!(replay.total_ticks, end);
            assert_eq!(replay.tick_actions.iter().filter(|a| a.tick == end
                && matches!(a.kind,ReplayActionKind::SetBrawlMode(_))).count(), toggles);
            // A legacy sandbox pre-action with no backing input row must NOT execute.
            replay.tick_actions.push(ReplayTickAction{tick:end, kind:ReplayActionKind::SpawnCrate});
            let mut rb = replay.build_battle().unwrap();
            assert_eq!(rb.to_state_bytes(), initial);
            for n in 0..end {
                assert!(replay.step_replay_tick(&mut rb,n,&mut Vec::new(),&mut Vec::new()));
            }
            assert_eq!(rb.to_state_bytes(), live);
            assert_eq!(rb.tick(),tick);
            let mut player=ReplayPlayer::from_decoded(replay).unwrap();
            let mut steps=0;
            while player.current_tick()<end {
                steps+=player.advance_playback_ms(40.0,|_,_| unreachable!()).len();
            }
            assert_eq!(steps,end as usize);
            assert_eq!(player.battle().to_state_bytes(),live);
            player.seek_to_tick(0);
            assert_eq!(player.battle().to_state_bytes(),initial);
            player.seek_to_tick(end);
            assert_eq!(player.battle().to_state_bytes(),live);
            assert!(player.enter_takeover(0));
            assert_eq!(player.battle().to_state_bytes(),live);
            player.step_takeover_tick(TankInput::default(),None).unwrap();
            player.exit_takeover();
            assert_eq!(player.current_tick(),end);
            assert_eq!(player.battle().to_state_bytes(),live);
        }
    }

    #[test]
    fn natural_round_end_after_brawl_toggle_replays_bit_exactly() {
        for seed in [4399, 7, 78] {
            let vp = Viewport::from_backing_pixels(692, 480);
            let mut session = GameSession::new(seed, None);
            session.start_match(MatchSetup::from_preset(DuelPreset::VsLaika, false, false, 5, seed));
            session.step_ticks_exact(4, vp);
            assert!(session.toggle_brawl());
            let round = session.battle().round_number();
            for _ in 0..5000 {
                session.step_ticks_exact(1, vp);
                if session.battle().round_number() != round { break; }
            }
            assert_ne!(session.battle().round_number(), round, "no natural end for {seed}");
            let bytes = &session.recorded_entries().last().unwrap().bytes;
            let replay = tank_core::TtrepReplay::decode(bytes).unwrap();
            assert!(replay.tick_actions.iter().any(|a| a.tick == 4 && a.kind == ReplayActionKind::SetBrawlMode(true)));
            let mut rb = replay.build_battle().unwrap();
            let (mut inputs, mut hits) = (vec![], vec![]);
            for i in 0..replay.total_ticks { assert!(replay.step_replay_tick(&mut rb, i, &mut inputs, &mut hits)); }
            assert_eq!(rb.to_state_bytes(), session.battle().to_state_bytes(), "seed={seed}");
        }
    }

    #[test]
    fn non_human_slots_never_receive_mouse_aim_and_3p_routes_mouse_to_p3() {
        let mut session = GameSession::new(0x4399_0001, None);
        assert_eq!(session.primary_mouse_human_slot(), Some(0));
        assert!(session.is_laika_1v1());

        let setup_3p = MatchSetup::from_preset(DuelPreset::LocalThree, false, false, 5, 100);
        session.start_match(setup_3p);
        assert_eq!(session.primary_mouse_human_slot(), Some(2));
        assert!(!session.is_laika_1v1());

        let setup_watch = MatchSetup::from_preset(DuelPreset::LaikaWatch, false, false, 5, 200);
        session.start_match(setup_watch);
        assert_eq!(session.primary_mouse_human_slot(), None);
        assert!(!session.is_laika_1v1());
        session.mouse_mut().set_mode(MouseMode::Classic);
        session.mouse_mut().on_pointer_move(400.0, 240.0, true);
        assert!(
            !session
                .mouse()
                .should_hide_os_cursor(false, session.primary_mouse_human_slot().is_some())
        );
    }

    #[test]
    fn single_player_merges_wasd_and_arrow_key_zones_with_nine_rapid_taps_on_key_m() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        let mut session = GameSession::new(0x4399_7777, None);
        session.set_max_bullets(10);
        let start_angle = session.snapshot().tanks()[0].pose.angle_deg;

        // Equip Shield (Digit0) so any close-wall ricochet cannot kill P1 mid-burst,
        // hold ArrowLeft (P2 zone rotation merged into P1) while tapping KeyM 9 times!
        session.keyboard_mut().set_key(KeyCode::Digit0, true);
        session.keyboard_mut().set_key(KeyCode::Digit0, false);
        session.keyboard_mut().set_key(KeyCode::ArrowLeft, true);
        for _ in 0..9 {
            session.keyboard_mut().set_key(KeyCode::KeyM, true);
            session.keyboard_mut().set_key(KeyCode::KeyM, false);
        }

        // Across 18 ticks (9 shots + 9 inserted release ticks), P1 must rotate via ArrowLeft
        // and emit all 9 distinct `WeaponFired` events without dropping a single tap.
        let mut p1_shots_fired = 0usize;
        for _ in 0..18 {
            session.step_frame_ms(40.0, vp);
            p1_shots_fired += session
                .battle()
                .last_events()
                .iter()
                .filter(|ev| matches!(ev, tank_core::SimEvent::WeaponFired { owner: 0, .. }))
                .count();
        }
        assert_ne!(
            session.snapshot().tanks()[0].pose.angle_deg,
            start_angle,
            "ArrowLeft must steer P1 in single-player mode"
        );
        assert_eq!(
            p1_shots_fired, 9,
            "1P merged ArrowLeft + 9x KeyM taps must fire all 9 shots across 18 ticks"
        );
        // SoundTracker must have emitted Bullet cues for the shots!
        let cues = session.drain_sound_cues();
        assert!(cues.iter().any(|c| matches!(
            c,
            SoundCue::Play {
                clip: SoundClip::Bullet,
                ..
            }
        )));
    }

    #[test]
    fn six_player_ffa_has_zero_implicit_3v3_and_free_team_builder_assigns_unique_solo_ids() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        let mut session = GameSession::new(0x4399_0006, None);

        // 1. 6P all-`None` must remain pure Free-For-All (`team_of == None` for all 6 tanks).
        let setup_6p_ffa = MatchSetup {
            preset: DuelPreset::VsLaika,
            slots: vec![
                SlotRole::Human(0),
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
            ],
            player_names: (1..=6).map(|i| format!("坦克 {i}")).collect(),
            teams: vec![None; 6],
            mode: tank_core::MatchMode::Classic,
            brawl: false,
            large_maze: false,
            max_bullets: 5,
            crate_max: 4,
            crate_interval_mult: 1.0,
            use_smooth_collision: true,
            seed: 0x6666,
        };
        session.start_match(setup_6p_ffa);
        assert_eq!(session.battle().tanks().len(), 6);
        assert_eq!(session.battle().maze().dimensions(), (15, 10),
                   "5-6 tanks use the 15×10 large maze even with the option off");
        assert!(session.battle().custom_teams().is_none());
        for id in 0..6 {
            assert_eq!(
                session.snapshot().team_of(id),
                None,
                "6-player FFA must NEVER implicitly activate 3v3 teams"
            );
        }

        // 2. Mixed 8P formation: Red trio [0, 1, 2], Green duo [3, 4], and 3 independent solos [5, 6, 7].
        let mixed_teams = vec![
            Some(0),
            Some(0),
            Some(0),
            Some(2),
            Some(2),
            None,
            None,
            None,
        ];
        assert_eq!(count_distinct_factions(&mixed_teams, 8), 5);
        let setup_8p_mixed = MatchSetup {
            preset: DuelPreset::VsLaika,
            slots: vec![
                SlotRole::Human(0),
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
                SlotRole::Laika,
            ],
            player_names: (1..=8).map(|i| format!("席位 {i}")).collect(),
            teams: mixed_teams,
            mode: tank_core::MatchMode::Brawl,
            brawl: false,
            large_maze: true,
            max_bullets: 6,
            crate_max: 6,
            crate_interval_mult: 0.5,
            use_smooth_collision: false,
            seed: 0x8888,
        };
        session.start_match(setup_8p_mixed);
        assert_eq!(session.battle().tanks().len(), 8);
        assert!(!session.battle().settings().use_smooth_collision);

        let snap = session.snapshot();
        assert_eq!(snap.team_of(0), Some(0));
        assert_eq!(snap.team_of(1), Some(0));
        assert_eq!(snap.team_of(2), Some(0));
        assert_eq!(snap.team_of(3), Some(2));
        assert_eq!(snap.team_of(4), Some(2));
        let solo_a = snap.team_of(5).expect("solo gets unique non-conflicting team id");
        let solo_b = snap.team_of(6).expect("solo gets unique non-conflicting team id");
        let solo_c = snap.team_of(7).expect("solo gets unique non-conflicting team id");
        for solo in [solo_a, solo_b, solo_c] {
            assert_ne!(solo, 0);
            assert_ne!(solo, 2);
        }
        assert_ne!(solo_a, solo_b);
        assert_ne!(solo_a, solo_c);
        assert_ne!(solo_b, solo_c);

        // Touch input OR-merges cleanly onto P1 (slot 0) while Laika slots write live Chinese thoughts.
        let p0_start_angle = snap.tanks()[0].pose.angle_deg;
        session.set_touch_override(Some(TankInput {
            left: true,
            ..TankInput::default()
        }));
        session.step_ticks_exact(2, vp);
        assert_ne!(
            session.snapshot().tanks()[0].pose.angle_deg,
            p0_start_angle,
            "touch override must steer P1 slot"
        );
        assert!(
            session.spectator_hud().thought(1).is_some(),
            "Laika slot must populate live Chinese thought into SpectatorHud"
        );
    }

    #[test]
    fn vs_laika_full_round_lifecycle_awards_winner_rolls_into_round_2_and_exports_lossless_ttrep_v2()
    {
        let vp = Viewport::from_backing_pixels(1384, 960);
        let mut session = GameSession::new(0x4399_2026, None);
        assert_eq!(session.battle().round_number(), 1);
        assert_eq!(session.spawn_tag_opacity(), 1.0);
        assert!(session.round_outcome().is_none());

        // Equip P1 with wall-piercing DeathRay via sandbox Digit7 and aim straight at Laika
        // with Classic 360° mouse so the kill, Frozen/Reset banner, Round 2 rollover, and
        // `.ttrep` v2 pre-action + mouse-aim recording are all deterministically exercised!
        session.keyboard_mut().set_key(KeyCode::Digit7, true);
        session.keyboard_mut().set_key(KeyCode::Digit7, false);
        session.mouse_mut().set_mode(MouseMode::Classic);

        let mut saw_winner_banner = false;
        let mut saw_kill_feed = false;
        let mut winner_slot: Option<usize> = None;

        for step in 0..400u32 {
            let snap = session.snapshot().clone();
            if !snap.frozen() {
                if let Some(laika_tank) = snap.tanks().get(1).filter(|t| t.alive) {
                    let origin = arena_origin(&snap);
                    let arena_xf = crate::render::arena_view(&snap, origin);
                    let (sx, sy) = arena_xf.apply(
                        (laika_tank.pose.position.x + origin.x) as f32,
                        (laika_tank.pose.position.y + origin.y) as f32,
                    );
                    let (bx, by) = vp.stage_to_backing().apply(sx, sy);
                    session
                        .mouse_mut()
                        .on_pointer_move(bx / vp.dpr, by / vp.dpr, true);
                    if step == 1 || (step >= 60 && step % 8 == 0) {
                        if step >= 60 && snap.tanks()[0].weapon != WeaponKind::DeathRay {
                            session.keyboard_mut().set_key(KeyCode::Digit7, true);
                            session.keyboard_mut().set_key(KeyCode::Digit7, false);
                        }
                        session
                            .mouse_mut()
                            .on_mouse_down(bx / vp.dpr, by / vp.dpr);
                        session.mouse_mut().on_mouse_up();
                    }
                }
            }

            assert_eq!(session.step_frame_ms(40.0, vp), 1);

            if !session.spectator_hud().kill_feed().is_empty() {
                saw_kill_feed = true;
            }
            if let Some(outcome) = session.round_outcome() {
                saw_winner_banner = true;
                if let RoundOutcome::Winner { ref label, .. } = outcome {
                    if label.contains("玩家 1") {
                        winner_slot = Some(0);
                    } else if label.contains("Laika") {
                        winner_slot = Some(1);
                    }
                }
            }

            if session.battle().round_number() == 2 {
                break;
            }
        }

        assert!(saw_kill_feed, "SpectatorHud must capture SimEvent::Kill");
        assert!(
            saw_winner_banner,
            "round 1 must pass through Frozen/Reset with a RoundOutcome"
        );
        assert_eq!(
            session.battle().round_number(),
            2,
            "session must automatically roll into round 2 after Frozen + Reset"
        );
        assert_eq!(session.spawn_tag_opacity(), 1.0);

        let scores = session.battle().scores().to_vec();
        if let Some(win_id) = winner_slot {
            assert_eq!(scores[win_id], 1);
        }

        // Verify `.ttrep` v2 archive was emitted into both memory list and pending upload queue!
        assert_eq!(session.completed_replays().len(), 1);
        assert_eq!(session.recorded_entries().len(), 1);
        let uploads = session.drain_pending_upload_replays();
        assert_eq!(uploads.len(), 1);
        assert!(uploads[0].0.starts_with("local_"));

        assert!(std::sync::Arc::ptr_eq(&uploads[0].1, &session.recorded_entries()[0].bytes));
        assert!(std::sync::Arc::ptr_eq(&uploads[0].1, &session.completed_replays()[0]));
        let raw_ttrep = &session.completed_replays()[0];
        let decoded = TtrepReplay::decode(raw_ttrep).expect("valid .ttrep v2 binary");
        assert!(decoded.total_ticks > 20);
        assert!(decoded.initial_state.is_some());

        let mut replay_battle = decoded.build_battle().expect("reconstruct round 1 battle");
        let mut inputs_buf = Vec::new();
        let mut hits_buf = Vec::new();
        for tick_idx in 0..decoded.total_ticks {
            assert!(decoded.step_replay_tick(
                &mut replay_battle,
                tick_idx,
                &mut inputs_buf,
                &mut hits_buf
            ));
        }
        assert_eq!(
            replay_battle.round_number(),
            2,
            "replaying all recorded ticks of round 1 must transition into round 2 at the exact same tick"
        );
        assert_eq!(
            replay_battle.scores(),
            scores,
            "replayed .ttrep v2 scores must match live session scores bit-for-bit"
        );
    }
}
