//! Pure-4399 v4.0 Protocol v1 wire types (tolerant deserialisation).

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
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub spinning: bool,
    #[serde(default)]
    pub warmup_left: u32,
    #[serde(default)]
    pub shots_left: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TankEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        age: u32,
        #[serde(default)]
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        #[serde(default)]
        phase: String,
        #[serde(default)]
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

impl TankEquipmentObs {
    pub fn shield_radius(&self) -> f64 {
        match self {
            TankEquipmentObs::Shield { radius, .. } => *radius,
            _ => 0.0,
        }
    }
    pub fn is_shield(&self) -> bool {
        matches!(self, TankEquipmentObs::Shield { .. })
    }
    pub fn is_toro(&self) -> bool {
        matches!(self, TankEquipmentObs::ElToro { .. })
    }
    pub fn is_toro_charging(&self) -> bool {
        match self {
            TankEquipmentObs::ElToro { phase, .. } => phase == "charge",
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WorldEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        #[serde(default)]
        owner: TankId,
        #[serde(default)]
        x: f64,
        #[serde(default)]
        y: f64,
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        age: u32,
        #[serde(default)]
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        #[serde(default)]
        owner: TankId,
        #[serde(default)]
        phase: String,
        #[serde(default)]
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyFragObs {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub vx: f64,
    #[serde(default)]
    pub vy: f64,
    #[serde(default)]
    pub can_detonate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyRcMissileObs {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub vx: f64,
    #[serde(default)]
    pub vy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyDeathRayObs {
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub tick: u32,
    #[serde(default)]
    pub origin: [f64; 2],
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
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
    #[serde(default)]
    pub alive: bool,
    #[serde(default)]
    pub score: u64,
    #[serde(default)]
    pub weapon: String,
    #[serde(default)]
    pub mines_left: u32,
    #[serde(default)]
    pub live_bullets: usize,
    #[serde(default = "five")]
    pub max_bullets: usize,
    #[serde(default)]
    pub control_locked: bool,
    #[serde(default)]
    pub tank_scale: f64,
    #[serde(default)]
    pub gatling: GatlingObs,
    #[serde(default)]
    pub equipment: Option<TankEquipmentObs>,
    #[serde(default)]
    pub my_frag: Option<MyFragObs>,
    #[serde(default)]
    pub my_rc_missile: Option<MyRcMissileObs>,
    #[serde(default)]
    pub my_aimer: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    pub my_death_ray: Option<MyDeathRayObs>,
}

fn five() -> usize {
    5
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TankObs {
    pub id: TankId,
    #[serde(default)]
    pub team: Option<u8>,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    #[serde(default)]
    pub alive: bool,
    #[serde(default)]
    pub score: u64,
    #[serde(default)]
    pub weapon: String,
    #[serde(default)]
    pub mines_left: u32,
    #[serde(default)]
    pub live_bullets: usize,
    #[serde(default)]
    pub control_locked: bool,
    #[serde(default)]
    pub equipment: Option<TankEquipmentObs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulletObs {
    #[serde(default)]
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectileObs {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub vx: f64,
    #[serde(default)]
    pub vy: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub target: Option<TankId>,
    #[serde(default)]
    pub armed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrateObs {
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub weapon: Option<String>,
    #[serde(default)]
    pub equip: Option<String>,
    #[serde(default)]
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathObs {
    #[serde(default)]
    pub owner: TankId,
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeathRayObs {
    #[serde(default)]
    pub owner: TankId,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub tick: u32,
    #[serde(default)]
    pub origin: [f64; 2],
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub end: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MineObs {
    #[serde(default)]
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub opacity: f64,
    #[serde(default)]
    pub armed: bool,
    #[serde(default)]
    pub countdown: bool,
    #[serde(default)]
    pub trigger_radius: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickObservation {
    #[serde(default)]
    pub protocol: u32,
    #[serde(rename = "type", default)]
    pub msg_type: String,
    #[serde(default)]
    pub tick: u64,
    #[serde(default)]
    pub round: u64,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub my_id: TankId,
    #[serde(default)]
    pub brawl_shield: bool,
    #[serde(default)]
    pub team_2v2: bool,
    pub maze: MazeObs,
    pub me: MeObs,
    #[serde(default)]
    pub tanks: Vec<TankObs>,
    #[serde(default)]
    pub bullets: Vec<BulletObs>,
    #[serde(default)]
    pub projectiles: Vec<ProjectileObs>,
    #[serde(default)]
    pub crates: Vec<CrateObs>,
    #[serde(default)]
    pub aimers: Vec<PathObs>,
    #[serde(default)]
    pub lasers: Vec<PathObs>,
    #[serde(default)]
    pub death_rays: Vec<DeathRayObs>,
    #[serde(default)]
    pub mines: Vec<MineObs>,
    #[serde(default)]
    pub equipment: Vec<WorldEquipmentObs>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotAction {
    #[serde(default)]
    pub forward: bool,
    #[serde(default)]
    pub backward: bool,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub right: bool,
    #[serde(default)]
    pub fire: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
}

impl BotAction {
    pub fn new(f: bool, b: bool, l: bool, r: bool, fire: bool) -> BotAction {
        BotAction {
            forward: f,
            backward: b,
            left: l,
            right: r,
            fire,
            thought: None,
        }
    }
}
