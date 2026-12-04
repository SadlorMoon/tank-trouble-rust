//! 镜像换边 BO2N 自动锦标赛与官方守门员试炼（Gatekeeper Trial）。
//!
//! - 每组 `pair` 使用同一 `seed = base_seed + pair` 跑两局：
//!   Game 1 席位 `[A, B]`，Game 2 互换为 `[B, A]`，消除出生点先手偏差。
//! - 赛道为 `TrackId::HumanAiMixed` 时强制执行拟人延迟 `delay_ticks >= 4`（160 ms）。
//! - 全程录制确定性 `.ttrep` 并立即通过 `verify_ttrep_replay` 验真。

use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::replay_io::ArenaReplay;
use tank_arena::subprocess::{decide_batch_with_pings, SubprocessBot};
use tank_core::{
    Battle, BattleOptions, Hit, MazeOptions, TankInput, TeamPingBoard,
};

use crate::schema::{MatchRecord, PlayerRating, TrackId, VerifiedReplayResult};
use crate::verify::{format_arena_replay, verify_ttrep_replay};
use crate::LadderStore;

/// 拟人人机混战赛道强制最小观测延迟（4 ticks = 160 ms）。
pub const HUMAN_AI_MIXED_MIN_DELAY_TICKS: usize = 4;
/// 单回合最大仿真帧数上限（60s 超时 + aftermath + frozen + reset 约 1680 ticks）。
const MAX_TICKS_PER_ROUND: usize = 2000;

/// 计算在指定赛道上生效的观测延迟帧数（`HumanAiMixed` 强制 `>= 4`）。
pub const fn effective_delay_ticks(track: TrackId, requested_delay: usize) -> usize {
    match track {
        TrackId::HumanAiMixed => {
            if requested_delay < HUMAN_AI_MIXED_MIN_DELAY_TICKS {
                HUMAN_AI_MIXED_MIN_DELAY_TICKS
            } else {
                requested_delay
            }
        }
        _ => requested_delay,
    }
}

/// 参赛席位 Bot 规格。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotSpec {
    /// 官方内置 1:1 确定性 Laika AI。
    Laika { name: String },
    /// 外部子进程战斗程序（Stdio JSON-Line 协议）。
    Subprocess { command: String, name: String },
}

impl BotSpec {
    pub fn official_laika() -> Self {
        Self::Laika {
            name: PlayerRating::ANCHOR_NAME.to_string(),
        }
    }

    pub fn laika(name: impl Into<String>) -> Self {
        Self::Laika { name: name.into() }
    }

    pub fn subprocess(command: impl Into<String>, name: impl Into<String>) -> Self {
        Self::Subprocess {
            command: command.into(),
            name: name.into(),
        }
    }

    /// 解析 CLI 规格字符串：`"laika"`（忽略大小写）映射为内置 Laika，其余作为外部子进程命令。
    pub fn parse(spec: &str, name: impl Into<String>) -> Self {
        if spec.trim().eq_ignore_ascii_case("laika") {
            Self::Laika { name: name.into() }
        } else {
            Self::Subprocess {
                command: spec.trim().to_string(),
                name: name.into(),
            }
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Laika { name } | Self::Subprocess { name, .. } => name,
        }
    }
}

/// 镜像换边 BO2N 对抗配置。
#[derive(Clone, Debug)]
pub struct MirroredDuelConfig {
    pub seat_a: BotSpec,
    pub seat_b: BotSpec,
    /// 镜像对数：`2` 表示 BO4（4 局），`3` 表示 BO6（6 局）。
    pub pairs: usize,
    pub base_seed: u64,
    pub track: TrackId,
    /// 请求的观测延迟帧数；`TrackId::HumanAiMixed` 赛道下自动强制 `>= 4`。
    pub delay_ticks: usize,
    /// 外部 Bot 单帧硬超时毫秒数（默认 25 ms）。
    pub timeout_ms: u64,
}

impl MirroredDuelConfig {
    pub fn new(seat_a: BotSpec, seat_b: BotSpec, track: TrackId) -> Self {
        Self {
            seat_a,
            seat_b,
            pairs: 2,
            base_seed: 2026,
            track,
            delay_ticks: 0,
            timeout_ms: 25,
        }
    }
}

/// 单方选手在整场镜像赛中的运行诊断统计。
#[derive(Clone, Debug, Default)]
pub struct BotSideStats {
    pub name: String,
    pub ticks_observed: u64,
    pub timeouts: u64,
    pub stale_replies: u64,
    pub timeout_rate: f64,
    pub avg_latency_ms: Option<f64>,
    pub p95_latency_ms: Option<f64>,
    pub max_latency_ms: Option<f64>,
    pub crashed: bool,
    pub exit_codes: Vec<i32>,
    pub stderr_tail: Vec<String>,
}

