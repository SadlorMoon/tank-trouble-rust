//! Pure-Rust local match session kernel (`GameSession`) driving 25 Hz fixed-step simulation,
//! high-refresh interpolation, dual-keyzone human input merging, fair `visible_for(None)`
//! `LaikaBot` AI decisions, brawl crate pacing, round rollover outcome banners, and
//! bit-exact `.ttrep` v2 `RoundRecorder` archiving.

use tank_ai::{LaikaBot, LaikaStatus, WorldThreats};
use tank_core::{
    encode_input, Battle, BattleSettings, CrateSettings, EquipmentKind, Hit, MazeOptions,
    ReplayActionKind, RenderSnapshot, RoundPhase, RoundRecorder, TankInput, WeaponKind,
    BRAWL_CRATE_INTERVAL_TICKS, MAX_PLAYABLE_TANKS,
};

use crate::input::Keyboard;
use crate::interpolate::Interpolator;
use crate::mouse::{MouseController, MouseMode};
use crate::painter::{Painter, Viewport};
use crate::render::{arena_origin, RenderOptions, SceneRenderer, TankColors};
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
            Self::VsLaika => "单机挑战 Laika",
            Self::LocalTwo => "双人同屏对战",
            Self::LocalThree => "三人同屏混战",
            Self::LaikaWatch => "双 Laika 观战",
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
            Self::VsLaika => "WASD/方向键 或 4399 经典鼠标直面对决原版 Laika 猎犬",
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchSetup {
    pub preset: DuelPreset,
    pub slots: Vec<SlotRole>,
    pub player_names: Vec<String>,
    pub brawl: bool,
    pub large_maze: bool,
    pub max_bullets: usize,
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
        Self {
            preset,
            slots,
            player_names,
            brawl,
            large_maze,
            max_bullets: max_bullets.clamp(1, 10),
            seed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoundOutcome {
    Winner { label: String, color_rgb: u32 },
    Draw,
}

pub struct GameSession {
    setup: MatchSetup,
    battle: Battle,
    interpolator: Interpolator,
    renderer: SceneRenderer,
    keyboard: Keyboard,
    mouse: MouseController,
    bots: Vec<Option<LaikaBot>>,
    threats_scratch: WorldThreats,
    hits_scratch: Vec<Hit>,
    inputs_scratch: Vec<TankInput>,
    input_bytes_scratch: Vec<u8>,
    recorder: RoundRecorder,
    completed_replays: Vec<Vec<u8>>,
    next_brawl_crate_tick: Option<u64>,
    round_start_tick: u64,
    accum_ms: f64,
    pacing: FramePacing,
    audio_muted: bool,
    use_skin: bool,
    show_probes: bool,
    show_nameplates: bool,
    menu_paused: bool,
}

impl GameSession {
    pub fn new(seed: u64, pack: Option<&RawAssetPack>) -> Self {
        let setup = MatchSetup::from_preset(DuelPreset::VsLaika, false, false, 5, seed);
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

        Self {
            setup,
            battle,
            interpolator,
            renderer,
            keyboard,
            mouse: MouseController::new(),
            bots,
            threats_scratch: WorldThreats::new(),
            hits_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            inputs_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            input_bytes_scratch: Vec::with_capacity(MAX_PLAYABLE_TANKS),
            recorder,
            completed_replays: Vec::new(),
            next_brawl_crate_tick: None,
            round_start_tick,
            accum_ms: 0.0,
            pacing: FramePacing::Auto,
            audio_muted: false,
            use_skin: true,
            show_probes: false,
            show_nameplates: true,
            menu_paused: false,
        }
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.renderer.set_skin_pack(pack);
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
        self.renderer.update_vfx(self.interpolator.current());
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
        self.renderer.update_vfx(self.interpolator.current());
        self.keyboard.reset();
        self.keyboard
            .set_round_frozen(self.interpolator.current().frozen());
        self.mouse.clear_trigger_state();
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

    pub fn toggle_audio_muted(&mut self) -> bool {
        self.audio_muted = !self.audio_muted;
        self.audio_muted
    }

    pub fn use_skin(&self) -> bool {
        self.use_skin
    }

    pub fn toggle_use_skin(&mut self) -> bool {
        self.use_skin = !self.use_skin;
        self.use_skin
    }

    pub fn show_probes(&self) -> bool {
        self.show_probes
    }

    pub fn toggle_show_probes(&mut self) -> bool {
        self.show_probes = !self.show_probes;
        self.show_probes
    }

    pub fn show_nameplates(&self) -> bool {
        self.show_nameplates
    }

    pub fn toggle_show_nameplates(&mut self) -> bool {
        self.show_nameplates = !self.show_nameplates;
        self.show_nameplates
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

    pub fn brawl_enabled(&self) -> bool {
        self.setup.brawl
    }

    pub fn toggle_brawl(&mut self) -> bool {
        self.setup.brawl = !self.setup.brawl;
        self.battle
            .set_spread_spawns(self.setup.brawl || self.setup.large_maze);
        self.next_brawl_crate_tick = None;
        self.setup.brawl
    }

    pub fn spawn_debug_crate(&mut self) -> bool {
        if self.battle.phase().frozen() {
            return false;
        }
        let spawned = self.battle.debug_spawn_crate();
        // Record unconditionally because `debug_spawn_crate` may advance `Battle`'s RNG even on `false`.
        self.recorder.record_pre_action(ReplayActionKind::SpawnCrate);
        if spawned {
            self.interpolator.refresh_sandbox(&self.battle);
        }
        spawned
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

    pub fn is_laika_1v1(&self) -> bool {
        self.setup.slots.len() == 2
            && matches!(self.setup.slots[0], SlotRole::Human(_))
            && self.setup.slots[1] == SlotRole::Laika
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
        if self.menu_paused || !dt_ms.is_finite() || dt_ms <= 0.0 {
            return 0;
        }
        self.accum_ms = (self.accum_ms + dt_ms).min(MAX_ACCUM_MS);
        let mut stepped = 0u32;
        while self.accum_ms >= TICK_MS {
            self.accum_ms -= TICK_MS;
            self.step_one_tick(viewport);
            stepped += 1;
        }
        stepped
    }

    pub fn step_ticks_exact(&mut self, ticks: u32, viewport: Viewport) {
        for _ in 0..ticks {
            self.step_one_tick(viewport);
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
            let name = self
                .setup
                .player_names
                .get(winner.id)
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("玩家 {}", winner.id + 1));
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

        let name = self
            .setup
            .player_names
            .get(winner_id)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| format!("玩家 {}", winner_id + 1));
        let color_rgb = TankColors::player(winner_id, self.is_laika_1v1()).turret;
        Some(RoundOutcome::Winner {
            label: format!("{name} 获胜"),
            color_rgb,
        })
    }

    pub fn completed_replays(&self) -> &[Vec<u8>] {
        &self.completed_replays
    }

    /// Renders the arena, tanks, VFX, overhead nameplates, bottom HUD, Laika portrait,
    /// and (when active) the 4399 mouse reticle — without mutating input queues.
    pub fn render_world(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
    ) -> BusyFrameCounts {
        let alpha = self.interpolation_alpha();
        let frame = self.interpolator.frame_f32(alpha);
        let name_refs: Vec<&str> = self.setup.player_names.iter().map(String::as_str).collect();
        let laika_1v1 = self.is_laika_1v1();
        let opts = RenderOptions {
            player_names: &name_refs,
            show_nameplates: self.show_nameplates,
            show_probes: self.show_probes,
            laika_status: if laika_1v1 { self.laika_status() } else { None },
            use_skin: self.use_skin,
            max_bullets: self.setup.max_bullets,
        };
        let counts = self.renderer.render(painter, viewport, frame, &opts);

        if !self.menu_paused && self.mouse.mode() != MouseMode::Off {
            if let Some(controlled_slot) = self.primary_mouse_human_slot() {
                let frame_after = self.interpolator.frame_f32(alpha);
                let snapshot = frame_after.snapshot;
                if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
                    let origin = arena_origin(snapshot);
                    let arena_scale =
                        crate::render::arena_view(snapshot, origin).a * viewport.stage_scale;
                    let shake_backing = self.renderer.vfx().screen_offset(arena_scale);
                    let active_skin = self.renderer.skin().filter(|_| self.use_skin);
                    self.mouse.draw_reticle(
                        painter,
                        viewport,
                        shake_backing,
                        frame_after,
                        origin,
                        controlled_slot,
                        laika_1v1,
                        active_skin,
                    );
                }
            }
        }
        counts
    }

    fn push_completed_replay(&mut self, bytes: Vec<u8>) {
        if self.completed_replays.len() >= MAX_COMPLETED_REPLAYS {
            self.completed_replays.remove(0);
        }
        self.completed_replays.push(bytes);
    }

    fn flush_recorder_if_at_least(&mut self, min_ticks: u32) {
        if let Some(bytes) = self
            .recorder
            .build_replay(min_ticks)
            .and_then(|rep| rep.encode().ok())
        {
            self.push_completed_replay(bytes);
        }
    }

    fn apply_sandbox_and_record(&mut self) {
        if self.battle.phase().frozen() {
            self.keyboard.clear_sandbox();
            return;
        }
        let count = self.battle.tanks().len();
        let human_count = self
            .setup
            .slots
            .iter()
            .filter(|r| matches!(r, SlotRole::Human(_)))
            .count();
        if human_count == 0 {
            self.keyboard.clear_sandbox();
            return;
        }

        let prev_weapons: Vec<WeaponKind> =
            self.battle.tanks().iter().map(|t| t.weapon()).collect();
        let prev_equips: Vec<Option<EquipmentKind>> =
            self.battle.tanks().iter().map(|t| t.equipment()).collect();
        let prev_crates_len = self.interpolator.current().crates().len();

        let (any_changed, duel_crate_flag) = if human_count >= 2 {
            let (l, c) = self.keyboard.apply_duel_sandbox(&mut self.battle);
            (l || c, Some(c))
        } else {
            (self.keyboard.apply_sandbox(&mut self.battle), None)
        };

        if !any_changed {
            return;
        }

        self.interpolator.refresh_sandbox(&self.battle);
        let crate_spawned = duel_crate_flag
            .unwrap_or_else(|| self.interpolator.current().crates().len() > prev_crates_len);

        for id in 0..count {
            let cur_w = self.battle.tanks()[id].weapon();
            if cur_w != prev_weapons[id] {
                self.recorder.record_pre_action(ReplayActionKind::SetWeapon {
                    slot: id as u8,
                    weapon_id: weapon_to_replay_id(cur_w),
                });
                if let Some(Some(bot)) = self.bots.get_mut(id) {
                    bot.reset_loadout();
                }
            }
            let cur_eq = self.battle.tanks()[id].equipment();
            if cur_eq != prev_equips[id] {
                self.recorder
                    .record_pre_action(ReplayActionKind::SetEquipment {
                        slot: id as u8,
                        equip_id: equip_to_replay_id(cur_eq),
                    });
            }
        }
        if crate_spawned {
            self.recorder.record_pre_action(ReplayActionKind::SpawnCrate);
        }
    }

    fn step_one_tick(&mut self, viewport: Viewport) {
        self.apply_sandbox_and_record();

        let count = self.battle.tanks().len();
        let human_slots_count = self
            .setup
            .slots
            .iter()
            .filter(|r| matches!(r, SlotRole::Human(_)))
            .count();

        // 1. Sample 3 physical keyboard zones once for this 25 Hz tick.
        let kb_ticks = self.keyboard.next_tick_3p();
        let single_human_merged = or_inputs(kb_ticks[0], kb_ticks[1]);

        // 2. Sample human-only mouse control (never given to any AI slot).
        let mouse_slot = self.primary_mouse_human_slot();
        let origin = arena_origin(self.interpolator.current());
        let mouse_sample = if self.mouse.mode() != MouseMode::Off {
            mouse_slot.map(|slot| {
                let out = self
                    .mouse
                    .sample_human_tick(slot, viewport, self.interpolator.current(), origin);
                (slot, out)
            })
        } else {
            None
        };

        for slot in 0..count {
            if let Some((m_slot, m_out)) = mouse_sample.filter(|(s, _)| *s == slot) {
                if let Some(pt) = m_out.engine_mouse_aim {
                    self.battle.set_mouse_aim(m_slot, Some(pt));
                    self.battle.set_remote_aim(m_slot, Some(pt));
                    self.recorder
                        .record_mouse_aim(m_slot, 1, pt.x as f32, pt.y as f32);
                } else if let Some(pt) = m_out.engine_remote_aim {
                    self.battle.set_mouse_aim(m_slot, None);
                    self.battle.set_remote_aim(m_slot, Some(pt));
                    self.recorder
                        .record_mouse_aim(m_slot, 2, pt.x as f32, pt.y as f32);
                } else {
                    self.battle.set_mouse_aim(m_slot, None);
                    self.battle.set_remote_aim(m_slot, None);
                    self.recorder.record_mouse_aim(m_slot, 0, 0.0, 0.0);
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
            let vis = self.interpolator.current().visible_for(None);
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

        if self.battle.round_number() != prev_round {
            // Seal the completed round into `.ttrep` v2 and re-arm for the new round.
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
        } else if self.setup.brawl
            && self.battle.phase() == RoundPhase::Playing
            && self.battle.first_crate_wave_done()
        {
            let cur_tick = self.battle.tick();
            match self.next_brawl_crate_tick {
                None => {
                    self.next_brawl_crate_tick =
                        Some(cur_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(due) if cur_tick >= due => {
                    let _ = self.battle.debug_spawn_crate();
                    self.recorder.record_post_brawl_crate();
                    self.next_brawl_crate_tick =
                        Some(cur_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(_) => {}
            }
        }

        self.interpolator.advance(&self.battle);
        let frozen = self.interpolator.current().frozen();
        self.renderer.update_vfx(self.interpolator.current());
        self.keyboard.set_round_frozen(frozen);
        if frozen {
            self.mouse.clear_trigger_state();
        }
    }
}

fn or_inputs(a: TankInput, b: TankInput) -> TankInput {
    TankInput {
        forward: a.forward || b.forward,
        backward: a.backward || b.backward,
        left: a.left || b.left,
        right: a.right || b.right,
        fire: a.fire || b.fire,
    }
}

fn normalize_setup(setup: &mut MatchSetup) {
    setup.max_bullets = setup.max_bullets.clamp(1, 10);
    if setup.slots.len() < 2 {
        setup.slots = vec![SlotRole::Human(0), SlotRole::Laika];
    } else if setup.slots.len() > MAX_PLAYABLE_TANKS {
        setup.slots.truncate(MAX_PLAYABLE_TANKS);
    }
    while setup.player_names.len() < setup.slots.len() {
        let idx = setup.player_names.len();
        let default_name = match setup.slots[idx] {
            SlotRole::Human(_) => format!("玩家 {}", idx + 1),
            SlotRole::Laika => "Laika AI".to_owned(),
        };
        setup.player_names.push(default_name);
    }
    setup.player_names.truncate(setup.slots.len());
}

fn fixed_maze_for(setup: &MatchSetup) -> Option<MazeOptions> {
    setup.large_maze.then_some(MazeOptions {
        width: 10,
        height: 7,
        open_dead_ends: false,
    })
}

fn build_battle_from_setup(setup: &MatchSetup) -> (Battle, Option<MazeOptions>) {
    let count = setup.slots.len().clamp(2, MAX_PLAYABLE_TANKS);
    let settings = BattleSettings {
        max_bullets: setup.max_bullets.clamp(1, 10),
        use_smooth_collision: true,
    };
    let options = settings.with_crates(CrateSettings::default());
    let fixed_maze = fixed_maze_for(setup);
    let spread_spawns = setup.brawl || setup.large_maze;
    let battle = Battle::new_configured_round(
        count,
        options,
        fixed_maze,
        setup.seed,
        spread_spawns,
        false,
    )
    .expect("valid configured local match battle");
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

fn team_cn_name(tid: u8) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::KeyCode;
    use tank_core::TtrepReplay;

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
                .filter(|ev| {
                    matches!(
                        ev,
                        tank_core::SimEvent::WeaponFired { owner: 0, .. }
                    )
                })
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
                    // Step 0 applies `Digit7` + turns toward Laika; step 1 fires the DeathRay
                    // (with periodic fallback clicks if still playing past tick 60).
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

        assert!(
            saw_winner_banner,
            "round 1 must pass through Frozen/Reset with a RoundOutcome"
        );
        assert_eq!(
            session.battle().round_number(),
            2,
            "session must automatically roll into round 2 after Frozen + Reset"
        );
        // Spawn tag opacity must reset to 1.0 at the start of round 2!
        assert_eq!(session.spawn_tag_opacity(), 1.0);

        // Total score must have accumulated for the winning tank (unless mutual simultaneous draw).
        let scores = session.battle().scores();
        if let Some(win_id) = winner_slot {
            assert_eq!(scores[win_id], 1);
        }

        // Verify `.ttrep` v2 archive was emitted and replays 100% losslessly via `TtrepReplay::decode`!
        assert_eq!(session.completed_replays().len(), 1);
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
