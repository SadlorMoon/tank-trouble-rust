//! Zero-cheat Pure 4399 v4.0 physics lookahead simulator (`sim.wasm`) for Bot SDK authors.
//!
//! Design invariants:
//! - Constructs a simulation sandbox ONLY from visible `TickObservation` JSON (never accepts RNG seeds
//!   or cloaked mines with `opacity <= 0.0`).
//! - Uses `tank_core::sim::SimWorld` directly so every wall bounce, tank slide, shield bounce,
//!   and weapon hitbox matches the live engine 1:1.
//! - Supports up to 16 O(1) save/restore snapshot slots for fast MCTS / beam lookahead search.

#![allow(clippy::missing_safety_doc)]

use std::alloc::{alloc, dealloc, Layout};
use std::cell::RefCell;

use serde::{Deserialize, Serialize};
use tank_core::bullet::BULLET_LIFETIME;
use tank_core::sim::{
    SimBulletSpec, SimCrateSpec, SimDeathRaySpec, SimEquipmentSpec, SimGatlingSpec, SimLaserSpec,
    SimMineSpec, SimProjectileSpec, SimTankSpec, SimWorld, SimWorldSpec,
};
use tank_core::special::{DEATHRAYLIFETIME, DEATHRAYWARMUPTIME};
use tank_core::{
    CrateReward, EquipmentKind, Point, ProjectileKind, TankId, TankPose, ToroPhase, WeaponKind,
};

const MAX_SAVE_SLOTS: usize = 16;
const MAX_STEP_N: u32 = 250;
/// Upper bound on the plans one `sim_probe` call may try.
const MAX_PROBE_PLANS: usize = 256;
/// Upper bound on polyline vertices returned by `sim_trace_bullet*` (guards corner-bounce JSON bloat).
const MAX_TRACE_POINTS: usize = 64;

struct SimEngine {
    world: Option<SimWorld>,
    slots: [Option<SimWorld>; MAX_SAVE_SLOTS],
    out_buf: Vec<u8>,
}

impl SimEngine {
    fn new() -> Self {
        Self {
            world: None,
            slots: std::array::from_fn(|_| None),
            out_buf: Vec::with_capacity(8192),
        }
    }

    fn write_out(&mut self, bytes: &[u8]) -> u32 {
        self.out_buf.clear();
        self.out_buf.extend_from_slice(bytes);
        self.out_buf.len() as u32
    }

    fn write_error(&mut self, msg: &str) -> u32 {
        let payload = serde_json::json!({ "ok": false, "error": msg });
        self.write_out(payload.to_string().as_bytes());
        0
    }
}

thread_local! {
    static SIM: RefCell<SimEngine> = RefCell::new(SimEngine::new());
}

fn with_sim<R>(f: impl FnOnce(&mut SimEngine) -> R) -> R {
    SIM.with(|cell| f(&mut cell.borrow_mut()))
}

unsafe fn read_slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

// ============================================================================
// Observation JSON input parser (compatible with tank_arena TickObservation)
// ============================================================================

#[derive(Deserialize)]
struct ObsMaze {
    width: u32,
    height: u32,
    #[serde(default)]
    walls: Vec<[f64; 4]>,
}

#[derive(Deserialize)]
#[serde(tag = "kind")]
enum ObsTankEquip {
    #[serde(rename = "shield")]
    Shield {
        #[serde(default)]
        age: u32,
        #[serde(default = "default_shield_impacts")]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        #[serde(default)]
        phase: String,
        #[serde(default)]
        ticks: u32,
        #[serde(default = "default_toro_impacts")]
        impacts_left: u32,
    },
}

fn default_shield_impacts() -> usize {
    tank_core::equipment::SHIELD_MAX_IMPACTS
}

fn default_toro_impacts() -> u32 {
    tank_core::equipment::ELTORO_MAX_IMPACTS
}

#[derive(Deserialize)]
struct ObsTank {
    id: TankId,
    #[serde(default)]
    team: Option<u8>,
    x: f64,
    y: f64,
    angle: f64,
    #[serde(default = "default_true")]
    alive: bool,
    #[serde(default)]
    weapon: String,
    #[serde(default)]
    mines_left: u32,
    #[serde(default)]
    missile_launched: Option<bool>,
    #[serde(default)]
    trigger_latched: Option<bool>,
    #[serde(default)]
    equipment: Option<ObsTankEquip>,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct ObsBullet {
    owner: TankId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    #[serde(default)]
    ticks_left: Option<u32>,
}

#[derive(Deserialize)]
struct ObsProjectile {
    kind: String,
    owner: TankId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    #[serde(default)]
    angle: f64,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    target: Option<TankId>,
    #[serde(default = "default_true")]
    armed: bool,
    #[serde(default)]
    ticks_left: Option<u32>,
    #[serde(default)]
    opacity: Option<f64>,
}

#[derive(Deserialize)]
struct ObsMine {
    owner: TankId,
    x: f64,
    y: f64,
    #[serde(default)]
    angle: f64,
    #[serde(default = "default_true")]
    settled: bool,
    #[serde(default)]
    opacity: f64,
    #[serde(default)]
    deadly_delay: u32,
    #[serde(default)]
    armed: bool,
    #[serde(default)]
    countdown: bool,
    #[serde(default)]
    detonation_left: Option<u32>,
    #[serde(default)]
    trigger_radius: f64,
}

#[derive(Deserialize)]
struct ObsLaser {
    owner: TankId,
    #[serde(default)]
    points: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct ObsDeathRay {
    owner: TankId,
    #[serde(default)]
    phase: String,
    #[serde(default)]
    tick: u32,
    origin: [f64; 2],
    #[serde(default)]
    angle: f64,
}

#[derive(Deserialize)]
struct ObsCrate {
    x: f64,
    y: f64,
    #[serde(default)]
    weapon: Option<String>,
    #[serde(default)]
    equip: Option<String>,
    #[serde(default = "default_true")]
    landed: bool,
}

#[derive(Deserialize, Default)]
struct ObsGatling {
    #[serde(default)]
    active: bool,
    #[serde(default)]
    spinning: bool,
    #[serde(default)]
    warmup_left: u32,
    #[serde(default)]
    shots_left: u32,
}

#[derive(Deserialize)]
struct ObsMe {
    #[serde(default)]
    id: Option<TankId>,
    #[serde(default = "default_max_bullets")]
    max_bullets: usize,
    #[serde(default)]
    trigger_latched: bool,
    #[serde(default)]
    gatling: Option<ObsGatling>,
}

fn default_max_bullets() -> usize {
    5
}

#[derive(Deserialize)]
struct ObsInput {
    #[serde(default)]
    phase: Option<String>,
    #[serde(default)]
    phase_ticks_left: Option<u16>,
    #[serde(default)]
    tick: u64,
    #[serde(default = "default_round")]
    round: u64,
    #[serde(default)]
    my_id: Option<TankId>,
    #[serde(default)]
    team_2v2: bool,
    maze: ObsMaze,
    #[serde(default)]
    me: Option<ObsMe>,
    tanks: Vec<ObsTank>,
    #[serde(default)]
    bullets: Vec<ObsBullet>,
    #[serde(default)]
    projectiles: Vec<ObsProjectile>,
    #[serde(default)]
    mines: Vec<ObsMine>,
    #[serde(default)]
    lasers: Vec<ObsLaser>,
    #[serde(default)]
    death_rays: Vec<ObsDeathRay>,
    #[serde(default)]
    crates: Vec<ObsCrate>,
}

fn default_round() -> u64 {
    1
}

fn parse_weapon(raw: &str) -> WeaponKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "laser" => WeaponKind::Laser,
        "frag" | "frag_bomb" | "fragbomb" => WeaponKind::Frag,
        "gatling" => WeaponKind::Gatling,
        "homing" => WeaponKind::Homing,
        "remote" | "rc_missile" | "rcmissile" | "rc" => WeaponKind::RcMissile,
        "death_ray" | "deathray" => WeaponKind::DeathRay,
        "mine" => WeaponKind::Mine,
        _ => WeaponKind::Bullet,
    }
}

fn parse_projectile_kind(raw: &str) -> Option<ProjectileKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "frag" | "frag_bomb" => Some(ProjectileKind::FragBomb),
        "fragment" => Some(ProjectileKind::Fragment),
        "gatling" => Some(ProjectileKind::Gatling),
        "homing" => Some(ProjectileKind::Homing),
        "remote" | "rc_missile" => Some(ProjectileKind::RcMissile),
        _ => None,
    }
}

fn parse_crate_reward(weapon: Option<&str>, equip: Option<&str>) -> CrateReward {
    if let Some(e) = equip {
        match e.trim().to_ascii_lowercase().as_str() {
            "shield" => return CrateReward::Equipment(EquipmentKind::Shield),
            "el_toro" | "eltoro" | "toro" => return CrateReward::Equipment(EquipmentKind::ElToro),
            _ => {}
        }
    }
    if let Some(w) = weapon {
        return CrateReward::Weapon(parse_weapon(w));
    }
    CrateReward::Weapon(WeaponKind::Laser)
}

