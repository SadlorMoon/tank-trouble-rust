//! Pure 4399 v4.0 headless Bot SDK arena, `.ttrep` v1 codec, and telemetry evaluator.
#![forbid(unsafe_code)]

pub mod builtin_bots;
pub mod protocol;
pub mod runner;
pub mod subprocess_bot;
pub use tank_core::replay as ttrep;

pub use protocol::{
    build_tick_observation, parse_equipment, parse_weapon, phase_to_str, weapon_to_str, BotAction,
    BulletObs, CrateObs, DeathRayObs, EndMessage, GatlingObs, MazeObs, MeObs, MineObs,
    MyDeathRayObs, MyFragObs, MyRcMissileObs, PathObs, ProjectileObs, TankEquipmentObs, TankObs,
    TickObservation, WorldEquipmentObs, MAX_THOUGHT_CHARS, SDK_PROTOCOL_VERSION,
};
pub use runner::{
    run_arena, ArenaConfig, ArenaResult, BotSpec, DeathCapture, PreDeathKeyframe, SlotTelemetry,
    TankBrief, TelemetryReport, PRE_DEATH_SAMPLE_STRIDE, PRE_DEATH_WINDOW_TICKS,
};
pub use subprocess_bot::{resolve_python_executable, split_command_args, SubprocessBot};
pub use ttrep::{TtrepError, TtrepReplay, TTREP_MAGIC, TTREP_VERSION};

pub fn sdk_protocol_version() -> u32 {
    SDK_PROTOCOL_VERSION
}

#[cfg(test)]
mod tests;
