//! Pure-4399 v4.0 Full-Weapon JSON-Lines Bot SDK v1 protocol types and builders.

use serde::{Deserialize, Serialize};
use tank_core::equipment::SHIELD_MAX_IMPACTS;
use tank_core::special::{
    DEATHRAYLIFETIME, DEATHRAYWARMUPTIME, GATLINGBULLETS, GATLING_FIRE_INTERVAL,
};
use tank_core::{
    Battle, DeathRaySnapshot, EquipmentKind, EquipmentSnapshot, KillWeapon, ProjectileKind,
    RenderSnapshot, RoundPhase, SimEvent, TankId, TankInput, ToroPhase, WeaponKind,
};

pub const SDK_PROTOCOL_VERSION: u32 = 1;
pub const MAX_THOUGHT_CHARS: usize = 120;

pub fn weapon_to_str(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Bullet => "bullet",
        WeaponKind::Laser => "laser",
        WeaponKind::Frag => "frag",
        WeaponKind::Gatling => "gatling",
        WeaponKind::Homing => "homing",
        WeaponKind::RcMissile => "remote",
        WeaponKind::DeathRay => "death_ray",
        WeaponKind::Mine => "mine",
    }
}

pub fn parse_weapon(raw: &str) -> Option<WeaponKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bullet" => Some(WeaponKind::Bullet),
        "laser" => Some(WeaponKind::Laser),
        "frag" | "frag_bomb" | "fragbomb" => Some(WeaponKind::Frag),
        "gatling" => Some(WeaponKind::Gatling),
        "homing" => Some(WeaponKind::Homing),
        "remote" | "rc_missile" | "rcmissile" | "rc" => Some(WeaponKind::RcMissile),
        "death_ray" | "deathray" => Some(WeaponKind::DeathRay),
        "mine" => Some(WeaponKind::Mine),
        _ => None,
    }
}

pub fn parse_equipment(raw: &str) -> Option<Option<EquipmentKind>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "null" | "" => Some(None),
        "shield" => Some(Some(EquipmentKind::Shield)),
        "el_toro" | "eltoro" | "toro" => Some(Some(EquipmentKind::ElToro)),
        _ => None,
    }
}

pub fn phase_to_str(phase: RoundPhase) -> &'static str {
    match phase {
        RoundPhase::Playing => "playing",
        RoundPhase::Aftermath { .. } => "aftermath",
        RoundPhase::Frozen { .. } => "frozen",
        RoundPhase::Reset { .. } => "reset",
    }
}

fn toro_phase_info(phase: ToroPhase) -> (&'static str, u32) {
    match phase {
        ToroPhase::Ready => ("ready", 0),
        ToroPhase::Charging { ticks_left } => ("charge", ticks_left),
        ToroPhase::Running { ticks_left } => ("running", ticks_left),
    }
}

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
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        phase: String,
        ticks: u32,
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
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        owner: TankId,
        phase: String,
        ticks: u32,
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
    #[serde(skip_serializing_if = "Option::is_none", default)]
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
    #[serde(skip_serializing_if = "Option::is_none", default)]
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

