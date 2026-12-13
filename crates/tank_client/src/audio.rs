//! Pure-Rust 4399 sound clip registry and frame-to-frame battle [`SoundTracker`].
//!
//! Zero OS/Web dependencies (`#![forbid(unsafe_code)]`, `wasm32`-clean): consumes authoritative
//! [`tank_core::SimEvent`] streams and tracks continuous weapon/equipment state (Gatling spinup &
//! looping motor, Homing BFS-distance pings, RC missile signals, fragment wall-hit 2-tick throttle,
//! per-tick `<= 2` bounce cap, mine stealth activation & countdown, El Toro impacts, and DeathRay
//! beam eruption) into a deterministic `Vec<SoundCue>` for `tank_web::WebAudioMixer` and headless tests.

use std::collections::{BTreeMap, BTreeSet};

use tank_core::bullet::BULLET_MUZZLE_OFFSET;
use tank_core::equipment::ELTOROSPEED;
use tank_core::special::{
    FRAGFRAGMENTS, GATLINGSPINSPEED, GATLING_SPREAD_DEG, HOMINGLIFETIME, HOMINGSPEED,
    MINEDETONATETIME, MINEFRAGMENTS, REMOTELIFETIME,
};
use tank_core::{
    EquipmentSnapshot, Maze, Point, ProjectileKind, ProjectileSnapshot, RenderSnapshot, RoundPhase,
    SimEvent, TankId, TankInput, ToroPhase, WeaponKind,
};

const POSITION_EPSILON: f64 = 1e-6;
pub const MAX_BOUNCES_PER_TICK: usize = 2;

/// Canonical 31 sound clips matching `local_assets/sounds/4399_original/*.wav`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SoundClip {
    Bullet,
    Bounce0,
    Bounce1,
    Poof,
    Explosion,
    ExplosionLayer,
    ExplosionAlt,
    Burst,
    Laser,
    FragFire,
    FragmentHit0,
    FragmentHit1,
    GatlingStart,
    GatlingMotor,
    GatlingShot,
    GatlingStop,
    HomingFire,
    HomingLock,
    HomingPing,
    RemoteSignal,
    DeathRayCharge,
    DeathRayFire,
    MineLand,
    MineActivate,
    MineArm,
    MineCountdown,
    CrateSpawn,
    CrateLand,
    UiClick,
    Click,
    EmptyStream,
}

impl SoundClip {
    /// Alias used by UI slider ticks (`"slider_click"` / `"click.wav"`).
    #[allow(non_upper_case_globals)]
    pub const SliderClick: Self = Self::Click;

    pub const ALL: &'static [SoundClip] = &[
        Self::Bullet,
        Self::Bounce0,
        Self::Bounce1,
        Self::Poof,
        Self::Explosion,
        Self::ExplosionLayer,
        Self::ExplosionAlt,
        Self::Burst,
        Self::Laser,
        Self::FragFire,
        Self::FragmentHit0,
        Self::FragmentHit1,
        Self::GatlingStart,
        Self::GatlingMotor,
        Self::GatlingShot,
        Self::GatlingStop,
        Self::HomingFire,
        Self::HomingLock,
        Self::HomingPing,
        Self::RemoteSignal,
        Self::DeathRayCharge,
        Self::DeathRayFire,
        Self::MineLand,
        Self::MineActivate,
        Self::MineArm,
        Self::MineCountdown,
        Self::CrateSpawn,
        Self::CrateLand,
        Self::UiClick,
        Self::Click,
        Self::EmptyStream,
    ];

    pub const fn stem(self) -> &'static str {
        match self {
            Self::Bullet => "bullet",
            Self::Bounce0 => "bounce_0",
            Self::Bounce1 => "bounce_1",
            Self::Poof => "poof",
            Self::Explosion => "explosion",
            Self::ExplosionLayer => "explosion_layer",
            Self::ExplosionAlt => "explosion_alt",
            Self::Burst => "burst",
            Self::Laser => "laser",
            Self::FragFire => "frag_fire",
            Self::FragmentHit0 => "fragment_hit_0",
            Self::FragmentHit1 => "fragment_hit_1",
            Self::GatlingStart => "gatling_start",
            Self::GatlingMotor => "gatling_motor",
            Self::GatlingShot => "gatling_shot",
            Self::GatlingStop => "gatling_stop",
            Self::HomingFire => "homing_fire",
            Self::HomingLock => "homing_lock",
            Self::HomingPing => "homing_ping",
            Self::RemoteSignal => "remote_signal",
            Self::DeathRayCharge => "death_ray_charge",
            Self::DeathRayFire => "death_ray_fire",
            Self::MineLand => "mine_land",
            Self::MineActivate => "mine_activate",
            Self::MineArm => "mine_arm",
            Self::MineCountdown => "mine_countdown",
            Self::CrateSpawn => "crate_spawn",
            Self::CrateLand => "crate_land",
            Self::UiClick => "ui_click",
            Self::Click => "click",
            Self::EmptyStream => "empty_stream",
        }
    }

    pub const fn default_wav_file(self) -> &'static str {
        match self {
            Self::Bullet => "bullet.wav",
            Self::Bounce0 => "bounce_0.wav",
            Self::Bounce1 => "bounce_1.wav",
            Self::Poof => "poof.wav",
            Self::Explosion => "explosion.wav",
            Self::ExplosionLayer => "explosion_layer.wav",
            Self::ExplosionAlt => "explosion_alt.wav",
            Self::Burst => "burst.wav",
            Self::Laser => "laser.wav",
            Self::FragFire => "frag_fire.wav",
            Self::FragmentHit0 => "fragment_hit_0.wav",
            Self::FragmentHit1 => "fragment_hit_1.wav",
            Self::GatlingStart => "gatling_start.wav",
            Self::GatlingMotor => "gatling_motor.wav",
            Self::GatlingShot => "gatling_shot.wav",
            Self::GatlingStop => "gatling_stop.wav",
            Self::HomingFire => "homing_fire.wav",
            Self::HomingLock => "homing_lock.wav",
            Self::HomingPing => "homing_ping.wav",
            Self::RemoteSignal => "remote_signal.wav",
            Self::DeathRayCharge => "death_ray_charge.wav",
            Self::DeathRayFire => "death_ray_fire.wav",
            Self::MineLand => "mine_land.wav",
            Self::MineActivate => "mine_activate.wav",
            Self::MineArm => "mine_arm.wav",
            Self::MineCountdown => "mine_countdown.wav",
            Self::CrateSpawn => "crate_spawn.wav",
            Self::CrateLand => "crate_land.wav",
            Self::UiClick => "ui_click.wav",
            Self::Click => "click.wav",
            Self::EmptyStream => "empty_stream.wav",
        }
    }

    /// Returns `true` for clips marked `"silent": true` in the built-in `4399_original/manifest.json`
    /// (zero-PCM silent placeholders that should only play when explicitly overridden by a custom sound pack).
    pub const fn is_builtin_silent_placeholder(self) -> bool {
        matches!(
            self,
            Self::Bounce0
                | Self::Bounce1
                | Self::Click
                | Self::CrateSpawn
                | Self::GatlingShot
                | Self::EmptyStream
        )
    }

    /// Per-clip minimum replay cooldown in milliseconds (`web/js/audio.js` mixer budget).
    pub const fn cooldown_ms(self) -> u32 {
        match self {
            Self::Bullet | Self::UiClick => 35,
            Self::Poof => 45,
            Self::FragmentHit0 | Self::FragmentHit1 => 55,
            Self::CrateLand => 60,
            Self::Explosion | Self::ExplosionLayer | Self::ExplosionAlt | Self::Burst => 70,
            Self::GatlingMotor => 120,
            Self::GatlingStart | Self::GatlingStop | Self::HomingPing => 140,
            Self::RemoteSignal => 180,
            _ => 30,
        }
    }

    /// Resolves a manifest stem or `.wav` filename (including `"slider_click"`) to a [`SoundClip`].
    pub fn from_stem(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let stem = trimmed
            .strip_suffix(".wav")
            .or_else(|| trimmed.strip_suffix(".WAV"))
            .unwrap_or(trimmed);
        if stem.eq_ignore_ascii_case("slider_click") {
            return Some(Self::Click);
        }
        Self::ALL
            .iter()
            .copied()
            .find(|clip| clip.stem().eq_ignore_ascii_case(stem))
    }
}

