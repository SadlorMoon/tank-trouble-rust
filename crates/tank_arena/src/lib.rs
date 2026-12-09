//! Pure 4399 v4.0 headless Bot SDK arena, `.ttrep` codec, telemetry evaluator, and online bridge.
#![forbid(unsafe_code)]

pub mod builtin_bots;
pub mod connect;
pub mod protocol;
pub mod runner;
pub mod subprocess_bot;
pub use tank_core::replay as ttrep;

pub use connect::{normalize_ws_url, run_connect, ConnectConfig, ConnectReport};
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

pub fn sdk_protocol_version() -> u32 {
    SDK_PROTOCOL_VERSION
}

#[cfg(test)]
mod tests;