/// Converts raw simulation events into visible SDK event observations.
///
/// Strictly filters mine lifecycle events (`MineSettled`, `MineArmed`, and mine `Detonated`)
/// against `visible_snapshot` (`opacity > 0.0`) so cloaked mines never leak coordinates.
pub fn build_visible_events(
    raw_events: &[SimEvent],
    visible_snapshot: &RenderSnapshot,
) -> Vec<SimEventObs> {
    let is_mine_visible = |owner: TankId, position: tank_core::Point| -> bool {
        visible_snapshot
            .mines()
            .iter()
            .any(|m| m.opacity > 0.0 && m.owner == owner && m.position == position)
    };
    let is_mine_fragment_visible = |owner: TankId, position: tank_core::Point| -> bool {
        visible_snapshot.projectiles().iter().any(|p| {
            p.kind == ProjectileKind::Fragment
                && p.opacity > 0.0
                && p.owner == owner
                && p.position == position
        })
    };

    raw_events
        .iter()
        .filter_map(|ev| match *ev {
            SimEvent::WeaponFired {
                owner,
                weapon,
                position,
                angle_deg,
            } => Some(SimEventObs::WeaponFired {
                owner,
                weapon: weapon_to_str(weapon).to_string(),
                x: position.x,
                y: position.y,
                angle: angle_deg,
            }),
            SimEvent::BulletBounced { owner, position } => Some(SimEventObs::BulletBounced {
                owner,
                x: position.x,
                y: position.y,
            }),
            SimEvent::BulletExpired { owner, position } => Some(SimEventObs::BulletExpired {
                owner,
                x: position.x,
                y: position.y,
            }),
            SimEvent::Kill {
                owner,
                victim,
                weapon,
            } => Some(SimEventObs::Kill {
                owner,
                victim,
                weapon: weapon.as_sdk_str().to_string(),
            }),
            SimEvent::Detonated {
                owner,
                weapon,
                position,
            } => {
                if weapon == KillWeapon::Mine
                    && !is_mine_visible(owner, position)
                    && !is_mine_fragment_visible(owner, position)
                {
                    None
                } else {
                    Some(SimEventObs::Detonated {
                        owner,
                        weapon: weapon.as_sdk_str().to_string(),
                        x: position.x,
                        y: position.y,
                    })
                }
            }
            SimEvent::CrateSpawned { position, .. } => Some(SimEventObs::CrateSpawned {
                x: position.x,
                y: position.y,
            }),
            SimEvent::CrateLanded { position } => Some(SimEventObs::CrateLanded {
                x: position.x,
                y: position.y,
            }),
            SimEvent::CratePicked { picker, position, .. } => Some(SimEventObs::CratePicked {
                picker,
                x: position.x,
                y: position.y,
            }),
            SimEvent::MineSettled { owner, position } => {
                is_mine_visible(owner, position).then_some(SimEventObs::MineSettled {
                    owner,
                    x: position.x,
                    y: position.y,
                })
            }
            SimEvent::MineArmed { owner, position } => {
                is_mine_visible(owner, position).then_some(SimEventObs::MineArmed {
                    owner,
                    x: position.x,
                    y: position.y,
                })
            }
            SimEvent::ShieldHit { owner, position, .. } => Some(SimEventObs::ShieldHit {
                owner,
                x: position.x,
                y: position.y,
            }),
            SimEvent::ToroChargeStart { owner, position } => Some(SimEventObs::ToroChargeStart {
                owner,
                x: position.x,
                y: position.y,
            }),
        })
        .collect()
}

