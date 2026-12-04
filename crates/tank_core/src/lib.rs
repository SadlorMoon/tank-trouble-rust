//! 原创坦克迷宫的确定性无头逻辑底座。

#![forbid(unsafe_code)]

pub mod battle;
pub mod bullet;
pub mod config;
pub mod crate_pickup;
pub mod det_math;
pub mod equipment;
pub mod math;
pub mod maze;
pub mod replay;
pub mod rl_obs;
pub mod rng;
pub mod snapshot;
pub mod special;
pub(crate) mod state_codec;
pub mod tank;
pub mod team_ping;
pub mod weapon;

pub use battle::{Battle, BattleError, Hit, RoundPhase, StormSnapshot, TickReport};
pub use bullet::Bullet;
pub use config::{
    BattleOptions, BattleSettings, CrateSettings, FriendlyFirePolicy, MazeOptions, MazeSymmetry,
    RuleProfile, MAX_TANKS,
};
pub use math::Point;
pub use maze::{Cell, DeadEndPenalties, DistanceField, Maze, MazeError, WallHitQuery, WallSegment};
pub use replay::{decode_input, encode_input, RemoteAimEvent, Replay};
pub use rl_obs::{encode_observation, RL_OBS_DIM};
pub use rng::{GameRng, SplitMix64};
pub use snapshot::{BulletSnapshot, RenderSnapshot, TankSnapshot};
pub use tank::{CollisionPoints, Tank, TankId, TankInput, TankPose};
pub use team_ping::{TeamPing, TeamPingBoard, TeamPingKind};

pub use crate_pickup::{AirdropReward, AirdropSnapshot, CrateSnapshot};
pub use equipment::{EquipmentKind, EquipmentSnapshot, ShieldImpact, ToroPhase, ToroTrail};
pub use special::{
    AimerSnapshot, DeathRaySnapshot, LaserSnapshot, MineSnapshot, ProjectileKind,
    ProjectileSnapshot, RemoteSignalSnapshot,
};
pub use weapon::WeaponKind;
