//! Headless Pure-4399 v4.0 arena runner, telemetry collector, and `.ttrep` recorder.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tank_ai::{LaikaBot, WorldThreats};
use tank_core::{
    encode_input, Battle, BattleSettings, CrateSettings, EquipmentKind, Hit,
    MazeOptions, RenderSnapshot, RoundPhase, RoundRecorder, TankId, TankInput,
    SimEvent, WeaponKind, MAX_PLAYABLE_TANKS,
};

#[cfg(feature = "game-bots")]
use crate::builtin_bots::EmbeddedBotKind;
use crate::protocol::{build_tick_observation_with_team_msgs, weapon_to_str, TeamMessageObs};
use crate::subprocess_bot::SubprocessBot;
use crate::ttrep::TtrepReplay;

/// 2.0 seconds at 25 Hz.
pub const PRE_DEATH_WINDOW_TICKS: usize = 50;
pub const PRE_DEATH_SAMPLE_STRIDE: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotSpec {
    Laika,
    #[cfg(feature = "game-bots")]
    Master,
    #[cfg(feature = "game-bots")]
    Sniper,
    #[cfg(feature = "game-bots")]
    Rusher,
    #[cfg(feature = "game-bots")]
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
        #[cfg(feature = "game-bots")]
        if trimmed.eq_ignore_ascii_case("master") || trimmed.eq_ignore_ascii_case("master4399") {
            return Ok(Self::Master);
        }
        #[cfg(feature = "game-bots")]
        if trimmed.eq_ignore_ascii_case("sniper") {
            return Ok(Self::Sniper);
        }
        #[cfg(feature = "game-bots")]
        if trimmed.eq_ignore_ascii_case("rusher") {
            return Ok(Self::Rusher);
        }
        #[cfg(feature = "game-bots")]
        if trimmed.eq_ignore_ascii_case("trapper") {
            return Ok(Self::Trapper);
        }
        #[cfg(feature = "game-bots")]
        if trimmed.eq_ignore_ascii_case("dummy") {
            return Ok(Self::Dummy);
        }
        if trimmed.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("cmd:")) {
            let cmd = trimmed[4..].trim();
            if cmd.is_empty() {
                return Err("`cmd:` bot specification requires a non-empty command".to_string());
            }
            return Ok(Self::Command(cmd.to_string()));
        }
        Err(format!(
            "invalid --bot spec `{raw}` (expected built-in Laika or cmd:<COMMAND>; other built-ins are not SDK opponents)"
        ))
    }

    pub fn kind_label(&self) -> String {
        match self {
            Self::Laika => "laika".to_string(),
            #[cfg(feature = "game-bots")]
            Self::Master => "master".to_string(),
            #[cfg(feature = "game-bots")]
            Self::Sniper => "sniper".to_string(),
            #[cfg(feature = "game-bots")]
            Self::Rusher => "rusher".to_string(),
            #[cfg(feature = "game-bots")]
            Self::Trapper => "trapper".to_string(),
            Self::Dummy => "dummy".to_string(),
            Self::Command(_) => "external".into(),
        }
    }

    pub fn default_name(&self, slot: usize) -> String {
        match self {
            Self::Laika => format!("Laika{}", slot + 1),
            #[cfg(feature = "game-bots")]
            Self::Master => EmbeddedBotKind::Master.display_name().to_string(),
            #[cfg(feature = "game-bots")]
            Self::Sniper => EmbeddedBotKind::Sniper.display_name().to_string(),
            #[cfg(feature = "game-bots")]
            Self::Rusher => EmbeddedBotKind::Rusher.display_name().to_string(),
            #[cfg(feature = "game-bots")]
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
    pub max_ticks_explicit: bool,
    pub fixed_maze: Option<MazeOptions>,
    pub max_bullets: usize,
    pub use_smooth_collision: bool,
    pub crate_max: usize,
    pub crate_interval_mult: f64,
    pub timeout_ms: u64,
    pub start_weapons: Vec<(TankId, WeaponKind)>,
    pub start_equips: Vec<(TankId, Option<EquipmentKind>)>,
    pub mode: tank_core::MatchMode,
    pub item_seed: Option<u64>,
    pub item_index: u64,
    pub item_pool: Vec<tank_core::CrateReward>,
    pub team_chat:bool,
    pub bot_dirs:BTreeMap<usize,PathBuf>,
    pub brawl_crates: bool,
    pub brawl_shield: bool,
    pub spread_spawns: bool,
    pub team_2v2: bool,
    pub teams: Option<Vec<u8>>,
    pub spawn_crate_at_start: bool,
    pub replay_path: Option<PathBuf>,
    pub telemetry_path: Option<PathBuf>,
    /// Folder for each command bot's stderr, as `seat<N>_stderr.txt` (seats from 0).
    pub bot_stderr_dir: Option<PathBuf>,
    /// Optional unix-ms deadline (saver tier): stop starting new rounds once reached.
    pub stop_deadline_unix_ms: Option<u64>,
}

impl Default for ArenaConfig {
    fn default() -> Self {
        Self {
            bots: vec![BotSpec::Laika, BotSpec::Laika],
            names: Vec::new(),
            seed: 4399,
            rounds: 1,
            max_ticks: 1500,
            max_ticks_explicit: false,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            timeout_ms: crate::DEFAULT_BOT_TIMEOUT_MS,
            start_weapons: Vec::new(),
            start_equips: Vec::new(),
            mode: tank_core::MatchMode::Classic,
            item_seed: None,
            item_index: 0,
            item_pool:tank_core::ITEMS.to_vec(),
            team_chat:true,
            bot_dirs:BTreeMap::new(),
            brawl_crates: false,
            brawl_shield: false,
            spread_spawns: false,
            team_2v2: false,
            teams: None,
            spawn_crate_at_start: false,
            replay_path: None,
            telemetry_path: None,
            bot_stderr_dir: None,
            stop_deadline_unix_ms: None,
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
    #[serde(default)]
    pub losses: u64,
    #[serde(default)]
    pub draws: u64,
    #[serde(default)]
    pub end_status: Option<String>,
    #[serde(default)]
    pub max_processed_latency_ms: f64,
    pub kills: u64,
    pub deaths: u64,
    pub suicides: u64,
    pub shots_fired: u64,
    pub weapon_shots: BTreeMap<String, u64>,
    pub weapon_kills: BTreeMap<String, u64>,
    pub crates_picked: u64,
    #[serde(default)]
    pub crashed_at: Option<(u64,u64)>,
    #[serde(default)]
    pub invalid_replies: u64,
    pub timeouts: u64,
    /// Observation tags [round, tick]; the counts above are not truncated.
    #[serde(default)]
    pub first_timeout_ticks: Vec<[u64; 2]>,
    /// Lined up with `first_timeout_ticks`: ms from sending that tick to its late reply,
    /// or null if none came. A few ms over the limit points at the bot; hundreds of ms,
    /// or several bots at once, point at a busy machine.
    #[serde(default)]
    pub first_timeout_reply_ms: Vec<Option<f64>>,
    #[serde(default)]
    pub first_invalid_reply_ticks: Vec<[u64; 2]>,
    /// Both leave out each round's tick 0, which may wait up to `ROUND_START_WAIT`.
    pub avg_latency_ms: f64,
    pub max_latency_ms: f64,
    /// Slowest reply to a round's tick 0 (external bots only).
    #[serde(default)]
    pub round_start_max_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetryReport {
    #[serde(default)]
    pub effective_rules: serde_json::Value,
    #[serde(default)] pub startup_ms:u64,
    #[serde(default)]
    pub round_details: Vec<crate::evidence::RoundEvidence>,
    /// Absent in older reports: do not silently label historical 100ms runs standard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_budget: Option<crate::ThinkingBudget>,
    pub seed: u64,
    pub rounds: usize,
    pub tank_count: usize,
    pub names: Vec<String>,
    pub scores: Vec<u64>,
    pub draws: u64,
    pub total_ticks: u64,
    pub avg_round_ticks: f64,
    pub per_slot: Vec<SlotTelemetry>,
    #[serde(default)]
    pub pre_death_2s: Vec<DeathCapture>,
}

#[derive(Clone, Debug)]
pub struct ArenaResult {
    pub telemetry: TelemetryReport,
    /// Recorded `.ttrep` v2 replay of round 1 (when `rounds == 1`) or the most action-packed round
    /// (when `rounds > 1`), preserving initial loadout/teams and post-wave brawl crate actions.
    pub replay: TtrepReplay,
    /// 1-based round number saved in `replay`.
    pub replay_round: usize,
}

// One controller per seat; boxing the Laika state would only add an indirection.
#[allow(clippy::large_enum_variant)]
enum SlotController {
    Laika(LaikaBot),
    Dummy,
    Subprocess(SubprocessBot),
}

struct SlotRuntime {
    controller: SlotController,
    last_input: TankInput,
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
        dir:Option<&Path>,
        stderr_dir: Option<&Path>,
    ) -> Result<Self, String> {
        let mut controller = match spec {
            BotSpec::Laika => {
                SlotController::Laika(LaikaBot::new(slot, settings).with_round_start_seed(seed))
            }
            #[cfg(feature = "game-bots")]
            BotSpec::Master => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Master.label(),
                EmbeddedBotKind::Master.payload_b64(),
                EmbeddedBotKind::Master.mask_key(),
                timeout,
            )?),
            #[cfg(feature = "game-bots")]
            BotSpec::Sniper => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Sniper.label(),
                EmbeddedBotKind::Sniper.payload_b64(),
                EmbeddedBotKind::Sniper.mask_key(),
                timeout,
            )?),
            #[cfg(feature = "game-bots")]
            BotSpec::Rusher => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Rusher.label(),
                EmbeddedBotKind::Rusher.payload_b64(),
                EmbeddedBotKind::Rusher.mask_key(),
                timeout,
            )?),
            #[cfg(feature = "game-bots")]
            BotSpec::Trapper => SlotController::Subprocess(SubprocessBot::spawn_embedded_python(
                EmbeddedBotKind::Trapper.label(),
                EmbeddedBotKind::Trapper.payload_b64(),
                EmbeddedBotKind::Trapper.mask_key(),
                timeout,
            )?),
            BotSpec::Dummy => SlotController::Dummy,
            BotSpec::Command(cmd) => {
                let log = stderr_dir.map(|d| d.join(format!("seat{slot}_stderr.txt")));
                SlotController::Subprocess(SubprocessBot::spawn_logged(cmd, timeout, dir, log.as_deref())?)
            }
        };
        if let SlotController::Subprocess(bot) = &mut controller {
            bot.set_round_start_wait(crate::ROUND_START_WAIT);
        }
        Ok(Self {
            controller,
            last_input: TankInput::default(),
            total_ticks: 0,
            total_latency_us: 0,
            max_latency_us: 0,
        })
    }

    fn reset_for_round(&mut self, slot: usize, settings: BattleSettings, round_seed: u64) {
        self.last_input = TankInput::default();
        if let SlotController::Laika(bot) = &mut self.controller {
            *bot = LaikaBot::new(slot, settings).with_round_start_seed(round_seed);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decide(
        &mut self,
        slot: usize,
        round_number: u64,
        max_bullets: usize,
        battle: &Battle,
        full_snapshot: &RenderSnapshot,
        visible_snapshot: &RenderSnapshot,
        threats: Option<&WorldThreats>,
        team_msgs: Vec<TeamMessageObs>,
    ) -> (TankInput, Option<String>,Option<String>,bool) {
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
                (input, None,None,false)
            }
            SlotController::Dummy => {
                self.total_ticks = self.total_ticks.saturating_add(1);
                (TankInput::default(), None,None,false)
            }
            SlotController::Subprocess(bot) => {
                let obs = build_tick_observation_with_team_msgs(
                    battle,
                    full_snapshot,
                    slot,
                    Some(round_number),
                    max_bullets,
                    team_msgs,
                );
                let outcome = bot.step_outcome(&obs);
                if outcome.timed_out {
                    (self.last_input, None,None,false) // never replay chat from the preceding tick
                } else {
                    self.last_input = outcome.input;
                    (outcome.input, outcome.say,outcome.thought,true)
                }
            }
        }
    }

    fn health(&self)->(u64,u64,Option<(u64,u64)>){
        match &self.controller {
            SlotController::Subprocess(bot)=>(bot.timeouts(),bot.invalid_replies(),bot.crashed_at()),
            _=>(0,0,None),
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

}

// Count exactly what the core emitted, including auto-fire, same-tick expiry and equipment.
fn count_events(slots: &mut [SlotTelemetry], events: &[SimEvent]) -> u64 {
    let mut score = 0;
    for event in events {
        let (slot, name) = match *event {
            SimEvent::WeaponFired { owner, weapon, .. } => (owner, weapon_to_str(weapon)),
            SimEvent::ToroChargeStart { owner, .. } => (owner, "el_toro"),
            SimEvent::CratePicked { picker, .. } => {
                slots[picker].crates_picked += 1;
                score += 3;
                continue;
            }
            _ => continue,
        };
        let stats = &mut slots[slot];
        stats.shots_fired += 1;
        *stats.weapon_shots.entry(name.into()).or_default() += 1;
        score += 1;
    }
    score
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

fn resolve_kill_weapon(hit: Hit, events: &[tank_core::SimEvent], before: &RenderSnapshot) -> &'static str {
    events
        .iter()
        .find_map(|ev| match *ev {
            tank_core::SimEvent::Kill {
                owner,
                victim,
                weapon,
            } if owner == hit.owner && victim == hit.victim => Some(weapon.as_sdk_str()),
            _ => None,
        })
        .unwrap_or_else(|| {
            before
                .tanks()
                .get(hit.owner)
                .map_or("bullet", |t| weapon_to_str(t.weapon))
        })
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

/// 默认单局拍数上限（25 Hz）：1～4 人 1500 拍（60 秒），5～6 人（15×10 大地图）2250 拍（90 秒），
/// 7～8 人（18×12 大地图）3000 拍（120 秒）。显式传入 `--max-ticks` 时永远优先采用用户指定值。
pub const fn default_max_ticks_for(tank_count: usize) -> u64 {
    match tank_count {
        0..=4 => 1500,
        5..=6 => 2250,
        _ => 3000,
    }
}

/// Runs a complete headless Pure-4399 match across `config.rounds` rounds,
/// collects telemetry + 2s pre-death captures, and optionally saves `.ttrep` and JSON telemetry.
pub fn run_arena(config: &ArenaConfig) -> Result<ArenaResult, String> {
    if config.mode!=tank_core::MatchMode::Classic && (config.brawl_crates || config.brawl_shield || config.spawn_crate_at_start){
        return Err("conflicting legacy/new crate rules".into());
    }
    let tank_count = config.bots.len();
    if !(2..=MAX_PLAYABLE_TANKS).contains(&tank_count) {
        return Err(format!(
            "arena requires between 2 and {MAX_PLAYABLE_TANKS} bots, got {tank_count}"
        ));
    }
    if config.max_ticks == 0 {
        return Err("--max-ticks 0 is outside the valid range 1..=u64::MAX".into());
    }
    for (flag, slot) in config.start_weapons.iter().map(|(i,_)| ("--start-weapon", *i))
        .chain(config.start_equips.iter().map(|(i,_)| ("--start-equip", *i))) {
        if slot >= tank_count {
            return Err(format!("{flag} slot {slot} is outside the valid range 0..{}", tank_count));
        }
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

    for (&i,dir) in &config.bot_dirs {
        if !matches!(config.bots.get(i),Some(BotSpec::Command(_))) || !dir.is_dir(){return Err(format!("--bot-dir must select a command seat and a real directory, slot={i}"));}
    }
    let profiles:Vec<_>=config.bots.iter().enumerate().map(|(i,spec)|crate::profile::profile_for(spec,config.bot_dirs.get(&i).map(PathBuf::as_path))).collect();
    let names: Vec<String> = (0..tank_count)
        .map(|slot| {
            config
                .names
                .get(slot)
                .filter(|n| !n.trim().is_empty())
                .cloned()
                .or_else(||profiles[slot].as_ref().filter(|p|!p.name.is_empty()).map(|p|p.name.clone()))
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
    let budget = crate::ThinkingBudget::new(config.timeout_ms);
    let timeout = Duration::from_millis(budget.timeout_ms);

    let startup=Instant::now();
    let mut runtimes: Vec<SlotRuntime> = config
        .bots
        .iter()
        .enumerate()
        .map(|(slot, spec)| SlotRuntime::new(slot, spec, settings, config.seed, timeout,config.bot_dirs.get(&slot).map(PathBuf::as_path), config.bot_stderr_dir.as_deref()))
        .collect::<Result<Vec<_>, _>>()?;

    if runtimes.iter().any(|r| matches!(r.controller, SlotController::Subprocess(_))) {
        std::thread::sleep(crate::BOT_STARTUP_WINDOW);
    }
    let startup_ms=startup.elapsed().as_millis() as u64;
    let mut per_slot: Vec<SlotTelemetry> = (0..tank_count)
        .map(|slot| SlotTelemetry {
            slot,
            name: names[slot].clone(),
            kind: config.bots[slot].kind_label(),
            wins: 0, losses: 0, draws: 0, end_status: None, max_processed_latency_ms: 0.0,
            kills: 0,
            deaths: 0,
            suicides: 0,
            shots_fired: 0,
            weapon_shots: BTreeMap::new(),
            weapon_kills: BTreeMap::new(),
            crates_picked: 0,
            crashed_at: None, invalid_replies: 0,
            timeouts: 0,
            first_timeout_ticks: Vec::new(),
            first_timeout_reply_ms: Vec::new(),
            first_invalid_reply_ticks: Vec::new(),
            avg_latency_ms: 0.0,
            max_latency_ms: 0.0,
            round_start_max_ms: 0.0,
        })
        .collect();

    let mut match_scores = vec![0u64; tank_count];
    let mut draws = 0u64;
    let mut round_details=Vec::new();
    let mut total_ticks = 0u64;
    let mut pre_death_2s: Vec<DeathCapture> = Vec::new();

    let mut best_replay: Option<(u64, usize, TtrepReplay)> = None;
    let has_laika = config.bots.iter().any(|b| matches!(b, BotSpec::Laika));

    for round_idx in 0..config.rounds {
        if round_idx > 0 {
            if let Some(deadline_ms) = config.stop_deadline_unix_ms {
                let now_unix_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                if now_unix_ms >= deadline_ms {
                    eprintln!(
                        "省钱档限时已到：已结束前 {round_idx} 局，不再开启后续回合 (saver tier deadline reached after {round_idx} rounds)"
                    );
                    break;
                }
            }
        }
        let round_number = (round_idx + 1) as u64;
        let round_seed = config.seed.wrapping_add(round_idx as u64);

        // 1v1 保持原版随机地图生成；人数 > 2 未显式指定 --maze 时自动采用大地图并分散出生
        let effective_maze = config
            .fixed_maze
            .or_else(|| MazeOptions::resolve(tank_count, false));
        let effective_spread = config.spread_spawns || tank_count > 2;

        let mut battle = if config.team_2v2 || effective_spread {
            Battle::new_configured_round(
                tank_count,
                options,
                effective_maze,
                round_seed,
                effective_spread,
                config.team_2v2,
            )
        } else {
            Battle::new_random_round_with_options(
                tank_count,
                options,
                effective_maze,
                round_seed,
            )
        }
        .map_err(|e| format!("failed to build round {round_number}: {e}"))?;
        // The map and starting physics always follow the same construction as classic.
        let draw = config.item_index.wrapping_add(round_idx as u64);
        if config.mode.item_mode().is_some() {
            battle.start_item_drill(config.mode, config.item_seed.unwrap_or(config.seed), draw,&config.item_pool)?;
        } else {
            battle.start_mode(config.mode, round_seed, 0);
        }
        let _ = config.brawl_shield;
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

        let mut last_say_tick: Vec<Option<u64>> = vec![None; tank_count];
        let mut prev_tick_team_msgs: Vec<(u8, TeamMessageObs)> = Vec::new();
        let mut ring: VecDeque<PreDeathKeyframe> = VecDeque::with_capacity(PRE_DEATH_WINDOW_TICKS);

        let mut recorder =
            RoundRecorder::start(&battle, round_seed, effective_maze, names.clone());
        let mut display=tank_core::DisplayBoard::default();
        for (slot,info) in profiles.iter().enumerate() {
            if let Some(profile)=info {
                if let Some(e)=display.register(slot,profile.clone()) {recorder.record_display(&e);}
            }
        }
        let health_before:Vec<_>=runtimes.iter().map(SlotRuntime::health).collect();
        let mut tick_input_bytes: Vec<u8> = Vec::with_capacity(tank_count);
        let mut round_action_score = 0u64;
        let mut hits = Vec::new();
        let mut next_brawl_crate_tick: Option<u64> = None;

        let mut evidence=crate::evidence::RoundEvidence::new(&battle,round_number,round_seed);
        let mut full_snap = battle.snapshot();

        let effective_max_ticks = if config.max_ticks_explicit || config.max_ticks != 1500 {
            config.max_ticks
        } else {
            default_max_ticks_for(tank_count)
        };
        for _ in 0..effective_max_ticks {
            if matches!(
                battle.phase(),
                RoundPhase::Frozen { .. } | RoundPhase::Reset { .. }
            ) {
                break;
            }

            let cur_tick = full_snap.tick();
            let visible_snap = full_snap.visible_for(None);
            let threats =
                has_laika.then(|| WorldThreats::from_snapshot(battle.maze(), &visible_snap));

            let mut inputs = Vec::with_capacity(tank_count);
            let mut next_team_msgs: Vec<(u8, TeamMessageObs)> = Vec::new();
            let mut display_updates=Vec::new();
            for (slot, runtime) in runtimes.iter_mut().enumerate() {
                let slot_team = full_snap.team_of(slot);
                let slot_team_msgs: Vec<TeamMessageObs> = prev_tick_team_msgs
                    .iter()
                    .filter(|(msg_team, msg)| Some(*msg_team) == slot_team && msg.from != slot)
                    .map(|(_, msg)| msg.clone())
                    .collect();
                let delivered:Vec<_>=slot_team_msgs.iter().map(|m|m.from).collect();
                let (input, maybe_say, thought, accepted) = runtime.decide(
                    slot,
                    round_number,
                    max_bullets,
                    &battle,
                    &full_snap,
                    &visible_snap,
                    threats.as_ref(),
                    slot_team_msgs,
                );
                inputs.push(input);
                if accepted {
                    for from in delivered { evidence.seats[from].say_delivered+=1; evidence.seats[slot].say_received+=1; }
                }
                let change=if runtime.health().2.is_some(){display.clear(slot)}
                    else{thought.as_deref().and_then(|text|display.submit(slot,cur_tick+1,text))};
                if let Some(update)=change {display_updates.push(update);}
                if maybe_say.is_some(){evidence.seats[slot].say_submitted+=1;}
                if let (Some(text), Some(team_id)) = (maybe_say.filter(|_|config.team_chat), slot_team) {
                    let allowed = last_say_tick[slot].is_none_or(|prev| {
                        cur_tick >= prev.saturating_add(tank_core::TEAM_MSG_COOLDOWN_TICKS)
                    });
                    if allowed {
                        last_say_tick[slot] = Some(cur_tick);
                        evidence.seats[slot].say_sent+=1;
                        next_team_msgs.push((
                            team_id,
                            TeamMessageObs {
                                from: slot,
                                tick: cur_tick,
                                text,
                            },
                        ));
                    }
                }
            }

            let current_thoughts: Vec<Option<String>> =
                (0..tank_count).map(|i|display.thought(i,cur_tick+1).map(str::to_owned)).collect();
            let current_tanks = summarize_tanks(&full_snap);
            if ring.len() == PRE_DEATH_WINDOW_TICKS {
                ring.pop_front();
            }
            ring.push_back(PreDeathKeyframe {
                tick: full_snap.tick(),
                tanks_summary: current_tanks,
                last_thoughts: current_thoughts.clone(),
            });

            for (_, msg) in &next_team_msgs {
                recorder.record_team_say(msg.from, &msg.text);
            }
            tick_input_bytes.clear();
            for &inp in &inputs {
                tick_input_bytes.push(encode_input(inp));
            }
            recorder.record_tick_inputs(&tick_input_bytes);
            for e in &display_updates {recorder.record_display(e);}
            prev_tick_team_msgs = next_team_msgs;

            let new_tick = battle
                .step_into(&inputs, &mut hits)
                .map_err(|e| format!("battle step failed on round {round_number}: {e}"))?;
            if config.brawl_crates && battle.finish_legacy_brawl_tick(&mut next_brawl_crate_tick) {
                recorder.record_post_brawl_crate();
            }
            total_ticks = total_ticks.saturating_add(1);

            let after_snap = battle.snapshot();
            evidence.observe(&battle);

            round_action_score += count_events(&mut per_slot, battle.last_events());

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
                if sampled_kfs.last().is_none_or(|last| last.tick != final_kf.tick) {
                    sampled_kfs.push(final_kf);
                }

                for &hit in &hits {
                    let weapon = resolve_kill_weapon(hit, battle.last_events(), &full_snap);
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
        for (slot,runtime) in runtimes.iter().enumerate() {
            let (timeouts,invalid,crashed)=runtime.health();
            let seat=&mut evidence.seats[slot];
            seat.timeouts=timeouts.saturating_sub(health_before[slot].0);
            seat.invalid_replies=invalid.saturating_sub(health_before[slot].1);
            seat.crashed_at=crashed;
        }
        evidence.finish(&battle);
        round_details.push(evidence);
        let any_winner = round_scores.iter().any(|&s| s > 0);
        if any_winner {
            for (slot, &s) in round_scores.iter().enumerate() {
                // With the legacy 2v2 score layout only the first slot of a team earns points.
                match_scores[slot] += s;
                if s > 0 || (battle.custom_teams().is_none() && battle.is_team_2v2()
                    && round_scores[slot / 2 * 2] > 0) {
                    per_slot[slot].wins += 1;
                } else {
                    per_slot[slot].losses += 1;
                }
            }
        } else {
            draws += 1;
            for stats in &mut per_slot { stats.draws += 1; }
        }

        let mut replay = recorder
            .build_replay(0)
            .ok_or_else(|| format!("failed to build v2 replay for round {round_number}"))?;
        // Every round's battle starts as round 1; the file has to say which one it is.
        // A single game keeps the old layout.
        if config.rounds > 1 {
            replay.round = u32::try_from(round_number).ok();
        }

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
        if let SlotController::Subprocess(bot) = &mut runtime.controller {
            per_slot[slot].end_status = Some(bot.send_end(&match_scores).into());
            per_slot[slot].max_processed_latency_ms = bot.max_processed_latency_ms();
            per_slot[slot].crashed_at = bot.crashed_at();
            per_slot[slot].invalid_replies = bot.invalid_replies();
            per_slot[slot].first_timeout_ticks = bot.first_timeout_ticks().to_vec();
            per_slot[slot].first_timeout_reply_ms = bot.first_timeout_reply_ms();
            per_slot[slot].first_invalid_reply_ticks = bot.first_invalid_reply_ticks().to_vec();
            per_slot[slot].round_start_max_ms = bot.round_start_max_ms();
        }
        per_slot[slot].timeouts = runtime.timeouts();
        per_slot[slot].avg_latency_ms = runtime.avg_latency_ms();
        per_slot[slot].max_latency_ms = runtime.max_latency_ms();
    }

    let (_, replay_round, replay) = best_replay.expect("rounds >= 1 guarantees a replay");

    let telemetry = TelemetryReport {
        effective_rules: serde_json::json!({
            "team_chat": config.team_chat,
            "version":tank_core::MODE_VERSION,"mode":config.mode.name(),"item_mode":config.mode.item_mode(),
            "crate_max":config.mode.cap(tank_count,options.crates).max_crates(),
            "classic_timer":config.mode==tank_core::MatchMode::Classic,
            "legacy_extra":config.brawl_crates,
            "first_tick":(config.mode==tank_core::MatchMode::Brawl).then_some(tank_core::BRAWL_FIRST_TICK),
            "interval":(config.mode==tank_core::MatchMode::Brawl || config.brawl_crates).then_some(tank_core::BRAWL_CRATE_INTERVAL_TICKS),
            "classic_multiplier":(config.mode==tank_core::MatchMode::Classic).then_some(options.crates.spawn_interval_multiplier()),
            "spread_spawns":config.spread_spawns || tank_count > 2, "teams":config.teams,
            "item_seed":config.mode.item_mode().map(|_|config.item_seed.unwrap_or(config.seed)),
            "item_index":config.mode.item_mode().map(|_|config.item_index),
            "pool":config.mode.item_mode().map(|_|config.item_pool.iter().map(|v|v.sdk_name()).collect::<Vec<_>>()),
            "training_override":config.item_pool!=tank_core::ITEMS || !config.start_equips.is_empty() || !config.start_weapons.is_empty()
        }),
        round_details,
        startup_ms,
        thinking_budget: Some(budget),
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