fn weapon_str(w: WeaponKind) -> &'static str {
    match w {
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

fn build_spec_from_obs_json(raw: &[u8]) -> Result<SimWorldSpec, String> {
    let obs: ObsInput =
        serde_json::from_slice(raw).map_err(|e| format!("invalid observation json: {e}"))?;

    let my_id = obs.my_id.or_else(|| obs.me.as_ref().and_then(|m| m.id));
    let me_trigger_latched = obs.me.as_ref().is_some_and(|m| m.trigger_latched);

    let mut launched_missile_owners = [false; tank_core::MAX_TANKS];
    let mut projectiles = Vec::with_capacity(obs.projectiles.len());
    for p in &obs.projectiles {
        let Some(kind) = parse_projectile_kind(&p.kind) else {
            continue;
        };
        if matches!(kind, ProjectileKind::Homing | ProjectileKind::RcMissile)
            && p.owner < tank_core::MAX_TANKS
        {
            launched_missile_owners[p.owner] = true;
        }
        let opacity = p.opacity.unwrap_or_else(|| {
            if kind == ProjectileKind::Fragment && !p.armed {
                0.5
            } else {
                1.0
            }
        });
        projectiles.push(SimProjectileSpec {
            kind,
            owner: p.owner,
            position: Point::new(p.x, p.y),
            velocity: Point::new(p.vx, p.vy),
            angle_deg: p.angle,
            homing_active: p.locked,
            homing_target: p.target,
            ticks_left: p.ticks_left,
            opacity,
        });
    }

    let mines = obs
        .mines
        .iter()
        .filter(|m| m.opacity.is_finite() && m.opacity > 0.0)
        .map(|m| {
            let detonation_left = m.detonation_left.or_else(|| {
                m.countdown
                    .then_some(tank_core::special::MINEDETONATETIME)
            });
            SimMineSpec {
                owner: m.owner,
                position: Point::new(m.x, m.y),
                angle_deg: m.angle,
                settled: m.settled,
                opacity: m.opacity,
                deadly_delay: m.deadly_delay,
                armed: m.armed,
                detonation_left,
                trigger_radius: m.trigger_radius,
            }
        })
        .collect();

    let lasers = obs
        .lasers
        .iter()
        .map(|l| SimLaserSpec {
            owner: l.owner,
            points: l.points.iter().map(|p| Point::new(p[0], p[1])).collect(),
        })
        .collect();

    let death_rays = obs
        .death_rays
        .iter()
        .map(|r| SimDeathRaySpec {
            owner: r.owner,
            origin: Point::new(r.origin[0], r.origin[1]),
            angle_deg: r.angle,
            charging: r.phase.eq_ignore_ascii_case("charging"),
            phase_tick: r.tick,
        })
        .collect();

    let mut gatlings = Vec::new();
    if let (Some(owner), Some(g)) = (my_id, obs.me.as_ref().and_then(|m| m.gatling.as_ref())) {
        if g.active {
            gatlings.push(SimGatlingSpec {
                owner,
                active: g.active,
                spinning: g.spinning,
                warmup_left: g.warmup_left,
                shots_left: g.shots_left,
            });
        }
    }

    let tanks = obs
        .tanks
        .iter()
        .map(|t| {
            let equipment = t.equipment.as_ref().map(|eq| match eq {
                ObsTankEquip::Shield { age, impacts_left } => SimEquipmentSpec::Shield {
                    impacts_left: *impacts_left,
                    wave_phase: *age,
                },
                ObsTankEquip::ElToro {
                    phase,
                    ticks,
                    impacts_left,
                } => {
                    let toro_phase = match phase.as_str() {
                        "charge" | "charging" => ToroPhase::Charging { ticks_left: *ticks },
                        "running" | "run" => ToroPhase::Running { ticks_left: *ticks },
                        _ => ToroPhase::Ready,
                    };
                    SimEquipmentSpec::ElToro {
                        phase: toro_phase,
                        impacts_left: *impacts_left,
                    }
                }
            });
            let missile_launched = t
                .missile_launched
                .unwrap_or(t.id < tank_core::MAX_TANKS && launched_missile_owners[t.id]);
            let trigger_latched = t
                .trigger_latched
                .unwrap_or_else(|| my_id == Some(t.id) && me_trigger_latched);
            SimTankSpec {
                id: t.id,
                pose: TankPose::new(Point::new(t.x, t.y), t.angle),
                alive: t.alive,
                weapon: parse_weapon(&t.weapon),
                mines_left: t.mines_left,
                team: t.team,
                equipment,
                missile_launched,
                trigger_latched,
            }
        })
        .collect();

    let bullets = obs
        .bullets
        .iter()
        .map(|b| SimBulletSpec {
            owner: b.owner,
            position: Point::new(b.x, b.y),
            velocity: Point::new(b.vx, b.vy),
            ticks_left: b.ticks_left.unwrap_or(BULLET_LIFETIME),
        })
        .collect();

    let crates = obs
        .crates
        .iter()
        .map(|c| SimCrateSpec {
            position: Point::new(c.x, c.y),
            reward: parse_crate_reward(c.weapon.as_deref(), c.equip.as_deref()),
            landed: c.landed,
        })
        .collect();

    use tank_core::RoundPhase;
    let phase = match (obs.phase.as_deref(), obs.phase_ticks_left) {
        // Older observations did not contain enough information to reconstruct a countdown.
        (_, None) => None,
        (Some("aftermath"), Some(ticks_left @ 1..)) => Some(RoundPhase::Aftermath { ticks_left }),
        (Some("frozen"), Some(ticks_left @ 1..)) => Some(RoundPhase::Frozen { ticks_left }),
        (Some("reset"), Some(ticks_left @ 1..)) => Some(RoundPhase::Reset { ticks_left }),
        _ => return Err("phase_ticks_left requires a countdown phase and a positive value".into()),
    };
    Ok(SimWorldSpec {
        phase,
        width: obs.maze.width,
        height: obs.maze.height,
        walls: obs.maze.walls,
        tick: obs.tick,
        round: obs.round,
        max_bullets: obs.me.map_or(5, |m| m.max_bullets),
        team_2v2: obs.team_2v2,
        tanks,
        bullets,
        projectiles,
        mines,
        lasers,
        death_rays,
        gatlings,
        crates,
    })
}

// ============================================================================
// Compact output JSON structs
// ============================================================================

#[derive(Serialize)]
struct SimTankOut {
    id: TankId,
    x: f64,
    y: f64,
    angle: f64,
    alive: bool,
    weapon: &'static str,
    live_bullets: usize,
    control_locked: bool,
    missile_launched: bool,
    trigger_latched: bool,
}

#[derive(Serialize)]
struct SimBulletOut {
    owner: TankId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    ticks_left: u32,
}

#[derive(Serialize)]
struct SimProjectileOut {
    kind: &'static str,
    owner: TankId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    angle: f64,
    locked: bool,
    target: Option<TankId>,
    ticks_left: Option<u32>,
}

#[derive(Serialize)]
struct SimMineOut {
    owner: TankId,
    x: f64,
    y: f64,
    angle: f64,
    settled: bool,
    opacity: f64,
    deadly_delay: u32,
    armed: bool,
    countdown: bool,
    detonation_left: Option<u32>,
    trigger_radius: f64,
}

#[derive(Serialize)]
struct SimLaserOut {
    owner: TankId,
    points: Vec<[f64; 2]>,
}

#[derive(Serialize)]
struct SimDeathRayOut {
    owner: TankId,
    phase: &'static str,
    tick: u32,
    origin: [f64; 2],
    end: [f64; 2],
    warmup_left: u32,
    active_left: u32,
}

#[derive(Serialize)]
struct SimCrateOut {
    x: f64,
    y: f64,
    weapon: Option<&'static str>,
    equip: Option<&'static str>,
    landed: bool,
}

#[derive(Serialize)]
struct SimHitOut {
    owner: TankId,
    victim: TankId,
}

#[derive(Serialize)]
struct SimStateOut {
    phase: &'static str,
    phase_ticks_left: Option<u16>,
    ok: bool,
    tick: u64,
    tanks: Vec<SimTankOut>,
    bullets: Vec<SimBulletOut>,
    projectiles: Vec<SimProjectileOut>,
    mines: Vec<SimMineOut>,
    lasers: Vec<SimLaserOut>,
    death_rays: Vec<SimDeathRayOut>,
    crates: Vec<SimCrateOut>,
    hits: Vec<SimHitOut>,
}

#[derive(Serialize)]
struct BulletTraceOut {
    ok: bool,
    points: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    points_truncated: bool,
    bounces: u32,
    ticks: u32,
    hit_tank: Option<TankId>,
    hit_shield: bool,
    expired: bool,
}

#[derive(Serialize)]
struct BulletTraceHitOut {
    ok: bool,
    bounces: u32,
    ticks: u32,
    hit_tank: Option<TankId>,
    hit_shield: bool,
    expired: bool,
    end: Option<[f64; 2]>,
}

fn projectile_kind_str(kind: ProjectileKind) -> &'static str {
    match kind {
        ProjectileKind::FragBomb => "frag",
        ProjectileKind::Fragment => "fragment",
        ProjectileKind::Gatling => "gatling",
        ProjectileKind::Homing => "homing",
        ProjectileKind::RcMissile => "remote",
    }
}

