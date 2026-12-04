//! Per-session interpolation history, turret animation variants, mine blink timers,
//! explosion cues, and authentic 4399 sound cue derivation.

use std::collections::{BTreeMap, BTreeSet};

use tank_core::bullet::{BULLET_LIFETIME, BULLET_MUZZLE_OFFSET};
use tank_core::equipment::ELTOROSPEED;
use tank_core::special::{
    DEATHRAYWARMUPTIME, FRAGFRAGMENTS, GATLINGBULLETS, GATLINGSPINSPEED, GATLING_FIRE_INTERVAL,
    GATLING_SPINDOWN, GATLING_SPREAD_DEG, HOMINGLIFETIME, HOMINGSPEED, MINEDEADLY,
    MINEDETONATETIME, MINEFRAGMENTS, REMOTELIFETIME,
};
use tank_core::{
    Battle, CrateSnapshot, EquipmentSnapshot, Point, ProjectileKind, ProjectileSnapshot,
    RenderSnapshot, TankId, TankInput, TankSnapshot, ToroPhase, WeaponKind,
};

const POSITION_EPSILON: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExplosionCue {
    pub x: f64,
    pub y: f64,
    pub owner: TankId,
    pub kind: &'static str,
}

struct GatlingSoundState {
    started: u64,
    released: Option<u64>,
}

#[derive(Default)]
struct MissileSoundState {
    start: Option<u64>,
    target: Option<TankId>,
    ping_ticks: u32,
}

pub struct FrameTracker {
    pub prev: RenderSnapshot,
    pub curr: RenderSnapshot,
    pub event_seq: u64,
    pub sounds: Vec<&'static str>,
    pub explosions: Vec<ExplosionCue>,
    bullet_lifetimes: Vec<u32>,
    bullet_starts: Vec<Point>,
    projectile_starts: Vec<Option<ProjectileSnapshot>>,
    last_shots: Vec<Option<(WeaponKind, u64)>>,
    gatling_spin_age: Vec<Option<u64>>,
    mine_blink_started: Vec<Option<u64>>,
    laser_ages: Vec<(TankId, u32)>,
    gatling_sound: BTreeMap<TankId, GatlingSoundState>,
    pressed_fire: BTreeSet<TankId>,
    missiles: BTreeMap<(TankId, bool), MissileSoundState>,
    bounce_variant: bool,
    fragment_variant: bool,
    last_fragment_hit: Option<u64>,
}

impl FrameTracker {
    pub fn new(battle: &Battle, initial_seq: u64) -> Self {
        let curr = battle.snapshot();
        let tank_count = curr.tanks().len();
        let mut tracker = Self {
            prev: curr.clone(),
            curr,
            event_seq: initial_seq.max(1),
            sounds: Vec::new(),
            explosions: Vec::new(),
            bullet_lifetimes: battle.bullets().iter().map(|b| b.ticks_left()).collect(),
            bullet_starts: Vec::new(),
            projectile_starts: Vec::new(),
            last_shots: vec![None; tank_count],
            gatling_spin_age: vec![None; tank_count],
            mine_blink_started: Vec::new(),
            laser_ages: Vec::new(),
            gatling_sound: BTreeMap::new(),
            pressed_fire: BTreeSet::new(),
            missiles: BTreeMap::new(),
            bounce_variant: false,
            fragment_variant: false,
            last_fragment_hit: None,
        };
        tracker.sync_mine_timers(None);
        tracker.sync_laser_ages(None);
        tracker
    }

    pub fn reset_to(&mut self, battle: &Battle) {
        let next_seq = self.event_seq.wrapping_add(1).max(1);
        *self = Self::new(battle, next_seq);
    }

