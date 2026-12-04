//! Loads replaceable PCM sound packs, derives sound cues from consecutive simulation ticks,
//! and mixes them on a background thread. The application owns UI cues and mute input.
//! This module is also compiled by the headless `sound_pack_check` example.
#![allow(dead_code)]
#![deny(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tank_core::bullet::{BULLET_LIFETIME, BULLET_MUZZLE_OFFSET, BULLET_SUBSTEPS};
use tank_core::equipment::ELTOROSPEED;
use tank_core::math::direction_from_angle_deg;
use tank_core::special::{
    FRAGHITCHECKINTERVALS, GATLINGBULLETS, GATLINGHITCHECKINTERVALS, GATLINGSPINSPEED,
    GATLING_FIRE_INTERVAL, GATLING_SPINDOWN, HOMINGHITCHECKINTERVALS, HOMINGLIFETIME, HOMINGSPEED,
    HOMING_ACCELERATION, MINEDEADLY, MINEDETONATETIME, MINEHITCHECKINTERVALS, MINESPEED,
    REMOTEHITCHECKINTERVALS, REMOTELIFETIME,
};
use tank_core::{
    Cell, EquipmentSnapshot, Maze, Point, ProjectileKind, ProjectileSnapshot, RenderSnapshot,
    TankId, TankInput, TankSnapshot, ToroPhase, WeaponKind,
};

const RATE: u32 = 44_100;
const MAX_WAV_BYTES: u64 = 16 * 1024 * 1024;

macro_rules! sound_clips {
    ($($clip:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        pub enum SoundClip { $($clip),+ }

        impl SoundClip {
            pub const ALL: [Self; 31] = [$(Self::$clip),+];

            pub const fn filename(self) -> &'static str {
                match self { $(Self::$clip => concat!($file, ".wav")),+ }
            }
        }
    };
}

sound_clips! {
    MineLand => "mine_land",
    HomingFire => "homing_fire",
    HomingPing => "homing_ping",
    Bounce0 => "bounce_0",
    Bounce1 => "bounce_1",
    Poof => "poof",
    Laser => "laser",
    Burst => "burst",
    MineActivate => "mine_activate",
    FragmentHit0 => "fragment_hit_0",
    FragmentHit1 => "fragment_hit_1",
    CrateLand => "crate_land",
    Explosion => "explosion",
    RemoteSignal => "remote_signal",
    Bullet => "bullet",
    FragFire => "frag_fire",
    MineCountdown => "mine_countdown",
    Click => "click",
    ExplosionLayer => "explosion_layer",
    MineArm => "mine_arm",
    ExplosionAlt => "explosion_alt",
    HomingLock => "homing_lock",
    CrateSpawn => "crate_spawn",
    DeathRayCharge => "death_ray_charge",
    DeathRayFire => "death_ray_fire",
    GatlingMotor => "gatling_motor",
    GatlingStart => "gatling_start",
    GatlingStop => "gatling_stop",
    GatlingShot => "gatling_shot",
    UiClick => "ui_click",
    EmptyStream => "empty_stream",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundEvent {
    Bullet,
    Laser,
    FragFire,
    FragDetonate,
    FragmentHit,
    GatlingStart { owner: TankId },
    GatlingMotor { owner: TankId },
    GatlingStop { owner: TankId, spin_ticks: u32 },
    GatlingCancel { owner: TankId },
    GatlingShot,
    HomingFire,
    HomingLock,
    HomingPing,
    RemoteFire,
    RemoteSignal,
    MineDeploy,
    MineLand,
    MineActivate,
    MineArm,
    MineCountdown,
    MineDetonate,
    DeathRayCharge { owner: TankId },
    DeathRayFire { owner: TankId },
    DeathRayCancel { owner: TankId },
    CrateSpawn,
    CrateLand,
    CratePickup,
    Explosion,
    ToroImpact,
    Bounce,
    Poof,
    UiClick,
    SliderClick,
    Clip(SoundClip),
    Mute(bool),
    Reset,
}

#[derive(Debug)]
pub struct PcmWav {
    rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

impl PcmWav {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
            Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
        }

        fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
            Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
        }

        if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let end = (u32_at(bytes, 4)? as usize).checked_add(8)?;
        let mut chunks = bytes.get(12..end)?;
        let (mut format, mut data) = (None, None);
        while !chunks.is_empty() {
            let len = u32_at(chunks, 4)? as usize;
            let end = 8usize.checked_add(len)?;
            let chunk = chunks.get(8..end)?;
            match chunks.get(..4)? {
                b"fmt " if format.is_none() => format = Some(chunk),
                b"data" if data.is_none() => data = Some(chunk),
                b"fmt " | b"data" => return None,
                _ => {}
            }
            chunks = chunks.get(end.checked_add(len & 1)?..)?;
        }
        let format = format?;
        let channels = u16_at(format, 2)?;
        let rate = u32_at(format, 4)?;
        let data = data?;
        if u16_at(format, 0)? != 1
            || !matches!(channels, 1 | 2)
            || !matches!(rate, 22_050 | RATE)
            || u16_at(format, 14)? != 16
            || u16_at(format, 12)? != channels * 2
            || u32_at(format, 8)? != rate * u32::from(channels) * 2
            || data.is_empty()
            || data.len() % (usize::from(channels) * 2) != 0
        {
            return None;
        }
        let samples = data
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        Some(Self {
            rate,
            channels,
            samples,
        })
    }

    pub fn read(path: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(MAX_WAV_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() as u64 <= MAX_WAV_BYTES)
            .then(|| Self::parse(&bytes))
            .flatten()
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn is_silent(&self) -> bool {
        self.samples.iter().all(|sample| *sample == 0)
    }

    fn stereo_frames(&self) -> Vec<[i16; 2]> {
        let channels = usize::from(self.channels);
        let frame = |index: usize| {
            let offset = index * channels;
            [self.samples[offset], self.samples[offset + channels - 1]]
        };
        let count = self.frame_count();
        if self.rate == RATE {
            return (0..count).map(frame).collect();
        }
        let mut frames = Vec::with_capacity(count * 2);
        for index in 0..count {
            let current = frame(index);
            let next = frame((index + 1).min(count - 1));
            let midpoint = |channel: usize| {
                ((i32::from(current[channel]) + i32::from(next[channel])) / 2) as i16
            };
            frames.extend([current, [midpoint(0), midpoint(1)]]);
        }
        frames
    }
}

struct LoadedClip {
    path: PathBuf,
    frames: Arc<[[i16; 2]]>,
}

#[derive(Default)]
pub struct SoundPack {
    clips: BTreeMap<SoundClip, LoadedClip>,
}

impl SoundPack {
    const SEARCH: [&str; 5] = [
        "assets/sounds/custom",
        "local_assets/sounds/4399_original",
        "crates/tank_debug_app/sounds/4399_original",
        "sounds/4399_original",
        ".",
    ];

    /// Relative paths, including `TANK_SOUND_DIR`, are relative to the supplied project root.
    pub fn load(root: &Path) -> Self {
        let override_dir = std::env::var_os("TANK_SOUND_DIR");
        let build_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        Self::from_dirs(
            Self::search_dirs(root, override_dir.as_deref().map(Path::new))
                .chain(Self::search_dirs(&build_root, None)),
        )
    }

    pub fn load_with_override(root: &Path, override_dir: Option<&Path>) -> Self {
        Self::from_dirs(Self::search_dirs(root, override_dir))
    }

    fn search_dirs(root: &Path, override_dir: Option<&Path>) -> impl Iterator<Item = PathBuf> {
        override_dir
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| root.join(path))
            .into_iter()
            .chain(Self::SEARCH.map(|path| root.join(path)))
    }

    pub fn from_dirs(dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        let dirs: Vec<_> = dirs.into_iter().collect();
        let clips = SoundClip::ALL
            .into_iter()
            .filter_map(|clip| {
                dirs.iter().find_map(|dir| {
                    let path = dir.join(clip.filename());
                    let wav = PcmWav::read(&path)?;
                    Some((
                        clip,
                        LoadedClip {
                            path,
                            frames: if wav.is_silent() {
                                Arc::from([])
                            } else {
                                wav.stereo_frames().into()
                            },
                        },
                    ))
                })
            })
            .collect();
        Self { clips }
    }

    pub fn source(&self, clip: SoundClip) -> Option<&Path> {
        self.clips.get(&clip).map(|sample| sample.path.as_path())
    }
}

struct GatlingSound {
    started: u64,
    released: Option<u64>,
}

#[derive(Default)]
struct MissileSound {
    start: Option<u64>,
    target: Option<TankId>,
    ping_ticks: u32,
}

/// Call once for each adjacent simulation tick, including when multiple ticks precede a draw.
#[derive(Default)]
pub struct SoundTracker {
    last: Option<(u64, u64)>,
    bullet_births: Vec<Option<u64>>,
    mine_velocities: Vec<Option<Point>>,
    gatling: BTreeMap<TankId, GatlingSound>,
    pressed: BTreeSet<TankId>,
    missiles: BTreeMap<(TankId, bool), MissileSound>,
    maze: Option<Maze>,
    last_fragment_hit: Option<u64>,
}

