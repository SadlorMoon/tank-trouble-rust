//! 原创坦克迷宫的确定性无头逻辑底座。

#![forbid(unsafe_code)]

pub mod battle;
pub mod bullet;
pub mod config;
pub mod crate_pickup;
pub mod det_math;
pub mod display;
pub use display::{BotProfile,DisplayEvent,DisplayBoard};
pub mod equipment;
pub mod math;
pub mod maze;
pub mod mode;
pub use mode::{DropAttempt, MatchMode, BRAWL_FIRST_TICK, ITEMS, MODE_VERSION};
pub mod replay;
pub mod rng;
pub mod rules;
pub mod sim;
pub mod snapshot;
pub mod special;
mod state_codec;
pub mod tank;
pub mod weapon;

pub use battle::{Battle, BattleError, Hit, KillWeapon, RoundPhase, SimEvent, TickReport};
pub use bullet::Bullet;
pub use config::{
    BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_PLAYABLE_TANKS, MAX_TANKS,
};
pub use math::Point;
pub use maze::{
    Cell, DeadEndPenalties, DistanceField, Maze, MazeError, WallHitQuery, WallSegment,
};
pub use replay::{
    decode_input, encode_input, sanitize_team_msg, ReplayActionKind, ReplayTickAction,
    RoundRecorder, TtrepError, TtrepReplay, MAX_REPLAY_PORTRAIT_BYTES, MAX_TEAM_MSG_BYTES, MAX_TEAM_MSG_CHARS,
    TEAM_MSG_COOLDOWN_TICKS, TTREP_MAGIC, TTREP_VERSION, TTREP_VERSION_V2,
};
pub use rng::{GameRng, SplitMix64};
pub use snapshot::{BulletSnapshot, RenderSnapshot, TankSnapshot};
pub use tank::{CollisionPoints, Tank, TankId, TankInput, TankPose, MAX_COLLISION_POINTS};

pub use crate_pickup::{
    CrateReward, CrateSnapshot, BRAWL_CRATE_INTERVAL_TICKS, DEFAULT_CRATE_EQUIPMENT,
};
pub use equipment::{EquipmentKind, EquipmentSnapshot, ShieldImpact, ToroPhase, ToroTrail};
pub use special::{
    AimerSnapshot, DeathRaySnapshot, LaserSnapshot, MineSnapshot, ProjectileKind,
    ProjectileSnapshot, RemoteSignalSnapshot,
};
pub use weapon::WeaponKind;
