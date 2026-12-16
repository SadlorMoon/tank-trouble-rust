//! Pure-4399 v4.0 Bot SDK Protocol v1 standalone Rust types (zero engine dependencies).
fn classic_mode()->String{"classic".into()}

use serde::{Deserialize, Serialize};

pub type TankId = usize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MazeObs {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub wall_thickness: f64,
    pub walls: Vec<[f64; 4]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatlingObs {
    pub active: bool,
    pub spinning: bool,
    pub warmup_left: u32,
    pub shots_left: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TankEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        radius: f64,
        age: u32,
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        phase: String,
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WorldEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        owner: TankId,
        x: f64,
        y: f64,
        radius: f64,
        age: u32,
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        owner: TankId,
        phase: String,
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyFragObs {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub can_detonate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyRcMissileObs {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyDeathRayObs {
    pub phase: String,
    pub tick: u32,
    pub origin: [f64; 2],
    pub angle: f64,
    pub end: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeObs {
    pub id: TankId,
    #[serde(default)]
    pub team: Option<u8>,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub alive: bool,
    pub score: u64,
    pub weapon: String,
    pub mines_left: u32,
    pub live_bullets: usize,
    pub max_bullets: usize,
    pub control_locked: bool,
    #[serde(default)]
    pub trigger_latched: bool,
    pub tank_scale: f64,
    pub gatling: GatlingObs,
    pub equipment: Option<TankEquipmentObs>,
    pub my_frag: Option<MyFragObs>,
    pub my_rc_missile: Option<MyRcMissileObs>,
    pub my_aimer: Option<Vec<[f64; 2]>>,
    pub my_death_ray: Option<MyDeathRayObs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TankObs {
    pub id: TankId,
    #[serde(default)]
    pub team: Option<u8>,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub alive: bool,
    pub score: u64,
    pub weapon: String,
    pub mines_left: u32,
    pub live_bullets: usize,
    pub control_locked: bool,
    pub equipment: Option<TankEquipmentObs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulletObs {
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks_left: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectileObs {
    pub kind: String,
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub angle: f64,
    pub locked: bool,
    pub target: Option<TankId>,
    pub armed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks_left: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrateObs {
    pub x: f64,
    pub y: f64,
    pub weapon: Option<String>,
    pub equip: Option<String>,
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathObs {
    pub owner: TankId,
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeathRayObs {
    pub owner: TankId,
    pub phase: String,
    pub tick: u32,
    pub origin: [f64; 2],
    pub angle: f64,
    pub end: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MineObs {
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "default_true_mine")]
    pub settled: bool,
    pub opacity: f64,
    #[serde(default)]
    pub deadly_delay: u32,
    pub armed: bool,
    pub countdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detonation_left: Option<u32>,
    pub trigger_radius: f64,
}

fn default_true_mine() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SimEventObs {
    #[serde(rename = "weapon_fired")]
    WeaponFired {
        owner: TankId,
        weapon: String,
        x: f64,
        y: f64,
        angle: f64,
    },
    #[serde(rename = "bullet_bounced")]
    BulletBounced { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "bullet_expired")]
    BulletExpired { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "kill")]
    Kill {
        owner: TankId,
        victim: TankId,
        weapon: String,
    },
    #[serde(rename = "detonated")]
    Detonated {
        owner: TankId,
        weapon: String,
        x: f64,
        y: f64,
    },
    #[serde(rename = "crate_spawned")]
    CrateSpawned { x: f64, y: f64 },
    #[serde(rename = "crate_landed")]
    CrateLanded { x: f64, y: f64 },
    #[serde(rename = "crate_picked")]
    CratePicked { picker: TankId, x: f64, y: f64 },
    #[serde(rename = "mine_settled")]
    MineSettled { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "mine_armed")]
    MineArmed { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "shield_hit")]
    ShieldHit { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "toro_charge_start")]
    ToroChargeStart { owner: TankId, x: f64, y: f64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamMessageObs {
    pub from: TankId,
    pub tick: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickObservation {
    #[serde(default = "classic_mode")]
    pub mode: String,
    #[serde(default)]
    pub item_mode: Option<String>,
    #[serde(default)]
    pub brawl_elapsed: Option<u64>,
    #[serde(default)]
    pub opening_items: Vec<String>,
    pub protocol: u32,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub tick: u64,
    pub round: u64,
    pub phase: String,
    #[serde(default)]
    pub phase_ticks_left: Option<u16>,
    pub my_id: TankId,
    #[serde(default)]
    pub brawl_shield: bool,
    #[serde(default)]
    pub team_2v2: bool,
    pub maze: MazeObs,
    pub me: MeObs,
    pub tanks: Vec<TankObs>,
    pub bullets: Vec<BulletObs>,
    pub projectiles: Vec<ProjectileObs>,
    pub crates: Vec<CrateObs>,
    pub aimers: Vec<PathObs>,
    pub lasers: Vec<PathObs>,
    pub death_rays: Vec<DeathRayObs>,
    pub mines: Vec<MineObs>,
    pub equipment: Vec<WorldEquipmentObs>,
    #[serde(default)]
    pub events: Vec<SimEventObs>,
    #[serde(default)]
    pub team_msgs: Vec<TeamMessageObs>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotAction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<u64>,
    #[serde(default, alias = "f")]
    pub forward: bool,
    #[serde(default, alias = "b")]
    pub backward: bool,
    #[serde(default, alias = "l")]
    pub left: bool,
    #[serde(default, alias = "r")]
    pub right: bool,
    #[serde(default, alias = "shoot")]
    pub fire: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
}