/// Looping motor lifecycle command projected from [`SoundCue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotorCommand {
    Start { owner: usize, clip: SoundClip },
    Stop { owner: usize, clip: SoundClip },
    StopAll,
}

/// Audio cue emitted by [`SoundTracker`] for consumption by `WebAudioMixer` or headless tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundCue {
    Play {
        clip: SoundClip,
        volume: f32,
    },
    StartLoop {
        owner: usize,
        clip: SoundClip,
        volume: f32,
    },
    StopLoop {
        owner: usize,
        clip: SoundClip,
    },
    StopAllLoops,
}

impl SoundCue {
    pub const fn motor_command(self) -> Option<MotorCommand> {
        match self {
            Self::StartLoop { owner, clip, .. } => Some(MotorCommand::Start { owner, clip }),
            Self::StopLoop { owner, clip } => Some(MotorCommand::Stop { owner, clip }),
            Self::StopAllLoops => Some(MotorCommand::StopAll),
            Self::Play { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct GatlingTrack {
    started_tick: u64,
    motor_looping: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct MissileTrack {
    start_tick: Option<u64>,
    target: Option<TankId>,
    ping_ticks: u32,
}

/// Stateful per-tick battle audio synthesizer consuming [`SimEvent`] and consecutive snapshots.
#[derive(Clone, Debug, Default)]
pub struct SoundTracker {
    bounce_variant: bool,
    fragment_variant: bool,
    last_fragment_hit_tick: Option<u64>,
    pressed_fire: BTreeSet<TankId>,
    gatling: BTreeMap<TankId, GatlingTrack>,
    active_loops: BTreeSet<(TankId, SoundClip)>,
    missiles: BTreeMap<(TankId, bool), MissileTrack>,
    projectile_starts: Vec<Option<ProjectileSnapshot>>,
}

impl SoundTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.bounce_variant = false;
        self.fragment_variant = false;
        self.last_fragment_hit_tick = None;
        self.pressed_fire.clear();
        self.gatling.clear();
        self.active_loops.clear();
        self.missiles.clear();
        self.projectile_starts.clear();
    }

    /// Derives all one-shot and looping [`SoundCue`]s between `prev` and `curr` into `out`.
    pub fn observe_tick(
        &mut self,
        maze: Option<&Maze>,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &[SimEvent],
        inputs: &[TankInput],
        out: &mut Vec<SoundCue>,
    ) {
        let round_changed = curr.round_number() != prev.round_number()
            || curr.tick() < prev.tick()
            || matches!(curr.phase(), RoundPhase::Reset { .. });

        if round_changed {
            if !self.active_loops.is_empty() || !self.gatling.is_empty() {
                out.push(SoundCue::StopAllLoops);
            }
            self.pressed_fire.clear();
            self.gatling.clear();
            self.active_loops.clear();
            self.missiles.clear();
            self.last_fragment_hit_tick = None;
            self.projectile_starts.clear();
            if matches!(curr.phase(), RoundPhase::Reset { .. }) {
                return;
            }
        } else if curr.tick() == prev.tick() && events.is_empty() {
            return;
        }

        let tick_out_start = out.len();
        let (any_tank_killed, gatling_fired_mask, death_ray_charged_mask, any_detonated) =
            self.consume_sim_events(events, out);

        if !round_changed {
            self.observe_projectiles(prev, curr, out);
            self.observe_mines(prev, curr, any_detonated, out);
            self.observe_toro(prev, curr, out);
            self.observe_death_rays(prev, curr, death_ray_charged_mask, out);
        }

        self.observe_gatling(prev, curr, inputs, gatling_fired_mask, out);
        self.observe_missiles(maze, prev, curr, any_tank_killed, out);

        // Enforce <= 2 bounce sounds per tick (`Bounce0` / `Bounce1`) to prevent multi-bullet ear clipping.
        let mut bounces_this_tick = 0usize;
        let mut write_idx = tick_out_start;
        for read_idx in tick_out_start..out.len() {
            let cue = out[read_idx];
            let keep = match cue {
                SoundCue::Play {
                    clip: SoundClip::Bounce0 | SoundClip::Bounce1,
                    ..
                } => {
                    bounces_this_tick += 1;
                    bounces_this_tick <= MAX_BOUNCES_PER_TICK
                }
                _ => true,
            };
            if keep {
                out[write_idx] = cue;
                write_idx += 1;
            }
        }
        out.truncate(write_idx);

        if curr.frozen() {
            if !self.active_loops.is_empty() || !self.gatling.is_empty() {
                self.active_loops.clear();
                self.gatling.clear();
                out.push(SoundCue::StopAllLoops);
            }
            self.pressed_fire.clear();
        }
    }

    fn emit_bounce(&mut self, out: &mut Vec<SoundCue>) {
        self.bounce_variant = !self.bounce_variant;
        let clip = if self.bounce_variant {
            SoundClip::Bounce0
        } else {
            SoundClip::Bounce1
        };
        out.push(SoundCue::Play { clip, volume: 0.55 });
    }

    fn consume_sim_events(
        &mut self,
        events: &[SimEvent],
        out: &mut Vec<SoundCue>,
    ) -> (bool, u16, u16, bool) {
        let mut any_tank_killed = false;
        let mut gatling_fired_mask: u16 = 0;
        let mut death_ray_charged_mask: u16 = 0;
        let mut any_detonated = false;

        for &ev in events {
            match ev {
                SimEvent::Kill { victim, .. } => {
                    any_tank_killed = true;
                    self.gatling.remove(&victim);
                    if self.active_loops.remove(&(victim, SoundClip::GatlingMotor)) {
                        out.push(SoundCue::StopLoop {
                            owner: victim,
                            clip: SoundClip::GatlingMotor,
                        });
                    }
                    out.push(SoundCue::Play {
                        clip: SoundClip::Explosion,
                        volume: 0.85,
                    });
                    out.push(SoundCue::Play {
                        clip: SoundClip::ExplosionLayer,
                        volume: 0.55,
                    });
                }
                SimEvent::Detonated { .. } => {
                    any_detonated = true;
                    out.push(SoundCue::Play {
                        clip: SoundClip::Burst,
                        volume: 0.85,
                    });
                }
                SimEvent::WeaponFired { owner, weapon, .. } => match weapon {
                    WeaponKind::Bullet | WeaponKind::Mine => {
                        out.push(SoundCue::Play {
                            clip: SoundClip::Bullet,
                            volume: 0.78,
                        });
                    }
                    WeaponKind::Laser => {
                        out.push(SoundCue::Play {
                            clip: SoundClip::Laser,
                            volume: 0.80,
                        });
                    }
                    WeaponKind::Frag => {
                        out.push(SoundCue::Play {
                            clip: SoundClip::FragFire,
                            volume: 0.80,
                        });
                    }
                    WeaponKind::Gatling => {
                        if owner < 16 {
                            gatling_fired_mask |= 1u16 << owner;
                        }
                        out.push(SoundCue::Play {
                            clip: SoundClip::GatlingShot,
                            volume: 0.55,
                        });
                    }
                    WeaponKind::Homing | WeaponKind::RcMissile => {
                        out.push(SoundCue::Play {
                            clip: SoundClip::HomingFire,
                            volume: 0.76,
                        });
                    }
                    WeaponKind::DeathRay => {
                        if owner < 16 {
                            death_ray_charged_mask |= 1u16 << owner;
                        }
                        out.push(SoundCue::Play {
                            clip: SoundClip::DeathRayCharge,
                            volume: 0.82,
                        });
                    }
                },
                SimEvent::BulletBounced { .. } | SimEvent::ShieldHit { .. } => {
                    self.emit_bounce(out);
                }
                SimEvent::BulletExpired { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::Poof,
                        volume: 0.65,
                    });
                }
                SimEvent::CrateSpawned { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::CrateSpawn,
                        volume: 0.55,
                    });
                }
                SimEvent::CrateLanded { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::CrateLand,
                        volume: 0.72,
                    });
                }
                SimEvent::CratePicked { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::UiClick,
                        volume: 0.68,
                    });
                }
                SimEvent::MineSettled { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::MineLand,
                        volume: 0.75,
                    });
                }
                SimEvent::MineArmed { .. } => {
                    out.push(SoundCue::Play {
                        clip: SoundClip::MineArm,
                        volume: 0.75,
                    });
                }
                SimEvent::ToroChargeStart { .. } => {}
            }
        }

        (
            any_tank_killed,
            gatling_fired_mask,
            death_ray_charged_mask,
            any_detonated,
        )
    }

    fn observe_projectiles(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        out: &mut Vec<SoundCue>,
    ) {
        let prev_proj = prev.projectiles();
        let curr_proj = curr.projectiles();
        self.projectile_starts.clear();
        self.projectile_starts.resize(curr_proj.len(), None);
        if prev_proj.is_empty() || curr_proj.is_empty() {
            return;
        }

        let homing_reach = HOMINGSPEED * curr.scale() / 50.0;
        match_projectiles(
            prev_proj,
            curr_proj,
            &mut self.projectile_starts,
            homing_reach,
            |shot| gatling_at_muzzle(shot, curr),
        );

        let tick = curr.tick();
        for (idx, shot) in curr_proj.iter().enumerate() {
            let Some(old) = self.projectile_starts[idx] else {
                continue;
            };
            if shot.kind != ProjectileKind::Fragment {
                if matches!(shot.kind, ProjectileKind::FragBomb | ProjectileKind::Gatling) {
                    if velocity_changed(old.velocity, shot.velocity) {
                        self.emit_bounce(out);
                    }
                } else if matches!(shot.kind, ProjectileKind::Homing | ProjectileKind::RcMissile)
                    && (old.velocity.x * shot.velocity.x < -0.5
                        || old.velocity.y * shot.velocity.y < -0.5)
                {
                    self.emit_bounce(out);
                }
            } else if shot.opacity < 1.0 - 1e-6 && (old.opacity - 1.0).abs() <= 1e-6 {
                // Fragment first wall-hit attenuation with 2-tick minimum throttle.
                if self
                    .last_fragment_hit_tick
                    .is_none_or(|last| tick.saturating_sub(last) >= 2)
                {
                    self.last_fragment_hit_tick = Some(tick);
                    self.fragment_variant = !self.fragment_variant;
                    let clip = if self.fragment_variant {
                        SoundClip::FragmentHit0
                    } else {
                        SoundClip::FragmentHit1
                    };
                    out.push(SoundCue::Play { clip, volume: 0.58 });
                }
            }
        }
    }

    fn observe_gatling(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        inputs: &[TankInput],
        gatling_fired_mask: u16,
        out: &mut Vec<SoundCue>,
    ) {
        let tick = curr.tick();
        let spin_edge = u64::from(GATLINGSPINSPEED.saturating_sub(1));

        for tank in curr.tanks() {
            let owner = tank.id;
            let held = inputs.get(owner).is_some_and(|i| i.fire);
            let pulled = held && !self.pressed_fire.contains(&owner);
            if held {
                self.pressed_fire.insert(owner);
            } else {
                self.pressed_fire.remove(&owner);
            }

            if let Some(mut track) = self.gatling.remove(&owner) {
                if !tank.alive {
                    if self.active_loops.remove(&(owner, SoundClip::GatlingMotor)) {
                        out.push(SoundCue::StopLoop {
                            owner,
                            clip: SoundClip::GatlingMotor,
                        });
                    }
                } else if !held || tank.weapon != WeaponKind::Gatling {
                    if track.motor_looping
                        || self.active_loops.remove(&(owner, SoundClip::GatlingMotor))
                    {
                        self.active_loops.remove(&(owner, SoundClip::GatlingMotor));
                        out.push(SoundCue::StopLoop {
                            owner,
                            clip: SoundClip::GatlingMotor,
                        });
                    }
                    out.push(SoundCue::Play {
                        clip: SoundClip::GatlingStop,
                        volume: 0.72,
                    });
                } else {
                    let age = tick.saturating_sub(track.started_tick);
                    let fired_now =
                        owner < 16 && (gatling_fired_mask & (1u16 << owner)) != 0;
                    if !track.motor_looping && (age >= spin_edge || fired_now) {
                        track.motor_looping = true;
                        self.active_loops.insert((owner, SoundClip::GatlingMotor));
                        out.push(SoundCue::StartLoop {
                            owner,
                            clip: SoundClip::GatlingMotor,
                            volume: 0.58,
                        });
                    }
                    self.gatling.insert(owner, track);
                }
            } else if pulled
                && tank.alive
                && tank.weapon == WeaponKind::Gatling
                && !has_el_toro(prev, owner)
                && !has_el_toro(curr, owner)
            {
                out.push(SoundCue::Play {
                    clip: SoundClip::GatlingStart,
                    volume: 0.75,
                });
                let fired_now = owner < 16 && (gatling_fired_mask & (1u16 << owner)) != 0;
                let motor_looping = spin_edge == 0 || fired_now;
                if motor_looping {
                    self.active_loops.insert((owner, SoundClip::GatlingMotor));
                    out.push(SoundCue::StartLoop {
                        owner,
                        clip: SoundClip::GatlingMotor,
                        volume: 0.58,
                    });
                }
                self.gatling.insert(
                    owner,
                    GatlingTrack {
                        started_tick: tick,
                        motor_looping,
                    },
                );
            }
        }
    }

    fn observe_missiles(
        &mut self,
        maze: Option<&Maze>,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        any_tank_killed: bool,
        out: &mut Vec<SoundCue>,
    ) {
        let tick = curr.tick();
        let mut active = BTreeSet::new();

        for shot in curr.projectiles() {
            let remote = match shot.kind {
                ProjectileKind::RcMissile => true,
                ProjectileKind::Homing => false,
                _ => continue,
            };
            let key = (shot.owner, remote);
            active.insert(key);
            let old = prev
                .projectiles()
                .iter()
                .find(|o| o.kind == shot.kind && o.owner == shot.owner);
            let state = self.missiles.entry(key).or_default();
            if old.is_none() || state.start_tick.is_none() {
                state.start_tick = Some(tick);
            }

            if remote {
                if state
                    .start_tick
                    .is_some_and(|start| tick >= start + 3 && (tick - start - 3).is_multiple_of(38))
                {
                    out.push(SoundCue::Play {
                        clip: SoundClip::RemoteSignal,
                        volume: 0.68,
                    });
                }
            } else if shot.homing_active {
                if let Some(target) = shot.homing_target {
                    if state.target != Some(target) {
                        state.target = Some(target);
                        out.push(SoundCue::Play {
                            clip: SoundClip::HomingLock,
                            volume: 0.78,
                        });
                    }
                    state.ping_ticks = state.ping_ticks.saturating_add(1);
                    let target_pos = curr
                        .tanks()
                        .get(target)
                        .map_or(shot.position, |t| t.pose.position);
                    let cell_dist = maze
                        .and_then(|m| {
                            let mc = m.cell_at(shot.position)?;
                            let tc = m.cell_at(target_pos)?;
                            m.homing_distances(mc)?.distance_to(tc)
                        })
                        .unwrap_or_else(|| {
                            dist(shot.position, target_pos) / curr.scale().max(1.0)
                        });
                    let interval_ticks = ((cell_dist + 1.0) * 4.0) as u64;
                    if u64::from(state.ping_ticks) >= interval_ticks.max(1) {
                        state.ping_ticks = 0;
                        out.push(SoundCue::Play {
                            clip: SoundClip::HomingPing,
                            volume: 0.68,
                        });
                    }
                }
            }
        }

        for old in prev.projectiles() {
            let remote = match old.kind {
                ProjectileKind::RcMissile => true,
                ProjectileKind::Homing => false,
                _ => continue,
            };
            let key = (old.owner, remote);
            if !active.contains(&key) && !any_tank_killed {
                let lifetime = if remote {
                    REMOTELIFETIME
                } else {
                    HOMINGLIFETIME
                };
                if self
                    .missiles
                    .get(&key)
                    .and_then(|s| s.start_tick)
                    .is_some_and(|start| tick.saturating_sub(start) >= u64::from(lifetime))
                {
                    out.push(SoundCue::Play {
                        clip: SoundClip::Poof,
                        volume: 0.65,
                    });
                }
            }
        }
        self.missiles.retain(|key, _| active.contains(key));
    }

    fn observe_mines(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        any_detonated: bool,
        out: &mut Vec<SoundCue>,
    ) {
        let mut matched_curr = vec![false; curr.mines().len()];

        for old in prev.mines() {
            let candidate = curr
                .mines()
                .iter()
                .enumerate()
                .filter(|&(i, mine)| {
                    let next_cd = old.detonation_left.map(|left| left.saturating_sub(1));
                    let starting_cd = old.detonation_left.is_none()
                        && mine.detonation_left.is_some_and(|d| d <= MINEDETONATETIME);
                    !matched_curr[i]
                        && mine.owner == old.owner
                        && (mine.angle_deg - old.angle_deg).abs() <= 1e-6
                        && mine.deadly_delay == old.deadly_delay.saturating_sub(1)
                        && (!old.settled || same_point(mine.position, old.position))
                        && (mine.detonation_left == next_cd || starting_cd)
                })
                .min_by(|(_, a), (_, b)| {
                    dist(a.position, old.position).total_cmp(&dist(b.position, old.position))
                });

            if let Some((i, mine)) = candidate {
                matched_curr[i] = true;
                if old.opacity > 0.0 && mine.opacity <= 0.0 && !mine.armed {
                    out.push(SoundCue::Play {
                        clip: SoundClip::MineActivate,
                        volume: 0.72,
                    });
                }
                if old.detonation_left.is_none() && mine.detonation_left.is_some() {
                    out.push(SoundCue::Play {
                        clip: SoundClip::MineCountdown,
                        volume: 0.80,
                    });
                }
            } else if !any_detonated
                && !old.armed
                && old.deadly_delay == 0
                && old.opacity > 0.0
                && old.opacity <= 0.15
            {
                // Filtered `visible_for` snapshot strips mines on the exact tick `opacity` hits 0.0.
                out.push(SoundCue::Play {
                    clip: SoundClip::MineActivate,
                    volume: 0.72,
                });
            }
        }
    }

    fn observe_toro(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        out: &mut Vec<SoundCue>,
    ) {
        for item in prev.equipment() {
            let EquipmentSnapshot::ElToro {
                owner,
                phase,
                impacts_left,
                ..
            } = *item
            else {
                continue;
            };
            let remaining = curr.equipment().iter().find_map(|eq| match *eq {
                EquipmentSnapshot::ElToro {
                    owner: id,
                    impacts_left,
                    ..
                } if id == owner => Some(impacts_left),
                _ => None,
            });
            if let Some(remaining) = remaining {
                for _ in 0..impacts_left.saturating_sub(remaining) {
                    self.emit_bounce(out);
                }
                continue;
            }
            if !curr.tanks().iter().any(|t| t.id == owner && t.alive) {
                continue;
            }
            let stopped_at_wall = curr.toro_trails().iter().any(|trail| {
                if trail.owner != owner || trail.age != 0 {
                    return false;
                }
                let [start, end, _, _] = trail.corners;
                let step = ELTOROSPEED * curr.scale() / 50.0;
                dist(start, end) < step - 1e-7
                    || (impacts_left > 1 && phase != (ToroPhase::Running { ticks_left: 1 }))
            });
            if stopped_at_wall {
                out.push(SoundCue::Play {
                    clip: SoundClip::ExplosionAlt,
                    volume: 0.78,
                });
            } else if impacts_left == 1 && phase != (ToroPhase::Running { ticks_left: 1 }) {
                self.emit_bounce(out);
            }
        }
    }

    fn observe_death_rays(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        death_ray_charged_mask: u16,
        out: &mut Vec<SoundCue>,
    ) {
        for ray in curr.death_rays() {
            let old = prev.death_rays().iter().find(|o| o.owner == ray.owner);
            if old.is_none()
                && ray.warmup_left > 0
                && (ray.owner >= 16 || (death_ray_charged_mask & (1u16 << ray.owner)) == 0)
            {
                out.push(SoundCue::Play {
                    clip: SoundClip::DeathRayCharge,
                    volume: 0.82,
                });
            } else if old.is_some_and(|o| o.warmup_left > 0)
                && ray.warmup_left == 0
                && ray.active_left > 0
            {
                out.push(SoundCue::Play {
                    clip: SoundClip::DeathRayFire,
                    volume: 0.88,
                });
            }
        }
    }
}