    pub fn refresh_sandbox(&mut self, battle: &Battle) {
        if battle.round_number() != self.curr.round_number() || battle.tick() != self.curr.tick() {
            self.reset_to(battle);
            return;
        }
        let next = battle.snapshot();
        if next.projectiles().len() != self.curr.projectiles().len() {
            let mut remaining = next.projectiles().iter().peekable();
            let mut old = self.curr.projectiles().iter();
            self.projectile_starts.retain(|_| {
                let kept = old.next() == remaining.peek().copied();
                if kept {
                    remaining.next();
                }
                kept
            });
        }
        self.curr = next;
        self.last_shots.resize(self.curr.tanks().len(), None);
        self.gatling_spin_age.resize(self.curr.tanks().len(), None);
        for tank in self.curr.tanks() {
            if self.last_shots[tank.id].is_some_and(|(w, _)| w != tank.weapon) {
                self.last_shots[tank.id] = None;
            }
            if tank.weapon != WeaponKind::Gatling {
                self.gatling_spin_age[tank.id] = None;
            }
        }
        self.sounds.clear();
        self.explosions.clear();
        self.event_seq = self.event_seq.wrapping_add(1).max(1);
    }

    pub fn advance(&mut self, battle: &Battle, inputs: &[TankInput]) {
        self.sounds.clear();
        self.explosions.clear();

        if battle.round_number() != self.curr.round_number()
            || self.curr.tick().checked_add(1) != Some(battle.tick())
        {
            self.reset_to(battle);
            return;
        }

        let next = battle.snapshot();
        let prev = std::mem::replace(&mut self.curr, next);
        self.prev = prev;
        self.event_seq = self.event_seq.wrapping_add(1).max(1);

        self.bullet_starts.clear();
        self.projectile_starts.clear();

        let prev_lifetimes = std::mem::take(&mut self.bullet_lifetimes);
        self.bullet_lifetimes
            .extend(battle.bullets().iter().map(|b| b.ticks_left()));

        let tank_count = self.curr.tanks().len();
        self.last_shots.resize(tank_count, None);
        self.gatling_spin_age.resize(tank_count, None);
        for tank in self.curr.tanks() {
            if !tank.alive || self.last_shots[tank.id].is_some_and(|(w, _)| w != tank.weapon) {
                self.last_shots[tank.id] = None;
            }
            if !tank.alive || tank.weapon != WeaponKind::Gatling {
                self.gatling_spin_age[tank.id] = None;
            } else if battle.gatling_state(tank.id).is_some() {
                let age = self.gatling_spin_age[tank.id].map_or(1, |a| a.saturating_add(1));
                self.gatling_spin_age[tank.id] = Some(age);
            } else {
                self.gatling_spin_age[tank.id] = None;
            }
        }

        if self.prev.frozen() {
            self.sync_mine_timers(Some(&self.prev.clone()));
            self.sync_laser_ages(Some(&self.prev.clone()));
            return;
        }

        // 1. Match bullets via lifetime & detect new shots, bounces, expirations
        let prev_snap = self.prev.clone();
        self.match_bullets_and_sounds(battle, &prev_snap, &prev_lifetimes);

        // 2. Match projectiles & detect new shots, bounces, detonations, fragments
        self.match_projectiles_and_sounds(&prev_snap);

        // 3. Detect tank kills -> explosion cues + sounds
        let mut any_tank_killed = false;
        for tank in self.curr.tanks() {
            if !tank.alive
                && prev_snap
                    .tanks()
                    .iter()
                    .any(|old| old.id == tank.id && old.alive)
            {
                any_tank_killed = true;
                self.explosions.push(ExplosionCue {
                    x: tank.pose.position.x,
                    y: tank.pose.position.y,
                    owner: tank.id,
                    kind: "tank",
                });
                self.sounds.push("explosion");
                self.sounds.push("explosion_layer");
            }
        }

        // 4. Lasers
        for laser in self.curr.lasers() {
            let existed = prev_snap
                .lasers()
                .iter()
                .any(|old| old.owner == laser.owner && old.points.len() == laser.points.len());
            if laser.points.len() <= 1 && !existed {
                self.sounds.push("laser");
            }
        }
        self.sync_laser_ages(Some(&prev_snap));

        // 5. Gatling sounds
        self.observe_gatling(&prev_snap, inputs);

        // 6. Missiles (homing / remote)
        self.observe_missiles(&prev_snap, any_tank_killed);

        // 7. Crates
        self.observe_crates(&prev_snap);

        // 8. Mines & mine blink timers
        self.observe_mines(&prev_snap);
        self.sync_mine_timers(Some(&prev_snap));

        // 9. El Toro impacts
        self.observe_toro(&prev_snap);

        // 10. Death rays
        self.observe_death_rays(&prev_snap);

        // 11. Fragment detonations -> explosion cues
        self.observe_detonation_explosions(&prev_snap);

        // Cap bounces per tick to 2 just like desktop audio.rs
        let mut bounces = 0usize;
        self.sounds.retain(|&s| {
            if s == "bounce_0" || s == "bounce_1" {
                bounces += 1;
                bounces <= 2
            } else {
                true
            }
        });

        if self.curr.frozen() {
            self.gatling_sound.clear();
        }
    }