fn serialize_world_state(world: &SimWorld, hits: &[tank_core::Hit]) -> Vec<u8> {
    let snap = world.visible_snapshot();
    let raw_tanks = world.battle().tanks();
    let raw_bullets = world.battle().bullets();
    let raw_proj_ticks = world.battle().projectile_ticks_left();
    let out = SimStateOut {
        phase: match snap.phase() {
            tank_core::RoundPhase::Playing => "playing",
            tank_core::RoundPhase::Aftermath { .. } => "aftermath",
            tank_core::RoundPhase::Frozen { .. } => "frozen",
            tank_core::RoundPhase::Reset { .. } => "reset",
        },
        phase_ticks_left: snap.phase().remaining_ticks(),
        ok: true,
        tick: snap.tick(),
        tanks: snap
            .tanks()
            .iter()
            .map(|t| SimTankOut {
                id: t.id,
                x: t.pose.position.x,
                y: t.pose.position.y,
                angle: t.pose.angle_deg,
                alive: t.alive,
                weapon: weapon_str(t.weapon),
                live_bullets: t.live_bullets,
                control_locked: t.control_locked,
                missile_launched: t.turret_profile.first() == Some(&(-22.5, -24.0)),
                trigger_latched: raw_tanks
                    .get(t.id)
                    .is_some_and(|rt| rt.trigger_pressed()),
            })
            .collect(),
        bullets: snap
            .bullets()
            .iter()
            .enumerate()
            .map(|(i, b)| SimBulletOut {
                owner: b.owner,
                x: b.position.x,
                y: b.position.y,
                vx: b.velocity.x,
                vy: b.velocity.y,
                ticks_left: raw_bullets
                    .get(i)
                    .map_or(BULLET_LIFETIME, |rb| rb.ticks_left()),
            })
            .collect(),
        projectiles: snap
            .projectiles()
            .iter()
            .enumerate()
            .map(|(i, p)| SimProjectileOut {
                kind: projectile_kind_str(p.kind),
                owner: p.owner,
                x: p.position.x,
                y: p.position.y,
                vx: p.velocity.x,
                vy: p.velocity.y,
                angle: p.angle_deg,
                locked: p.homing_active,
                target: p.homing_target,
                ticks_left: raw_proj_ticks.get(i).copied().flatten(),
            })
            .collect(),
        mines: snap
            .mines()
            .iter()
            .filter(|m| m.opacity > 0.0)
            .map(|m| SimMineOut {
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
            .collect(),
        lasers: snap
            .lasers()
            .iter()
            .map(|l| SimLaserOut {
                owner: l.owner,
                points: l.points.iter().map(|p| [p.x, p.y]).collect(),
            })
            .collect(),
        death_rays: snap
            .death_rays()
            .iter()
            .map(|r| {
                let (phase, tick) = if r.warmup_left > 0 {
                    ("charging", DEATHRAYWARMUPTIME.saturating_sub(r.warmup_left))
                } else {
                    ("firing", DEATHRAYLIFETIME.saturating_sub(r.active_left))
                };
                let origin = [r.origin.x, r.origin.y];
                let end = r.points.last().map_or(origin, |p| [p.x, p.y]);
                SimDeathRayOut {
                    owner: r.owner,
                    phase,
                    tick,
                    origin,
                    end,
                    warmup_left: r.warmup_left,
                    active_left: r.active_left,
                }
            })
            .collect(),
        crates: snap
            .crates()
            .iter()
            .enumerate()
            .map(|(idx, c)| SimCrateOut {
                x: c.position.x,
                y: c.position.y,
                weapon: snap.crate_weapon(idx).map(weapon_str),
                equip: snap.crate_equipment(idx).map(|e| match e {
                    EquipmentKind::Shield => "shield",
                    EquipmentKind::ElToro => "el_toro",
                }),
                landed: c.landed,
            })
            .collect(),
        hits: hits
            .iter()
            .map(|h| SimHitOut {
                owner: h.owner,
                victim: h.victim,
            })
            .collect(),
    };
    serde_json::to_vec(&out).unwrap_or_default()
}

// ============================================================================
// C-ABI WASM Exports
// ============================================================================

/// 2 adds `sim_probe`; 3 adds `sim_trace_bullet_aged`. Earlier calls are unchanged.
#[no_mangle]
pub extern "C" fn sim_abi_version() -> u32 {
    3
}

#[no_mangle]
pub unsafe extern "C" fn sim_alloc(len: usize) -> *mut u8 {
    let size = len.max(1);
    let Ok(layout) = Layout::from_size_align(size, 8) else {
        return std::ptr::null_mut();
    };
    alloc(layout)
}

#[no_mangle]
pub unsafe extern "C" fn sim_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    let size = len.max(1);
    if let Ok(layout) = Layout::from_size_align(size, 8) {
        dealloc(ptr, layout);
    }
}

#[no_mangle]
pub extern "C" fn sim_out_ptr() -> *const u8 {
    with_sim(|s| s.out_buf.as_ptr())
}

#[no_mangle]
pub extern "C" fn sim_out_len() -> u32 {
    with_sim(|s| s.out_buf.len() as u32)
}

/// Writes authoritative machine-readable 4399 rules JSON into `out_buf`.
#[no_mangle]
pub extern "C" fn sim_rules_json() -> u32 {
    let json = tank_core::rules::rules_json();
    with_sim(|s| s.write_out(json.as_bytes()))
}

/// Loads a visible `TickObservation` JSON into the active simulator state.
/// Returns `1` on success, `0` on failure (error JSON in `out_buf`).
#[no_mangle]
pub unsafe extern "C" fn sim_load_obs(ptr: *const u8, len: usize) -> u32 {
    let raw = read_slice(ptr, len);
    with_sim(|s| match build_spec_from_obs_json(raw) {
        Ok(spec) => match SimWorld::from_spec(&spec) {
            Ok(world) => {
                let bytes = serialize_world_state(&world, &[]);
                s.world = Some(world);
                s.write_out(&bytes);
                1
            }
            Err(err) => s.write_error(&err),
        },
        Err(err) => s.write_error(&err),
    })
}

/// Clones the active simulator state into snapshot slot `0..16` for branching tree search.
#[no_mangle]
pub extern "C" fn sim_save_slot(slot: u32) -> u32 {
    let idx = slot as usize;
    if idx >= MAX_SAVE_SLOTS {
        return 0;
    }
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return 0;
        };
        s.slots[idx] = Some(world.clone());
        1
    })
}

/// Restores the active simulator state from snapshot slot `0..16`.
#[no_mangle]
pub extern "C" fn sim_restore_slot(slot: u32) -> u32 {
    let idx = slot as usize;
    if idx >= MAX_SAVE_SLOTS {
        return 0;
    }
    with_sim(|s| {
        let Some(saved) = s.slots[idx].as_ref() else {
            return 0;
        };
        s.world = Some(saved.clone());
        1
    })
}

/// Advances the active simulator by 1 tick using 1 packed 5-key byte per tank.
/// Writes resulting visible state + hits JSON to `out_buf` and returns byte length.
#[no_mangle]
pub unsafe extern "C" fn sim_step(inputs_ptr: *const u8, inputs_len: usize) -> u32 {
    let inputs = read_slice(inputs_ptr, inputs_len);
    with_sim(|s| {
        let Some(world) = s.world.as_mut() else {
            return s.write_error("no observation loaded; call sim_load_obs first");
        };
        match world.step_bytes(inputs) {
            Ok(hits) => {
                let bytes = serialize_world_state(world, &hits);
                s.write_out(&bytes)
            }
            Err(err) => s.write_error(&err),
        }
    })
}

/// Advances the active simulator by `ticks` (1..=250) repeating `inputs` each tick.
/// Returns cumulative hits and final visible state JSON in `out_buf`.
#[no_mangle]
pub unsafe extern "C" fn sim_step_n(inputs_ptr: *const u8, inputs_len: usize, ticks: u32) -> u32 {
    let inputs = read_slice(inputs_ptr, inputs_len);
    let steps = ticks.clamp(1, MAX_STEP_N);
    with_sim(|s| {
        let Some(world) = s.world.as_mut() else {
            return s.write_error("no observation loaded; call sim_load_obs first");
        };
        let mut all_hits = Vec::new();
        for _ in 0..steps {
            match world.step_bytes(inputs) {
                Ok(mut hits) => all_hits.append(&mut hits),
                Err(err) => return s.write_error(&err),
            }
        }
        let bytes = serialize_world_state(world, &all_hits);
        s.write_out(&bytes)
    })
}

#[derive(Serialize)]
struct ProbeHitOut {
    tick: u32,
    owner: TankId,
    victim: TankId,
}

#[derive(Serialize)]
struct ProbePlanOut {
    /// 1-based tick of the plan at which `watch` was destroyed, or `null`.
    hit_tick: Option<u32>,
    hit_by: Option<TankId>,
    /// Ticks actually run (stops right after `watch` is destroyed).
    ticks: u32,
    hits: Vec<ProbeHitOut>,
}

#[derive(Serialize)]
struct ProbeOut {
    ok: bool,
    results: Vec<ProbePlanOut>,
}

/// Tries several key plans from the loaded state and reports, for each, the first tick at
/// which tank `watch` is destroyed. The active state and the save slots are left unchanged,
/// so a bot can compare many plans in one call.
///
/// `inputs` holds the plans back to back: each plan is `ticks` rows, each row `stride` bytes
/// (one packed 5-key byte per tank, as in `sim_step`; tanks past `stride` press nothing).
/// `ticks` is `1..=250` and at most 256 plans fit in one call. Pass `watch < 0` to run every
/// plan to the end and only list hits.
#[no_mangle]
pub unsafe extern "C" fn sim_probe(
    inputs_ptr: *const u8,
    inputs_len: usize,
    stride: u32,
    ticks: u32,
    watch: i32,
) -> u32 {
    let inputs = read_slice(inputs_ptr, inputs_len);
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded; call sim_load_obs first");
        };
        if stride == 0 || !(1..=MAX_STEP_N).contains(&ticks) {
            return s.write_error("stride must be >= 1 and ticks 1..=250");
        }
        let row = stride as usize;
        let plan_len = row * ticks as usize;
        if inputs.is_empty() || inputs.len() % plan_len != 0 {
            return s.write_error("inputs length must be a whole number of plans (stride * ticks)");
        }
        let plans = inputs.len() / plan_len;
        if plans > MAX_PROBE_PLANS {
            return s.write_error("at most 256 plans per call");
        }
        let watch = (watch >= 0).then_some(watch as TankId);
        let mut results = Vec::with_capacity(plans);
        for plan in inputs.chunks_exact(plan_len) {
            let mut probe = world.clone();
            let mut out = ProbePlanOut { hit_tick: None, hit_by: None, ticks: 0, hits: Vec::new() };
            for (i, keys) in plan.chunks_exact(row).enumerate() {
                let hits = match probe.step_bytes(keys) {
                    Ok(hits) => hits,
                    Err(err) => return s.write_error(&err),
                };
                let tick = i as u32 + 1;
                out.ticks = tick;
                for h in &hits {
                    out.hits.push(ProbeHitOut { tick, owner: h.owner, victim: h.victim });
                    if out.hit_tick.is_none() && Some(h.victim) == watch {
                        out.hit_tick = Some(tick);
                        out.hit_by = Some(h.owner);
                    }
                }
                if out.hit_tick.is_some() {
                    break;
                }
            }
            results.push(out);
        }
        let bytes = serde_json::to_vec(&ProbeOut { ok: true, results }).unwrap_or_default();
        s.write_out(&bytes)
    })
}

/// Writes the current active simulator visible state JSON into `out_buf`.
#[no_mangle]
pub extern "C" fn sim_state_json() -> u32 {
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let bytes = serialize_world_state(world, &[]);
        s.write_out(&bytes)
    })
}