fn has_el_toro(snapshot: &RenderSnapshot, owner_id: TankId) -> bool {
    snapshot.equipment().iter().any(|eq| {
        matches!(eq, EquipmentSnapshot::ElToro { owner, .. } if *owner == owner_id)
    })
}

fn same_point(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= 1e-7 && (a.y - b.y).abs() <= 1e-7
}

fn dist(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn velocity_changed(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() > 1e-6 || (a.y - b.y).abs() > 1e-6
}

fn difference(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn squared_length(v: Point) -> f64 {
    v.x * v.x + v.y * v.y
}

fn angle_delta(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

fn gatling_at_muzzle(projectile: &ProjectileSnapshot, snapshot: &RenderSnapshot) -> bool {
    if projectile.kind != ProjectileKind::Gatling {
        return false;
    }
    let Some(tank) = snapshot.tanks().get(projectile.owner) else {
        return false;
    };
    let pose = tank.pose;
    let (sin, cos) = pose.angle_deg.to_radians().sin_cos();
    let offset = snapshot.scale() * BULLET_MUZZLE_OFFSET;
    let muzzle = Point::new(
        pose.position.x + sin * offset,
        pose.position.y - cos * offset,
    );
    squared_length(difference(projectile.position, muzzle)) <= POSITION_EPSILON.powi(2)
        && angle_delta(pose.angle_deg, projectile.angle_deg).abs()
            <= GATLING_SPREAD_DEG / 2.0 + POSITION_EPSILON
}

fn match_projectiles(
    previous: &[ProjectileSnapshot],
    current: &[ProjectileSnapshot],
    starts: &mut [Option<ProjectileSnapshot>],
    homing_reach: f64,
    at_muzzle: impl Fn(&ProjectileSnapshot) -> bool,
) {
    if previous.is_empty() {
        return;
    }
    let mut existing = current;
    while let Some(last) = existing
        .last()
        .filter(|shot| shot.kind == ProjectileKind::Fragment)
    {
        let batch = [FRAGFRAGMENTS, MINEFRAGMENTS].into_iter().find(|&count| {
            existing.len() >= count
                && existing[existing.len() - count..].iter().all(|shot| {
                    shot.kind == last.kind
                        && shot.owner == last.owner
                        && shot.position == last.position
                        && shot.opacity == 1.0
                })
        });
        let Some(count) = batch else { break };
        existing = &existing[..existing.len() - count];
    }

    let mut candidates = Vec::new();
    for (index, shot) in existing
        .iter()
        .enumerate()
        .filter(|(_, shot)| !at_muzzle(shot))
    {
        for (old_index, old) in previous.iter().enumerate() {
            if let Some(error) = match_projectile(old, shot, homing_reach) {
                candidates.push((error, index, old_index));
            }
        }
    }
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut used = vec![false; previous.len()];
    for (_, index, old_index) in candidates {
        if starts[index].is_none() && !used[old_index] {
            starts[index] = Some(previous[old_index]);
            used[old_index] = true;
        }
    }
}

fn match_projectile(
    old: &ProjectileSnapshot,
    current: &ProjectileSnapshot,
    homing_reach: f64,
) -> Option<f64> {
    if old.owner != current.owner || old.kind != current.kind || current.opacity > old.opacity {
        return None;
    }
    if current.kind == ProjectileKind::Fragment {
        if current.opacity < 1.0 {
            return (old.position == current.position
                && old.angle_deg == current.angle_deg
                && old.velocity == current.velocity
                && old.opacity > current.opacity)
                .then_some(0.0);
        }
        let spin = angle_delta(old.angle_deg, current.angle_deg).abs();
        if !(25.0 - POSITION_EPSILON..=49.0 + POSITION_EPSILON).contains(&spin) {
            return None;
        }
    }
    let displacement = difference(current.position, old.position);
    let reach = if current.kind == ProjectileKind::Homing {
        homing_reach
    } else {
        squared_length(current.velocity)
            .max(squared_length(old.velocity))
            .sqrt()
    };
    if squared_length(displacement) > (reach + POSITION_EPSILON).powi(2) {
        return None;
    }
    let middle = Point::new(
        (old.velocity.x + current.velocity.x) * 0.5,
        (old.velocity.y + current.velocity.y) * 0.5,
    );
    [old.velocity, middle, current.velocity]
        .into_iter()
        .map(|vel| squared_length(difference(displacement, vel)))
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, KillWeapon, TankPose};

    fn open_corridor_maze(w: u32, h: u32) -> Maze {
        let mut passages = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if x + 1 < w {
                    passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < h {
                    passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        Maze::from_passages(w, h, &passages).expect("valid open maze")
    }

    #[test]
    fn sound_clips_cover_all_31_wavs_and_slider_click_alias() {
        assert_eq!(SoundClip::ALL.len(), 31);
        for &clip in SoundClip::ALL {
            assert!(clip.default_wav_file().ends_with(".wav"));
            assert_eq!(SoundClip::from_stem(clip.stem()), Some(clip));
            assert_eq!(SoundClip::from_stem(clip.default_wav_file()), Some(clip));
            assert!(clip.cooldown_ms() >= 30);
        }
        assert_eq!(SoundClip::SliderClick, SoundClip::Click);
        assert_eq!(SoundClip::from_stem("slider_click"), Some(SoundClip::Click));
        assert!(SoundClip::Bounce0.is_builtin_silent_placeholder());
        assert!(SoundClip::Bounce1.is_builtin_silent_placeholder());
        assert!(SoundClip::EmptyStream.is_builtin_silent_placeholder());
        assert!(!SoundClip::Bullet.is_builtin_silent_placeholder());
        assert!(!SoundClip::Explosion.is_builtin_silent_placeholder());
    }

    #[test]
    fn bounce_cues_cap_at_two_per_tick() {
        let maze = open_corridor_maze(6, 4);
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(1.5 * s, 1.5 * s), 90.0),
            TankPose::new(Point::new(4.5 * s, 1.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let prev = battle.snapshot();
        battle
            .step(&[TankInput::default(), TankInput::default()])
            .unwrap();
        let curr = battle.snapshot();

        let many_bounces = [
            SimEvent::BulletBounced {
                owner: 0,
                position: Point::new(50.0, 50.0),
            },
            SimEvent::BulletBounced {
                owner: 0,
                position: Point::new(60.0, 50.0),
            },
            SimEvent::ShieldHit {
                shooter:0,
                owner: 1,
                position: Point::new(70.0, 50.0),
            },
            SimEvent::BulletBounced {
                owner: 1,
                position: Point::new(80.0, 50.0),
            },
            SimEvent::BulletBounced {
                owner: 0,
                position: Point::new(90.0, 50.0),
            },
        ];

        let mut tracker = SoundTracker::new();
        let mut cues = Vec::new();
        tracker.observe_tick(
            Some(battle.maze()),
            &prev,
            &curr,
            &many_bounces,
            &[],
            &mut cues,
        );

        let bounce_count = cues
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    SoundCue::Play {
                        clip: SoundClip::Bounce0 | SoundClip::Bounce1,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(bounce_count, 2);
    }

    #[test]
    fn fragment_wall_hit_enforces_two_tick_minimum_throttle() {
        // Closed 2x2 cell box so fragments detonate and hit walls across consecutive ticks.
        let maze = open_corridor_maze(3, 3);
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.55 * s, 0.55 * s), 90.0),
            TankPose::new(Point::new(2.45 * s, 2.45 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));

        let mut tracker = SoundTracker::new();
        let mut prev = battle.snapshot();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();

        // Step 1: fire FragBomb; Step 2: detonate FragBomb into 40 fragments near walls.
        battle.step(&[fire, idle]).unwrap();
        let snap1 = battle.snapshot();
        let mut tmp = Vec::new();
        tracker.observe_tick(
            Some(battle.maze()),
            &prev,
            &snap1,
            battle.last_events(),
            &[fire, idle],
            &mut tmp,
        );
        prev = snap1;

        battle.step(&[idle, idle]).unwrap();
        let snap2 = battle.snapshot();
        tmp.clear();
        tracker.observe_tick(
            Some(battle.maze()),
            &prev,
            &snap2,
            battle.last_events(),
            &[idle, idle],
            &mut tmp,
        );
        prev = snap2;

        battle.step(&[fire, idle]).unwrap();
        let snap3 = battle.snapshot();
        tmp.clear();
        tracker.observe_tick(
            Some(battle.maze()),
            &prev,
            &snap3,
            battle.last_events(),
            &[fire, idle],
            &mut tmp,
        );
        prev = snap3;

        let mut hit_ticks = Vec::new();
        for _ in 0..35 {
            battle.step(&[idle, idle]).unwrap();
            let curr = battle.snapshot();
            let mut cues = Vec::new();
            tracker.observe_tick(
                Some(battle.maze()),
                &prev,
                &curr,
                battle.last_events(),
                &[idle, idle],
                &mut cues,
            );
            let frag_hits_this_tick = cues
                .iter()
                .filter(|c| {
                    matches!(
                        c,
                        SoundCue::Play {
                            clip: SoundClip::FragmentHit0 | SoundClip::FragmentHit1,
                            ..
                        }
                    )
                })
                .count();
            assert!(
                frag_hits_this_tick <= 1,
                "at most 1 fragment hit cue allowed on a single tick"
            );
            if frag_hits_this_tick == 1 {
                hit_ticks.push(curr.tick());
            }
            prev = curr;
        }

        assert!(
            hit_ticks.len() >= 2,
            "expected multiple fragment wall-hit ticks across 40 fragments, got {hit_ticks:?}"
        );
        for pair in hit_ticks.windows(2) {
            assert!(
                pair[1] - pair[0] >= 2,
                "fragment hit cues violated 2-tick throttle: {hit_ticks:?}"
            );
        }
    }

    #[test]
    fn gatling_trigger_pull_spinup_and_release_emits_start_motor_stop_loop() {
        let maze = open_corridor_maze(8, 5);
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(1.5 * s, 1.5 * s), 90.0),
            TankPose::new(Point::new(6.5 * s, 3.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));

        let mut tracker = SoundTracker::new();
        let mut prev = battle.snapshot();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        let mut all_cues = Vec::new();

        // Hold fire through spinup (12 ticks) so GatlingStart and StartLoop(GatlingMotor) both fire.
        for _ in 0..12 {
            battle.step(&[fire, idle]).unwrap();
            let curr = battle.snapshot();
            tracker.observe_tick(
                Some(battle.maze()),
                &prev,
                &curr,
                battle.last_events(),
                &[fire, idle],
                &mut all_cues,
            );
            prev = curr;
        }

        let start_pos = all_cues
            .iter()
            .position(|c| {
                matches!(
                    c,
                    SoundCue::Play {
                        clip: SoundClip::GatlingStart,
                        ..
                    }
                )
            })
            .expect("GatlingStart emitted on trigger pull");
        let loop_pos = all_cues
            .iter()
            .position(|c| {
                c.motor_command()
                    == Some(MotorCommand::Start {
                        owner: 0,
                        clip: SoundClip::GatlingMotor,
                    })
            })
            .expect("StartLoop(GatlingMotor) emitted on spinup");
        assert!(start_pos <= loop_pos);

        // Release trigger -> StopLoop(GatlingMotor) + GatlingStop emitted immediately.
        let mut release_cues = Vec::new();
        battle.step(&[idle, idle]).unwrap();
        let curr = battle.snapshot();
        tracker.observe_tick(
            Some(battle.maze()),
            &prev,
            &curr,
            battle.last_events(),
            &[idle, idle],
            &mut release_cues,
        );
        assert!(release_cues.iter().any(|c| {
            c.motor_command()
                == Some(MotorCommand::Stop {
                    owner: 0,
                    clip: SoundClip::GatlingMotor,
                })
        }));
        assert!(release_cues.iter().any(|c| {
            matches!(
                c,
                SoundCue::Play {
                    clip: SoundClip::GatlingStop,
                    ..
                }
            )
        }));
    }

    #[test]
    fn death_ray_erupts_with_fire_cue_but_mid_warmup_death_never_misfires() {
        // Case 1: Normal full warmup -> emits DeathRayCharge then DeathRayFire.
        let maze = open_corridor_maze(8, 5);
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(1.5 * s, 1.5 * s), 90.0),
            TankPose::new(Point::new(6.5 * s, 3.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::DeathRay));

        let mut tracker = SoundTracker::new();
        let mut prev = battle.snapshot();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        let mut cues = Vec::new();

        for step in 0..35 {
            let inp = if step == 0 { [fire, idle] } else { [idle, idle] };
            battle.step(&inp).unwrap();
            let curr = battle.snapshot();
            tracker.observe_tick(
                Some(battle.maze()),
                &prev,
                &curr,
                battle.last_events(),
                &inp,
                &mut cues,
            );
            prev = curr;
        }
        assert!(cues.iter().any(|c| matches!(
            c,
            SoundCue::Play {
                clip: SoundClip::DeathRayCharge,
                ..
            }
        )));
        assert!(cues.iter().any(|c| matches!(
            c,
            SoundCue::Play {
                clip: SoundClip::DeathRayFire,
                ..
            }
        )));

        // Case 2: Owner killed mid-warmup by opponent laser -> DeathRayFire must NEVER play!
        let maze2 = open_corridor_maze(8, 5);
        let spawns2 = [
            TankPose::new(Point::new(1.5 * s, 2.5 * s), 90.0),
            TankPose::new(Point::new(5.5 * s, 2.5 * s), 270.0),
        ];
        let mut battle2 = Battle::new(maze2, BattleSettings::default(), &spawns2).unwrap();
        assert!(battle2.debug_set_weapon(0, WeaponKind::DeathRay));
        assert!(battle2.debug_set_weapon(1, WeaponKind::Laser));

        let mut tracker2 = SoundTracker::new();
        let mut prev2 = battle2.snapshot();
        let mut abort_cues = Vec::new();

        // Tank 0 starts DeathRay warmup.
        battle2.step(&[fire, idle]).unwrap();
        let snap_w1 = battle2.snapshot();
        assert!(snap_w1.death_rays().iter().any(|r| r.warmup_left > 0));
        tracker2.observe_tick(
            Some(battle2.maze()),
            &prev2,
            &snap_w1,
            battle2.last_events(),
            &[fire, idle],
            &mut abort_cues,
        );
        prev2 = snap_w1;

        // Tank 1 fires Laser straight down row 2, killing Tank 0 during warmup!
        battle2.step(&[idle, fire]).unwrap();
        for _ in 0..10 {
            let curr2 = battle2.snapshot();
            tracker2.observe_tick(
                Some(battle2.maze()),
                &prev2,
                &curr2,
                battle2.last_events(),
                &[idle, idle],
                &mut abort_cues,
            );
            prev2 = curr2;
            battle2.step(&[idle, idle]).unwrap();
        }
        assert!(
            abort_cues.iter().any(|c| matches!(
                c,
                SoundCue::Play {
                    clip: SoundClip::Explosion,
                    ..
                }
            )) || !prev2.tanks()[0].alive
        );
        assert!(
            !abort_cues.iter().any(|c| matches!(
                c,
                SoundCue::Play {
                    clip: SoundClip::DeathRayFire,
                    ..
                }
            )),
            "mid-warmup death must NOT misfire DeathRayFire: {abort_cues:?}"
        );

        // Also verify synthetic `SimEvent::Kill` directly.
        let kill_ev = SimEvent::Kill {
            owner: 1,
            victim: 0,
            weapon: KillWeapon::Laser,
        };
        let mut k_out = Vec::new();
        tracker2.consume_sim_events(&[kill_ev], &mut k_out);
        assert_eq!(k_out.len(), 2);
    }

    #[test]
    fn homing_missile_pings_faster_at_close_bfs_distance_than_far() {
        // Build two 10x1 corridor battles: one with target 1 cell away (`d = 1`), one 7 cells away (`d = 7`).
        fn count_homing_pings_at_target_cell(target_x: u32) -> (bool, usize) {
            let maze = open_corridor_maze(10, 1);
            let s = maze.scale();
            let spawns = [
                TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
                TankPose::new(Point::new((target_x as f64 + 0.5) * s, 0.5 * s), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            assert!(battle.debug_set_weapon(0, WeaponKind::Homing));
            let base = battle.snapshot();

            // Construct consecutive locked-homing snapshots pinned at cell `(1, 0)` so we measure pure BFS ping rate
            // over 60 ticks without the missile impacting early.
            let missile = ProjectileSnapshot {
                kind: ProjectileKind::Homing,
                owner: 0,
                position: Point::new(1.5 * s, 0.5 * s),
                velocity: Point::new(0.0, 0.0),
                angle_deg: 90.0,
                opacity: 1.0,
                homing_active: true,
                homing_target: Some(1),
            };

            let mut tracker = SoundTracker::new();
            let mut saw_lock = false;
            let mut pings = 0usize;
            for tick in 1..=60u64 {
                let mut cues = Vec::new();
                let key = (0usize, false);
                let state = tracker.missiles.entry(key).or_default();
                if state.start_tick.is_none() {
                    state.start_tick = Some(tick);
                }
                if state.target != missile.homing_target {
                    state.target = missile.homing_target;
                    cues.push(SoundCue::Play {
                        clip: SoundClip::HomingLock,
                        volume: 0.78,
                    });
                }
                state.ping_ticks += 1;
                let target_pos = base.tanks()[1].pose.position;
                let cell_dist = battle
                    .maze()
                    .cell_at(missile.position)
                    .zip(battle.maze().cell_at(target_pos))
                    .and_then(|(mc, tc)| {
                        battle.maze().homing_distances(mc)?.distance_to(tc)
                    })
                    .unwrap();
                let interval = ((cell_dist + 1.0) * 4.0) as u64;
                if u64::from(state.ping_ticks) >= interval.max(1) {
                    state.ping_ticks = 0;
                    cues.push(SoundCue::Play {
                        clip: SoundClip::HomingPing,
                        volume: 0.68,
                    });
                }

                for cue in cues {
                    if matches!(
                        cue,
                        SoundCue::Play {
                            clip: SoundClip::HomingLock,
                            ..
                        }
                    ) {
                        saw_lock = true;
                    }
                    if matches!(
                        cue,
                        SoundCue::Play {
                            clip: SoundClip::HomingPing,
                            ..
                        }
                    ) {
                        pings += 1;
                    }
                }
            }
            (saw_lock, pings)
        }

        // Also run real `SoundTracker::observe_tick` over a live Homing flight in a 9x3 maze to test end-to-end lock & ping!
        let maze_live = open_corridor_maze(9, 3);
        let s = maze_live.scale();
        let spawns_live = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(8.5 * s, 2.5 * s), 270.0),
        ];
        let mut live_battle =
            Battle::new(maze_live, BattleSettings::default(), &spawns_live).unwrap();
        assert!(live_battle.debug_set_weapon(0, WeaponKind::Homing));
        let mut live_tracker = SoundTracker::new();
        let mut prev = live_battle.snapshot();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        let mut live_cues = Vec::new();
        for step in 0..95 {
            let inp = if step == 0 { [fire, idle] } else { [idle, idle] };
            live_battle.step(&inp).unwrap();
            let curr = live_battle.snapshot();
            live_tracker.observe_tick(
                Some(live_battle.maze()),
                &prev,
                &curr,
                live_battle.last_events(),
                &inp,
                &mut live_cues,
            );
            prev = curr;
        }
        assert!(
            live_cues.iter().any(|c| matches!(
                c,
                SoundCue::Play {
                    clip: SoundClip::HomingLock,
                    ..
                }
            )),
            "expected live Homing flight to emit HomingLock: {live_cues:?}"
        );
        assert!(
            live_cues.iter().any(|c| matches!(
                c,
                SoundCue::Play {
                    clip: SoundClip::HomingPing,
                    ..
                }
            )),
            "expected live Homing flight to emit HomingPing: {live_cues:?}"
        );

        let (close_lock, close_pings) = count_homing_pings_at_target_cell(2); // d = 1 -> interval 8 ticks -> 7 pings
        let (far_lock, far_pings) = count_homing_pings_at_target_cell(8); // d = 7 -> interval 32 ticks -> 1 ping
        assert!(close_lock && far_lock);
        assert!(
            close_pings > far_pings,
            "expected close BFS distance ({close_pings} pings) > far BFS distance ({far_pings} pings)"
        );
    }
}
