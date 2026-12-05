//! Headless Pure-4399 v4.0 arena runner, telemetry collector, and `.ttrep` recorder.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tank_ai::{LaikaBot, WorldThreats};
use tank_core::special::GATLING_FIRE_INTERVAL;
use tank_core::{
    encode_input, Battle, BattleSettings, CrateSettings, EquipmentKind, EquipmentSnapshot, Hit,
    MazeOptions, Point, ProjectileKind, RenderSnapshot, RoundPhase, TankId, TankInput, ToroPhase,
    WeaponKind, MAX_TANKS,
};

use crate::builtin_bots::EmbeddedBotKind;
use crate::protocol::{build_tick_observation, weapon_to_str};
use crate::subprocess_bot::SubprocessBot;
use crate::ttrep::TtrepReplay;

/// 2.0 seconds at 25 Hz.
pub const PRE_DEATH_WINDOW_TICKS: usize = 50;
pub const PRE_DEATH_SAMPLE_STRIDE: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotSpec {
    Laika,
    Master,
    Sniper,
    Rusher,
    Trapper,
    Dummy,
    Command(String),
}

impl BotSpec {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("laika") {
            return Ok(Self::Laika);
        }
        if trimmed.eq_ignore_ascii_case("master") || trimmed.eq_ignore_ascii_case("master4399") {
            return Ok(Self::Master);
        }
        if trimmed.eq_ignore_ascii_case("sniper") {
            return Ok(Self::Sniper);
        }
        if trimmed.eq_ignore_ascii_case("rusher") {
            return Ok(Self::Rusher);
        }
        if trimmed.eq_ignore_ascii_case("trapper") {
            return Ok(Self::Trapper);
        }
        if trimmed.eq_ignore_ascii_case("dummy") {
            return Ok(Self::Dummy);
        }
        if trimmed.len() >= 4 && trimmed[..4].eq_ignore_ascii_case("cmd:") {
            let cmd = trimmed[4..].trim();
            if cmd.is_empty() {
                return Err("`cmd:` bot specification requires a non-empty command".to_string());
            }
            return Ok(Self::Command(cmd.to_string()));
        }
        Err(format!(
            "invalid --bot spec `{raw}` (expected `laika`, `master`, `sniper`, `rusher`, `trapper`, `dummy`, or `cmd:<COMMAND>`)"
        ))
    }

    pub fn kind_label(&self) -> String {
        match self {
            Self::Laika => "laika".to_string(),
            Self::Master => "master".to_string(),
            Self::Sniper => "sniper".to_string(),
            Self::Rusher => "rusher".to_string(),
            Self::Trapper => "trapper".to_string(),
            Self::Dummy => "dummy".to_string(),
            Self::Command(cmd) => format!("cmd:{cmd}"),
        }
    }

    pub fn default_name(&self, slot: usize) -> String {
        match self {
            Self::Laika => format!("Laika{}", slot + 1),
            Self::Master => EmbeddedBotKind::Master.display_name().to_string(),
            Self::Sniper => EmbeddedBotKind::Sniper.display_name().to_string(),
            Self::Rusher => EmbeddedBotKind::Rusher.display_name().to_string(),
            Self::Trapper => EmbeddedBotKind::Trapper.display_name().to_string(),
            Self::Dummy => format!("Dummy{}", slot + 1),
            Self::Command(_) => format!("Bot{}", slot + 1),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArenaConfig {
    pub bots: Vec<BotSpec>,
    pub names: Vec<String>,
    pub seed: u64,
    pub rounds: usize,
    pub max_ticks: u64,
    pub fixed_maze: Option<MazeOptions>,
    pub max_bullets: usize,
    pub use_smooth_collision: bool,
    pub crate_max: usize,
    pub crate_interval_mult: f64,
    pub timeout_ms: u64,
    pub start_weapons: Vec<(TankId, WeaponKind)>,
    pub start_equips: Vec<(TankId, Option<EquipmentKind>)>,
    pub brawl_shield: bool,
    pub spread_spawns: bool,
    pub team_2v2: bool,
    pub teams: Option<Vec<u8>>,
    pub spawn_crate_at_start: bool,
    pub replay_path: Option<PathBuf>,
    pub telemetry_path: Option<PathBuf>,
}

impl Default for ArenaConfig {
    fn default() -> Self {
        Self {
            bots: vec![BotSpec::Laika, BotSpec::Laika],
            names: Vec::new(),
            seed: 4399,
            rounds: 1,
            max_ticks: 1500,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            timeout_ms: 100,
            start_weapons: Vec::new(),
            start_equips: Vec::new(),
            brawl_shield: false,
            spread_spawns: false,
            team_2v2: false,
            teams: None,
            spawn_crate_at_start: false,
            replay_path: None,
            telemetry_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TankBrief {
    pub id: TankId,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub alive: bool,
    pub weapon: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreDeathKeyframe {
    pub tick: u64,
    pub tanks_summary: Vec<TankBrief>,
    pub last_thoughts: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeathCapture {
    pub round: usize,
    pub tick: u64,
    pub victim: TankId,
    pub killer: TankId,
    pub weapon: String,
    pub tanks_summary: Vec<TankBrief>,
    pub last_thoughts: Vec<Option<String>>,
    pub keyframes: Vec<PreDeathKeyframe>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotTelemetry {
    pub slot: usize,
    pub name: String,
    pub kind: String,
    pub wins: u64,
    pub kills: u64,
    pub deaths: u64,
    pub suicides: u64,
    pub shots_fired: u64,
    pub weapon_shots: BTreeMap<String, u64>,
    pub weapon_kills: BTreeMap<String, u64>,
    pub crates_picked: u64,
    pub timeouts: u64,
    pub avg_latency_ms: f64,
    pub max_latency_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetryReport {
    pub seed: u64,
    pub rounds: usize,
    pub tank_count: usize,
    pub names: Vec<String>,
    pub scores: Vec<u64>,
    pub draws: u64,
    pub total_ticks: u64,
    pub avg_round_ticks: f64,
    pub per_slot: Vec<SlotTelemetry>,
    pub pre_death_2s: Vec<DeathCapture>,
}

#[derive(Clone, Debug)]
pub struct ArenaResult {
    pub telemetry: TelemetryReport,
    /// Recorded `.ttrep` v1 replay of round 1 (when `rounds == 1`) or the most action-packed round
    /// (when `rounds > 1`).
    pub replay: TtrepReplay,
    /// 1-based round number saved in `replay`.
    pub replay_round: usize,
}

enum SlotController {
    Laika(LaikaBot),
    Dummy,
    Subprocess(SubprocessBot),
}

struct SlotRuntime {
    controller: SlotController,
    total_ticks: u64,
    total_latency_us: u64,
    max_latency_us: u64,
}

impl SlotRuntime {
    fn new(
        slot: usize,
        spec: &BotSpec,
        settings: BattleSettings,
        seed: u64,
        timeout: Duration,
    ) -> Result<Self, String> {
        let controller = match spec {
            BotSpec::Laika => {
                SlotController::Laika(LaikaBot::new(slot, settings).with_round_start_seed(seed))
            }
            BotSpec::Master => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Master.label(),
                EmbeddedBotKind::Master.payload_b64(),
                EmbeddedBotKind::Master.mask_key(),
                timeout,
            )?),
            BotSpec::Sniper => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Sniper.label(),
                EmbeddedBotKind::Sniper.payload_b64(),
                EmbeddedBotKind::Sniper.mask_key(),
                timeout,
            )?),
            BotSpec::Rusher => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Rusher.label(),
                EmbeddedBotKind::Rusher.payload_b64(),
                EmbeddedBotKind::Rusher.mask_key(),
                timeout,
            )?),
            BotSpec::Trapper => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Trapper.label(),
                EmbeddedBotKind::Trapper.payload_b64(),
                EmbeddedBotKind::Trapper.mask_key(),
                timeout,
            )?),
            BotSpec::Dummy => SlotController::Dummy,
            BotSpec::Command(cmd) => SlotController::Subprocess(SubprocessBot::spawn(cmd, timeout)?),
        };
        Ok(Self {
            controller,
            total_ticks: 0,
            total_latency_us: 0,
            max_latency_us: 0,
        })
    }

    fn reset_for_round(&mut self, slot: usize, settings: BattleSettings, round_seed: u64) {
        if let SlotController::Laika(bot) = &mut self.controller {
            *bot = LaikaBot::new(slot, settings).with_round_start_seed(round_seed);
        }
    }

    fn decide(
        &mut self,
        slot: usize,
        round_number: u64,
        max_bullets: usize,
        battle: &Battle,
        full_snapshot: &RenderSnapshot,
        visible_snapshot: &RenderSnapshot,
        threats: Option<&WorldThreats>,
    ) -> TankInput {
        match &mut self.controller {
            SlotController::Laika(bot) => {
                let start = Instant::now();
                let input = match threats {
                    Some(t) => {
                        bot.decide_snapshot_with_threats(battle.maze(), visible_snapshot, t)
                    }
                    None => bot.input(battle.maze(), visible_snapshot),
                };
                let elapsed_us = start.elapsed().as_micros() as u64;
                self.total_ticks = self.total_ticks.saturating_add(1);
                self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                self.max_latency_us = self.max_latency_us.max(elapsed_us);
                input
            }
            SlotController::Dummy => {
                self.total_ticks = self.total_ticks.saturating_add(1);
                TankInput::default()
            }
            SlotController::Subprocess(bot) => {
                let obs = build_tick_observation(
                    battle,
                    full_snapshot,
                    slot,
                    Some(round_number),
                    max_bullets,
                );
                bot.step(&obs)
            }
        }
    }

    fn last_thought(&self) -> Option<String> {
        match &self.controller {
            SlotController::Laika(bot) => Some(format!("laika:{:?}", bot.status())),
            SlotController::Dummy => None,
            SlotController::Subprocess(bot) => bot.last_thought().map(str::to_string),
        }
    }

    fn timeouts(&self) -> u64 {
        match &self.controller {
            SlotController::Subprocess(bot) => bot.timeouts(),
            _ => 0,
        }
    }

    fn avg_latency_ms(&self) -> f64 {
        match &self.controller {
            SlotController::Subprocess(bot) => bot.avg_latency_ms(),
            _ => {
                if self.total_ticks == 0 {
                    0.0
                } else {
                    (self.total_latency_us as f64 / self.total_ticks as f64) / 1000.0
                }
            }
        }
    }

    fn max_latency_ms(&self) -> f64 {
        match &self.controller {
            SlotController::Subprocess(bot) => bot.max_latency_ms(),
            _ => self.max_latency_us as f64 / 1000.0,
        }
    }

    fn send_end(&mut self, scores: &[u64]) {
        if let SlotController::Subprocess(bot) = &mut self.controller {
            bot.send_end(scores);
        }
    }
}

fn gatling_shots_left(battle: &Battle, slot: TankId) -> u32 {
    match battle.gatling_state(slot) {
        Some((warmup_left, fire_ticks_left)) => {
            if warmup_left == 0 && fire_ticks_left == 0 {
                0
            } else {
                let rem = fire_ticks_left.saturating_sub(warmup_left.saturating_sub(1));
                if rem == 0 {
                    0
                } else {
                    rem.div_ceil(GATLING_FIRE_INTERVAL)
                }
            }
        }
        None => 0,
    }
}

fn toro_phase_of(snapshot: &RenderSnapshot, slot: TankId) -> Option<ToroPhase> {
    snapshot.equipment().iter().find_map(|eq| match *eq {
        EquipmentSnapshot::ElToro { owner, phase, .. } if owner == slot => Some(phase),
        _ => None,
    })
}

fn summarize_tanks(snapshot: &RenderSnapshot) -> Vec<TankBrief> {
    snapshot
        .tanks()
        .iter()
        .map(|t| TankBrief {
            id: t.id,
            x: t.pose.position.x,
            y: t.pose.position.y,
            angle: t.pose.angle_deg,
            alive: t.alive,
            weapon: weapon_to_str(t.weapon).to_string(),
        })
        .collect()
}

fn dist_sq(a: Point, b: Point) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

fn infer_kill_weapon(
    hit: Hit,
    before: &RenderSnapshot,
    after: &RenderSnapshot,
    tick: u64,
    last_mine_det_tick: &[Option<u64>],
    last_frag_det_tick: &[Option<u64>],
) -> &'static str {
    let owner = hit.owner;
    let victim_pos = after
        .tanks()
        .get(hit.victim)
        .or_else(|| before.tanks().get(hit.victim))
        .map_or(Point::new(0.0, 0.0), |t| t.pose.position);

    // 1. Active Death Ray firing on this tick
    if after
        .death_rays()
        .iter()
        .any(|r| r.owner == owner && r.warmup_left == 0 && r.active_left > 0)
    {
        return "death_ray";
    }

    // 2. Active Laser beam whose polyline reaches near victim
    let scale = before.scale();
    let laser_hit = after.lasers().iter().any(|l| {
        l.owner == owner
            && l.points
                .last()
                .map_or(false, |&p| dist_sq(p, victim_pos) <= (scale * 1.1).powi(2))
    });
    if laser_hit {
        return "laser";
    }

    // 3. Check vanished bullets or special projectiles belonging to owner
    let before_bullets = before.bullets().iter().filter(|b| b.owner == owner).count();
    let after_bullets = after.bullets().iter().filter(|b| b.owner == owner).count();

    let mut best_kind: Option<(&'static str, f64)> = None;
    let consider = |best: &mut Option<(&'static str, f64)>, kind: &'static str, d2: f64| {
        if best.map_or(true, |(_, cur)| d2 < cur) {
            *best = Some((kind, d2));
        }
    };

    if before_bullets > after_bullets {
        for b in before.bullets().iter().filter(|b| b.owner == owner) {
            consider(&mut best_kind, "bullet", dist_sq(b.position, victim_pos));
        }
    }

    for kind in [
        ProjectileKind::RcMissile,
        ProjectileKind::Homing,
        ProjectileKind::Gatling,
        ProjectileKind::FragBomb,
        ProjectileKind::Fragment,
    ] {
        let before_count = before
            .projectiles()
            .iter()
            .filter(|p| p.owner == owner && p.kind == kind)
            .count();
        let after_count = after
            .projectiles()
            .iter()
            .filter(|p| p.owner == owner && p.kind == kind)
            .count();
        if before_count > after_count {
            let label = match kind {
                ProjectileKind::RcMissile => "remote",
                ProjectileKind::Homing => "homing",
                ProjectileKind::Gatling => "gatling",
                ProjectileKind::FragBomb => "frag",
                ProjectileKind::Fragment => {
                    let mine_t = last_mine_det_tick.get(owner).copied().flatten();
                    let frag_t = last_frag_det_tick.get(owner).copied().flatten();
                    match (mine_t, frag_t) {
                        (Some(mt), Some(ft)) if mt >= ft && tick.saturating_sub(mt) <= 80 => "mine",
                        (Some(mt), None) if tick.saturating_sub(mt) <= 80 => "mine",
                        _ => "frag",
                    }
                }
            };
            for p in before
                .projectiles()
                .iter()
                .filter(|p| p.owner == owner && p.kind == kind)
            {
                consider(&mut best_kind, label, dist_sq(p.position, victim_pos));
            }
        }
    }

    if let Some((kind, _)) = best_kind {
        return kind;
    }

    before
        .tanks()
        .get(owner)
        .map_or("bullet", |t| weapon_to_str(t.weapon))
}

fn write_json_file(path: &Path, report: &TelemetryReport) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dir `{}`: {e}", parent.display()))?;
        }
    }
    let json = serde_json::to_string_pretty(report)
        .map_err(|e| format!("failed to serialize telemetry: {e}"))?;
    fs::write(path, json)
        .map_err(|e| format!("failed to write telemetry `{}`: {e}", path.display()))
}