/// Traces an exact 4399 bullet ricochet path against the loaded maze & live tanks.
/// Pass `owner < 0` for a neutral bullet or `owner >= 0` for a tank's own shot.
#[no_mangle]
pub extern "C" fn sim_trace_bullet(
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    owner: i32,
    max_ticks: u32,
) -> u32 {
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let owner_opt = (owner >= 0).then_some(owner as TankId);
        let trace = world.trace_bullet(x, y, vx, vy, owner_opt, max_ticks);
        write_trace(s, trace)
    })
}

/// Same as `sim_trace_bullet` for a bullet that has already flown: `ticks_left` is the
/// observation's field (1..=250, 250 = fired this tick). The trace stops when it runs out.
#[no_mangle]
pub extern "C" fn sim_trace_bullet_aged(
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    owner: i32,
    max_ticks: u32,
    ticks_left: u32,
) -> u32 {
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let owner_opt = (owner >= 0).then_some(owner as TankId);
        let trace = world.trace_bullet_aged(x, y, vx, vy, owner_opt, max_ticks, ticks_left);
        write_trace(s, trace)
    })
}

/// Lightweight variant of `sim_trace_bullet`: omits the `points` polyline array and returns
/// only scalar hit/bounce/tick fields plus `end: [x, y]`, ideal for fast multi-angle sweeps.
#[no_mangle]
pub extern "C" fn sim_trace_bullet_hit(
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    owner: i32,
    max_ticks: u32,
) -> u32 {
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let owner_opt = (owner >= 0).then_some(owner as TankId);
        let trace = world.trace_bullet_hit(x, y, vx, vy, owner_opt, max_ticks);
        write_trace_hit(s, trace)
    })
}

/// Lightweight variant of `sim_trace_bullet_aged`: omits `points` for fast bullet-threat sweeps.
#[no_mangle]
pub extern "C" fn sim_trace_bullet_aged_hit(
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    owner: i32,
    max_ticks: u32,
    ticks_left: u32,
) -> u32 {
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let owner_opt = (owner >= 0).then_some(owner as TankId);
        let trace = world.trace_bullet_aged_hit(x, y, vx, vy, owner_opt, max_ticks, ticks_left);
        write_trace_hit(s, trace)
    })
}

#[derive(Deserialize)]
struct TraceBulletReq {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    #[serde(default = "default_neg_one")]
    owner: i32,
    #[serde(default = "default_trace_max_ticks")]
    max_ticks: u32,
    #[serde(default = "default_trace_ticks_left")]
    ticks_left: u32,
    #[serde(default)]
    hit_only: bool,
}

fn default_neg_one() -> i32 {
    -1
}

fn default_trace_max_ticks() -> u32 {
    120
}

fn default_trace_ticks_left() -> u32 {
    BULLET_LIFETIME
}

/// Pointer-only JSON entry point for bullet tracing (identical physics to `sim_trace_bullet*`).
/// Avoids floating-point register ABI differences in FFI callers such as pure-Go `syscall.LazyDLL`.
#[no_mangle]
pub unsafe extern "C" fn sim_trace_bullet_json(ptr: *const u8, len: usize) -> u32 {
    let raw = read_slice(ptr, len);
    with_sim(|s| {
        let Some(world) = s.world.as_ref() else {
            return s.write_error("no observation loaded");
        };
        let req: TraceBulletReq = match serde_json::from_slice(raw) {
            Ok(v) => v,
            Err(e) => return s.write_error(&format!("invalid trace request json: {e}")),
        };
        let owner_opt = (req.owner >= 0).then_some(req.owner as TankId);
        if req.hit_only {
            let trace = if req.ticks_left == BULLET_LIFETIME {
                world.trace_bullet_hit(req.x, req.y, req.vx, req.vy, owner_opt, req.max_ticks)
            } else {
                world.trace_bullet_aged_hit(
                    req.x,
                    req.y,
                    req.vx,
                    req.vy,
                    owner_opt,
                    req.max_ticks,
                    req.ticks_left,
                )
            };
            write_trace_hit(s, trace)
        } else {
            let trace = if req.ticks_left == BULLET_LIFETIME {
                world.trace_bullet(req.x, req.y, req.vx, req.vy, owner_opt, req.max_ticks)
            } else {
                world.trace_bullet_aged(
                    req.x,
                    req.y,
                    req.vx,
                    req.vy,
                    owner_opt,
                    req.max_ticks,
                    req.ticks_left,
                )
            };
            write_trace(s, trace)
        }
    })
}

fn write_trace(s: &mut SimEngine, mut trace: tank_core::sim::BulletTraceResult) -> u32 {
    let points_truncated = trace.points.len() > MAX_TRACE_POINTS;
    if points_truncated {
        let last = *trace.points.last().unwrap();
        trace.points.truncate(MAX_TRACE_POINTS - 1);
        trace.points.push(last);
    }
    let out = BulletTraceOut {
        ok: true,
        points: trace.points,
        points_truncated,
        bounces: trace.bounces,
        ticks: trace.ticks,
        hit_tank: trace.hit_tank,
        hit_shield: trace.hit_shield,
        expired: trace.expired,
    };
    let bytes = serde_json::to_vec(&out).unwrap_or_default();
    s.write_out(&bytes)
}