    pub fn bullet_prev_pos(&self, index: usize, curr: Point) -> Point {
        self.bullet_starts.get(index).copied().unwrap_or(curr)
    }

    pub fn projectile_prev(&self, index: usize) -> Option<ProjectileSnapshot> {
        self.projectile_starts.get(index).copied().flatten()
    }

    pub fn prev_tank(&self, id: TankId) -> Option<&TankSnapshot> {
        if self.prev.round_number() == self.curr.round_number()
            && self.prev.tick() != self.curr.tick()
            && !self.prev.frozen()
        {
            self.prev.tanks().get(id)
        } else {
            None
        }
    }

    pub fn prev_crate_scale(&self, item: &CrateSnapshot) -> f64 {
        if self.prev.round_number() != self.curr.round_number()
            || self.prev.tick() == self.curr.tick()
            || self.prev.frozen()
        {
            return item.scale;
        }
        self.prev
            .crates()
            .iter()
            .find(|old| old.position == item.position && old.angle_deg == item.angle_deg)
            .map_or(0.0, |old| old.scale)
    }

    pub fn laser_age(&self, owner: TankId) -> u32 {
        self.laser_ages
            .iter()
            .find(|&&(id, _)| id == owner)
            .map_or(0, |&(_, age)| age)
    }

    pub fn mine_blink_lit(&self, index: usize) -> bool {
        let Some(Some(started)) = self.mine_blink_started.get(index) else {
            return false;
        };
        let elapsed = self.curr.tick().saturating_sub(*started) % 20;
        elapsed < 10
    }

    pub fn turret_variant(&self, tank: &TankSnapshot) -> Option<&'static str> {
        // El Toro uses its own horn overlay, never weapon recoil variants
        if self.curr.equipment().iter().any(|eq| {
            matches!(eq, EquipmentSnapshot::ElToro { owner, .. } if *owner == tank.id)
        }) {
            return None;
        }
        let has_shot = |kind| {
            self.curr
                .projectiles()
                .iter()
                .any(|shot| shot.owner == tank.id && shot.kind == kind)
        };
        let shot_age = self
            .last_shots
            .get(tank.id)
            .copied()
            .flatten()
            .filter(|&(w, _)| w == tank.weapon)
            .map(|(_, t)| self.curr.tick().saturating_sub(t));