fn classic_mode() -> String { "classic".into() }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickObservation {
    #[serde(default = "classic_mode")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brawl_elapsed: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opening_items: Vec<String>,
    pub protocol: u32,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub tick: u64,
    pub round: u64,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_ticks_left: Option<u16>,
    pub my_id: TankId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndMessage {
    pub protocol: u32,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub scores: Vec<u64>,
}

impl EndMessage {
    pub fn new(scores: Vec<u64>) -> Self {
        Self {
            protocol: SDK_PROTOCOL_VERSION,
            msg_type: "end".to_string(),
            scores,
        }
    }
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
    #[serde(default,deserialize_with="read_thought",skip_serializing_if="Option::is_none")]
    pub thought: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
}

// A missing field means no update; explicit null is an immediate clear.
fn read_thought<'de,D:serde::Deserializer<'de>>(d:D)->Result<Option<String>,D::Error>{
    Ok(Some(Option::<String>::deserialize(d)?.unwrap_or_default()))
}

impl BotAction {
    pub fn to_tank_input(&self) -> TankInput {
        TankInput {
            forward: self.forward,
            backward: self.backward,
            left: self.left,
            right: self.right,
            fire: self.fire,
        }
    }

    pub fn truncated_thought(&self) -> Option<String> {
        self.thought.as_deref().map(|s| {
            let trimmed = s.trim();
            if trimmed.chars().count() <= MAX_THOUGHT_CHARS {
                trimmed.to_string()
            } else {
                trimmed.chars().take(MAX_THOUGHT_CHARS).collect()
            }
        })
    }

    pub fn sanitized_say(&self) -> Option<String> {
        self.say.as_deref().and_then(tank_core::sanitize_team_msg)
    }
}

fn equipment_for_tank(snapshot: &RenderSnapshot, id: TankId) -> Option<TankEquipmentObs> {
    snapshot.equipment().iter().find_map(|eq| match *eq {
        EquipmentSnapshot::Shield {
            owner,
            radius,
            impacts_left,
            wave_phase,
            ..
        } if owner == id => Some(TankEquipmentObs::Shield {
            radius,
            age: wave_phase,
            impacts: SHIELD_MAX_IMPACTS.saturating_sub(impacts_left),
            impacts_left,
        }),
        EquipmentSnapshot::ElToro {
            owner,
            phase,
            impacts_left,
            ..
        } if owner == id => {
            let (phase_str, ticks) = toro_phase_info(phase);
            Some(TankEquipmentObs::ElToro {
                phase: phase_str.to_string(),
                ticks,
                impacts_left,
            })
        }
        _ => None,
    })
}

fn death_ray_fields(ray: &DeathRaySnapshot, snapshot: &RenderSnapshot) -> (String, u32, [f64; 2], f64, [f64; 2]) {
    let (phase, tick) = if ray.warmup_left > 0 {
        (
            "charging".to_string(),
            DEATHRAYWARMUPTIME.saturating_sub(ray.warmup_left),
        )
    } else {
        (
            "firing".to_string(),
            DEATHRAYLIFETIME.saturating_sub(ray.active_left),
        )
    };
    let origin = [ray.origin.x, ray.origin.y];
    let end = ray
        .points
        .last()
        .map_or(origin, |p| [p.x, p.y]);
    let angle = if ray.points.len() >= 2 {
        let dx = ray.points[1].x - ray.points[0].x;
        let dy = ray.points[1].y - ray.points[0].y;
        (dy.atan2(dx).to_degrees() + 90.0).rem_euclid(360.0)
    } else {
        snapshot
            .tanks()
            .iter()
            .find(|t| t.id == ray.owner)
            .map_or(0.0, |t| t.pose.angle_deg)
    };
    (phase, tick, origin, angle, end)
}

fn build_gatling_obs(battle: &Battle, my_id: TankId, held_weapon: WeaponKind) -> GatlingObs {
    match battle.gatling_state(my_id) {
        Some((warmup_left, fire_ticks_left)) => {
            if warmup_left == 0 && fire_ticks_left == 0 {
                GatlingObs {
                    active: true,
                    spinning: false,
                    warmup_left: 0,
                    shots_left: 0,
                }
            } else {
                let rem_ticks = fire_ticks_left.saturating_sub(warmup_left.saturating_sub(1));
                let shots_left = if rem_ticks == 0 {
                    0
                } else {
                    rem_ticks.div_ceil(GATLING_FIRE_INTERVAL)
                };
                GatlingObs {
                    active: true,
                    spinning: true,
                    warmup_left,
                    shots_left,
                }
            }
        }
        None => GatlingObs {
            active: false,
            spinning: false,
            warmup_left: 0,
            shots_left: if held_weapon == WeaponKind::Gatling {
                GATLINGBULLETS
            } else {
                0
            },
        },
    }
}

/// Builds a Pure-4399 v4.0 JSON-Lines `TickObservation` for `my_id`.
///
/// Strictly applies `snapshot.visible_for(Some(my_id))` so cloaked enemy mines
/// (`opacity <= 0.0`) are NEVER exposed to any bot.
pub fn build_tick_observation(
    battle: &Battle,
    full_snapshot: &RenderSnapshot,
    my_id: TankId,
    round_override: Option<u64>,
    max_bullets: usize,
) -> TickObservation {
    build_tick_observation_with_team_msgs(
        battle,
        full_snapshot,
        my_id,
        round_override,
        max_bullets,
        Vec::new(),
    )
}

/// Builds a Pure-4399 v4.0 JSON-Lines `TickObservation` for `my_id` with visible events
/// and delivered teammate messages (`team_msgs`).
pub fn build_tick_observation_with_team_msgs(
    battle: &Battle,
    full_snapshot: &RenderSnapshot,
    my_id: TankId,
    round_override: Option<u64>,
    max_bullets: usize,
    team_msgs: Vec<TeamMessageObs>,
) -> TickObservation {
    let visible = full_snapshot.visible_for(Some(my_id));
    let events = build_visible_events(battle.last_events(), &visible);
    let (width, height) = visible.dimensions();
    let walls = visible
        .wall_segments()
        .iter()
        .map(|w| [w.start().x, w.start().y, w.end().x, w.end().y])
        .collect();
    let maze = MazeObs {
        width,
        height,
        scale: visible.scale(),
        wall_thickness: visible.wall_thickness(),
        walls,
    };

    let tanks: Vec<TankObs> = visible
        .tanks()
        .iter()
        .map(|t| TankObs {
            id: t.id,
            team: visible.team_of(t.id),
            x: t.pose.position.x,
            y: t.pose.position.y,
            angle: t.pose.angle_deg,
            alive: t.alive,
            score: t.score,
            weapon: weapon_to_str(t.weapon).to_string(),
            mines_left: t.mines_left,
            live_bullets: t.live_bullets,
            control_locked: t.control_locked,
            equipment: equipment_for_tank(&visible, t.id),
        })
        .collect();

    let me_snap = visible.tanks().iter().find(|t| t.id == my_id);
    let me = if let Some(t) = me_snap {
        let my_frag = visible
            .projectiles()
            .iter()
            .find(|p| p.owner == my_id && p.kind == ProjectileKind::FragBomb)
            .map(|p| MyFragObs {
                x: p.position.x,
                y: p.position.y,
                vx: p.velocity.x,
                vy: p.velocity.y,
                can_detonate: true,
            });
        let my_rc_missile = visible
            .projectiles()
            .iter()
            .find(|p| p.owner == my_id && p.kind == ProjectileKind::RcMissile)
            .map(|p| MyRcMissileObs {
                x: p.position.x,
                y: p.position.y,
                angle: p.angle_deg,
                vx: p.velocity.x,
                vy: p.velocity.y,
            });
        let my_aimer = visible
            .aimers()
            .iter()
            .find(|a| a.owner == my_id)
            .map(|a| a.points.iter().map(|p| [p.x, p.y]).collect());
        let my_death_ray = visible
            .death_rays()
            .iter()
            .find(|r| r.owner == my_id)
            .map(|r| {
                let (phase, tick, origin, angle, end) = death_ray_fields(r, &visible);
                MyDeathRayObs {
                    phase,
                    tick,
                    origin,
                    angle,
                    end,
                }
            });
        MeObs {
            id: t.id,
            team: visible.team_of(t.id),
            x: t.pose.position.x,
            y: t.pose.position.y,
            angle: t.pose.angle_deg,
            alive: t.alive,
            score: t.score,
            weapon: weapon_to_str(t.weapon).to_string(),
            mines_left: t.mines_left,
            live_bullets: t.live_bullets,
            max_bullets,
            control_locked: t.control_locked,
            trigger_latched: battle
                .tanks()
                .get(my_id)
                .is_some_and(|tank| tank.trigger_pressed()),
            tank_scale: t.tank_scale,
            gatling: build_gatling_obs(battle, my_id, t.weapon),
            equipment: equipment_for_tank(&visible, my_id),
            my_frag,
            my_rc_missile,
            my_aimer,
            my_death_ray,
        }
    } else {
        MeObs {
            id: my_id,
            team: visible.team_of(my_id),
            x: 0.0,
            y: 0.0,
            angle: 0.0,
            alive: false,
            score: 0,
            weapon: "bullet".to_string(),
            mines_left: 0,
            live_bullets: 0,
            max_bullets,
            control_locked: false,
            trigger_latched: false,
            tank_scale: 0.0,
            gatling: GatlingObs::default(),
            equipment: None,
            my_frag: None,
            my_rc_missile: None,
            my_aimer: None,
            my_death_ray: None,
        }
    };

    let raw_bullets = battle.bullets();
    let bullets = visible
        .bullets()
        .iter()
        .enumerate()
        .map(|(idx, b)| BulletObs {
            owner: b.owner,
            x: b.position.x,
            y: b.position.y,
            vx: b.velocity.x,
            vy: b.velocity.y,
            ticks_left: raw_bullets.get(idx).map(|rb| rb.ticks_left()),
        })
        .collect();

    let raw_proj_ticks = battle.projectile_ticks_left();
    let projectiles = visible
        .projectiles()
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let (kind, armed) = match p.kind {
                ProjectileKind::FragBomb => ("frag", true),
                ProjectileKind::Fragment => ("fragment", p.opacity >= 1.0),
                ProjectileKind::Gatling => ("gatling", true),
                ProjectileKind::Homing => ("homing", p.homing_active),
                ProjectileKind::RcMissile => ("remote", true),
            };
            ProjectileObs {
                kind: kind.to_string(),
                owner: p.owner,
                x: p.position.x,
                y: p.position.y,
                vx: p.velocity.x,
                vy: p.velocity.y,
                angle: p.angle_deg,
                locked: p.homing_active,
                target: p.homing_target,
                armed,
                ticks_left: raw_proj_ticks.get(idx).copied().flatten(),
            }
        })
        .collect();

    let crates = visible
        .crates()
        .iter()
        .enumerate()
        .map(|(idx, c)| CrateObs {
            x: c.position.x,
            y: c.position.y,
            weapon: visible
                .crate_weapon(idx)
                .map(|w| weapon_to_str(w).to_string()),
            equip: visible.crate_equipment(idx).map(|e| match e {
                EquipmentKind::Shield => "shield".to_string(),
                EquipmentKind::ElToro => "el_toro".to_string(),
            }),
            landed: c.landed,
        })
        .collect();

    let aimers = visible
        .aimers()
        .iter()
        .map(|a| PathObs {
            owner: a.owner,
            points: a.points.iter().map(|p| [p.x, p.y]).collect(),
        })
        .collect();

    let lasers = visible
        .lasers()
        .iter()
        .map(|l| PathObs {
            owner: l.owner,
            points: l.points.iter().map(|p| [p.x, p.y]).collect(),
        })
        .collect();

    let death_rays = visible
        .death_rays()
        .iter()
        .map(|r| {
            let (phase, tick, origin, angle, end) = death_ray_fields(r, &visible);
            DeathRayObs {
                owner: r.owner,
                phase,
                tick,
                origin,
                angle,
                end,
            }
        })
        .collect();

    let mines = visible
        .mines()
        .iter()
        .map(|m| MineObs {
            owner: m.owner,
            x: m.position.x,
            y: m.position.y,
            angle: m.angle_deg,
            settled: m.settled,
            opacity: m.opacity,
            deadly_delay: m.deadly_delay,
            armed: m.armed,
            countdown: m.detonation_left.is_some(),
            detonation_left: m.detonation_left,
            trigger_radius: m.trigger_radius,
        })
        .collect();

    let equipment = visible
        .equipment()
        .iter()
        .map(|eq| match *eq {
            EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                wave_phase,
                ..
            } => WorldEquipmentObs::Shield {
                owner,
                x: center.x,
                y: center.y,
                radius,
                age: wave_phase,
                impacts: SHIELD_MAX_IMPACTS.saturating_sub(impacts_left),
                impacts_left,
            },
            EquipmentSnapshot::ElToro {
                owner,
                phase,
                impacts_left,
                ..
            } => {
                let (phase_str, ticks) = toro_phase_info(phase);
                WorldEquipmentObs::ElToro {
                    owner,
                    phase: phase_str.to_string(),
                    ticks,
                    impacts_left,
                }
            }
        })
        .collect();

    TickObservation {
        mode:battle.mode().name().into(),
        item_mode:battle.mode().item_mode().map(str::to_owned),
        brawl_elapsed:battle.brawl_elapsed(),
        opening_items:battle.opening_items().iter().map(|v|v.sdk_name().into()).collect(),
        protocol: SDK_PROTOCOL_VERSION,
        msg_type: "tick".to_string(),
        tick: visible.tick(),
        round: round_override.unwrap_or_else(|| visible.round_number()),
        phase: phase_to_str(visible.phase()).to_string(),
        phase_ticks_left: visible.phase().remaining_ticks(),
        my_id,
        brawl_shield: false,
        team_2v2: battle.is_team_2v2(),
        maze,
        me,
        tanks,
        bullets,
        projectiles,
        crates,
        aimers,
        lasers,
        death_rays,
        mines,
        equipment,
        events,
        team_msgs,
    }
}
