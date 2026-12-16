//! Pure 4399 v4.0 headless Bot SDK arena, `.ttrep` codec, telemetry evaluator, and online bridge.
#![forbid(unsafe_code)]

#[cfg(feature = "game-bots")]
pub mod builtin_bots;
pub mod connect;
pub mod evidence;
pub mod ledger;
pub mod overview;
pub mod protocol;
pub mod profile;
pub mod replay_dump;
pub mod runner;
pub mod subprocess_bot;
pub use tank_core::replay as ttrep;

pub use connect::{normalize_ws_url, read_portrait_file, run_connect, ConnectConfig, ConnectReport};
pub use protocol::{
    build_tick_observation, build_tick_observation_with_team_msgs, build_visible_events,
    parse_equipment, parse_weapon, phase_to_str, weapon_to_str, BotAction, BulletObs, CrateObs,
    DeathRayObs, EndMessage, GatlingObs, MazeObs, MeObs, MineObs, MyDeathRayObs, MyFragObs,
    MyRcMissileObs, PathObs, ProjectileObs, SimEventObs, TankEquipmentObs, TankObs,
    TeamMessageObs, TickObservation, WorldEquipmentObs, MAX_THOUGHT_CHARS, SDK_PROTOCOL_VERSION,
};
pub use runner::{
    run_arena, ArenaConfig, ArenaResult, BotSpec, DeathCapture, PreDeathKeyframe, SlotTelemetry,
    TankBrief, TelemetryReport, PRE_DEATH_SAMPLE_STRIDE, PRE_DEATH_WINDOW_TICKS,
};
pub use subprocess_bot::{
    resolve_python_executable, split_command_args, SubprocessBot, SubprocessStepOutcome,
};
pub use ttrep::{TtrepError, TtrepReplay, TTREP_MAGIC, TTREP_VERSION};

/// One per-tick subprocess reply budget in both evaluation and live play.
pub const DEFAULT_BOT_TIMEOUT_MS: u64 = 25;

/// SDK v1 has no ready handshake. Give all spawned interpreters one bounded
/// pre-match window, before they can see any observation. Never per slot/round/tick.
pub(crate) const BOT_STARTUP_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);

/// Local arena games: each round's tick 0 waits up to this long for an external bot
/// (user 12-16), so a warm-up on the first state is not a timeout. Every later tick
/// keeps the per-tick limit; live rooms and `connect` do not use this.
pub const ROUND_START_WAIT: std::time::Duration = std::time::Duration::from_millis(1000);

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetMode {
    Standard,
    Relaxed,
    Tightened,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ThinkingBudget {
    pub timeout_ms: u64,
    pub mode: BudgetMode,
}

impl ThinkingBudget {
    pub fn new(requested_ms: u64) -> Self {
        use std::cmp::Ordering;
        let timeout_ms = requested_ms.max(1);
        let mode = match timeout_ms.cmp(&DEFAULT_BOT_TIMEOUT_MS) {
            Ordering::Less => BudgetMode::Tightened,
            Ordering::Equal => BudgetMode::Standard,
            Ordering::Greater => BudgetMode::Relaxed,
        };
        Self { timeout_ms, mode }
    }
}

impl std::fmt::Display for ThinkingBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = match self.mode {
            BudgetMode::Standard => "标准",
            BudgetMode::Relaxed => "放宽（非标准成绩）",
            BudgetMode::Tightened => "收紧（非标准成绩）",
        };
        write!(f, "思考时间：{} ms，{label}", self.timeout_ms)
    }
}

pub fn sdk_protocol_version() -> u32 {
    SDK_PROTOCOL_VERSION
}

#[cfg(test)]
mod tests;