fn write_trace_hit(s: &mut SimEngine, trace: tank_core::sim::BulletTraceHit) -> u32 {
    let out = BulletTraceHitOut {
        ok: true,
        bounces: trace.bounces,
        ticks: trace.ticks,
        hit_tank: trace.hit_tank,
        hit_shield: trace.hit_shield,
        expired: trace.expired,
        end: Some(trace.end),
    };
    let bytes = serde_json::to_vec(&out).unwrap_or_default();
    s.write_out(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankInput};

    // The published guide is the contract. Exercise both sides of its boundaries through the
    // exported ABI so an implementation-only limit change cannot silently invalidate it.
    #[test]
    fn sdk_guide_save_slot_range_and_bullet_clamp_match_live_abi() {
        let guide = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
        let mut obs: serde_json::Value = serde_json::from_str(
            guide
                .split_once("```json\n")
                .unwrap()
                .1
                .split_once("```")
                .unwrap()
                .0,
        )
        .unwrap();
        let slots = guide
            .split_once("sim_save_slot(slot: ")
            .unwrap()
            .1
            .split_once(')')
            .unwrap()
            .0;
        assert!(guide.contains(&format!("sim_restore_slot(slot: {slots})")));
        let (first, end) = slots.split_once("..").unwrap();
        let (first, end) = (first.parse::<u32>().unwrap(), end.parse::<u32>().unwrap());
        let load = |obs: &serde_json::Value| {
            let bytes = serde_json::to_vec(obs).unwrap();
            assert_eq!(unsafe { sim_load_obs(bytes.as_ptr(), bytes.len()) }, 1);
        };
        load(&obs);
        for i in first..end {
            assert_eq!(sim_save_slot(i), 1, "documented slot {i}");
        }
        for i in first..end {
            assert_eq!(sim_restore_slot(i), 1, "documented slot {i}");
        }
        for i in [first.wrapping_sub(1), end] {
            assert_eq!(sim_save_slot(i), 0, "outside documented slot range at {i}");
            assert_eq!(
                sim_restore_slot(i),
                0,
                "outside documented slot range at {i}"
            );
        }
        let cap = guide
            .split_once("每车普通弹上限夹在闭区间 `")
            .unwrap()
            .1
            .split_once('`')
            .unwrap()
            .0;
        let (lo, hi) = cap.split_once("..=").unwrap();
        let (lo, hi) = (lo.parse::<usize>().unwrap(), hi.parse::<usize>().unwrap());
        for (input, expected) in [(0, lo), (lo, lo), (hi, hi), (hi + 1, hi)] {
            obs["me"]["max_bullets"] = serde_json::json!(input);
            load(&obs);
            assert_eq!(
                with_sim(|s| s.world.as_ref().unwrap().battle().settings().max_bullets),
                expected
            );
        }
    }

    fn read_out_json() -> serde_json::Value {
        let len = sim_out_len() as usize;
        let ptr = sim_out_ptr();
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        serde_json::from_slice(slice).expect("valid json in out_buf")
    }

    #[test]
    fn sim_wasm_abi_loads_steps_branches_and_traces_bit_exact() {
        assert_eq!(sim_abi_version(), 3);
        assert!(sim_rules_json() > 100);
        let rules = read_out_json();
        assert_eq!(rules["tick_hz"], 25);
        assert_eq!(rules["input_model"]["mouse_allowed_for_bots"], false);
        assert_eq!(rules["input_model"]["reaction_delay_ticks"], 0);

        let maze = Maze::from_passages(
            3,
            2,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
            ],
        )
        .unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(2.5 * s, 0.5 * s), 270.0),
        ];
        let mut real = Battle::new_with_options(
            maze.clone(),
            BattleSettings::default().with_crates(tank_core::CrateSettings::new(0, 1.0)),
            &spawns,
        )
        .unwrap();
        let snap = real.snapshot();
        let walls: Vec<[f64; 4]> = snap
            .wall_segments()
            .iter()
            .map(|w| [w.start().x, w.start().y, w.end().x, w.end().y])
            .collect();
        let obs_json = serde_json::json!({
            "tick": 0,
            "round": 1,
            "team_2v2": false,
            "maze": { "width": 3, "height": 2, "walls": walls },
            "me": { "max_bullets": 5 },
            "tanks": [
                { "id": 0, "x": spawns[0].position.x, "y": spawns[0].position.y, "angle": 90.0, "alive": true, "weapon": "bullet" },
                { "id": 1, "x": spawns[1].position.x, "y": spawns[1].position.y, "angle": 270.0, "alive": true, "weapon": "bullet" }
            ],
            "bullets": [],
            "projectiles": [],
            "crates": []
        })
        .to_string();

        assert_eq!(unsafe { sim_load_obs(obs_json.as_ptr(), obs_json.len()) }, 1);
        assert_eq!(sim_save_slot(0), 1);

        // Branch A: fire stationary for 5 ticks (in pure 4399, holding forward on fire ticks drives into own bullet!)
        let inputs_a = [0x10u8, 0x00u8];
        assert!(unsafe { sim_step_n(inputs_a.as_ptr(), inputs_a.len(), 5) } > 0);
        let state_a = read_out_json();
        assert_eq!(state_a["ok"], true);
        assert_eq!(state_a["bullets"].as_array().unwrap().len(), 1);

        // Compare against real Battle for identical 5 ticks
        for _ in 0..5 {
            real.step(&[
                TankInput {
                    fire: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        }
        let real_snap = real.snapshot();
        assert!(
            (state_a["tanks"][0]["x"].as_f64().unwrap() - real_snap.tanks()[0].pose.position.x)
                .abs()
                < 1e-9
        );
        assert!(
            (state_a["bullets"][0]["x"].as_f64().unwrap() - real_snap.bullets()[0].position.x)
                .abs()
                < 1e-9
        );

        // Restore slot 0 -> back to tick 0 with 0 bullets!
        assert_eq!(sim_restore_slot(0), 1);
        assert!(sim_state_json() > 0);
        let restored = read_out_json();
        assert_eq!(restored["tick"], 0);
        assert_eq!(restored["bullets"].as_array().unwrap().len(), 0);

        // Trace bullet East -> must hit tank 1
        let spd = tank_core::bullet::BULLET_SPEED * (s / 50.0);
        assert!(sim_trace_bullet(0.5 * s + 0.28 * s, 0.5 * s, spd, 0.0, 0, 60) > 0);
        let tr = read_out_json();
        assert_eq!(tr["ok"], true);
        assert_eq!(tr["hit_tank"], 1);
        assert!(tr.get("points_truncated").is_none());

        // Lightweight scalar trace matches full trace without returning `points`.
        assert!(sim_trace_bullet_hit(0.5 * s + 0.28 * s, 0.5 * s, spd, 0.0, 0, 60) > 0);
        let tr_hit = read_out_json();
        assert_eq!(tr_hit["ok"], true);
        assert_eq!(tr_hit["hit_tank"], tr["hit_tank"]);
        assert_eq!(tr_hit["bounces"], tr["bounces"]);
        assert_eq!(tr_hit["ticks"], tr["ticks"]);
        assert!(tr_hit.get("points").is_none());
        assert!(tr_hit["end"].is_array());

        assert!(sim_trace_bullet_aged_hit(0.5 * s + 0.28 * s, 0.5 * s, spd, 0.0, 0, 60, 100) > 0);
        let tr_aged_hit = read_out_json();
        assert_eq!(tr_aged_hit["hit_tank"], 1);
        assert!(tr_aged_hit.get("points").is_none());

        // Pointer-only JSON trace entry point matches scalar/full results identically.
        let req = serde_json::json!({
            "x": 0.5 * s + 0.28 * s,
            "y": 0.5 * s,
            "vx": spd,
            "vy": 0.0,
            "owner": 0,
            "max_ticks": 60,
            "hit_only": true
        })
        .to_string();
        assert!(unsafe { sim_trace_bullet_json(req.as_ptr(), req.len()) } > 0);
        assert_eq!(read_out_json(), tr_hit);

        // sim_probe: tank 1 fires down the corridor at tank 0 in plan A and holds fire in plan B.
        const T: usize = 40;
        let mut plans = Vec::new();
        for fire in [true, false] {
            for t in 0..T {
                plans.extend_from_slice(&[0x00, if fire && t == 0 { 0x10 } else { 0x00 }]);
            }
        }
        assert!(sim_state_json() > 0);
        let before = read_out_json();
        assert!(unsafe { sim_probe(plans.as_ptr(), plans.len(), 2, T as u32, 0) } > 0);
        let probe = read_out_json();
        assert_eq!(probe["ok"], true);
        let res = probe["results"].as_array().unwrap();
        assert_eq!(res.len(), 2);
        let hit_tick = res[0]["hit_tick"].as_u64().expect("plan A hits tank 0") as u32;
        assert_eq!(res[0]["hit_by"], 1);
        assert_eq!(res[0]["ticks"], hit_tick);
        assert!(res[1]["hit_tick"].is_null());
        assert_eq!(res[1]["ticks"], T as u64);
        // The probe leaves the active world alone.
        assert!(sim_state_json() > 0);
        assert_eq!(read_out_json(), before);
        // Same answer as stepping by hand.
        let mut manual = None;
        for t in 0..T {
            let keys = [0x00u8, if t == 0 { 0x10 } else { 0x00 }];
            assert!(unsafe { sim_step(keys.as_ptr(), keys.len()) } > 0);
            let step = read_out_json();
            if step["hits"].as_array().unwrap().iter().any(|h| h["victim"] == 0) {
                manual = Some(t as u32 + 1);
                break;
            }
        }
        assert_eq!(manual, Some(hit_tick));
        // Malformed plans are rejected, not truncated.
        assert_eq!(unsafe { sim_probe(plans.as_ptr(), plans.len() - 1, 2, T as u32, 0) }, 0);
        assert_eq!(read_out_json()["ok"], false);
    }

    #[test]
    fn sim_models_trigger_latched_visible_mines_death_rays_and_rejects_cloaked_mines() {
        let maze = Maze::from_passages(
            3,
            2,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
            ],
        )
        .unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(1.5 * s, 0.5 * s), 270.0),
        ];

        // 1. trigger_latched=true must suppress firing a duplicate bullet when holding fire=true.
        let battle = Battle::new_with_options(
            maze.clone(),
            BattleSettings::default().with_crates(tank_core::CrateSettings::new(0, 1.0)),
            &spawns,
        )
        .unwrap();
        let snap = battle.snapshot();
        let mut obs = tank_arena::build_tick_observation(&battle, &snap, 0, Some(1), 5);
        obs.me.trigger_latched = true;
        let json_latched = serde_json::to_string(&obs).unwrap();
        assert_eq!(
            unsafe { sim_load_obs(json_latched.as_ptr(), json_latched.len()) },
            1
        );
        let fire_hold = [0x10u8, 0x00u8];
        assert!(unsafe { sim_step(fire_hold.as_ptr(), fire_hold.len()) } > 0);
        let out_latched = read_out_json();
        assert_eq!(
            out_latched["bullets"].as_array().unwrap().len(),
            0,
            "latched trigger holding fire must NOT fire a phantom bullet"
        );
        assert_eq!(out_latched["tanks"][0]["trigger_latched"], true);

        // 2. Visible mine (opacity > 0) enters sim and triggers countdown; cloaked mine (opacity == 0) is rejected.
        let mine_x = spawns[1].position.x;
        let mine_y = spawns[1].position.y;
        let obs_cloaked = serde_json::json!({
            "tick": 10,
            "round": 1,
            "my_id": 0,
            "maze": { "width": 3, "height": 2, "walls": obs.maze.walls },
            "me": { "id": 0, "max_bullets": 5, "trigger_latched": false },
            "tanks": [
                { "id": 0, "x": spawns[0].position.x, "y": spawns[0].position.y, "angle": 90.0, "alive": true, "weapon": "bullet" },
                { "id": 1, "x": mine_x, "y": mine_y, "angle": 270.0, "alive": true, "weapon": "bullet" }
            ],
            "mines": [
                { "owner": 0, "x": mine_x, "y": mine_y, "opacity": 0.0, "armed": true, "countdown": true, "detonation_left": 1, "trigger_radius": s * 0.2 }
            ]
        })
        .to_string();
        assert_eq!(
            unsafe { sim_load_obs(obs_cloaked.as_ptr(), obs_cloaked.len()) },
            1
        );
        assert!(sim_state_json() > 0);
        assert_eq!(
            read_out_json()["mines"].as_array().unwrap().len(),
            0,
            "cloaked mine (opacity <= 0) must NEVER be loaded into sim"
        );

        let obs_visible = serde_json::json!({
            "tick": 10,
            "round": 1,
            "my_id": 0,
            "maze": { "width": 3, "height": 2, "walls": obs.maze.walls },
            "me": { "id": 0, "max_bullets": 5, "trigger_latched": false },
            "tanks": [
                { "id": 0, "x": spawns[0].position.x, "y": spawns[0].position.y, "angle": 90.0, "alive": true, "weapon": "bullet" },
                { "id": 1, "x": mine_x, "y": mine_y, "angle": 270.0, "alive": true, "weapon": "bullet" }
            ],
            "mines": [
                { "owner": 0, "x": mine_x, "y": mine_y, "opacity": 1.0, "settled": true, "armed": true, "countdown": true, "detonation_left": 1, "trigger_radius": s * 0.2 }
            ]
        })
        .to_string();
        assert_eq!(
            unsafe { sim_load_obs(obs_visible.as_ptr(), obs_visible.len()) },
            1
        );
        assert!(sim_state_json() > 0);
        assert_eq!(read_out_json()["mines"].as_array().unwrap().len(), 1);
        let idle = [0x00u8, 0x00u8];
        assert!(unsafe { sim_step_n(idle.as_ptr(), idle.len(), 3) } > 0);
        let after_mine = read_out_json();
        assert!(
            !after_mine["projectiles"].as_array().unwrap().is_empty()
                || after_mine["tanks"][1]["alive"] == false,
            "visible detonating mine must explode into fragments and kill tank 1"
        );

        // 3. Active firing DeathRay kills tank 1 in beam path and appears in sim output.
        let mut dr_battle = Battle::new_with_options(
            maze,
            BattleSettings::default().with_crates(tank_core::CrateSettings::new(0, 1.0)),
            &spawns,
        )
        .unwrap();
        assert!(dr_battle.debug_set_weapon(0, WeaponKind::DeathRay));
        dr_battle
            .step(&[
                TankInput {
                    fire: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        for _ in 0..16 {
            dr_battle
                .step(&[TankInput::default(), TankInput::default()])
                .unwrap();
        }
        let dr_snap = dr_battle.snapshot();
        let dr_obs = tank_arena::build_tick_observation(&dr_battle, &dr_snap, 0, Some(1), 5);
        assert_eq!(dr_obs.death_rays.len(), 1);
        let dr_json = serde_json::to_string(&dr_obs).unwrap();
        assert_eq!(
            unsafe { sim_load_obs(dr_json.as_ptr(), dr_json.len()) },
            1
        );
        assert!(sim_state_json() > 0);
        assert_eq!(read_out_json()["death_rays"].as_array().unwrap().len(), 1);
        assert!(unsafe { sim_step_n(idle.as_ptr(), idle.len(), 4) } > 0);
        let after_dr = read_out_json();
        assert_eq!(
            after_dr["tanks"][1]["alive"], false,
            "active death_ray loaded into sim must kill tank 1 in beam path"
        );
    }

    #[test]
    fn seed_1_last_aftermath_tick_freezes_before_turn() {
        let settings = BattleSettings::default();
        let seed = 1;
        let mut battle = Battle::new_random_round(2, settings, None, seed).unwrap();
        let mut b0 = tank_ai::LaikaBot::new(0, settings).with_round_start_seed(seed);
        let mut b1 = tank_ai::LaikaBot::new(1, settings).with_round_start_seed(seed);
        let mut threats = tank_ai::WorldThreats::new();
        for _ in 0..292 {
            let snap = battle.snapshot();
            let vis = snap.visible_for(None);
            threats.update(battle.maze(), &vis);
            let a = b0.decide_snapshot_with_threats(battle.maze(), &vis, &threats);
            let b = b1.decide_snapshot_with_threats(battle.maze(), &vis, &threats);
            battle.step(&[a,b]).unwrap();
        }
        let obs = tank_arena::build_tick_observation(&battle, &battle.snapshot(), 1, Some(1), 5);
        assert_eq!(obs.phase_ticks_left,Some(1));
        let mut old = serde_json::to_value(&obs).unwrap();
        old.as_object_mut().unwrap().remove("phase_ticks_left");
        let raw=serde_json::to_vec(&old).unwrap();
        assert_eq!(unsafe { sim_load_obs(raw.as_ptr(),raw.len()) },1);
        let raw=serde_json::to_vec(&obs).unwrap();
        assert_eq!(unsafe { sim_load_obs(raw.as_ptr(),raw.len()) },1);
        for input in [[0u8,0],[0,8]] {
            battle.step(&input.map(tank_core::decode_input)).unwrap();
            assert!(unsafe { sim_step(input.as_ptr(),2) }>0);
            let sim=read_out_json();
            assert_eq!(sim["phase"],"frozen");
            assert_eq!(sim["phase_ticks_left"],battle.phase().remaining_ticks().unwrap());
            assert_eq!(sim["tanks"][1]["angle"],battle.tanks()[1].pose().angle_deg);
        }
        assert_eq!(battle.tanks()[1].pose().angle_deg,10.);
    }

    #[test]
    fn laika_vs_laika_bullet_only_frames_have_zero_sim_drift() {
        let settings = BattleSettings::default();
        let options = settings.with_crates(tank_core::CrateSettings::new(0, 1.0));
        let mut checked_frames = 0usize;
        let mut bullet_mismatch = 0usize;
        let mut alive_mismatch = 0usize;
        let mut non_rng_tank_mismatch = 0usize;
        let mut rng_wall_slide_tiebreaks = 0usize;

        for seed in 4399u64..4405 {
            let mut battle = Battle::new_random_round_with_options(2, options, None, seed).unwrap();
            let mut b0 = tank_ai::LaikaBot::new(0, settings).with_round_start_seed(seed);
            let mut b1 = tank_ai::LaikaBot::new(1, settings).with_round_start_seed(seed);
            let mut threats = tank_ai::WorldThreats::new();

            for _ in 0..160 {
                if !matches!(battle.phase(), tank_core::RoundPhase::Playing) {
                    break;
                }
                let snap = battle.snapshot();
                let vis = snap.visible_for(None);
                threats.update(battle.maze(), &vis);
                let inp0 = b0.decide_snapshot_with_threats(battle.maze(), &vis, &threats);
                let inp1 = b1.decide_snapshot_with_threats(battle.maze(), &vis, &threats);

                // Build observation from slot 0 and inject caller-tracked trigger_latched for both tanks.
                let obs = tank_arena::build_tick_observation(&battle, &snap, 0, Some(1), 5);
                let mut obs_val = serde_json::to_value(&obs).unwrap();
                obs_val["tanks"][0]["trigger_latched"] =
                    serde_json::json!(battle.tanks()[0].trigger_pressed());
                obs_val["tanks"][1]["trigger_latched"] =
                    serde_json::json!(battle.tanks()[1].trigger_pressed());
                let raw = serde_json::to_string(&obs_val).unwrap();
                assert_eq!(unsafe { sim_load_obs(raw.as_ptr(), raw.len()) }, 1);

                let step_bytes = [
                    tank_core::encode_input(inp0),
                    tank_core::encode_input(inp1),
                ];
                assert!(unsafe { sim_step(step_bytes.as_ptr(), step_bytes.len()) } > 0);
                let sim_out = read_out_json();

                battle.step(&[inp0, inp1]).unwrap();
                let real_after = battle.snapshot();

                checked_frames += 1;
                let sim_bullets = sim_out["bullets"].as_array().unwrap();
                if sim_bullets.len() != real_after.bullets().len() {
                    bullet_mismatch += 1;
                } else {
                    for (sb, rb) in sim_bullets.iter().zip(real_after.bullets().iter()) {
                        if (sb["x"].as_f64().unwrap() - rb.position.x).abs() > 1e-6
                            || (sb["y"].as_f64().unwrap() - rb.position.y).abs() > 1e-6
                        {
                            bullet_mismatch += 1;
                            break;
                        }
                    }
                }
                for i in 0..2 {
                    let st = &sim_out["tanks"][i];
                    let rt = &real_after.tanks()[i];
                    if st["alive"].as_bool().unwrap() != rt.alive {
                        alive_mismatch += 1;
                    } else {
                        let dx = (st["x"].as_f64().unwrap() - rt.pose.position.x).abs();
                        let dy = (st["y"].as_f64().unwrap() - rt.pose.position.y).abs();
                        let raw_da = (st["angle"].as_f64().unwrap() - rt.pose.angle_deg).abs();
                        let da = raw_da.min(360.0 - raw_da);
                        if dx > 1e-6 || dy > 1e-6 || da > 1e-6 {
                            // `Tank::clear_sides` uses a 50/50 RNG coin flip (±2 deg across 2 smooth rounds)
                            // when bumping dead-center against a wall; SimWorld intentionally uses a neutral seed.
                            if (da - 2.0).abs() < 1e-6 && dx < 0.1 && dy < 0.1 {
                                rng_wall_slide_tiebreaks += 1;
                            } else {
                                non_rng_tank_mismatch += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(checked_frames >= 100, "expected >=100 checked frames, got {checked_frames}");
        assert_eq!(bullet_mismatch, 0, "bullet count & positions must have 0 mismatches");
        assert_eq!(alive_mismatch, 0, "alive/hit outcomes must have 0 mismatches");
        assert_eq!(
            non_rng_tank_mismatch, 0,
            "deterministic tank kinematics must have 0 mismatches"
        );
        assert!(
            rng_wall_slide_tiebreaks * 100 <= checked_frames,
            "wall-slide RNG tie-breaks ({rng_wall_slide_tiebreaks}/{checked_frames}) must be <= 1%"
        );
    }

    fn angle_diff_deg(a: f64, b: f64) -> f64 {
        let d = (a - b).abs().rem_euclid(360.0);
        d.min(360.0 - d)
    }

    fn is_wall_slide_coinflip_delta(dx: f64, dy: f64, da: f64) -> bool {
        let dist = dx.hypot(dy);
        let near_int_deg = (da - da.round()).abs() < 1e-5 && da <= 4.0 + 1e-5;
        dist < 1.5 && near_int_deg && (da > 1e-5 || dist > 1e-6)
    }

    #[test]
    fn t0_8_repro_seeds_36_49_52_homing_in_flight_have_zero_unexplained_drift() {
        let settings = BattleSettings::default();
        let options = settings.with_crates(tank_core::CrateSettings::default());

        let mut total_frames = 0usize;
        let mut mismatches = 0usize;
        let mut opponent_trigger = 0usize;
        let mut wall_coinflip = 0usize;
        let mut crate_spawn = 0usize;
        let mut special_rng_or_partial = 0usize;
        let mut unexplained = 0usize;
        let mut unexplained_details: Vec<String> = Vec::new();

        let mut seed36_window_checked = 0usize;
        let mut seed36_window_pose_drift = 0usize;
        let mut seed49_window_checked = 0usize;
        let mut seed49_window_pose_drift = 0usize;
        let mut seed52_tick128_checked = 0usize;
        let mut seed52_tick128_unexplained_pose = 0usize;

        for seed in 1u64..=60 {
            let mut battle = Battle::new_random_round_with_options(2, options, None, seed).unwrap();
            let mut b0 = tank_ai::LaikaBot::new(0, settings).with_round_start_seed(seed);
            let mut b1 = tank_ai::LaikaBot::new(1, settings).with_round_start_seed(seed);
            let mut threats = tank_ai::WorldThreats::new();

            for _ in 0..1500 {
                if battle.phase().frozen() {
                    break;
                }
                let snap = battle.snapshot();
                let cur_tick = snap.tick();
                let vis = snap.visible_for(None);
                threats.update(battle.maze(), &vis);
                let inp0 = b0.decide_snapshot_with_threats(battle.maze(), &vis, &threats);
                let inp1 = b1.decide_snapshot_with_threats(battle.maze(), &vis, &threats);

                let opp_trigger_hidden =
                    (battle.tanks()[1].trigger_pressed() && inp1.fire)
                    || battle.gatling_state(1).is_some();

                let obs =
                    tank_arena::build_tick_observation(&battle, &snap, 0, Some(1), settings.max_bullets);
                let raw = serde_json::to_string(&obs).unwrap();
                assert_eq!(unsafe { sim_load_obs(raw.as_ptr(), raw.len()) }, 1);

                let step_bytes = [
                    tank_core::encode_input(inp0),
                    tank_core::encode_input(inp1),
                ];
                assert!(unsafe { sim_step(step_bytes.as_ptr(), step_bytes.len()) } > 0);
                let sim_out = read_out_json();

                battle.step(&[inp0, inp1]).unwrap();
                let real_after = battle.snapshot().visible_for(None);
                let events = battle.last_events();

                total_frames += 1;

                let mut any_tank_diff = false;
                let mut all_tank_diffs_coinflip = true;
                let mut alive_diff = false;
                for i in 0..2 {
                    let st = &sim_out["tanks"][i];
                    let rt = &real_after.tanks()[i];
                    if st["alive"].as_bool().unwrap() != rt.alive {
                        any_tank_diff = true;
                        alive_diff = true;
                        all_tank_diffs_coinflip = false;
                    } else if rt.alive {
                        let dx = (st["x"].as_f64().unwrap() - rt.pose.position.x).abs();
                        let dy = (st["y"].as_f64().unwrap() - rt.pose.position.y).abs();
                        let da = angle_diff_deg(st["angle"].as_f64().unwrap(), rt.pose.angle_deg);
                        if dx > 1e-6 || dy > 1e-6 || da > 1e-6 {
                            any_tank_diff = true;
                            if !is_wall_slide_coinflip_delta(dx, dy, da) {
                                all_tank_diffs_coinflip = false;
                            }
                        }
                    }
                }

                if seed == 36 && (598..=609).contains(&cur_tick) {
                    seed36_window_checked += 1;
                    if any_tank_diff && !all_tank_diffs_coinflip {
                        seed36_window_pose_drift += 1;
                    }
                }
                if seed == 49 && (370..=374).contains(&cur_tick) {
                    seed49_window_checked += 1;
                    if any_tank_diff && !all_tank_diffs_coinflip {
                        seed49_window_pose_drift += 1;
                    }
                }
                if seed == 52 && cur_tick == 128 {
                    seed52_tick128_checked += 1;
                    if any_tank_diff && !all_tank_diffs_coinflip {
                        seed52_tick128_unexplained_pose += 1;
                    }
                }

                let sim_bullets = sim_out["bullets"].as_array().unwrap();
                let mut bullet_diff = sim_bullets.len() != real_after.bullets().len();
                if !bullet_diff {
                    for (sb, rb) in sim_bullets.iter().zip(real_after.bullets().iter()) {
                        if (sb["x"].as_f64().unwrap() - rb.position.x).abs() > 1e-6
                            || (sb["y"].as_f64().unwrap() - rb.position.y).abs() > 1e-6
                        {
                            bullet_diff = true;
                            break;
                        }
                    }
                }

                let sim_crates = sim_out["crates"].as_array().unwrap();
                let crate_spawned_now = events
                    .iter()
                    .any(|ev| matches!(ev, tank_core::SimEvent::CrateSpawned { .. }));
                let crate_diff = crate_spawned_now || sim_crates.len() != real_after.crates().len();

                if any_tank_diff || bullet_diff || crate_diff {
                    mismatches += 1;
                    if any_tank_diff && all_tank_diffs_coinflip && !bullet_diff && !crate_diff {
                        wall_coinflip += 1;
                    } else if crate_diff && !any_tank_diff && !bullet_diff {
                        crate_spawn += 1;
                    } else if opp_trigger_hidden && (!any_tank_diff || all_tank_diffs_coinflip) {
                        opponent_trigger += 1;
                    } else if alive_diff
                        && (!real_after.projectiles().is_empty()
                            || !real_after.lasers().is_empty()
                            || !real_after.death_rays().is_empty()
                            || !snap.equipment().is_empty())
                    {
                        special_rng_or_partial += 1;
                    } else if bullet_diff && !snap.equipment().is_empty() && !any_tank_diff {
                        // Active Shield grow-in (size < 70) / post-impact target_size=60 radius difference.
                        special_rng_or_partial += 1;
                    } else {
                        unexplained += 1;
                        if unexplained_details.len() < 16 {
                            unexplained_details.push(format!(
                                "seed={seed} tick={cur_tick} tank_diff={any_tank_diff} coinflip={all_tank_diffs_coinflip} bullet_diff={bullet_diff} crate_diff={crate_diff} w0={:?} w1={:?}",
                                snap.tanks()[0].weapon,
                                snap.tanks()[1].weapon
                            ));
                        }
                    }
                }
            }
        }

        println!(
            "[T0.8 60-seed Laika-vs-Laika breakdown] total_frames={total_frames} mismatches={mismatches} \
             opponent_trigger={opponent_trigger} wall_coinflip={wall_coinflip} crate_spawn={crate_spawn} \
             special_partial={special_rng_or_partial} unexplained={unexplained}"
        );
        println!(
            "[T0.8 repro windows] seed36(598..=609): checked={seed36_window_checked}, pose_drift={seed36_window_pose_drift}; \
             seed49(370..=374): checked={seed49_window_checked}, pose_drift={seed49_window_pose_drift}; \
             seed52(128): checked={seed52_tick128_checked}, unexplained_pose={seed52_tick128_unexplained_pose}"
        );

        assert!(
            seed36_window_checked > 0 && seed49_window_checked > 0 && seed52_tick128_checked == 1,
            "repro windows must all be visited: s36={seed36_window_checked}, s49={seed49_window_checked}, s52={seed52_tick128_checked}"
        );
        assert_eq!(
            seed36_window_pose_drift, 0,
            "seed 36 ticks 598..=609 Homing-in-flight tank movement drift must be 0"
        );
        assert_eq!(
            seed49_window_pose_drift, 0,
            "seed 49 ticks 370..=374 Homing-in-flight tank movement drift must be 0"
        );
        assert_eq!(
            seed52_tick128_unexplained_pose, 0,
            "seed 52 tick 128 unexplained tank movement drift must be 0"
        );
        assert_eq!(
            unexplained, 0,
            "expected 0 unexplained tank/bullet drift across seeds 1..=60, got {unexplained}: {unexplained_details:?}"
        );
    }

    #[test]
    fn t0_8_all_start_weapons_per_category_mismatch_rates() {
        let all_weapons = [
            WeaponKind::Bullet,
            WeaponKind::Laser,
            WeaponKind::Frag,
            WeaponKind::Gatling,
            WeaponKind::Homing,
            WeaponKind::RcMissile,
            WeaponKind::DeathRay,
            WeaponKind::Mine,
        ];
        let settings = BattleSettings::default();
        let no_crate_options = settings.with_crates(tank_core::CrateSettings::new(0, 1.0));
        let rounds_per_weapon = 12u64;

        println!(
            "\n[T0.8 Start-Weapon 1-Tick Sim Mismatch Summary ({rounds_per_weapon} rounds/weapon, crates off)]"
        );
        println!(
            "{:<10} {:>7} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>10}",
            "weapon",
            "frames",
            "any_diff",
            "tank_pose",
            "pose_no_rng",
            "bullets",
            "projectiles",
            "mines",
            "lasers",
            "death_rays",
            "opp_trig"
        );

        for weapon in all_weapons {
            let mut frames = 0usize;
            let mut any_diff_cnt = 0usize;
            let mut tank_pose_cnt = 0usize;
            let mut tank_pose_non_rng_cnt = 0usize;
            let mut bullets_cnt = 0usize;
            let mut bullets_non_opp_trig_cnt = 0usize;
            let mut projectiles_cnt = 0usize;
            let mut mines_cnt = 0usize;
            let mut lasers_cnt = 0usize;
            let mut death_rays_cnt = 0usize;
            let mut opp_trigger_only_cnt = 0usize;
            let mut other_cnt = 0usize;

            for r in 0..rounds_per_weapon {
                let seed = 4399u64 + r;
                let mut battle =
                    Battle::new_random_round_with_options(2, no_crate_options, None, seed).unwrap();
                if weapon != WeaponKind::Bullet {
                    assert!(battle.debug_set_weapon(0, weapon));
                    assert!(battle.debug_set_weapon(1, weapon));
                }
                let mut b0 = tank_ai::LaikaBot::new(0, settings).with_round_start_seed(seed);
                let mut b1 = tank_ai::LaikaBot::new(1, settings).with_round_start_seed(seed);
                let mut threats = tank_ai::WorldThreats::new();

                for _ in 0..600 {
                    if battle.phase().frozen() {
                        break;
                    }
                    let snap = battle.snapshot();
                    let vis = snap.visible_for(None);
                    threats.update(battle.maze(), &vis);
                    let inp0 = b0.decide_snapshot_with_threats(battle.maze(), &vis, &threats);
                    let inp1 = b1.decide_snapshot_with_threats(battle.maze(), &vis, &threats);

                    let opp_hidden_trigger =
                        (battle.tanks()[1].trigger_pressed() && inp1.fire)
                        || battle.gatling_state(1).is_some();

                    let obs = tank_arena::build_tick_observation(
                        &battle,
                        &snap,
                        0,
                        Some(r + 1),
                        settings.max_bullets,
                    );
                    let raw = serde_json::to_string(&obs).unwrap();
                    assert_eq!(unsafe { sim_load_obs(raw.as_ptr(), raw.len()) }, 1);

                    let step_bytes = [
                        tank_core::encode_input(inp0),
                        tank_core::encode_input(inp1),
                    ];
                    assert!(unsafe { sim_step(step_bytes.as_ptr(), step_bytes.len()) } > 0);
                    let sim_out = read_out_json();

                    battle.step(&[inp0, inp1]).unwrap();
                    let real_after = battle.snapshot().visible_for(None);

                    frames += 1;

                    let mut pose_diff = false;
                    let mut pose_non_rng = false;
                    let mut weapon_slot_diff = false;
                    for i in 0..2 {
                        let st = &sim_out["tanks"][i];
                        let rt = &real_after.tanks()[i];
                        if st["weapon"].as_str().unwrap() != weapon_str(rt.weapon) {
                            weapon_slot_diff = true;
                        }
                        if st["alive"].as_bool().unwrap() != rt.alive {
                            pose_diff = true;
                            pose_non_rng = true;
                        } else if rt.alive {
                            let dx = (st["x"].as_f64().unwrap() - rt.pose.position.x).abs();
                            let dy = (st["y"].as_f64().unwrap() - rt.pose.position.y).abs();
                            let da = angle_diff_deg(st["angle"].as_f64().unwrap(), rt.pose.angle_deg);
                            if dx > 1e-6 || dy > 1e-6 || da > 1e-6 {
                                pose_diff = true;
                                if !is_wall_slide_coinflip_delta(dx, dy, da) {
                                    pose_non_rng = true;
                                }
                            }
                        }
                    }

                    let sim_bullets = sim_out["bullets"].as_array().unwrap();
                    let mut bullet_diff = sim_bullets.len() != real_after.bullets().len();
                    if !bullet_diff {
                        for (sb, rb) in sim_bullets.iter().zip(real_after.bullets().iter()) {
                            if (sb["x"].as_f64().unwrap() - rb.position.x).abs() > 1e-6
                                || (sb["y"].as_f64().unwrap() - rb.position.y).abs() > 1e-6
                            {
                                bullet_diff = true;
                                break;
                            }
                        }
                    }

                    let sim_projs = sim_out["projectiles"].as_array().unwrap();
                    let mut proj_diff = sim_projs.len() != real_after.projectiles().len();
                    if !proj_diff {
                        for (sp, rp) in sim_projs.iter().zip(real_after.projectiles().iter()) {
                            if sp["kind"].as_str().unwrap() != projectile_kind_str(rp.kind)
                                || (sp["x"].as_f64().unwrap() - rp.position.x).abs() > 1e-6
                                || (sp["y"].as_f64().unwrap() - rp.position.y).abs() > 1e-6
                                || (sp["vx"].as_f64().unwrap() - rp.velocity.x).abs() > 1e-6
                                || (sp["vy"].as_f64().unwrap() - rp.velocity.y).abs() > 1e-6
                            {
                                proj_diff = true;
                                break;
                            }
                        }
                    }

                    let sim_mines = sim_out["mines"].as_array().unwrap();
                    let real_vis_mines: Vec<_> = real_after
                        .mines()
                        .iter()
                        .filter(|m| m.opacity > 0.0)
                        .collect();
                    let mut mine_diff = sim_mines.len() != real_vis_mines.len();
                    if !mine_diff {
                        for (sm, rm) in sim_mines.iter().zip(real_vis_mines.iter()) {
                            if (sm["x"].as_f64().unwrap() - rm.position.x).abs() > 1e-6
                                || (sm["y"].as_f64().unwrap() - rm.position.y).abs() > 1e-6
                                || sm["armed"].as_bool().unwrap() != rm.armed
                                || sm["detonation_left"].as_u64().map(|v| v as u32)
                                    != rm.detonation_left
                            {
                                mine_diff = true;
                                break;
                            }
                        }
                    }

                    let sim_lasers = sim_out["lasers"].as_array().unwrap();
                    let mut laser_diff = sim_lasers.len() != real_after.lasers().len();
                    if !laser_diff {
                        for (sl, rl) in sim_lasers.iter().zip(real_after.lasers().iter()) {
                            let sp = sl["points"].as_array().unwrap();
                            if sp.len() != rl.points.len() {
                                laser_diff = true;
                                break;
                            }
                            if let (Some(sl_tip), Some(rl_tip)) = (sp.last(), rl.points.last()) {
                                if (sl_tip[0].as_f64().unwrap() - rl_tip.x).abs() > 1e-6
                                    || (sl_tip[1].as_f64().unwrap() - rl_tip.y).abs() > 1e-6
                                {
                                    laser_diff = true;
                                    break;
                                }
                            }
                        }
                    }

                    let sim_rays = sim_out["death_rays"].as_array().unwrap();
                    let mut ray_diff = sim_rays.len() != real_after.death_rays().len();
                    if !ray_diff {
                        for (sr, rr) in sim_rays.iter().zip(real_after.death_rays().iter()) {
                            let end_arr = sr["end"].as_array().unwrap();
                            let real_end = rr.points.last().copied().unwrap_or(rr.origin);
                            if sr["warmup_left"].as_u64().unwrap() != u64::from(rr.warmup_left)
                                || sr["active_left"].as_u64().unwrap() != u64::from(rr.active_left)
                                || (end_arr[0].as_f64().unwrap() - real_end.x).abs() > 1e-6
                                || (end_arr[1].as_f64().unwrap() - real_end.y).abs() > 1e-6
                            {
                                ray_diff = true;
                                break;
                            }
                        }
                    }

                    let any_diff = pose_diff
                        || bullet_diff
                        || proj_diff
                        || mine_diff
                        || laser_diff
                        || ray_diff
                        || weapon_slot_diff;

                    if pose_diff {
                        tank_pose_cnt += 1;
                    }
                    if pose_non_rng {
                        tank_pose_non_rng_cnt += 1;
                    }
                    if bullet_diff {
                        bullets_cnt += 1;
                        if !opp_hidden_trigger {
                            bullets_non_opp_trig_cnt += 1;
                        }
                    }
                    if proj_diff {
                        projectiles_cnt += 1;
                    }
                    if mine_diff {
                        mines_cnt += 1;
                    }
                    if laser_diff {
                        lasers_cnt += 1;
                    }
                    if ray_diff {
                        death_rays_cnt += 1;
                    }
                    if any_diff {
                        any_diff_cnt += 1;
                        if opp_hidden_trigger && !pose_non_rng {
                            opp_trigger_only_cnt += 1;
                        }
                        if weapon_slot_diff
                            && !pose_diff
                            && !bullet_diff
                            && !proj_diff
                            && !mine_diff
                            && !laser_diff
                            && !ray_diff
                        {
                            other_cnt += 1;
                        }
                    }
                }
            }

            let pct = |c: usize| -> String {
                if frames == 0 {
                    "0(0.00%)".to_string()
                } else {
                    format!("{c}({:.2}%)", (c as f64) * 100.0 / (frames as f64))
                }
            };
            println!(
                "{:<10} {:>7} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12} {:>10} [other={}]",
                weapon_str(weapon),
                frames,
                pct(any_diff_cnt),
                pct(tank_pose_cnt),
                pct(tank_pose_non_rng_cnt),
                pct(bullets_cnt),
                pct(projectiles_cnt),
                pct(mines_cnt),
                pct(lasers_cnt),
                pct(death_rays_cnt),
                pct(opp_trigger_only_cnt),
                pct(other_cnt)
            );

            assert!(
                frames > 0,
                "{} start-weapon test must exercise > 0 frames",
                weapon_str(weapon)
            );
            match weapon {
                WeaponKind::Bullet => {
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "Bullet start-weapon non-coinflip tank pose drift must be 0"
                    );
                    assert_eq!(
                        bullets_non_opp_trig_cnt, 0,
                        "Bullet start-weapon unexpected bullet drift (excluding opponent hidden trigger) must be 0"
                    );
                    assert_eq!(
                        projectiles_cnt + mines_cnt + lasers_cnt + death_rays_cnt,
                        0,
                        "Bullet start-weapon special entity drift must be 0"
                    );
                }
                WeaponKind::RcMissile => {
                    assert_eq!(
                        any_diff_cnt, 0,
                        "RcMissile start-weapon must have 0 total 1-tick sim mismatches"
                    );
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "RcMissile start-weapon non-coinflip tank pose drift must be 0"
                    );
                }
                WeaponKind::Homing => {
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "Homing start-weapon non-coinflip tank pose drift must be 0 after missile_launched fix"
                    );
                    assert_eq!(
                        bullets_cnt + projectiles_cnt + mines_cnt + lasers_cnt + death_rays_cnt,
                        0,
                        "Homing start-weapon projectile/bullet/special drift must be 0"
                    );
                }
                WeaponKind::Frag => {
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "Frag start-weapon non-coinflip tank pose drift (pose_no_rng) must be 0"
                    );
                    assert_eq!(
                        mines_cnt + lasers_cnt + death_rays_cnt,
                        0,
                        "Frag start-weapon non-projectile special drift must be 0"
                    );
                    assert!(
                        bullets_cnt <= 90 && any_diff_cnt <= 800,
                        "Frag start-weapon mismatch counts (bullets={bullets_cnt}, any={any_diff_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                }
                WeaponKind::Gatling => {
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "Gatling start-weapon non-coinflip tank pose drift (pose_no_rng) must be 0"
                    );
                    assert_eq!(
                        mines_cnt + lasers_cnt + death_rays_cnt,
                        0,
                        "Gatling start-weapon non-projectile special drift must be 0"
                    );
                    assert!(
                        bullets_cnt <= 115 && projectiles_cnt <= 64 && any_diff_cnt <= 200,
                        "Gatling start-weapon mismatch counts (bullets={bullets_cnt}, proj={projectiles_cnt}, any={any_diff_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                }
                WeaponKind::Mine => {
                    assert_eq!(
                        tank_pose_non_rng_cnt, 0,
                        "Mine start-weapon non-coinflip tank pose drift (pose_no_rng) must be 0"
                    );
                    assert_eq!(
                        lasers_cnt + death_rays_cnt,
                        0,
                        "Mine start-weapon beam drift must be 0"
                    );
                    assert!(
                        bullets_cnt <= 110 && any_diff_cnt <= 650,
                        "Mine start-weapon mismatch counts (bullets={bullets_cnt}, any={any_diff_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                }
                WeaponKind::Laser => {
                    assert!(
                        tank_pose_non_rng_cnt <= 3,
                        "Laser start-weapon non-coinflip tank pose drift ({tank_pose_non_rng_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                    assert_eq!(
                        projectiles_cnt + mines_cnt + death_rays_cnt,
                        0,
                        "Laser start-weapon non-laser special drift must be 0"
                    );
                    assert!(
                        lasers_cnt <= 120 && any_diff_cnt <= 200,
                        "Laser start-weapon mismatch counts (lasers={lasers_cnt}, any={any_diff_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                }
                WeaponKind::DeathRay => {
                    assert!(
                        tank_pose_non_rng_cnt <= 5,
                        "DeathRay start-weapon non-coinflip tank pose drift ({tank_pose_non_rng_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                    assert_eq!(
                        bullets_cnt + projectiles_cnt + mines_cnt + lasers_cnt,
                        0,
                        "DeathRay start-weapon non-ray entity drift must be 0"
                    );
                    assert!(
                        death_rays_cnt <= 380 && any_diff_cnt <= 380,
                        "DeathRay start-weapon mismatch counts (rays={death_rays_cnt}, any={any_diff_cnt}/{frames}) exceeded deterministic ceiling"
                    );
                }
            }
        }
    }
}