/// 镜像 BO2N 对抗完整结果（含确定性 `.ttrep` 与验真结果）。
#[derive(Clone, Debug)]
pub struct TournamentMatchOutcome {
    pub track: TrackId,
    pub pairs: usize,
    pub base_seed: u64,
    pub delay_ticks: usize,
    pub wins_a: u64,
    pub wins_b: u64,
    pub draws: u64,
    pub rounds_played: usize,
    pub total_ticks: usize,
    pub seat_a_stats: BotSideStats,
    pub seat_b_stats: BotSideStats,
    pub ttrep_text: String,
    pub verified: VerifiedReplayResult,
}

#[derive(Default)]
struct SideAccumulator {
    ticks_observed: u64,
    timeouts: u64,
    stale_replies: u64,
    avg_lat_sum: f64,
    avg_lat_count: u64,
    p95_max: Option<f64>,
    max_lat: Option<f64>,
    crashed: bool,
    exit_codes: Vec<i32>,
    stderr_tail: Vec<String>,
}

impl SideAccumulator {
    fn record_subprocess(&mut self, ticks: u64, bot: &mut SubprocessBot) {
        self.ticks_observed += ticks;
        self.timeouts += bot.timeouts;
        self.stale_replies += bot.stale_replies;
        if let Some((avg, p95, max)) = bot.latency_summary_ms() {
            self.avg_lat_sum += avg;
            self.avg_lat_count += 1;
            self.p95_max = Some(self.p95_max.map_or(p95, |prev| prev.max(p95)));
            self.max_lat = Some(self.max_lat.map_or(max, |prev| prev.max(max)));
        }
        if let Some(code) = bot.exited_early() {
            self.crashed = true;
            self.exit_codes.push(code);
        }
        for line in bot.stderr_tail() {
            if self.stderr_tail.len() < 20 {
                self.stderr_tail.push(line);
            }
        }
    }

    fn record_laika(&mut self, ticks: u64) {
        self.ticks_observed += ticks;
    }

    fn finish(self, name: impl Into<String>) -> BotSideStats {
        let timeout_rate = if self.ticks_observed > 0 {
            self.timeouts as f64 / self.ticks_observed as f64
        } else {
            0.0
        };
        let avg_latency_ms = if self.avg_lat_count > 0 {
            Some(self.avg_lat_sum / self.avg_lat_count as f64)
        } else {
            None
        };
        BotSideStats {
            name: name.into(),
            ticks_observed: self.ticks_observed,
            timeouts: self.timeouts,
            stale_replies: self.stale_replies,
            timeout_rate,
            avg_latency_ms,
            p95_latency_ms: self.p95_max,
            max_latency_ms: self.max_lat,
            crashed: self.crashed,
            exit_codes: self.exit_codes,
            stderr_tail: self.stderr_tail,
        }
    }
}

struct SingleGameOutput {
    ticks: usize,
    scores_by_slot: [u64; 2],
    ttrep_segment: String,
}