impl SoundTracker {
    pub fn observe(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        inputs: &[TankInput],
    ) -> Vec<SoundEvent> {
        let prev_key = (prev.round_number(), prev.tick());
        let curr_key = (curr.round_number(), curr.tick());
        if self.last == Some(curr_key) || prev_key == curr_key {
            return Vec::new();
        }
        if curr.round_number() != prev.round_number()
            || curr.tick() != prev.tick().saturating_add(1)
            || !std::ptr::eq(prev.wall_segments(), curr.wall_segments())
        {
            *self = Self {
                last: Some(curr_key),
                ..Self::default()
            };
            return vec![SoundEvent::Reset];
        }
        let missed_ticks = self.last.is_some() && self.last != Some(prev_key);
        if missed_ticks {
            *self = Self::default();
        }
        self.last = Some(curr_key);
        if prev.frozen() {
            return if missed_ticks {
                vec![SoundEvent::Reset]
            } else {
                Vec::new()
            };
        }
        let mut events = Vec::new();
        if missed_ticks {
            events.push(SoundEvent::Reset);
        }
        self.observe_gatling(prev, curr, inputs, &mut events);
        self.observe_simulation(prev, curr, &mut events);
        if curr.frozen() {
            for &owner in self.gatling.keys() {
                events.push(SoundEvent::GatlingCancel { owner });
            }
            self.gatling.clear();
            for ray in curr.death_rays() {
                events.push(SoundEvent::DeathRayCancel { owner: ray.owner });
            }
        }
        self.limit_impacts(curr.tick(), &mut events);
        events
    }

    fn limit_impacts(&mut self, tick: u64, events: &mut Vec<SoundEvent>) {
        let mut bounces = 0;
        events.retain(|event| match event {
            SoundEvent::Bounce => {
                bounces += 1;
                bounces <= 2
            }
            SoundEvent::FragmentHit
                if self.last_fragment_hit.is_none_or(|last| tick - last >= 2) =>
            {
                self.last_fragment_hit = Some(tick);
                true
            }
            SoundEvent::FragmentHit => false,
            _ => true,
        });
    }

    fn observe_simulation(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &mut Vec<SoundEvent>,
    ) {
        for tank in curr.tanks() {
            if !tank.alive
                && prev
                    .tanks()
                    .iter()
                    .any(|old| old.id == tank.id && old.alive)
            {
                events.push(SoundEvent::Explosion);
            }
        }
        self.observe_bullets(prev, curr, events);
        for laser in curr.lasers() {
            if laser.points.len() <= 1
                && !prev
                    .lasers()
                    .iter()
                    .any(|old| old.owner == laser.owner && old.points == laser.points)
            {
                events.push(SoundEvent::Laser);
            }
        }
        self.observe_projectiles(prev, curr, events);
        self.observe_missiles(prev, curr, events);
        observe_crates(prev, curr, events);
        self.observe_mines(prev, curr, events);
        observe_toro(prev, curr, events);
        observe_death_rays(prev, curr, events);
    }