/// Runs a complete headless Pure-4399 match across `config.rounds` rounds,
/// collects telemetry + 2s pre-death captures, and optionally saves `.ttrep` and JSON telemetry.
pub fn run_arena(config: &ArenaConfig) -> Result<ArenaResult, String> {
    let tank_count = config.bots.len();
    if !(2..=MAX_TANKS).contains(&tank_count) {
        return Err(format!(
            "arena requires between 2 and {MAX_TANKS} bots, got {tank_count}"
        ));
    }
    if config.rounds == 0 {
        return Err("rounds must be at least 1".to_string());
    }
    if !config.crate_interval_mult.is_finite() || config.crate_interval_mult <= 0.0 {
        return Err(format!(
            "invalid crate_interval_mult: {}",
            config.crate_interval_mult
        ));
    }

    let names: Vec<String> = (0..tank_count)
        .map(|slot| {
            config
                .names
                .get(slot)
                .filter(|n| !n.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| config.bots[slot].default_name(slot))
        })
        .collect();

    let max_bullets = config.max_bullets.min(10);
    let settings = BattleSettings {
        max_bullets,
        use_smooth_collision: config.use_smooth_collision,
    };
    let crate_settings = CrateSettings::new(config.crate_max.min(10), config.crate_interval_mult);
    let options = settings.with_crates(crate_settings);
    let timeout = Duration::from_millis(config.timeout_ms.max(1));

    let mut runtimes: Vec<SlotRuntime> = config
        .bots
        .iter()
        .enumerate()
        .map(|(slot, spec)| SlotRuntime::new(slot, spec, settings, config.seed, timeout))
        .collect::<Result<Vec<_>, _>>()?;

    let mut per_slot: Vec<SlotTelemetry> = (0..tank_count)
        .map(|slot| SlotTelemetry {
            slot,
            name: names[slot].clone(),
            kind: config.bots[slot].kind_label(),
            wins: 0,
            kills: 0,
            deaths: 0,
            suicides: 0,
            shots_fired: 0,
            weapon_shots: BTreeMap::new(),
            weapon_kills: BTreeMap::new(),
            crates_picked: 0,
            timeouts: 0,
            avg_latency_ms: 0.0,
            max_latency_ms: 0.0,
        })
        .collect();

    let mut match_scores = vec![0u64; tank_count];
    let mut draws = 0u64;
    let mut total_ticks = 0u64;
    let mut pre_death_2s: Vec<DeathCapture> = Vec::new();

    let mut best_replay: Option<(u64, usize, TtrepReplay)> = None;
    let has_laika = config.bots.iter().any(|b| matches!(b, BotSpec::Laika));

    for round_idx in 0..config.rounds {
        let round_number = (round_idx + 1) as u64;
        let round_seed = config.seed.wrapping_add(round_idx as u64);

        let mut battle = if config.team_2v2 || config.spread_spawns {
            Battle::new_configured_round(
                tank_count,
                options,
                config.fixed_maze,
                round_seed,
                config.spread_spawns,
                config.team_2v2,
            )
        } else {
            Battle::new_random_round_with_options(
                tank_count,
                options,
                config.fixed_maze,
                round_seed,
            )
        }
        .map_err(|e| format!("failed to build round {round_number}: {e}"))?;
        if config.brawl_shield {
            battle.set_brawl_shield(true);
        }
        if let Some(teams) = &config.teams {
            battle.set_custom_teams(teams)?;
        }

        for &(slot, weapon) in &config.start_weapons {
            if slot < tank_count {
                battle.debug_set_weapon(slot, weapon);
            }
        }
        for &(slot, equip) in &config.start_equips {
            if slot < tank_count {
                battle.set_equipment(slot, equip);
            }
        }
        if config.spawn_crate_at_start {
            battle.debug_spawn_crate();
        }

        for (slot, runtime) in runtimes.iter_mut().enumerate() {
            runtime.reset_for_round(slot, settings, round_seed);
        }

        let mut prev_fire = vec![false; tank_count];
        let mut last_mine_det_tick: Vec<Option<u64>> = vec![None; tank_count];
        let mut last_frag_det_tick: Vec<Option<u64>> = vec![None; tank_count];
        let mut ring: VecDeque<PreDeathKeyframe> = VecDeque::with_capacity(PRE_DEATH_WINDOW_TICKS);

        let mut round_inputs: Vec<u8> = Vec::new();
        let mut round_ticks = 0u32;
        let mut round_action_score = 0u64;
        let mut hits = Vec::new();

        let mut full_snap = battle.snapshot();

        for _ in 0..config.max_ticks {
            if matches!(
                battle.phase(),
                RoundPhase::Frozen { .. } | RoundPhase::Reset { .. }
            ) {
                break;
            }

            let visible_snap = full_snap.visible_for(None);
            let threats =
                has_laika.then(|| WorldThreats::from_snapshot(battle.maze(), &visible_snap));

            let mut inputs = Vec::with_capacity(tank_count);
            for (slot, runtime) in runtimes.iter_mut().enumerate() {
                let input = runtime.decide(
                    slot,
                    round_number,
                    max_bullets,
                    &battle,
                    &full_snap,
                    &visible_snap,
                    threats.as_ref(),
                );
                inputs.push(input);
            }

            let current_thoughts: Vec<Option<String>> =
                runtimes.iter().map(SlotRuntime::last_thought).collect();
            let current_tanks = summarize_tanks(&full_snap);
            if ring.len() == PRE_DEATH_WINDOW_TICKS {
                ring.pop_front();
            }
            ring.push_back(PreDeathKeyframe {
                tick: full_snap.tick(),
                tanks_summary: current_tanks,
                last_thoughts: current_thoughts.clone(),
            });

            // Capture pre-step per-slot weapon/gatling/mine counts for accurate shot telemetry.
            let prev_gatling_shots: Vec<u32> = (0..tank_count)
                .map(|s| gatling_shots_left(&battle, s))
                .collect();
            let prev_bullet_counts: Vec<usize> = (0..tank_count)
                .map(|s| full_snap.bullets().iter().filter(|b| b.owner == s).count())
                .collect();
            let prev_laser_counts: Vec<usize> = (0..tank_count)
                .map(|s| full_snap.lasers().iter().filter(|l| l.owner == s).count())
                .collect();
            let prev_frag_counts: Vec<usize> = (0..tank_count)
                .map(|s| {
                    full_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == s && p.kind == ProjectileKind::FragBomb)
                        .count()
                })
                .collect();
            let prev_homing_counts: Vec<usize> = (0..tank_count)
                .map(|s| {
                    full_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == s && p.kind == ProjectileKind::Homing)
                        .count()
                })
                .collect();
            let prev_rc_counts: Vec<usize> = (0..tank_count)
                .map(|s| {
                    full_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == s && p.kind == ProjectileKind::RcMissile)
                        .count()
                })
                .collect();
            let prev_ray_counts: Vec<usize> = (0..tank_count)
                .map(|s| {
                    full_snap
                        .death_rays()
                        .iter()
                        .filter(|r| r.owner == s)
                        .count()
                })
                .collect();
            let prev_mine_counts: Vec<usize> = (0..tank_count)
                .map(|s| full_snap.mines().iter().filter(|m| m.owner == s).count())
                .collect();

            for &inp in &inputs {
                round_inputs.push(encode_input(inp));
            }

            let new_tick = battle
                .step_into(&inputs, &mut hits)
                .map_err(|e| format!("battle step failed on round {round_number}: {e}"))?;
            round_ticks = round_ticks.saturating_add(1);
            total_ticks = total_ticks.saturating_add(1);

            let after_snap = battle.snapshot();

            // Detect mine/frag detonations for accurate fragment kill attribution.
            for slot in 0..tank_count {
                let after_mines = after_snap.mines().iter().filter(|m| m.owner == slot).count();
                if after_mines < prev_mine_counts[slot] {
                    last_mine_det_tick[slot] = Some(new_tick);
                }
                let after_frags = after_snap
                    .projectiles()
                    .iter()
                    .filter(|p| p.owner == slot && p.kind == ProjectileKind::FragBomb)
                    .count();
                if after_frags < prev_frag_counts[slot] {
                    last_frag_det_tick[slot] = Some(new_tick);
                }
            }

            // Track crate pickups and weapon shots.
            for slot in 0..tank_count {
                let before_tank = &full_snap.tanks()[slot];
                let after_tank = &after_snap.tanks()[slot];
                let pulled = inputs[slot].fire && !prev_fire[slot];
                prev_fire[slot] = inputs[slot].fire;

                if before_tank.weapon == WeaponKind::Bullet
                    && after_tank.weapon != WeaponKind::Bullet
                {
                    per_slot[slot].crates_picked += 1;
                    round_action_score += 3;
                }

                let mut fired_weapon: Option<&'static str> = None;
                let mut fired_count = 0u64;

                let before_toro = toro_phase_of(&full_snap, slot);
                let after_toro = toro_phase_of(&after_snap, slot);
                if before_toro == Some(ToroPhase::Ready)
                    && matches!(after_toro, Some(ToroPhase::Charging { .. }))
                {
                    fired_weapon = Some("el_toro");
                    fired_count = 1;
                } else if pulled
                    && before_tank.alive
                    && !before_tank.control_locked
                    && before_tank.weapon == WeaponKind::Bullet
                    && before_toro.is_none()
                    && prev_bullet_counts[slot] < max_bullets
                {
                    fired_weapon = Some("bullet");
                    fired_count = 1;
                } else {
                    let after_lasers = after_snap
                        .lasers()
                        .iter()
                        .filter(|l| l.owner == slot)
                        .count();
                    let after_frags = after_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == slot && p.kind == ProjectileKind::FragBomb)
                        .count();
                    let after_homing = after_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == slot && p.kind == ProjectileKind::Homing)
                        .count();
                    let after_rc = after_snap
                        .projectiles()
                        .iter()
                        .filter(|p| p.owner == slot && p.kind == ProjectileKind::RcMissile)
                        .count();
                    let after_rays = after_snap
                        .death_rays()
                        .iter()
                        .filter(|r| r.owner == slot)
                        .count();
                    let after_gatling_shots = gatling_shots_left(&battle, slot);

                    if after_lasers > prev_laser_counts[slot] {
                        fired_weapon = Some("laser");
                        fired_count = (after_lasers - prev_laser_counts[slot]) as u64;
                    } else if after_frags > prev_frag_counts[slot] {
                        fired_weapon = Some("frag");
                        fired_count = (after_frags - prev_frag_counts[slot]) as u64;
                    } else if after_homing > prev_homing_counts[slot] {
                        fired_weapon = Some("homing");
                        fired_count = (after_homing - prev_homing_counts[slot]) as u64;
                    } else if after_rc > prev_rc_counts[slot] {
                        fired_weapon = Some("remote");
                        fired_count = (after_rc - prev_rc_counts[slot]) as u64;
                    } else if after_rays > prev_ray_counts[slot] {
                        fired_weapon = Some("death_ray");
                        fired_count = (after_rays - prev_ray_counts[slot]) as u64;
                    } else if before_tank.weapon == WeaponKind::Mine
                        && after_tank.mines_left < before_tank.mines_left
                    {
                        fired_weapon = Some("mine");
                        fired_count = u64::from(before_tank.mines_left - after_tank.mines_left);
                    } else if before_tank.weapon == WeaponKind::Gatling
                        && prev_gatling_shots[slot] > after_gatling_shots
                    {
                        fired_weapon = Some("gatling");
                        fired_count = u64::from(prev_gatling_shots[slot] - after_gatling_shots);
                    }
                }

                if let Some(w) = fired_weapon {
                    per_slot[slot].shots_fired += fired_count;
                    *per_slot[slot]
                        .weapon_shots
                        .entry(w.to_string())
                        .or_insert(0) += fired_count;
                    round_action_score += fired_count;
                }
            }

            // Record hits, kills, deaths, suicides, and 2.0s pre-death ring-buffer keyframes.
            if !hits.is_empty() {
                let after_tanks_summary = summarize_tanks(&after_snap);
                let final_kf = PreDeathKeyframe {
                    tick: new_tick,
                    tanks_summary: after_tanks_summary.clone(),
                    last_thoughts: current_thoughts.clone(),
                };
                let mut sampled_kfs: Vec<PreDeathKeyframe> = ring
                    .iter()
                    .enumerate()
                    .filter(|(idx, _)| idx % PRE_DEATH_SAMPLE_STRIDE == 0)
                    .map(|(_, kf)| kf.clone())
                    .collect();
                if sampled_kfs.last().map_or(true, |last| last.tick != final_kf.tick) {
                    sampled_kfs.push(final_kf);
                }

                for &hit in &hits {
                    let weapon = infer_kill_weapon(
                        hit,
                        &full_snap,
                        &after_snap,
                        new_tick,
                        &last_mine_det_tick,
                        &last_frag_det_tick,
                    );
                    per_slot[hit.victim].deaths += 1;
                    if hit.owner == hit.victim {
                        per_slot[hit.owner].suicides += 1;
                    } else {
                        per_slot[hit.owner].kills += 1;
                        *per_slot[hit.owner]
                            .weapon_kills
                            .entry(weapon.to_string())
                            .or_insert(0) += 1;
                    }
                    round_action_score += 10;

                    pre_death_2s.push(DeathCapture {
                        round: round_idx + 1,
                        tick: new_tick,
                        victim: hit.victim,
                        killer: hit.owner,
                        weapon: weapon.to_string(),
                        tanks_summary: after_tanks_summary.clone(),
                        last_thoughts: current_thoughts.clone(),
                        keyframes: sampled_kfs.clone(),
                    });
                }
            }

            full_snap = after_snap;
        }

        // Tallies from battle.scores() (awarded upon Aftermath -> Frozen).
        let round_scores = battle.scores();
        let any_winner = round_scores.iter().any(|&s| s > 0);
        if any_winner {
            for (slot, &s) in round_scores.iter().enumerate() {
                if s > 0 {
                    match_scores[slot] += s;
                    per_slot[slot].wins += s;
                }
            }
        } else {
            draws += 1;
        }

        let replay = TtrepReplay {
            seed: round_seed,
            tank_count: tank_count as u8,
            fixed_maze: config.fixed_maze,
            max_bullets: max_bullets as u8,
            use_smooth_collision: config.use_smooth_collision,
            crate_max: crate_settings.max_crates() as u8,
            crate_interval_mult: crate_settings.spawn_interval_multiplier(),
            names: names.clone(),
            total_ticks: round_ticks,
            inputs: round_inputs,
        };

        let should_replace = match &best_replay {
            None => true,
            Some((best_score, _, _)) => config.rounds > 1 && round_action_score > *best_score,
        };
        if should_replace {
            best_replay = Some((round_action_score, round_idx + 1, replay));
        }
    }

    // Notify subprocess bots of match completion and finalize latency/timeout stats.
    for (slot, runtime) in runtimes.iter_mut().enumerate() {
        runtime.send_end(&match_scores);
        per_slot[slot].timeouts = runtime.timeouts();
        per_slot[slot].avg_latency_ms = runtime.avg_latency_ms();
        per_slot[slot].max_latency_ms = runtime.max_latency_ms();
    }

    let (_, replay_round, replay) = best_replay.expect("rounds >= 1 guarantees a replay");

    let telemetry = TelemetryReport {
        seed: config.seed,
        rounds: config.rounds,
        tank_count,
        names,
        scores: match_scores,
        draws,
        total_ticks,
        avg_round_ticks: total_ticks as f64 / config.rounds as f64,
        per_slot,
        pre_death_2s,
    };

    if let Some(ref replay_path) = config.replay_path {
        replay
            .save_to_file(replay_path)
            .map_err(|e| format!("failed to save replay `{}`: {e}", replay_path.display()))?;
    }

    if let Some(ref telemetry_path) = config.telemetry_path {
        write_json_file(telemetry_path, &telemetry)?;
    }

    Ok(ArenaResult {
        telemetry,
        replay,
        replay_round,
    })
}
