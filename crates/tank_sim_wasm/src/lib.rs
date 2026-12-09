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
    SimBulletSpec, SimCrateSpec, SimEquipmentSpec, SimProjectileSpec, SimTankSpec, SimWorld,
    SimWorldSpec,
};
use tank_core::{
    CrateReward, EquipmentKind, Point, ProjectileKind, TankId, TankPose, ToroPhase, WeaponKind,
};

const MAX_SAVE_SLOTS: usize = 16;
const MAX_STEP_N: u32 = 250;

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

#[derive(Deserialize)]
struct ObsMeMaxBullets {
    #[serde(default = "default_max_bullets")]
    max_bullets: usize,
}

fn default_max_bullets() -> usize {
    5
}

#[derive(Deserialize)]
struct ObsInput {
    #[serde(default)]
    tick: u64,
    #[serde(default = "default_round")]
    round: u64,
    #[serde(default)]
    team_2v2: bool,
    maze: ObsMaze,
    #[serde(default)]
    me: Option<ObsMeMaxBullets>,
    tanks: Vec<ObsTank>,
    #[serde(default)]
    bullets: Vec<ObsBullet>,
    #[serde(default)]
    projectiles: Vec<ObsProjectile>,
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

    let mut rc_owners = [false; tank_core::MAX_TANKS];
    let mut projectiles = Vec::with_capacity(obs.projectiles.len());
    for p in &obs.projectiles {
        let Some(kind) = parse_projectile_kind(&p.kind) else {
            continue;
        };
        if kind == ProjectileKind::RcMissile && p.owner < tank_core::MAX_TANKS {
            rc_owners[p.owner] = true;
        }
        projectiles.push(SimProjectileSpec {
            kind,
            owner: p.owner,
            position: Point::new(p.x, p.y),
            velocity: Point::new(p.vx, p.vy),
            angle_deg: p.angle,
            homing_active: p.locked,
            homing_target: p.target,
        });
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
            SimTankSpec {
                id: t.id,
                pose: TankPose::new(Point::new(t.x, t.y), t.angle),
                alive: t.alive,
                weapon: parse_weapon(&t.weapon),
                mines_left: t.mines_left,
                team: t.team,
                equipment,
                missile_launched: t.id < tank_core::MAX_TANKS && rc_owners[t.id],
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

    Ok(SimWorldSpec {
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
struct SimHitOut {
    owner: TankId,
    victim: TankId,
}

#[derive(Serialize)]
struct SimStateOut {
    ok: bool,
    tick: u64,
    tanks: Vec<SimTankOut>,
    bullets: Vec<SimBulletOut>,
    hits: Vec<SimHitOut>,
}

#[derive(Serialize)]
struct BulletTraceOut {
    ok: bool,
    points: Vec<[f64; 2]>,
    bounces: u32,
    ticks: u32,
    hit_tank: Option<TankId>,
    hit_shield: bool,
    expired: bool,
}

fn serialize_world_state(world: &SimWorld, hits: &[tank_core::Hit]) -> Vec<u8> {
    let snap = world.visible_snapshot();
    let raw_bullets = world.battle().bullets();
    let out = SimStateOut {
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

#[no_mangle]
pub extern "C" fn sim_abi_version() -> u32 {
    1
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
        let out = BulletTraceOut {
            ok: true,
            points: trace.points,
            bounces: trace.bounces,
            ticks: trace.ticks,
            hit_tank: trace.hit_tank,
            hit_shield: trace.hit_shield,
            expired: trace.expired,
        };
        let bytes = serde_json::to_vec(&out).unwrap_or_default();
        s.write_out(&bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankInput};

    fn read_out_json() -> serde_json::Value {
        let len = sim_out_len() as usize;
        let ptr = sim_out_ptr();
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        serde_json::from_slice(slice).expect("valid json in out_buf")
    }

    #[test]
    fn sim_wasm_abi_loads_steps_branches_and_traces_bit_exact() {
        assert_eq!(sim_abi_version(), 1);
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
    }
}