        match tank.weapon {
            WeaponKind::Bullet => match shot_age? {
                0 => Some("bullet_recoil"),
                1 => Some("bullet_recover"),
                _ => None,
            },
            WeaponKind::Frag => match shot_age? {
                0 => Some("frag_recoil"),
                1 => Some("frag_recover_1"),
                2 => Some("frag_recover_2"),
                3 => Some("frag_recover_3"),
                _ => None,
            },
            WeaponKind::Gatling => {
                let age = self
                    .gatling_spin_age
                    .get(tank.id)
                    .copied()
                    .flatten()
                    .or(shot_age.filter(|&a| a <= u64::from(GATLING_SPINDOWN)))?;
                match age % 3 {
                    1 => Some("gatling_spin_2"),
                    2 => Some("gatling_spin_3"),
                    _ => None,
                }
            }
            WeaponKind::Homing if has_shot(ProjectileKind::Homing) => Some("homing_spent"),
            WeaponKind::RcMissile if tank.control_locked && has_shot(ProjectileKind::RcMissile) => {
                Some("remote_spent")
            }
            WeaponKind::DeathRay => {
                const FIRING: [&str; 11] = [
                    "death_ray_fire_01",
                    "death_ray_fire_02",
                    "death_ray_fire_03",
                    "death_ray_fire_04",
                    "death_ray_fire_05",
                    "death_ray_fire_06",
                    "death_ray_fire_07",
                    "death_ray_fire_08",
                    "death_ray_fire_09",
                    "death_ray_fire_10",
                    "death_ray_fire_11",
                ];
                let ray = self
                    .curr
                    .death_rays()
                    .iter()
                    .find(|ray| ray.owner == tank.id)?;
                let elapsed = if ray.warmup_left > 0 {
                    DEATHRAYWARMUPTIME.saturating_sub(ray.warmup_left) as usize
                } else {
                    FIRING.len() - 1
                };
                Some(FIRING[elapsed.min(FIRING.len() - 1)])
            }
            _ => None,
        }
    }

    fn emit_bounce_sound(&mut self) {
        emit_bounce(&mut self.bounce_variant, &mut self.sounds);
    }

    fn match_bullets_and_sounds(
        &mut self,
        battle: &Battle,
        prev: &RenderSnapshot,
        prev_lifetimes: &[u32],
    ) {
        let mut prev_used = vec![false; prev.bullets().len()];
        let max_step = 4.5 * (self.curr.scale() / 50.0) * 1.5 + 1.0;

        for (bullet, view) in battle.bullets().iter().zip(self.curr.bullets()) {
            let lifetime = bullet.ticks_left();
            let mut start = view.position;
            let mut matched_prev = None;
            if lifetime < BULLET_LIFETIME {
                let target_prev_life = lifetime + 1;
                if let Some((idx, old)) = prev
                    .bullets()
                    .iter()
                    .enumerate()
                    .zip(prev_lifetimes.iter().copied())
                    .find(|&((idx, old), pl)| {
                        !prev_used[idx] && old.owner == view.owner && pl == target_prev_life
                    })
                    .map(|((idx, old), _)| (idx, old))
                {
                    prev_used[idx] = true;
                    matched_prev = Some(*old);
                    let d = dist(old.position, view.position);
                    if d <= max_step {
                        start = old.position;
                    }
                }
            } else {
                // Brand new bullet fired this tick!
                self.sounds.push("bullet");
                if view.owner < self.last_shots.len() {
                    if let Some(t) = self.curr.tanks().get(view.owner) {
                        if t.alive && t.weapon == WeaponKind::Bullet {
                            self.last_shots[view.owner] =
                                Some((WeaponKind::Bullet, self.curr.tick()));
                        }
                    }
                }
            }
            if let Some(old) = matched_prev {
                if velocity_changed(old.velocity, view.velocity) {
                    emit_bounce(&mut self.bounce_variant, &mut self.sounds);
                }
            }
            self.bullet_starts.push(start);
        }

        // Expired bullets -> poof
        for (idx, _old) in prev.bullets().iter().enumerate() {
            if !prev_used[idx] && prev_lifetimes.get(idx).copied() == Some(1) {
                self.sounds.push("poof");
            }
        }
    }

    fn match_projectiles_and_sounds(&mut self, prev: &RenderSnapshot) {
        let curr_proj = self.curr.projectiles();
        let prev_proj = prev.projectiles();
        self.projectile_starts.resize(curr_proj.len(), None);

        let homing_reach = HOMINGSPEED * self.curr.scale() / 50.0;
        match_projectiles(
            prev_proj,
            curr_proj,
            &mut self.projectile_starts,
            homing_reach,
            |shot| gatling_at_muzzle(shot, &self.curr),
        );

        let tick = self.curr.tick();
        for (idx, shot) in curr_proj.iter().enumerate() {
            if let Some(old) = self.projectile_starts[idx] {
                if shot.kind != ProjectileKind::Fragment {
                    // Check wall/shield reflection bounce
                    if shot.kind == ProjectileKind::FragBomb
                        || shot.kind == ProjectileKind::Gatling
                    {
                        if velocity_changed(old.velocity, shot.velocity) {
                            emit_bounce(&mut self.bounce_variant, &mut self.sounds);
                        }
                    } else if matches!(shot.kind, ProjectileKind::Homing | ProjectileKind::RcMissile)
                        && (old.velocity.x * shot.velocity.x < -0.5
                            || old.velocity.y * shot.velocity.y < -0.5)
                    {
                        emit_bounce(&mut self.bounce_variant, &mut self.sounds);
                    }
                } else if shot.opacity < 1.0 && (old.opacity - 1.0).abs() < 1e-6 {
                    // Fragment just hit a wall and started fading
                    if self.last_fragment_hit.map_or(true, |last| tick - last >= 2) {
                        self.last_fragment_hit = Some(tick);
                        self.fragment_variant = !self.fragment_variant;
                        self.sounds.push(if self.fragment_variant {
                            "fragment_hit_0"
                        } else {
                            "fragment_hit_1"
                        });
                    }
                }
            } else {
                // Newly spawned projectile
                match shot.kind {
                    ProjectileKind::FragBomb => {
                        self.sounds.push("frag_fire");
                        if shot.owner < self.last_shots.len() {
                            self.last_shots[shot.owner] = Some((WeaponKind::Frag, tick));
                        }
                    }
                    ProjectileKind::Gatling => {
                        if shot.owner < self.last_shots.len() {
                            self.last_shots[shot.owner] = Some((WeaponKind::Gatling, tick));
                        }
                    }
                    _ => {}
                }
            }
        }

        // Frag bomb disappeared -> burst sound
        for old in prev_proj {
            if old.kind == ProjectileKind::FragBomb
                && !curr_proj
                    .iter()
                    .any(|s| s.kind == ProjectileKind::FragBomb && s.owner == old.owner)
            {
                self.sounds.push("burst");
            }
        }
    }

    fn observe_gatling(&mut self, prev: &RenderSnapshot, inputs: &[TankInput]) {
        let tick = self.curr.tick();
        for tank in self.curr.tanks() {
            let owner = tank.id;
            let held = inputs.get(owner).is_some_and(|i| i.fire);
            let pulled = held && !self.pressed_fire.contains(&owner);
            if held {
                self.pressed_fire.insert(owner);
            } else {
                self.pressed_fire.remove(&owner);
            }

            if let Some(ctrl) = self.gatling_sound.get_mut(&owner) {
                if !tank.alive
                    || (tank.weapon != WeaponKind::Gatling && ctrl.released.is_none())
                {
                    self.gatling_sound.remove(&owner);
                } else if let Some(end) = ctrl.released {
                    if tick >= end {
                        self.gatling_sound.remove(&owner);
                    }
                } else if !held {
                    let spin_ticks =
                        (tick - ctrl.started - 1).min(u64::from(GATLINGSPINSPEED)) as u32;
                    self.sounds.push("gatling_stop");
                    ctrl.released = Some(tick + u64::from(spin_ticks + GATLING_SPINDOWN - 1));
                } else {
                    let age = tick - ctrl.started;
                    let spin_edge = u64::from(GATLINGSPINSPEED - 1);
                    let interval = u64::from(GATLING_FIRE_INTERVAL);
                    if age == spin_edge {
                        self.sounds.push("gatling_motor");
                    } else if age > spin_edge {
                        let firing_ticks = age - spin_edge;
                        if firing_ticks <= interval * u64::from(GATLINGBULLETS)
                            && firing_ticks % interval == 0
                        {
                            self.sounds.push("gatling_shot");
                        }
                    }
                }
            } else if pulled
                && tank.alive
                && tank.weapon == WeaponKind::Gatling
                && !prev.equipment().iter().any(|eq| {
                    matches!(eq, EquipmentSnapshot::ElToro { owner: id, .. } if *id == owner)
                })
            {
                self.gatling_sound.insert(
                    owner,
                    GatlingSoundState {
                        started: tick,
                        released: None,
                    },
                );
                self.sounds.push("gatling_start");
            }
        }
    }

    fn observe_missiles(&mut self, prev: &RenderSnapshot, any_tank_killed: bool) {
        let tick = self.curr.tick();
        let mut active = BTreeSet::new();
        for shot in self.curr.projectiles() {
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
                state.start = Some(tick);
                self.sounds.push("homing_fire");
            }
            if remote {
                if state
                    .start
                    .is_some_and(|start| tick >= start + 3 && (tick - start - 3) % 38 == 0)
                {
                    self.sounds.push("remote_signal");
                }
            } else if shot.homing_active {
                if let Some(target) = shot.homing_target {
                    if state.target != Some(target) {
                        state.target = Some(target);
                        self.sounds.push("homing_lock");
                    }
                    state.ping_ticks += 1;
                    let target_pos = self
                        .curr
                        .tanks()
                        .get(target)
                        .map_or(shot.position, |t| t.pose.position);
                    let cell_dist =
                        dist(shot.position, target_pos) / self.curr.scale().max(1.0);
                    if f64::from(state.ping_ticks) > (cell_dist + 1.0) * 4.0 {
                        state.ping_ticks = 0;
                        self.sounds.push("homing_ping");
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
            if !active.contains(&key) {
                let lifetime = if remote {
                    REMOTELIFETIME
                } else {
                    HOMINGLIFETIME
                };
                if any_tank_killed {
                    self.explosions.push(ExplosionCue {
                        x: old.position.x,
                        y: old.position.y,
                        owner: old.owner,
                        kind: "missile",
                    });
                } else if self
                    .missiles
                    .get(&key)
                    .and_then(|s| s.start)
                    .is_some_and(|start| tick.saturating_sub(start) >= u64::from(lifetime))
                {
                    self.sounds.push("poof");
                }
            }
        }
        self.missiles.retain(|key, _| active.contains(key));
    }

    fn observe_crates(&mut self, prev: &RenderSnapshot) {
        for item in self.curr.crates() {
            match prev
                .crates()
                .iter()
                .find(|old| old.position == item.position && old.angle_deg == item.angle_deg)
            {
                None => self.sounds.push("crate_spawn"),
                Some(old) if !old.landed && item.landed => self.sounds.push("crate_land"),
                _ => {}
            }
        }
        for old in prev.crates() {
            if !self
                .curr
                .crates()
                .iter()
                .any(|item| item.position == old.position && item.angle_deg == old.angle_deg)
            {
                self.sounds.push("ui_click");
            }
        }
    }

    fn observe_mines(&mut self, prev: &RenderSnapshot) {
        let mut matched = vec![false; self.curr.mines().len()];
        for old in prev.mines() {
            let candidate = self
                .curr
                .mines()
                .iter()
                .enumerate()
                .filter(|&(i, mine)| {
                    let next_cd = old.detonation_left.map(|left| left.saturating_sub(1));
                    let starting_cd = old.armed
                        && old.detonation_left.is_none()
                        && mine.detonation_left == Some(MINEDETONATETIME - 1);
                    !matched[i]
                        && mine.owner == old.owner
                        && mine.angle_deg == old.angle_deg
                        && mine.deadly_delay == old.deadly_delay.saturating_sub(1)
                        && (!old.settled || mine.position == old.position)
                        && (mine.detonation_left == next_cd || starting_cd)
                })
                .min_by(|(_, a), (_, b)| {
                    dist(a.position, old.position).total_cmp(&dist(b.position, old.position))
                });
            if let Some((i, mine)) = candidate {
                matched[i] = true;
                if !old.settled && mine.settled {
                    self.sounds.push("mine_land");
                }
                if old.deadly_delay == 2 && mine.deadly_delay == 1 {
                    self.sounds.push("mine_activate");
                }
                if !old.armed && mine.armed {
                    self.sounds.push("mine_arm");
                }
                if old.detonation_left.is_none() && mine.detonation_left.is_some() {
                    self.sounds.push("mine_countdown");
                }
            } else if old.detonation_left == Some(1) {
                self.sounds.push("burst");
            }
        }
        for (i, mine) in self.curr.mines().iter().enumerate() {
            if !matched[i] && mine.deadly_delay == MINEDEADLY {
                self.sounds.push("bullet");
            }
        }
    }

    fn observe_toro(&mut self, prev: &RenderSnapshot) {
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
            let remaining = self.curr.equipment().iter().find_map(|eq| match *eq {
                EquipmentSnapshot::ElToro {
                    owner: id,
                    impacts_left,
                    ..
                } if id == owner => Some(impacts_left),
                _ => None,
            });
            if let Some(remaining) = remaining {
                for _ in 0..impacts_left.saturating_sub(remaining) {
                    self.emit_bounce_sound();
                }
                continue;
            }
            if !self
                .curr
                .tanks()
                .iter()
                .any(|t| t.id == owner && t.alive)
            {
                continue;
            }
            let stopped_at_wall = self.curr.toro_trails().iter().any(|trail| {
                if trail.owner != owner || trail.age != 0 {
                    return false;
                }
                let [start, end, _, _] = trail.corners;
                let step = ELTOROSPEED * self.curr.scale() / 50.0;
                dist(start, end) < step - 1e-7
                    || (impacts_left > 1 && phase != (ToroPhase::Running { ticks_left: 1 }))
            });
            if stopped_at_wall {
                self.sounds.push("burst");
            } else if impacts_left == 1 && phase != (ToroPhase::Running { ticks_left: 1 }) {
                self.emit_bounce_sound();
            }
        }
    }

    fn observe_death_rays(&mut self, prev: &RenderSnapshot) {
        for ray in self.curr.death_rays() {
            let old = prev.death_rays().iter().find(|o| o.owner == ray.owner);
            if old.is_none() && ray.warmup_left > 0 {
                self.sounds.push("death_ray_charge");
            } else if old.is_some_and(|o| o.warmup_left > 0) && ray.warmup_left == 0 {
                self.sounds.push("death_ray_fire");
            }
        }
    }

    fn observe_detonation_explosions(&mut self, prev: &RenderSnapshot) {
        let min_batch = FRAGFRAGMENTS.min(MINEFRAGMENTS);
        for batch in self.curr.projectiles().chunk_by(|a, b| {
            a.owner == b.owner && a.kind == b.kind && a.position == b.position
        }) {
            let shot = &batch[0];
            if shot.kind == ProjectileKind::Fragment
                && batch.len() >= min_batch
                && !prev.projectiles().iter().any(|old| {
                    old.kind == shot.kind
                        && old.owner == shot.owner
                        && old.position == shot.position
                })
            {
                let from_mine = prev.mines().iter().any(|m| {
                    m.owner == shot.owner
                        && m.detonation_left == Some(1)
                        && dist(m.position, shot.position) <= 2.0
                });
                self.explosions.push(ExplosionCue {
                    x: shot.position.x,
                    y: shot.position.y,
                    owner: shot.owner,
                    kind: if from_mine { "mine" } else { "frag" },
                });
            }
        }
    }

    fn sync_mine_timers(&mut self, previous: Option<&RenderSnapshot>) {
        let tick = self.curr.tick();
        let prev_tick = previous.map_or(tick, RenderSnapshot::tick);
        let old_mines = previous.map_or(&[][..], RenderSnapshot::mines);
        let mut old = old_mines
            .iter()
            .zip(self.mine_blink_started.iter().copied());
        self.mine_blink_started = self
            .curr
            .mines()
            .iter()
            .map(|mine| {
                (mine.deadly_delay <= 1).then(|| {
                    let mut candidates = old.clone();
                    let matched = candidates.find(|(prior, _)| {
                        prior.owner == mine.owner
                            && prior.position == mine.position
                            && prior.angle_deg == mine.angle_deg
                            && prior.detonation_left.is_none_or(|left| {
                                mine.detonation_left.is_some_and(|new| new <= left)
                            })
                    });
                    if let Some((prior, started)) = matched {
                        old = candidates;
                        let delay = u64::from(prior.deadly_delay.saturating_sub(1));
                        return started.unwrap_or((prev_tick + delay).min(tick));
                    }
                    tick
                })
            })
            .collect();
    }

    fn sync_laser_ages(&mut self, previous: Option<&RenderSnapshot>) {
        let old_ages = std::mem::take(&mut self.laser_ages);
        for laser in self.curr.lasers() {
            let age = if previous.is_some() {
                old_ages
                    .iter()
                    .find(|&&(id, _)| id == laser.owner)
                    .map_or(0, |&(_, a)| a.saturating_add(1))
            } else {
                0
            };
            self.laser_ages.push((laser.owner, age));
        }
    }
}

fn emit_bounce(variant: &mut bool, sounds: &mut Vec<&'static str>) {
    *variant = !*variant;
    sounds.push(if *variant { "bounce_0" } else { "bounce_1" });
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
        .map(|velocity| squared_length(difference(displacement, velocity)))
        .min_by(f64::total_cmp)
}