    fn observe_bullets(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &mut Vec<SoundEvent>,
    ) {
        let mut births = vec![None; curr.bullets().len()];
        let mut matched = vec![false; births.len()];
        for (old_index, old) in prev.bullets().iter().enumerate() {
            let intended = replay_reflections(prev, old.position, old.velocity, BULLET_SUBSTEPS);
            let candidate = curr
                .bullets()
                .iter()
                .enumerate()
                .filter(|(i, bullet)| !matched[*i] && bullet.owner == old.owner)
                .filter_map(|(i, bullet)| {
                    motion_error(
                        old.position,
                        old.velocity,
                        intended,
                        bullet.position,
                        bullet.velocity,
                    )
                    .filter(|error| {
                        *error == 0.0 || !at_muzzle(curr, bullet.owner, bullet.position)
                    })
                    .map(|error| (i, error))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let birth = self.bullet_births.get(old_index).copied().flatten();
            if let Some((i, _)) = candidate {
                matched[i] = true;
                births[i] = birth;
                emit_bounces(
                    intended,
                    curr.bullets()[i].position,
                    curr.bullets()[i].velocity,
                    events,
                );
            } else if birth.is_some_and(|tick| curr.tick() - tick == u64::from(BULLET_LIFETIME)) {
                events.push(SoundEvent::Poof);
            }
        }
        for (index, bullet) in curr.bullets().iter().enumerate() {
            if !matched[index] && at_muzzle(curr, bullet.owner, bullet.position) {
                births[index] = Some(curr.tick());
                events.push(SoundEvent::Bullet);
            }
        }
        self.bullet_births = births;
    }

    fn observe_projectiles(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &mut Vec<SoundEvent>,
    ) {
        let mut matched = vec![false; curr.projectiles().len()];
        for old in prev.projectiles() {
            if old.kind == ProjectileKind::Fragment {
                continue;
            }
            let substeps = match old.kind {
                ProjectileKind::FragBomb => FRAGHITCHECKINTERVALS,
                ProjectileKind::Gatling => GATLINGHITCHECKINTERVALS,
                ProjectileKind::Homing => HOMINGHITCHECKINTERVALS,
                ProjectileKind::RcMissile => REMOTEHITCHECKINTERVALS,
                ProjectileKind::Fragment => unreachable!(),
            };
            let steer = (old.kind == ProjectileKind::Homing && old.homing_active)
                .then(|| {
                    let maze = self.maze.get_or_insert_with(|| snapshot_maze(curr));
                    homing_target(maze, old, curr.tanks()).map(|(_, _, target)| target)
                })
                .flatten();
            let intended = replay_motion(
                prev,
                old.position,
                old.velocity,
                substeps,
                |position, step| {
                    if let Some(target) = steer {
                        let delta = HOMING_ACCELERATION / substeps as f64;
                        step.x += if target.x < position.x { -delta } else { delta };
                        step.y += if target.y < position.y { -delta } else { delta };
                        let max = HOMINGSPEED * prev.scale() / 50.0 / substeps as f64;
                        let speed = step.x.hypot(step.y);
                        if speed > max {
                            step.x *= max / speed;
                            step.y *= max / speed;
                        }
                    }
                },
            );
            let candidate = curr
                .projectiles()
                .iter()
                .enumerate()
                .filter(|(i, shot)| {
                    !matched[*i] && shot.kind == old.kind && shot.owner == old.owner
                })
                .filter_map(|(i, shot)| {
                    if old.kind == ProjectileKind::Gatling {
                        motion_error(
                            old.position,
                            old.velocity,
                            intended,
                            shot.position,
                            shot.velocity,
                        )
                        .filter(|error| {
                            *error == 0.0 || !at_muzzle(curr, shot.owner, shot.position)
                        })
                        .map(|error| (i, error))
                    } else {
                        Some((i, 0.0))
                    }
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = candidate {
                matched[i] = true;
                let shot = &curr.projectiles()[i];
                if shot.kind == ProjectileKind::RcMissile {
                    // Steering accelerates before the first substep. Wall reflections
                    // only change the signs of that velocity until the end of the tick.
                    let [vx, vy] = [shot.velocity.x, shot.velocity.y];
                    let motion = [(vx, vy), (-vx, vy), (vx, -vy), (-vx, -vy)]
                        .into_iter()
                        .map(|(x, y)| {
                            replay_reflections(prev, old.position, Point::new(x, y), substeps)
                        })
                        .find(|motion| {
                            same_point(motion.position, shot.position)
                                && same_point(motion.velocity, shot.velocity)
                        });
                    if let Some(motion) = motion {
                        events.extend(std::iter::repeat_n(SoundEvent::Bounce, motion.bounces));
                    }
                } else {
                    emit_bounces(intended, shot.position, shot.velocity, events);
                }
            } else if old.kind == ProjectileKind::FragBomb {
                events.push(SoundEvent::FragDetonate);
            }
        }
        for (i, shot) in curr.projectiles().iter().enumerate() {
            match shot.kind {
                ProjectileKind::Fragment if near(shot.opacity, 1.0) => {
                    // The first fade frame remains opaque. Rotation changes on impact and
                    // stays fixed on following frames. New fragments share the blast origin.
                    let in_wall = wall_contains(curr, shot.position);
                    if prev.projectiles().iter().any(|old| {
                        old.kind == shot.kind
                            && old.owner == shot.owner
                            && near(old.opacity, 1.0)
                            && !near(old.angle_deg, shot.angle_deg)
                            && moved_toward(old.position, old.velocity, shot.position)
                            && same_point(old.velocity, shot.velocity)
                            && (in_wall
                                || (curr.wall_thickness() == 0.0
                                    && segment_crosses_wall(curr, old.position, shot.position)))
                    }) {
                        events.push(SoundEvent::FragmentHit);
                    }
                }
                ProjectileKind::FragBomb if !matched[i] => events.push(SoundEvent::FragFire),
                _ => {}
            }
        }
    }

    fn observe_gatling(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        inputs: &[TankInput],
        events: &mut Vec<SoundEvent>,
    ) {
        let tick = curr.tick();
        for tank in curr.tanks() {
            let owner = tank.id;
            let held = inputs.get(owner).is_some_and(|input| input.fire);
            let pulled = held && !self.pressed.contains(&owner);
            if held {
                self.pressed.insert(owner);
            } else {
                self.pressed.remove(&owner);
            }

            if let Some(controller) = self.gatling.get_mut(&owner) {
                if !tank.alive || (tank.weapon != WeaponKind::Gatling && controller.released.is_none()) {
                    events.push(SoundEvent::GatlingCancel { owner });
                    self.gatling.remove(&owner);
                } else if let Some(end) = controller.released {
                    if tick >= end {
                        self.gatling.remove(&owner);
                    }
                } else if !held {
                    let spin_ticks = (tick - controller.started - 1).min(u64::from(GATLINGSPINSPEED)) as u32;
                    events.push(SoundEvent::GatlingStop { owner, spin_ticks });
                    controller.released = Some(tick + u64::from(spin_ticks + GATLING_SPINDOWN - 1));
                } else {
                    let age = tick - controller.started;
                    let spin_edge = u64::from(GATLINGSPINSPEED - 1);
                    let interval = u64::from(GATLING_FIRE_INTERVAL);
                    if age == spin_edge {
                        events.push(SoundEvent::GatlingMotor { owner });
                    } else if age > spin_edge {
                        let firing_ticks = age - spin_edge;
                        if firing_ticks <= interval * u64::from(GATLINGBULLETS)
                            && firing_ticks.is_multiple_of(interval)
                        {
                            events.push(SoundEvent::GatlingShot);
                        }
                    }
                }
            } else if pulled && tank.alive && tank.weapon == WeaponKind::Gatling
                && !prev.equipment().iter().any(|equip| matches!(equip, EquipmentSnapshot::ElToro { owner: id, .. } if *id == owner))
            {
                self.gatling.insert(owner, GatlingSound { started: tick, released: None });
                events.push(SoundEvent::GatlingStart { owner });
            }
        }
    }

    fn observe_missiles(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &mut Vec<SoundEvent>,
    ) {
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
                .find(|old| old.kind == shot.kind && old.owner == shot.owner);
            let state = self.missiles.entry(key).or_default();
            if old.is_none() {
                state.start = Some(curr.tick());
                events.push(if remote {
                    SoundEvent::RemoteFire
                } else {
                    SoundEvent::HomingFire
                });
            }
            if remote {
                // The outgoing AVM1 signal tests fraction 9 before each increment.
                // It reaches 11 on its third frame, and resets every 38 frames.
                if state.start.is_some_and(|start| {
                    let age = curr.tick() - start;
                    age >= 3 && (age - 3).is_multiple_of(38)
                }) {
                    events.push(SoundEvent::RemoteSignal);
                }
            } else if let Some(old) = old.filter(|old| old.homing_active) {
                let maze = self.maze.get_or_insert_with(|| snapshot_maze(curr));
                if let Some((target, distance, _)) = homing_target(maze, old, curr.tanks()) {
                    if state.target != Some(target) {
                        state.target = Some(target);
                        events.push(SoundEvent::HomingLock);
                    }
                    state.ping_ticks += 1;
                    if f64::from(state.ping_ticks) > (distance + 1.0) * 4.0 {
                        state.ping_ticks = 0;
                        events.push(SoundEvent::HomingPing);
                    }
                }
            }
        }
        self.missiles.retain(|key, state| {
            let removed = !active.contains(key);
            let lifetime = if key.1 {
                REMOTELIFETIME
            } else {
                HOMINGLIFETIME
            };
            if removed
                && state
                    .start
                    .is_some_and(|start| curr.tick() - start == u64::from(lifetime))
            {
                events.push(SoundEvent::Poof);
            }
            !removed
        });
    }

    fn observe_mines(
        &mut self,
        prev: &RenderSnapshot,
        curr: &RenderSnapshot,
        events: &mut Vec<SoundEvent>,
    ) {
        let mut matched = vec![false; curr.mines().len()];
        let mut velocities = vec![None; curr.mines().len()];
        for (old_index, old) in prev.mines().iter().enumerate() {
            let old_velocity = self
                .mine_velocities
                .get(old_index)
                .copied()
                .flatten()
                .or_else(|| {
                    (old.deadly_delay == MINEDEADLY).then(|| {
                        advance(
                            Point::new(0.0, 0.0),
                            direction_from_angle_deg(old.angle_deg),
                            MINESPEED * prev.scale() / 50.0,
                        )
                    })
                });
            let intended = old_velocity.filter(|_| !old.settled).map(|velocity| {
                replay_reflections(prev, old.position, velocity, MINEHITCHECKINTERVALS)
            });
            let expected = intended.map_or(old.position, |motion| motion.position);
            let candidate = curr
                .mines()
                .iter()
                .enumerate()
                .filter(|(i, mine)| {
                    let next_countdown = old.detonation_left.map(|left| left.saturating_sub(1));
                    let starting_countdown = old.armed
                        && old.detonation_left.is_none()
                        && mine.detonation_left == Some(MINEDETONATETIME - 1);
                    !matched[*i]
                        && mine.owner == old.owner
                        && mine.angle_deg == old.angle_deg
                        && mine.deadly_delay == old.deadly_delay.saturating_sub(1)
                        && (!old.settled || mine.position == old.position)
                        && (mine.detonation_left == next_countdown || starting_countdown)
                })
                .min_by(|(_, a), (_, b)| {
                    distance(a.position, expected).total_cmp(&distance(b.position, expected))
                });
            if let Some((i, mine)) = candidate {
                matched[i] = true;
                if let Some(motion) =
                    intended.filter(|motion| same_point(motion.position, mine.position))
                {
                    events.extend(std::iter::repeat_n(SoundEvent::Bounce, motion.bounces));
                    velocities[i] = Some(advance(Point::new(0.0, 0.0), motion.velocity, 0.75));
                }
                if !old.settled && mine.settled {
                    events.push(SoundEvent::MineLand);
                }
                if old.deadly_delay == 2 && mine.deadly_delay == 1 {
                    events.push(SoundEvent::MineActivate);
                }
                if !old.armed && mine.armed {
                    events.push(SoundEvent::MineArm);
                }
                if old.detonation_left.is_none() && mine.detonation_left.is_some() {
                    events.push(SoundEvent::MineCountdown);
                }
            } else if old.detonation_left == Some(1) {
                events.push(SoundEvent::MineDetonate);
            }
        }
        for (i, mine) in curr.mines().iter().enumerate() {
            if !matched[i] && mine.deadly_delay == MINEDEADLY {
                events.push(SoundEvent::MineDeploy);
            }
        }
        self.mine_velocities = velocities;
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7
}

fn same_point(a: Point, b: Point) -> bool {
    near(a.x, b.x) && near(a.y, b.y)
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn advance(position: Point, velocity: Point, fraction: f64) -> Point {
    Point::new(
        position.x + velocity.x * fraction,
        position.y + velocity.y * fraction,
    )
}

fn at_muzzle(frame: &RenderSnapshot, owner: TankId, position: Point) -> bool {
    frame.tanks().iter().any(|tank| {
        tank.id == owner
            && same_point(
                position,
                advance(
                    tank.pose.position,
                    direction_from_angle_deg(tank.pose.angle_deg),
                    frame.scale() * BULLET_MUZZLE_OFFSET,
                ),
            )
    })
}

fn moved_toward(from: Point, velocity: Point, to: Point) -> bool {
    let length_squared = velocity.x * velocity.x + velocity.y * velocity.y;
    if length_squared == 0.0 {
        return same_point(from, to);
    }
    let fraction = ((to.x - from.x) * velocity.x + (to.y - from.y) * velocity.y) / length_squared;
    (-1e-7..=1.0 + 1e-7).contains(&fraction) && same_point(advance(from, velocity, fraction), to)
}

fn wall_contains(frame: &RenderSnapshot, point: Point) -> bool {
    let half = frame.wall_thickness() / 2.0;
    let coordinate = |value: f64| if half == 0.0 { value } else { value.floor() };
    frame.wall_segments().iter().any(|wall| {
        let (start, end) = (wall.start(), wall.end());
        (coordinate(start.x) - half - 1e-9..=coordinate(end.x) + half + 1e-9).contains(&point.x)
            && (coordinate(start.y) - half - 1e-9..=coordinate(end.y) + half + 1e-9)
                .contains(&point.y)
    })
}

fn segment_crosses_wall(frame: &RenderSnapshot, from: Point, to: Point) -> bool {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    frame.wall_segments().iter().any(|wall| {
        let (start, end) = (wall.start(), wall.end());
        let (min_x, max_x) = (start.x.min(end.x), start.x.max(end.x));
        let (min_y, max_y) = (start.y.min(end.y), start.y.max(end.y));
        let (tx0, tx1) = if dx == 0.0 {
            if (min_x - 1e-9..=max_x + 1e-9).contains(&from.x) {
                (0.0_f64, 1.0_f64)
            } else {
                return false;
            }
        } else {
            let a = (min_x - from.x) / dx;
            let b = (max_x - from.x) / dx;
            (a.min(b), a.max(b))
        };
        let (ty0, ty1) = if dy == 0.0 {
            if (min_y - 1e-9..=max_y + 1e-9).contains(&from.y) {
                (0.0_f64, 1.0_f64)
            } else {
                return false;
            }
        } else {
            let a = (min_y - from.y) / dy;
            let b = (max_y - from.y) / dy;
            (a.min(b), a.max(b))
        };
        let enter = tx0.max(ty0).max(0.0);
        let exit = tx1.min(ty1).min(1.0);
        enter <= exit + 1e-9
    })
}

#[derive(Clone, Copy)]
struct Reflected {
    position: Point,
    velocity: Point,
    bounces: usize,
}

fn replay_reflections(
    frame: &RenderSnapshot,
    position: Point,
    velocity: Point,
    substeps: usize,
) -> Reflected {
    replay_motion(frame, position, velocity, substeps, |_, _| {})
}

fn replay_motion(
    frame: &RenderSnapshot,
    mut position: Point,
    velocity: Point,
    substeps: usize,
    mut steer: impl FnMut(Point, &mut Point),
) -> Reflected {
    let count = substeps as f64;
    let mut step = Point::new(velocity.x / count, velocity.y / count);
    let mut bounces = 0;
    for _ in 0..substeps {
        let blocked = |delta: Point| {
            let target = advance(position, delta, 1.0);
            wall_contains(frame, target)
                || (frame.wall_thickness() == 0.0
                    && frame.wall_segments().iter().any(|wall| {
                        let (a, b) = (wall.start(), wall.end());
                        // Test the axis-aligned segment, including a starting wall contact.
                        if a.x == b.x && delta.x != 0.0 {
                            let t = (a.x - position.x) / delta.x;
                            (0.0..=1.0).contains(&t)
                                && (a.y..=b.y).contains(&(position.y + t * delta.y))
                        } else if a.y == b.y && delta.y != 0.0 {
                            let t = (a.y - position.y) / delta.y;
                            (0.0..=1.0).contains(&t)
                                && (a.x..=b.x).contains(&(position.x + t * delta.x))
                        } else {
                            false
                        }
                    }))
        };
        if blocked(step) {
            bounces += 1;
            let x_blocked = blocked(Point::new(-step.x, step.y));
            let y_blocked = blocked(Point::new(step.x, -step.y));
            if !x_blocked || y_blocked {
                step.x = -step.x;
            }
            if !y_blocked || x_blocked {
                step.y = -step.y;
            }
        }
        if frame.wall_thickness() != 0.0 || !blocked(step) {
            position = advance(position, step, 1.0);
        }
        steer(position, &mut step);
    }
    Reflected {
        position,
        velocity: Point::new(step.x * count, step.y * count),
        bounces,
    }
}

fn motion_error(
    from: Point,
    velocity: Point,
    intended: Reflected,
    actual: Point,
    actual_velocity: Point,
) -> Option<f64> {
    if same_point(intended.position, actual) && same_point(intended.velocity, actual_velocity) {
        return Some(0.0);
    }
    // Repulsion by a shield may alter a path. The projectile still travels at most one tick's speed.
    let speed = velocity.x.hypot(velocity.y);
    let traveled = distance(from, actual);
    (traveled <= speed + 1e-7 && near(speed, actual_velocity.x.hypot(actual_velocity.y)))
        .then_some(1.0 + distance(intended.position, actual))
}

fn emit_bounces(
    intended: Reflected,
    position: Point,
    velocity: Point,
    events: &mut Vec<SoundEvent>,
) {
    if same_point(intended.position, position) && same_point(intended.velocity, velocity) {
        events.extend(std::iter::repeat_n(SoundEvent::Bounce, intended.bounces));
    }
}

fn snapshot_maze(frame: &RenderSnapshot) -> Maze {
    let (width, height) = frame.dimensions();
    let walls: BTreeSet<_> = frame
        .wall_segments()
        .iter()
        .map(|wall| {
            let grid = |point: Point| {
                (
                    (point.x / frame.scale()).round() as u32,
                    (point.y / frame.scale()).round() as u32,
                )
            };
            (grid(wall.start()), grid(wall.end()))
        })
        .collect();
    let mut passages = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let cell = Cell::new(x, y);
            if x + 1 < width && !walls.contains(&((x + 1, y), (x + 1, y + 1))) {
                passages.push((cell, Cell::new(x + 1, y)));
            }
            if y + 1 < height && !walls.contains(&((x, y + 1), (x + 1, y + 1))) {
                passages.push((cell, Cell::new(x, y + 1)));
            }
        }
    }
    Maze::from_passages(width, height, &passages)
        .expect("snapshot dimensions came from a valid maze")
}

fn homing_target(
    maze: &Maze,
    missile: &ProjectileSnapshot,
    tanks: &[TankSnapshot],
) -> Option<(TankId, f64, Point)> {
    let cell = maze.cell_at(missile.position)?;
    let distances = maze.distances_from(cell)?;
    let (tank, target, distance) = tanks
        .iter()
        .filter(|tank| tank.alive)
        .filter_map(|tank| {
            let target = maze.cell_at(tank.pose.position)?;
            Some((tank, target, distances.distance_to(target)?))
        })
        .min_by(|(a, _, da), (b, _, db)| {
            da.total_cmp(db)
                .then((a.id == missile.owner).cmp(&(b.id == missile.owner)))
                .then(a.id.cmp(&b.id))
        })?;
    let aim = if target == cell {
        tank.pose.position
    } else {
        let to_target = maze.distances_from(target)?;
        let origin = maze.cell_center(cell)?;
        // Match the core's ordered eight-neighbor search. A diagonal through
        // a closed corner crosses at least one wall at the shared grid vertex.
        [
            (0, -1),
            (1, 0),
            (0, 1),
            (-1, 0),
            (1, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
        ]
        .into_iter()
        .find_map(|(dx, dy)| {
            let next = Cell::new(
                cell.x.checked_add_signed(dx)?,
                cell.y.checked_add_signed(dy)?,
            );
            let rest = to_target.distance_to(next)?;
            let edge = f64::from(dx).hypot(f64::from(dy));
            let center = maze.cell_center(next)?;
            ((rest + edge - distance).abs() < 1e-10
                && maze.wall_entry_fraction(origin, center).is_none())
            .then_some(center)
        })?
    };
    Some((tank.id, distance, aim))
}

fn observe_crates(prev: &RenderSnapshot, curr: &RenderSnapshot, events: &mut Vec<SoundEvent>) {
    for item in curr.crates() {
        match prev
            .crates()
            .iter()
            .find(|old| old.position == item.position && old.angle_deg == item.angle_deg)
        {
            None => events.push(SoundEvent::CrateSpawn),
            Some(old) if !old.landed && item.landed => events.push(SoundEvent::CrateLand),
            _ => {}
        }
    }
    for old in prev.crates() {
        if !curr
            .crates()
            .iter()
            .any(|item| item.position == old.position && item.angle_deg == old.angle_deg)
        {
            events.push(SoundEvent::CratePickup);
        }
    }
}

fn observe_toro(prev: &RenderSnapshot, curr: &RenderSnapshot, events: &mut Vec<SoundEvent>) {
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
        let remaining = curr.equipment().iter().find_map(|item| match *item {
            EquipmentSnapshot::ElToro {
                owner: id,
                impacts_left,
                ..
            } if id == owner => Some(impacts_left),
            _ => None,
        });
        if let Some(remaining) = remaining {
            events.extend(std::iter::repeat_n(
                SoundEvent::Bounce,
                impacts_left.saturating_sub(remaining) as usize,
            ));
            continue;
        }
        if !curr
            .tanks()
            .iter()
            .any(|tank| tank.id == owner && tank.alive)
        {
            continue;
        }
        let stopped_at_wall = curr.toro_trails().iter().any(|trail| {
            if trail.owner != owner || trail.age != 0 {
                return false;
            }
            let [start, end, _, _] = trail.corners;
            let step = ELTOROSPEED * curr.scale() / 50.0;
            distance(start, end) < step - 1e-7
                || (impacts_left > 1 && phase != (ToroPhase::Running { ticks_left: 1 }))
        });
        if stopped_at_wall {
            events.push(SoundEvent::ToroImpact);
        } else if impacts_left == 1 && phase != (ToroPhase::Running { ticks_left: 1 }) {
            events.push(SoundEvent::Bounce);
        }
    }
}

fn observe_death_rays(prev: &RenderSnapshot, curr: &RenderSnapshot, events: &mut Vec<SoundEvent>) {
    for ray in curr.death_rays() {
        let old = prev.death_rays().iter().find(|old| old.owner == ray.owner);
        if old.is_none() && ray.warmup_left > 0 {
            events.push(SoundEvent::DeathRayCharge { owner: ray.owner });
        } else if old.is_some_and(|old| old.warmup_left > 0) && ray.warmup_left == 0 {
            events.push(SoundEvent::DeathRayFire { owner: ray.owner });
        }
    }
    for ray in prev.death_rays() {
        if !curr.death_rays().iter().any(|next| next.owner == ray.owner)
            && (ray.warmup_left > 0
                || curr
                    .tanks()
                    .iter()
                    .any(|tank| tank.id == ray.owner && !tank.alive))
        {
            events.push(SoundEvent::DeathRayCancel { owner: ray.owner });
        }
    }
}

const BLOCK_FRAMES: usize = RATE as usize / 50;
const BLOCK_SAMPLES: usize = BLOCK_FRAMES * 2;
const MAX_VOICES: usize = 64;
const QUEUE_CAPACITY: usize = 8;
const MAX_EVENTS_PER_BATCH: usize = 512;

fn impact_voice_limit(clip: SoundClip) -> Option<(usize, &'static [SoundClip])> {
    use SoundClip as Clip;
    match clip {
        Clip::Bounce0 | Clip::Bounce1 => Some((4, &[Clip::Bounce0, Clip::Bounce1])),
        Clip::FragmentHit0 | Clip::FragmentHit1 => {
            Some((4, &[Clip::FragmentHit0, Clip::FragmentHit1]))
        }
        Clip::GatlingShot => Some((8, &[Clip::GatlingShot])),
        _ => None,
    }
}

struct Voice {
    clip: SoundClip,
    owner: Option<TankId>,
    frames: Arc<[[i16; 2]]>,
    cursor: usize,
    looping: bool,
}

struct Mixer {
    pack: SoundPack,
    voices: Vec<Voice>,
    bounce_variant: bool,
    fragment_variant: bool,
}

impl Mixer {
    fn new(pack: SoundPack) -> Self {
        Self {
            pack,
            voices: Vec::with_capacity(MAX_VOICES),
            bounce_variant: false,
            fragment_variant: false,
        }
    }

    fn play(&mut self, clip: SoundClip, owner: Option<TankId>, offset: usize, looping: bool) {
        let Some(sample) = self.pack.clips.get(&clip) else {
            return;
        };
        if offset >= sample.frames.len()
            || (looping
                && self
                    .voices
                    .iter()
                    .any(|voice| voice.clip == clip && voice.owner == owner))
        {
            return;
        }
        if let Some((limit, family)) = impact_voice_limit(clip) {
            if self
                .voices
                .iter()
                .filter(|voice| family.contains(&voice.clip))
                .count()
                >= limit
            {
                return;
            }
        }
        if self.voices.len() == MAX_VOICES {
            let expendable = self
                .voices
                .iter()
                .position(|voice| impact_voice_limit(voice.clip).is_some());
            let fallback = || {
                impact_voice_limit(clip)
                    .is_none()
                    .then(|| self.voices.iter().position(|voice| !voice.looping))
                    .flatten()
            };
            let Some(oldest) = expendable.or_else(fallback) else {
                return;
            };
            self.voices.remove(oldest);
        }
        self.voices.push(Voice {
            clip,
            owner,
            frames: Arc::clone(&sample.frames),
            cursor: offset,
            looping,
        });
    }

    fn stop(&mut self, clip: SoundClip, owner: Option<TankId>) {
        self.voices
            .retain(|voice| voice.clip != clip || voice.owner != owner);
    }

    fn apply(&mut self, event: SoundEvent) {
        use SoundClip as Clip;
        use SoundEvent as Event;

        let clip = match event {
            Event::Bullet | Event::MineDeploy => Clip::Bullet,
            Event::Laser => Clip::Laser,
            Event::FragFire => Clip::FragFire,
            Event::FragDetonate | Event::MineDetonate => {
                if event == Event::MineDetonate {
                    self.stop(Clip::MineCountdown, None);
                }
                for _ in 0..3 {
                    self.play(Clip::Burst, None, 0, false);
                }
                return;
            }
            Event::ToroImpact => Clip::Burst,
            Event::FragmentHit => {
                self.fragment_variant = !self.fragment_variant;
                if self.fragment_variant {
                    Clip::FragmentHit0
                } else {
                    Clip::FragmentHit1
                }
            }
            Event::GatlingStart { owner } => {
                self.stop(Clip::GatlingStop, Some(owner));
                self.play(Clip::GatlingStart, Some(owner), 0, false);
                return;
            }
            Event::GatlingMotor { owner } => {
                self.stop(Clip::GatlingStart, Some(owner));
                self.play(Clip::GatlingMotor, Some(owner), 0, true);
                return;
            }
            Event::GatlingStop { owner, spin_ticks } => {
                self.stop(Clip::GatlingStart, Some(owner));
                self.stop(Clip::GatlingMotor, Some(owner));
                let spin =
                    f64::from(spin_ticks.min(GATLINGSPINSPEED)) / f64::from(GATLINGSPINSPEED);
                let offset = (2.1 * (1.0 - spin.powf(0.3)) * f64::from(RATE)) as usize;
                self.play(Clip::GatlingStop, Some(owner), offset, false);
                return;
            }
            Event::GatlingCancel { owner } => {
                for clip in [Clip::GatlingStart, Clip::GatlingMotor, Clip::GatlingStop] {
                    self.stop(clip, Some(owner));
                }
                return;
            }
            Event::GatlingShot => Clip::GatlingShot,
            Event::HomingFire | Event::RemoteFire => Clip::HomingFire,
            Event::HomingLock => Clip::HomingLock,
            Event::HomingPing => Clip::HomingPing,
            Event::RemoteSignal => Clip::RemoteSignal,
            Event::MineLand => Clip::MineLand,
            Event::MineActivate => Clip::MineActivate,
            Event::MineArm => {
                self.stop(Clip::MineActivate, None);
                Clip::MineArm
            }
            Event::MineCountdown => Clip::MineCountdown,
            Event::DeathRayCharge { owner } => {
                self.play(Clip::DeathRayCharge, Some(owner), RATE as usize, false);
                return;
            }
            Event::DeathRayFire { owner } => {
                self.stop(Clip::DeathRayCharge, Some(owner));
                self.play(Clip::DeathRayFire, Some(owner), 0, false);
                return;
            }
            Event::DeathRayCancel { owner } => {
                self.stop(Clip::DeathRayCharge, Some(owner));
                self.stop(Clip::DeathRayFire, Some(owner));
                return;
            }
            Event::CrateSpawn => Clip::CrateSpawn,
            Event::CrateLand => Clip::CrateLand,
            Event::CratePickup | Event::UiClick => Clip::UiClick,
            Event::SliderClick => Clip::Click,
            Event::Explosion => {
                self.play(Clip::ExplosionLayer, None, 0, false);
                Clip::Explosion
            }
            Event::Bounce => {
                self.bounce_variant = !self.bounce_variant;
                if self.bounce_variant {
                    Clip::Bounce0
                } else {
                    Clip::Bounce1
                }
            }
            Event::Poof => Clip::Poof,
            Event::Clip(clip) => clip,
            Event::Mute(_) | Event::Reset => return,
        };
        self.play(clip, None, 0, false);
    }

    fn render(&mut self, output: &mut [i16; BLOCK_SAMPLES]) {
        let mut sums = [[0i32; 2]; BLOCK_FRAMES];
        for voice in &mut self.voices {
            for sum in &mut sums {
                if voice.cursor == voice.frames.len() {
                    if !voice.looping {
                        break;
                    }
                    voice.cursor = 0;
                }
                let [left, right] = voice.frames[voice.cursor];
                sum[0] += i32::from(left);
                sum[1] += i32::from(right);
                voice.cursor += 1;
            }
        }
        self.voices
            .retain(|voice| voice.looping || voice.cursor < voice.frames.len());
        for (samples, [left, right]) in output.as_chunks_mut::<2>().0.iter_mut().zip(sums) {
            let quantize = |sum: i32| sum.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            samples.copy_from_slice(&[quantize(left), quantize(right)]);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueStatus {
    Accepted,
    Saturated,
    Disabled,
}

trait SoundBackend {
    fn status(&self) -> QueueStatus;
    fn submit(&mut self, events: &[SoundEvent]) -> QueueStatus;
}

#[derive(Default)]
pub struct SilentBackend;

impl SoundBackend for SilentBackend {
    fn status(&self) -> QueueStatus {
        QueueStatus::Disabled
    }

    fn submit(&mut self, _: &[SoundEvent]) -> QueueStatus {
        QueueStatus::Disabled
    }
}

/// Owns the battle sound tracker and the playback worker (or the silent backend).
pub struct AudioEngine {
    tracker: SoundTracker,
    backend: Box<dyn SoundBackend>,
    muted: bool,
}

impl AudioEngine {
    pub fn new(root: &Path) -> Self {
        if std::env::var_os("TANK_SOUND_DISABLED").is_some_and(|value| value == "1") {
            return Self::silent();
        }
        Self::with_backend(playback_backend(SoundPack::load(root)))
    }

    pub fn silent() -> Self {
        Self::with_backend(Box::new(SilentBackend))
    }

    fn with_backend(backend: Box<dyn SoundBackend>) -> Self {
        Self {
            tracker: SoundTracker::default(),
            backend,
            muted: false,
        }
    }

    pub fn status(&self) -> QueueStatus {
        self.backend.status()
    }

    /// Submit a UI cue on its input edge. Use `set_muted` and `reset` for controls.
    pub fn play(&mut self, cue: SoundEvent) -> QueueStatus {
        match cue {
            SoundEvent::Mute(muted) => self.set_muted(muted),
            SoundEvent::Reset => self.reset(),
            _ => self.backend.submit(&[cue]),
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) -> QueueStatus {
        self.muted = muted;
        self.backend.submit(&[SoundEvent::Mute(muted)])
    }

    pub fn reset(&mut self) -> QueueStatus {
        self.tracker = SoundTracker::default();
        self.backend.submit(&[SoundEvent::Reset])
    }
}

/// Observe every successful fixed-step update using the same final inputs as `Battle::step`.
/// Pass the snapshots immediately before and after that step, including automatic round changes.
pub fn observe_battle_audio(
    engine: &mut AudioEngine,
    before: &RenderSnapshot,
    after: &RenderSnapshot,
    inputs: &[TankInput],
) -> QueueStatus {
    if engine.status() == QueueStatus::Disabled {
        return QueueStatus::Disabled;
    }
    if engine.is_muted() {
        return QueueStatus::Accepted;
    }
    engine
        .backend
        .submit(&engine.tracker.observe(before, after, inputs))
}

fn playback_backend(pack: SoundPack) -> Box<dyn SoundBackend> {
    #[cfg(windows)]
    if pack.clips.values().any(|clip| !clip.frames.is_empty()) {
        if let Ok(audio) = AsyncAudio::windows(pack) {
            return Box::new(audio);
        }
    }

    #[cfg(not(windows))]
    drop(pack);
    Box::new(SilentBackend)
}

struct Batch {
    state: u64,
    events: Vec<SoundEvent>,
}

/// Playback and hardware calls occur on a worker thread. The caller only enqueues cues.
pub struct AsyncAudio {
    sender: SyncSender<Batch>,
    state: Arc<AtomicU64>,
    worker: JoinHandle<()>,
}

impl AsyncAudio {
    #[cfg(windows)]
    pub fn windows(pack: SoundPack) -> io::Result<Self> {
        Self::start_with_sink(pack, windows::WaveOut::open)
    }

    fn start_with_sink<S, F>(pack: SoundPack, open: F) -> io::Result<Self>
    where
        S: AudioSink,
        F: FnOnce() -> io::Result<S> + Send + 'static,
    {
        let (started, status) = mpsc::sync_channel(1);
        let backend = Self::with_sink(pack, move || match open() {
            Ok(sink) => {
                let _ = started.send(Ok(()));
                Ok(sink)
            }
            Err(error) => {
                let _ = started.send(Err(error));
                Err(io::Error::other("audio sink unavailable"))
            }
        })?;
        status
            .recv_timeout(Duration::from_secs(1))
            .map_err(io::Error::other)??;
        Ok(backend)
    }

    fn with_sink<S, F>(pack: SoundPack, open: F) -> io::Result<Self>
    where
        S: AudioSink,
        F: FnOnce() -> io::Result<S> + Send + 'static,
    {
        let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
        let state = Arc::new(AtomicU64::new(0));
        let worker_state = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("tank-audio".into())
            .spawn(move || {
                if let Ok(mut sink) = open() {
                    let _ = playback_loop(pack, &mut sink, &receiver, &worker_state);
                }
            })?;
        Ok(Self {
            sender,
            state,
            worker,
        })
    }

    /// For command-line tools that need to wait for the device to release its buffers.
    pub fn shutdown(self) -> thread::Result<()> {
        drop(self.sender);
        self.worker.join()
    }

    fn set_state(&self, muted: bool) {
        let state = self.state.load(Ordering::Relaxed);
        // A single submitting thread owns this value. The low bit stores mute.
        self.state.store(
            (state & !1).wrapping_add(2) | u64::from(muted),
            Ordering::Release,
        );
    }

    fn enqueue(&self, events: &[SoundEvent]) -> QueueStatus {
        let state = self.state.load(Ordering::Relaxed);
        if events.is_empty() || state & 1 != 0 {
            return QueueStatus::Accepted;
        }
        if events.len() > MAX_EVENTS_PER_BATCH {
            self.set_state(false);
            return QueueStatus::Saturated;
        }
        match self.sender.try_send(Batch {
            state,
            events: events.to_vec(),
        }) {
            Ok(()) => QueueStatus::Accepted,
            Err(mpsc::TrySendError::Full(_)) => {
                // Flush stale cues and loops after overflow so a dropped stop can't stick.
                self.set_state(false);
                QueueStatus::Saturated
            }
            Err(mpsc::TrySendError::Disconnected(_)) => QueueStatus::Disabled,
        }
    }
}

impl SoundBackend for AsyncAudio {
    fn status(&self) -> QueueStatus {
        if self.worker.is_finished() {
            QueueStatus::Disabled
        } else {
            QueueStatus::Accepted
        }
    }

    fn submit(&mut self, events: &[SoundEvent]) -> QueueStatus {
        if self.status() == QueueStatus::Disabled {
            return QueueStatus::Disabled;
        }
        // The last effective control event invalidates all earlier queued sounds.
        let mut audible_start = 0;
        let mut muted = self.state.load(Ordering::Relaxed) & 1 != 0;
        for (index, event) in events.iter().enumerate() {
            match *event {
                SoundEvent::Mute(next) if muted != next => {
                    muted = next;
                    audible_start = index + 1;
                }
                SoundEvent::Reset => {
                    audible_start = index + 1;
                }
                _ => {}
            }
        }
        if audible_start != 0 {
            self.set_state(muted);
        }
        self.enqueue(&events[audible_start..])
    }
}

/// `ready` reclaims finished buffers before checking capacity.
trait AudioSink {
    fn ready(&mut self) -> io::Result<bool>;
    fn write(&mut self, block: &[i16; BLOCK_SAMPLES]) -> io::Result<()>;
    fn pending(&self) -> bool;
    fn reset(&mut self) -> io::Result<()>;
}

fn playback_loop(
    pack: SoundPack,
    sink: &mut impl AudioSink,
    receiver: &Receiver<Batch>,
    state: &AtomicU64,
) -> io::Result<()> {
    let mut mixer = Mixer::new(pack);
    let mut block = [0; BLOCK_SAMPLES];
    let mut generation = 0;
    let mut pending = None;
    loop {
        let current = state.load(Ordering::Acquire);
        if current != generation {
            mixer.voices.clear();
            if sink.pending() {
                sink.reset()?;
            }
            generation = current;
        }
        if let Some(batch) = pending.take() {
            mix_batch(&mut mixer, generation, batch);
        }
        for _ in 0..QUEUE_CAPACITY {
            match receiver.try_recv() {
                Ok(batch) if state.load(Ordering::Acquire) != generation => {
                    pending = Some(batch);
                    break;
                }
                Ok(batch) => mix_batch(&mut mixer, generation, batch),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if state.load(Ordering::Acquire) != generation {
            continue;
        }
        for _ in 0..2 {
            if !sink.ready()? || mixer.voices.is_empty() {
                break;
            }
            mixer.render(&mut block);
            if state.load(Ordering::Acquire) != generation {
                break;
            }
            sink.write(&block)?;
        }
        if sink.pending() || !mixer.voices.is_empty() {
            match receiver.recv_timeout(Duration::from_millis(2)) {
                Ok(batch) => pending = Some(batch),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            match receiver.recv() {
                Ok(batch) => pending = Some(batch),
                Err(_) => return Ok(()),
            }
        }
    }
}

fn mix_batch(mixer: &mut Mixer, state: u64, batch: Batch) {
    if batch.state == state && state & 1 == 0 {
        for event in batch.events {
            mixer.apply(event);
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    // Only this adapter touches WinMM. Headers and PCM buffers are owned by the worker
    // and remain at stable addresses until WinMM returns ownership via unprepare.
    use std::ffi::c_void;
    use std::io;
    use std::mem::size_of;
    use std::ptr::{self, NonNull};

    use super::{AudioSink, BLOCK_SAMPLES, RATE};

    type Device = *mut c_void;
    const WAVE_MAPPER: u32 = u32::MAX;
    const STILL_PLAYING: u32 = 33;
    const HEADER_SIZE: u32 = size_of::<Header>() as u32;

    #[repr(C)]
    struct Format {
        tag: u16,
        channels: u16,
        rate: u32,
        bytes_per_second: u32,
        block_align: u16,
        bits: u16,
        extra_size: u16,
    }

    #[repr(C)]
    struct Header {
        data: *mut i16,
        length: u32,
        recorded: u32,
        user: usize,
        flags: u32,
        loops: u32,
        next: *mut Header,
        reserved: usize,
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(
            device: *mut Device,
            id: u32,
            format: *const Format,
            callback: usize,
            instance: usize,
            flags: u32,
        ) -> u32;
        fn waveOutClose(device: Device) -> u32;
        fn waveOutReset(device: Device) -> u32;
        fn waveOutPrepareHeader(device: Device, header: *mut Header, size: u32) -> u32;
        fn waveOutUnprepareHeader(device: Device, header: *mut Header, size: u32) -> u32;
        fn waveOutWrite(device: Device, header: *mut Header, size: u32) -> u32;
    }

    fn result(status: u32) -> io::Result<()> {
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::other(format!("WinMM status {status}")))
        }
    }

    struct Buffer {
        header: NonNull<Header>,
        samples: NonNull<[i16; BLOCK_SAMPLES]>,
        prepared: bool,
    }

    impl Buffer {
        fn new() -> Self {
            let samples = NonNull::from(Box::leak(Box::new([0; BLOCK_SAMPLES])));
            let header = NonNull::from(Box::leak(Box::new(Header {
                data: samples.as_ptr().cast(),
                length: size_of::<[i16; BLOCK_SAMPLES]>() as u32,
                recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: ptr::null_mut(),
                reserved: 0,
            })));
            Self {
                header,
                samples,
                prepared: false,
            }
        }

        fn reclaim(&mut self, device: Device) -> io::Result<()> {
            if self.prepared {
                // SAFETY: This is the same header and size passed to PrepareHeader.
                // WinMM returns STILL_PLAYING if it still owns the storage.
                let status =
                    unsafe { waveOutUnprepareHeader(device, self.header.as_ptr(), HEADER_SIZE) };
                if status != STILL_PLAYING {
                    result(status)?;
                    self.prepared = false;
                }
            }
            Ok(())
        }
    }

    impl Drop for Buffer {
        fn drop(&mut self) {
            if !self.prepared {
                // SAFETY: Both pointers came from Box::leak. A successful unprepare
                // releases all outstanding driver references. If cleanup failed, leak
                // the buffers so WinMM can never access freed memory.
                unsafe {
                    drop(Box::from_raw(self.header.as_ptr()));
                    drop(Box::from_raw(self.samples.as_ptr()));
                }
            }
        }
    }

    pub(super) struct WaveOut {
        device: Device,
        buffers: [Buffer; 2],
    }

    impl WaveOut {
        pub(super) fn open() -> io::Result<Self> {
            let format = Format {
                tag: 1,
                channels: 2,
                rate: RATE,
                bytes_per_second: RATE * 4,
                block_align: 4,
                bits: 16,
                extra_size: 0,
            };
            let mut device = ptr::null_mut();
            // SAFETY: Both arguments point to live, correctly laid out WinMM structures.
            // CALLBACK_NULL (flags 0) delivers no callbacks and opens no window.
            result(unsafe { waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, 0) })?;
            Ok(Self {
                device,
                buffers: [Buffer::new(), Buffer::new()],
            })
        }
    }

    impl AudioSink for WaveOut {
        fn ready(&mut self) -> io::Result<bool> {
            for buffer in &mut self.buffers {
                buffer.reclaim(self.device)?;
            }
            Ok(self.buffers.iter().any(|buffer| !buffer.prepared))
        }

        fn write(&mut self, block: &[i16; BLOCK_SAMPLES]) -> io::Result<()> {
            let buffer = self
                .buffers
                .iter_mut()
                .find(|buffer| !buffer.prepared)
                .ok_or_else(|| io::Error::other("WinMM queue is full"))?;
            let header = buffer.header.as_ptr();
            // SAFETY: Only an unprepared buffer can be edited here. Its header and
            // sample array keep their addresses and are retained until unprepare.
            unsafe {
                buffer.samples.as_mut().copy_from_slice(block);
                (*header).flags = 0;
                result(waveOutPrepareHeader(self.device, header, HEADER_SIZE))?;
                buffer.prepared = true;
                result(waveOutWrite(self.device, header, HEADER_SIZE))
            }
        }

        fn pending(&self) -> bool {
            self.buffers.iter().any(|buffer| buffer.prepared)
        }

        fn reset(&mut self) -> io::Result<()> {
            // SAFETY: This worker owns the open device and all queued buffers.
            result(unsafe { waveOutReset(self.device) })?;
            for buffer in &mut self.buffers {
                buffer.reclaim(self.device)?;
            }
            Ok(())
        }
    }

    impl Drop for WaveOut {
        fn drop(&mut self) {
            let _ = self.reset();
            // SAFETY: The handle belongs to this adapter and is closed only here.
            let _ = unsafe { waveOutClose(self.device) };
        }
    }

    pub(super) fn probe() -> io::Result<Duration> {
        use std::time::Instant;

        let mut sink = WaveOut::open()?;
        let start = Instant::now();
        sink.write(&[0; BLOCK_SAMPLES])?;
        while sink.pending() {
            if start.elapsed() > Duration::from_secs(2) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "WinMM did not finish the buffer",
                ));
            }
            std::thread::sleep(Duration::from_millis(2));
            sink.ready()?;
        }
        Ok(start.elapsed())
    }

    use std::time::Duration;
}

#[cfg(windows)]
pub fn probe_windows_audio() -> io::Result<Duration> {
    windows::probe()
}

pub fn original_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local_assets/sounds/4399_original")
}

pub fn check_original_wavs(directory: &Path) -> Result<(), String> {
    const FRAME_COUNTS: [usize; 31] = [
        48_384, 47_232, 5_512, 5_764, 7_588, 2_200, 25_540, 61_148, 12_672, 18_816, 27_632, 31_600,
        85_628, 67_952, 17_656, 15_616, 62_208, 2_424, 90_624, 11_520, 176_904, 9_844, 6_912,
        92_160, 61_884, 20_800, 75_044, 90_844, 9_996, 16_016, 1,
    ];
    for (clip, expected_frames) in SoundClip::ALL.into_iter().zip(FRAME_COUNTS) {
        let name = clip.filename();
        let wav =
            PcmWav::read(&directory.join(name)).ok_or_else(|| format!("invalid WAV: {name}"))?;
        let silent = matches!(
            clip,
            SoundClip::Bounce0
                | SoundClip::Bounce1
                | SoundClip::Click
                | SoundClip::CrateSpawn
                | SoundClip::GatlingShot
                | SoundClip::EmptyStream
        );
        if (
            wav.sample_rate(),
            wav.channels(),
            wav.frame_count(),
            wav.is_silent(),
        ) != (44_100, 1, expected_frames, silent)
        {
            return Err(format!(
                "unexpected PCM format, frame count or silence: {name}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn wave(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_bytes = samples.len() as u32 * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + data_bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(channels.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * u32::from(channels) * 2).to_le_bytes());
        wav.extend((channels * 2).to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(data_bytes.to_le_bytes());
        for sample in samples {
            wav.extend(sample.to_le_bytes());
        }
        wav
    }

    #[test]
    fn reads_chunk_padding_and_converts_half_rate_mono_or_stereo() {
        let mut bytes = wave(22_050, 2, &[100, 200, 400, 800]);
        bytes.splice(12..12, *b"JUNK\x01\0\0\0\xff\0");
        let size = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        let wav = PcmWav::parse(&bytes).unwrap();
        assert_eq!(
            wav.stereo_frames(),
            [[100, 200], [250, 500], [400, 800], [400, 800]]
        );
        let mono = PcmWav::parse(&wave(44_100, 1, &[-70, 500])).unwrap();
        assert_eq!(mono.stereo_frames(), [[-70, -70], [500, 500]]);
    }

    #[test]
    fn invalid_pcm_is_rejected_without_panicking() {
        let valid = wave(44_100, 1, &[1, 2]);
        for limit in 0..valid.len() {
            assert!(PcmWav::parse(&valid[..limit]).is_none());
        }
        assert!(PcmWav::parse(&wave(48_000, 1, &[1])).is_none());
        assert!(PcmWav::parse(&wave(44_100, 1, &[])).is_none());
        assert!(PcmWav::parse(&wave(44_100, 2, &[1])).is_none());
        let mut bad = valid;
        bad[34] = 8;
        assert!(PcmWav::parse(&bad).is_none());
    }

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn create() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let name = format!(
                "tank-sound-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn overrides_are_per_clip_and_valid_silence_wins() {
        let dir = TempTestDir::create();
        let root = &dir.0;
        assert!(SoundPack::load_with_override(root, None).clips.is_empty());
        let override_dir = root.join("override");
        let custom = root.join("assets/sounds/custom");
        let original = root.join("local_assets/sounds/4399_original");
        let bundled = root.join("crates/tank_debug_app/sounds/4399_original");
        let crate_local = root.join("sounds/4399_original");
        for path in [&override_dir, &custom, &original, &bundled, &crate_local] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("bullet.wav"), wave(44_100, 1, &[200])).unwrap();
        }
        fs::write(override_dir.join("bullet.wav"), wave(22_050, 1, &[0])).unwrap();
        fs::write(override_dir.join("laser.wav"), b"broken").unwrap();
        fs::write(custom.join("laser.wav"), wave(44_100, 2, &[1, 2])).unwrap();
        fs::write(original.join("ui_click.wav"), wave(44_100, 1, &[10])).unwrap();
        fs::write(bundled.join("burst.wav"), wave(44_100, 1, &[10])).unwrap();
        fs::write(crate_local.join("poof.wav"), wave(44_100, 1, &[10])).unwrap();
        fs::write(root.join("frag_fire.wav"), wave(44_100, 1, &[10])).unwrap();

        let pack = SoundPack::load_with_override(root, Some(Path::new("override")));
        assert_eq!(
            pack.source(SoundClip::Bullet),
            Some(override_dir.join("bullet.wav").as_path())
        );
        assert!(pack.clips[&SoundClip::Bullet].frames.is_empty());
        assert_eq!(
            pack.source(SoundClip::Laser),
            Some(custom.join("laser.wav").as_path())
        );
        assert_eq!(
            pack.source(SoundClip::UiClick),
            Some(original.join("ui_click.wav").as_path())
        );
        assert!(pack.source(SoundClip::Explosion).is_none());
        for (clip, path) in [
            (SoundClip::Burst, &bundled),
            (SoundClip::Poof, &crate_local),
            (SoundClip::FragFire, root),
        ] {
            assert_eq!(
                pack.source(clip),
                Some(path.join(clip.filename()).as_path())
            );
        }
        let custom_only = SoundPack::load_with_override(root, Some(Path::new("missing")));
        assert_eq!(
            custom_only.source(SoundClip::Bullet),
            Some(custom.join("bullet.wav").as_path())
        );
    }

    fn pack_for_tests() -> SoundPack {
        let clips = SoundClip::ALL
            .into_iter()
            .map(|clip| {
                let count = match clip {
                    SoundClip::DeathRayCharge | SoundClip::GatlingStop => 3 * RATE as usize,
                    _ => 4,
                };
                (
                    clip,
                    LoadedClip {
                        path: clip.filename().into(),
                        frames: vec![[100, -200]; count].into(),
                    },
                )
            })
            .collect();
        SoundPack { clips }
    }

    #[test]
    fn mixer_layers_explosions_and_rotates_collision_variants() {
        let mut mixer = Mixer::new(pack_for_tests());
        let mut samples = [0; BLOCK_SAMPLES];
        mixer.apply(SoundEvent::Explosion);
        mixer.render(&mut samples);
        assert_eq!(&samples[..4], &[200, -400, 200, -400]);
        assert!(mixer.voices.is_empty());
        mixer.apply(SoundEvent::MineCountdown);
        mixer.apply(SoundEvent::MineDetonate);
        mixer.apply(SoundEvent::FragDetonate);
        assert_eq!(mixer.voices.len(), 6);
        assert!(mixer
            .voices
            .iter()
            .all(|voice| voice.clip == SoundClip::Burst));
        mixer.render(&mut samples);
        assert_eq!(&samples[..2], &[600, -1_200]);
        assert!(samples[8..].iter().all(|sample| *sample == 0));

        mixer.apply(SoundEvent::Bounce);
        mixer.apply(SoundEvent::Bounce);
        mixer.apply(SoundEvent::FragmentHit);
        mixer.apply(SoundEvent::FragmentHit);
        let clips: Vec<_> = mixer.voices.iter().map(|voice| voice.clip).collect();
        assert_eq!(
            clips,
            [
                SoundClip::Bounce0,
                SoundClip::Bounce1,
                SoundClip::FragmentHit0,
                SoundClip::FragmentHit1
            ]
        );
    }

    #[test]
    fn one_shot_events_route_to_their_original_linkages() {
        use SoundClip as Clip;
        use SoundEvent as Event;
        let mut mixer = Mixer::new(pack_for_tests());
        for (event, clip) in [
            (Event::Bullet, Clip::Bullet),
            (Event::MineDeploy, Clip::Bullet),
            (Event::Laser, Clip::Laser),
            (Event::FragFire, Clip::FragFire),
            (Event::GatlingShot, Clip::GatlingShot),
            (Event::GatlingStart { owner: 0 }, Clip::GatlingStart),
            (Event::HomingFire, Clip::HomingFire),
            (Event::RemoteFire, Clip::HomingFire),
            (Event::HomingLock, Clip::HomingLock),
            (Event::HomingPing, Clip::HomingPing),
            (Event::RemoteSignal, Clip::RemoteSignal),
            (Event::MineLand, Clip::MineLand),
            (Event::MineActivate, Clip::MineActivate),
            (Event::MineArm, Clip::MineArm),
            (Event::MineCountdown, Clip::MineCountdown),
            (Event::CrateSpawn, Clip::CrateSpawn),
            (Event::CrateLand, Clip::CrateLand),
            (Event::CratePickup, Clip::UiClick),
            (Event::UiClick, Clip::UiClick),
            (Event::SliderClick, Clip::Click),
            (Event::ToroImpact, Clip::Burst),
            (Event::Poof, Clip::Poof),
            (Event::Clip(Clip::ExplosionAlt), Clip::ExplosionAlt),
        ] {
            mixer.voices.clear();
            mixer.apply(event);
            assert_eq!(mixer.voices.len(), 1, "{event:?}");
            assert_eq!(mixer.voices[0].clip, clip, "{event:?}");
        }
    }

    #[test]
    fn impact_cooldowns_and_voice_limits_preserve_explosions_and_gatling_motor() {
        use SoundEvent as Event;
        let mut tracker = SoundTracker::default();
        let mut crowded = vec![
            Event::Bounce,
            Event::Bounce,
            Event::Bounce,
            Event::FragmentHit,
            Event::FragmentHit,
            Event::Explosion,
            Event::GatlingShot,
        ];
        tracker.limit_impacts(12, &mut crowded);
        assert_eq!(
            crowded,
            [
                Event::Bounce,
                Event::Bounce,
                Event::FragmentHit,
                Event::Explosion,
                Event::GatlingShot
            ]
        );
        let mut events = vec![Event::FragmentHit];
        tracker.limit_impacts(13, &mut events);
        assert!(events.is_empty());
        events.push(Event::FragmentHit);
        tracker.limit_impacts(14, &mut events);
        assert_eq!(events, [Event::FragmentHit]);

        let mut mixer = Mixer::new(pack_for_tests());
        mixer.apply(Event::GatlingMotor { owner: 0 });
        for _ in 0..MAX_VOICES {
            for event in [Event::Bounce, Event::FragmentHit, Event::GatlingShot] {
                mixer.apply(event);
            }
        }
        assert_eq!(mixer.voices.len(), 1 + 4 + 4 + 8);
        for _ in 0..MAX_VOICES {
            mixer.apply(Event::Explosion);
            mixer.apply(Event::FragmentHit);
        }
        assert_eq!(mixer.voices.len(), MAX_VOICES);
        assert_eq!(mixer.voices[0].clip, SoundClip::GatlingMotor);
        assert!(mixer.voices[1..]
            .iter()
            .all(|voice| matches!(voice.clip, SoundClip::Explosion | SoundClip::ExplosionLayer)));
    }

    #[test]
    fn mixer_loops_by_owner_and_honors_source_offsets_and_stops() {
        let mut mixer = Mixer::new(pack_for_tests());
        let mut samples = [0; BLOCK_SAMPLES];
        mixer.apply(SoundEvent::GatlingStart { owner: 0 });
        mixer.apply(SoundEvent::GatlingMotor { owner: 0 });
        mixer.apply(SoundEvent::GatlingMotor { owner: 0 });
        mixer.apply(SoundEvent::GatlingMotor { owner: 1 });
        mixer.render(&mut samples);
        assert_eq!(&samples[BLOCK_SAMPLES - 2..], &[200, -400]);
        assert_eq!(mixer.voices.len(), 2);
        mixer.apply(SoundEvent::GatlingStop {
            owner: 0,
            spin_ticks: 5,
        });
        assert!(mixer
            .voices
            .iter()
            .any(|voice| voice.clip == SoundClip::GatlingStop && voice.cursor > 0));
        mixer.apply(SoundEvent::GatlingCancel { owner: 0 });
        assert_eq!(mixer.voices.len(), 1);
        assert_eq!(mixer.voices[0].owner, Some(1));

        mixer.apply(SoundEvent::DeathRayCharge { owner: 1 });
        assert_eq!(mixer.voices[1].cursor, RATE as usize);
        mixer.apply(SoundEvent::DeathRayFire { owner: 1 });
        assert_eq!(mixer.voices[1].clip, SoundClip::DeathRayFire);
        mixer.apply(SoundEvent::DeathRayCancel { owner: 1 });
        mixer.apply(SoundEvent::MineActivate);
        mixer.apply(SoundEvent::MineArm);
        assert_eq!(mixer.voices[1].clip, SoundClip::MineArm);
        assert_eq!(mixer.voices.len(), 2);
    }

    #[test]
    fn missing_clips_and_voice_limit_are_safe() {
        let mut mixer = Mixer::new(SoundPack::default());
        mixer.apply(SoundEvent::Explosion);
        assert!(mixer.voices.is_empty());
        let mut mixer = Mixer::new(pack_for_tests());
        mixer.apply(SoundEvent::GatlingMotor { owner: 0 });
        for _ in 0..MAX_VOICES * 2 {
            mixer.apply(SoundEvent::Bullet);
        }
        assert_eq!(mixer.voices.len(), MAX_VOICES);
        assert_eq!(mixer.voices[0].clip, SoundClip::GatlingMotor);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Recorded {
        Samples([i16; 2]),
        Reset,
    }

    struct RecordingSink {
        output: mpsc::Sender<Recorded>,
        pending: bool,
    }

    impl AudioSink for RecordingSink {
        fn ready(&mut self) -> io::Result<bool> {
            Ok(!self.pending)
        }

        fn write(&mut self, block: &[i16; BLOCK_SAMPLES]) -> io::Result<()> {
            self.pending = true;
            self.output
                .send(Recorded::Samples([block[0], block[1]]))
                .unwrap();
            Ok(())
        }

        fn pending(&self) -> bool {
            self.pending
        }

        fn reset(&mut self) -> io::Result<()> {
            self.pending = false;
            self.output.send(Recorded::Reset).unwrap();
            Ok(())
        }
    }

    #[test]
    fn failed_device_open_and_empty_pack_are_disabled() {
        let missing_device = AsyncAudio::start_with_sink(pack_for_tests(), || {
            Err::<RecordingSink, _>(io::Error::new(io::ErrorKind::NotFound, "no audio device"))
        });
        assert_eq!(
            missing_device.err().unwrap().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            playback_backend(SoundPack::default()).status(),
            QueueStatus::Disabled
        );
        let mut audio = AudioEngine::silent();
        assert!(!audio.is_muted());
        assert_eq!(audio.set_muted(true), QueueStatus::Disabled);
        assert!(audio.is_muted());
        assert_eq!(audio.play(SoundEvent::UiClick), QueueStatus::Disabled);
        assert_eq!(audio.reset(), QueueStatus::Disabled);
        assert!(audio.is_muted());
        assert_eq!(audio.set_muted(false), QueueStatus::Disabled);
        assert!(!audio.is_muted());
    }

    #[test]
    fn worker_mixes_batches_and_mute_flushes_device_and_queue() {
        let (output, records) = mpsc::channel();
        let mut backend = AsyncAudio::with_sink(pack_for_tests(), move || {
            Ok(RecordingSink {
                output,
                pending: false,
            })
        })
        .unwrap();
        let wait = || records.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            backend.submit(&[SoundEvent::Bullet, SoundEvent::UiClick]),
            QueueStatus::Accepted
        );
        assert_eq!(wait(), Recorded::Samples([200, -400]));
        assert_eq!(
            backend.submit(&[SoundEvent::Mute(true), SoundEvent::Bullet]),
            QueueStatus::Accepted
        );
        assert_eq!(wait(), Recorded::Reset);
        assert_eq!(
            backend.submit(&[SoundEvent::Mute(false), SoundEvent::Laser]),
            QueueStatus::Accepted
        );
        assert_eq!(wait(), Recorded::Samples([100, -200]));
        assert_eq!(backend.submit(&[SoundEvent::Reset]), QueueStatus::Accepted);
        assert_eq!(wait(), Recorded::Reset);
        backend.shutdown().unwrap();
        assert!(records.try_recv().is_err());
    }

    #[test]
    fn a_full_queue_drops_stale_cues_and_recovers() {
        let (release, wait) = mpsc::channel();
        let (output, records) = mpsc::channel();
        let mut backend = AsyncAudio::with_sink(pack_for_tests(), move || {
            wait.recv().unwrap();
            Ok(RecordingSink {
                output,
                pending: false,
            })
        })
        .unwrap();
        for _ in 0..QUEUE_CAPACITY {
            assert_eq!(backend.submit(&[SoundEvent::Bullet]), QueueStatus::Accepted);
        }
        assert_eq!(
            backend.submit(&[SoundEvent::Bullet]),
            QueueStatus::Saturated
        );
        release.send(()).unwrap();
        let start = std::time::Instant::now();
        while backend.submit(&[SoundEvent::Explosion]) == QueueStatus::Saturated {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::yield_now();
        }
        assert_eq!(
            records.recv_timeout(Duration::from_secs(2)).unwrap(),
            Recorded::Samples([200, -400])
        );
        backend.shutdown().unwrap();
    }
}