fn run_single_duel_game(
    slot_specs: [&BotSpec; 2],
    seat_map: [usize; 2],
    seed: u64,
    delay_ticks: usize,
    timeout_ms: u64,
    accum_a: &mut SideAccumulator,
    accum_b: &mut SideAccumulator,
) -> Result<SingleGameOutput, String> {
    let maze_opts = MazeOptions::for_arena(2);
    let battle_opts = BattleOptions::arena(2);
    let mut battle = Battle::new_random_round_with_options(2, battle_opts, Some(maze_opts), seed)
        .map_err(|e| format!("初始化对战失败 (seed={seed}): {e}"))?;

    let mut laika_bots: [Option<Box<LaikaBot>>; 2] = [None, None];
    let mut ext_bots: [Option<SubprocessBot>; 2] = [None, None];
    let mut bot_names = Vec::with_capacity(2);

    for (slot, spec) in slot_specs.iter().enumerate() {
        bot_names.push(spec.name().to_string());
        match spec {
            BotSpec::Laika { .. } => {
                laika_bots[slot] = Some(Box::new(
                    LaikaBot::new(slot, battle_opts.battle).with_round_start_pause(),
                ));
            }
            BotSpec::Subprocess { command, name } => {
                let bot = SubprocessBot::spawn(name, slot, command, timeout_ms, delay_ticks)?;
                ext_bots[slot] = Some(bot);
            }
        }
    }

    let mut replay = ArenaReplay::new(seed, 2, maze_opts, bot_names)
        .with_battle_options(&battle_opts);

    let mut snapshot = battle.snapshot();
    let mut next_snapshot = battle.snapshot();
    let mut world_threats = WorldThreats::new();
    let mut ping_board = TeamPingBoard::new();
    let has_laika = laika_bots.iter().any(Option::is_some);
    let mut inputs = [TankInput::default(); 2];
    let mut hits: Vec<Hit> = Vec::new();
    let mut ticks = 0usize;

    for _ in 0..MAX_TICKS_PER_ROUND {
        if battle.round_number() > 1 {
            break;
        }
        ping_board.sync(snapshot.round_number(), snapshot.tick());
        let active_pings = ping_board.all().to_vec();
        let ext_inputs =
            decide_batch_with_pings(&mut ext_bots, &snapshot, timeout_ms, &active_pings);
        if has_laika {
            world_threats.update(battle.maze(), &snapshot);
        }
        for slot in 0..2 {
            inputs[slot] = if let Some(inp) = ext_inputs[slot] {
                inp
            } else if let Some(bot) = laika_bots[slot].as_mut() {
                bot.input_with_world_and_pings(
                    battle.maze(),
                    &snapshot,
                    Some(&world_threats),
                    &active_pings,
                )
            } else {
                TankInput::default()
            };
        }
        replay.push_tick(&inputs);
        ticks += 1;
        battle
            .step_into(&inputs, &mut hits)
            .map_err(|e| format!("推进仿真失败 (seed={seed}, tick={ticks}): {e}"))?;
        battle.snapshot_into(&mut next_snapshot);
        std::mem::swap(&mut snapshot, &mut next_snapshot);
    }

    for (slot, ext_opt) in ext_bots.iter_mut().enumerate() {
        let target_accum = if seat_map[slot] == 0 {
            &mut *accum_a
        } else {
            &mut *accum_b
        };
        if let Some(bot) = ext_opt.as_mut() {
            target_accum.record_subprocess(ticks as u64, bot);
        } else {
            target_accum.record_laika(ticks as u64);
        }
    }

    let scores = battle.scores();
    let scores_by_slot = [
        scores.first().copied().unwrap_or(0),
        scores.get(1).copied().unwrap_or(0),
    ];
    let ttrep_segment = format_arena_replay(&replay, Some(&battle_opts), Some(&seat_map));

    Ok(SingleGameOutput {
        ticks,
        scores_by_slot,
        ttrep_segment,
    })
}

/// 运行镜像换边 BO2N 自动化对抗赛，并生成且验真完整 `.ttrep` 回放。
pub fn run_mirrored_duel(config: &MirroredDuelConfig) -> Result<TournamentMatchOutcome, String> {
    let pairs = config.pairs.max(1);
    let delay_ticks = effective_delay_ticks(config.track, config.delay_ticks);
    let timeout_ms = config.timeout_ms.max(1);

    let mut wins_a = 0u64;
    let mut wins_b = 0u64;
    let mut draws = 0u64;
    let mut total_ticks = 0usize;
    let mut accum_a = SideAccumulator::default();
    let mut accum_b = SideAccumulator::default();
    let mut segments = Vec::with_capacity(pairs * 2);

    for pair_idx in 0..pairs {
        let seed = config.base_seed.wrapping_add(pair_idx as u64);

        // Game 1: [Seat A, Seat B] -> canonical [0, 1]
        let g1 = run_single_duel_game(
            [&config.seat_a, &config.seat_b],
            [0, 1],
            seed,
            delay_ticks,
            timeout_ms,
            &mut accum_a,
            &mut accum_b,
        )?;
        total_ticks += g1.ticks;
        if g1.scores_by_slot[0] > g1.scores_by_slot[1] {
            wins_a += g1.scores_by_slot[0];
        } else if g1.scores_by_slot[1] > g1.scores_by_slot[0] {
            wins_b += g1.scores_by_slot[1];
        } else {
            draws += 1;
        }
        segments.push(g1.ttrep_segment);

        // Game 2: 同一 seed 镜像换边 [Seat B, Seat A] -> canonical [1, 0]
        let g2 = run_single_duel_game(
            [&config.seat_b, &config.seat_a],
            [1, 0],
            seed,
            delay_ticks,
            timeout_ms,
            &mut accum_a,
            &mut accum_b,
        )?;
        total_ticks += g2.ticks;
        // g2 slot 0 是 B，slot 1 是 A
        if g2.scores_by_slot[1] > g2.scores_by_slot[0] {
            wins_a += g2.scores_by_slot[1];
        } else if g2.scores_by_slot[0] > g2.scores_by_slot[1] {
            wins_b += g2.scores_by_slot[0];
        } else {
            draws += 1;
        }
        segments.push(g2.ttrep_segment);
    }

    let ttrep_text = segments.join("\n");
    let verified = verify_ttrep_replay(&ttrep_text, None);
    if !verified.valid {
        return Err(format!("内部回放自校验失败: {}", verified.reason));
    }

    let seat_a_stats = accum_a.finish(config.seat_a.name());
    let seat_b_stats = accum_b.finish(config.seat_b.name());

    Ok(TournamentMatchOutcome {
        track: config.track,
        pairs,
        base_seed: config.base_seed,
        delay_ticks,
        wins_a,
        wins_b,
        draws,
        rounds_played: pairs * 2,
        total_ticks,
        seat_a_stats,
        seat_b_stats,
        ttrep_text,
        verified,
    })
}

/// 官方守门员试炼配置。
#[derive(Clone, Debug)]
pub struct GatekeeperConfig {
    pub candidate: BotSpec,
    pub track: TrackId,
    /// 镜像对数（默认 `2` = BO4，共 4 局镜像对抗）。
    pub pairs: usize,
    pub base_seed: u64,
    /// 至少赢下官方 Laika 的回合数（默认 `1`）。
    pub min_wins: u64,
    /// 允许的最大单帧超时率（默认 `0.10` = 10%）。
    pub max_timeout_rate: f64,
    /// 请求延迟帧数（`HumanAiMixed` 自动强制 `>= 4`）。
    pub delay_ticks: usize,
    pub timeout_ms: u64,
    pub replay_file: Option<String>,
}

impl GatekeeperConfig {
    pub fn new(candidate: BotSpec, track: TrackId) -> Self {
        Self {
            candidate,
            track,
            pairs: 2,
            base_seed: 2026,
            min_wins: 1,
            max_timeout_rate: 0.10,
            delay_ticks: 0,
            timeout_ms: 25,
            replay_file: None,
        }
    }
}

/// 官方守门员试炼结果。
#[derive(Clone, Debug)]
pub struct GatekeeperOutcome {
    pub passed: bool,
    pub reason: String,
    pub match_outcome: TournamentMatchOutcome,
    pub recorded_match: MatchRecord,
    pub candidate_rating_after: PlayerRating,
}

/// 运行官方 1:1 Laika (1500 锚点) 守门员试炼并更新天梯榜单。
///
/// 通过条件：
/// 1. 回放确定性验真通过；
/// 2. 候选 Bot 全程无崩溃/提前退出；
/// 3. 超时率 `<= max_timeout_rate`（默认 10%）；
/// 4. 对抗官方 Laika 赢下 `>= min_wins` 局（默认 1 局）。
pub fn run_gatekeeper_trial(
    store: &mut LadderStore,
    config: &GatekeeperConfig,
) -> Result<GatekeeperOutcome, String> {
    let duel_cfg = MirroredDuelConfig {
        seat_a: config.candidate.clone(),
        seat_b: BotSpec::official_laika(),
        pairs: config.pairs.max(1),
        base_seed: config.base_seed,
        track: config.track,
        delay_ticks: config.delay_ticks,
        timeout_ms: config.timeout_ms,
    };

    let match_outcome = run_mirrored_duel(&duel_cfg)?;

    let mut failures = Vec::new();
    if !match_outcome.verified.valid {
        failures.push(format!("回放验真失败: {}", match_outcome.verified.reason));
    }
    if match_outcome.seat_a_stats.crashed {
        failures.push(format!(
            "Bot 发生崩溃或提前退出 (exit_codes={:?})",
            match_outcome.seat_a_stats.exit_codes
        ));
    }
    if match_outcome.seat_a_stats.timeout_rate > config.max_timeout_rate {
        failures.push(format!(
            "超时率 {:.2}% 超过阈值 {:.2}%",
            match_outcome.seat_a_stats.timeout_rate * 100.0,
            config.max_timeout_rate * 100.0
        ));
    }
    if match_outcome.wins_a < config.min_wins {
        failures.push(format!(
            "对阵官方 Laika 胜局数 {} 低于通过门槛 {}",
            match_outcome.wins_a, config.min_wins
        ));
    }

    let passed = failures.is_empty();
    let reason = if passed {
        format!(
            "通过守门员试炼: 对阵 Laika 取得 {} 胜 {} 负 {} 平 (超时率 {:.2}%)",
            match_outcome.wins_a,
            match_outcome.wins_b,
            match_outcome.draws,
            match_outcome.seat_a_stats.timeout_rate * 100.0
        )
    } else {
        failures.join("; ")
    };

    let recorded_match = store.record_verified_replay(
        config.track,
        &match_outcome.verified,
        config.replay_file.clone(),
    )?;

    if passed {
        store.mark_gatekeeper_passed(config.track, config.candidate.name());
    }

    let candidate_rating_after = store
        .snapshot()
        .players
        .iter()
        .find(|p| p.track == config.track && p.name == config.candidate.name())
        .cloned()
        .unwrap_or_else(|| PlayerRating::new_player(config.candidate.name(), config.track));

    Ok(GatekeeperOutcome {
        passed,
        reason,
        match_outcome,
        recorded_match,
        candidate_rating_after,
    })
}
