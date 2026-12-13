//! High-refresh render interpolation between 25 Hz logical snapshots (`2af1767` port).
//!
//! Matches ordinary bullets deterministically by `(owner, ticks_left + 1)`, matches special
//! flights by global error-sorted prediction while excluding fresh blast batches and muzzle
//! births, interpolates angles along the shortest arc, and resets previous state on round
//! changes or tick rollbacks.

use tank_core::bullet::{BULLET_LIFETIME, BULLET_MUZZLE_OFFSET};
use tank_core::special::{FRAGFRAGMENTS, GATLING_SPREAD_DEG, HOMINGSPEED, MINEFRAGMENTS};
use tank_core::{
    Battle, BulletSnapshot, CrateSnapshot, Point, ProjectileKind, ProjectileSnapshot,
    RenderSnapshot, TankPose,
};

const POSITION_EPSILON: f64 = 1e-6;

pub type Snapshots = Interpolator;

/// Simulation snapshots and entity correspondences computed once per 25 Hz tick.
#[derive(Clone, Debug)]
pub struct Interpolator {
    prev_snapshot: RenderSnapshot,
    curr_snapshot: RenderSnapshot,
    prev_bullet_lifetimes: Vec<u32>,
    bullet_lifetimes: Vec<u32>,
    bullet_starts: Vec<Point>,
    projectile_starts: Vec<Option<ProjectileSnapshot>>,
    snapped_tanks: u16,
}

impl Interpolator {
    pub fn new(battle: &Battle) -> Self {
        let curr_snapshot = battle.snapshot();
        let lifetimes: Vec<u32> = battle.bullets().iter().map(|b| b.ticks_left()).collect();
        Self {
            prev_snapshot: curr_snapshot.clone(),
            curr_snapshot,
            prev_bullet_lifetimes: lifetimes.clone(),
            bullet_lifetimes: lifetimes,
            bullet_starts: Vec::new(),
            projectile_starts: Vec::new(),
            snapped_tanks: 0,
        }
    }

    pub fn from_snapshot(snapshot: RenderSnapshot) -> Self {
        Self {
            prev_snapshot: snapshot.clone(),
            curr_snapshot: snapshot,
            prev_bullet_lifetimes: Vec::new(),
            bullet_lifetimes: Vec::new(),
            bullet_starts: Vec::new(),
            projectile_starts: Vec::new(),
            snapped_tanks: 0,
        }
    }

    /// Stamps the display-only seat colors (from `bot.json`) on both snapshots. Later ticks keep
    /// them, because each new snapshot is refreshed in place from one already stamped.
    pub fn set_seat_palette(&mut self, palette: Option<[u8; tank_core::MAX_TANKS]>) {
        self.prev_snapshot.set_seat_palette(palette);
        self.curr_snapshot.set_seat_palette(palette);
    }

    pub fn current(&self) -> &RenderSnapshot {
        &self.curr_snapshot
    }

    pub fn previous(&self) -> &RenderSnapshot {
        &self.prev_snapshot
    }

    /// Marks `tank_id` (`0..16`) so its pose snaps to current without interpolating from `previous`
    /// during the current tick interval (used when reviving a tank in continuous benchmark mode).
    pub fn snap_tank(&mut self, tank_id: usize) {
        if tank_id < 16 {
            self.snapped_tanks |= 1u16 << tank_id;
        }
    }

    pub fn refresh_sandbox(&mut self, battle: &Battle) {
        if battle.round_number() != self.curr_snapshot.round_number()
            || battle.tick() != self.curr_snapshot.tick()
        {
            let palette = self.curr_snapshot.seat_palette_all();
            *self = Self::new(battle);
            self.set_seat_palette(palette);
            return;
        }
        let mut next = self.curr_snapshot.clone();
        battle.snapshot_into(&mut next);
        // Equipping a weapon may remove an active remote without advancing the tick.
        // Carry the other flights' existing correspondences across that removal.
        if next.projectiles().len() != self.curr_snapshot.projectiles().len() {
            let mut remaining = next.projectiles().iter().peekable();
            let mut old = self.curr_snapshot.projectiles().iter();
            self.projectile_starts.retain(|_| {
                let kept = old.next() == remaining.peek().copied();
                if kept {
                    remaining.next();
                }
                kept
            });
            if self.projectile_starts.len() < next.projectiles().len() {
                self.projectile_starts.resize(next.projectiles().len(), None);
            }
        }
        if next.bullets().len() != self.curr_snapshot.bullets().len() {
            self.bullet_starts.clear();
            if !self.prev_snapshot.frozen() && self.prev_snapshot.tick() != next.tick() {
                for (bullet, view) in battle.bullets().iter().zip(next.bullets()) {
                    let mut start = view.position;
                    if bullet.ticks_left() < BULLET_LIFETIME {
                        let previous_lifetime = bullet.ticks_left() + 1;
                        start = self
                            .prev_snapshot
                            .bullets()
                            .iter()
                            .zip(&self.prev_bullet_lifetimes)
                            .find(|(previous, lifetime)| {
                                previous.owner == view.owner && **lifetime == previous_lifetime
                            })
                            .map_or(start, |(previous, _)| previous.position);
                    }
                    self.bullet_starts.push(start);
                }
            }
            self.bullet_lifetimes.clear();
            self.bullet_lifetimes
                .extend(battle.bullets().iter().map(|b| b.ticks_left()));
        }
        self.curr_snapshot = next;
    }

    pub fn advance(&mut self, battle: &Battle) {
        if battle.round_number() != self.curr_snapshot.round_number()
            || self.curr_snapshot.tick().checked_add(1) != Some(battle.tick())
        {
            let palette = self.curr_snapshot.seat_palette_all();
            *self = Self::new(battle);
            self.set_seat_palette(palette);
            return;
        }
        self.snapped_tanks = 0;
        self.bullet_starts.clear();
        self.projectile_starts.clear();

        // Reuse `prev_snapshot`'s internal Vec allocations for the new current snapshot.
        let mut next = std::mem::replace(&mut self.prev_snapshot, self.curr_snapshot.clone());
        battle.snapshot_into(&mut next);
        let last = &self.prev_snapshot;

        if !last.frozen() {
            for (bullet, view) in battle.bullets().iter().zip(next.bullets()) {
                // New shots retain their full lifetime at the muzzle. Older shots
                // age together, so `(owner, ticks_left + 1)` is unique even after removals.
                let mut start = view.position;
                if bullet.ticks_left() < BULLET_LIFETIME {
                    let previous_lifetime = bullet.ticks_left() + 1;
                    start = last
                        .bullets()
                        .iter()
                        .zip(&self.bullet_lifetimes)
                        .find(|(previous, lifetime)| {
                            previous.owner == view.owner && **lifetime == previous_lifetime
                        })
                        .map_or(start, |(previous, _)| previous.position);
                }
                self.bullet_starts.push(start);
            }
            self.projectile_starts
                .resize(next.projectiles().len(), None);
            match_projectiles(
                last.projectiles(),
                next.projectiles(),
                &mut self.projectile_starts,
                HOMINGSPEED * next.scale() / 50.0,
                |projectile| gatling_at_muzzle(projectile, &next),
            );
        }
        self.prev_bullet_lifetimes.clear();
        self.prev_bullet_lifetimes
            .extend_from_slice(&self.bullet_lifetimes);
        self.bullet_lifetimes.clear();
        self.bullet_lifetimes
            .extend(battle.bullets().iter().map(|b| b.ticks_left()));
        self.curr_snapshot = next;
    }

    /// Advances interpolation from a standalone `RenderSnapshot` (e.g. network spectator or replay).
    /// Resets previous state automatically when `round_number` changes or `tick` is non-consecutive.
    pub fn advance_snapshot(&mut self, next: RenderSnapshot) {
        if next.round_number() != self.curr_snapshot.round_number()
            || self.curr_snapshot.tick().checked_add(1) != Some(next.tick())
        {
            *self = Self::from_snapshot(next);
            return;
        }
        self.snapped_tanks = 0;
        self.bullet_starts.clear();
        self.projectile_starts.clear();
        self.prev_bullet_lifetimes.clear();
        self.bullet_lifetimes.clear();

        let last = &self.curr_snapshot;
        if !last.frozen() {
            match_ordinary_bullets_without_lifetimes(
                last.bullets(),
                next.bullets(),
                &next,
                &mut self.bullet_starts,
            );
            self.projectile_starts
                .resize(next.projectiles().len(), None);
            match_projectiles(
                last.projectiles(),
                next.projectiles(),
                &mut self.projectile_starts,
                HOMINGSPEED * next.scale() / 50.0,
                |projectile| gatling_at_muzzle(projectile, &next),
            );
        }
        self.prev_snapshot = std::mem::replace(&mut self.curr_snapshot, next);
    }

    pub fn frame(&self, alpha: f64) -> RenderFrame<'_> {
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha >= 1.0
            || alpha.is_nan()
            || self.prev_snapshot.frozen()
            || self.prev_snapshot.tick() == self.curr_snapshot.tick()
        {
            return RenderFrame::still(&self.curr_snapshot);
        }
        RenderFrame {
            snapshot: &self.curr_snapshot,
            previous: Some(&self.prev_snapshot),
            bullet_starts: &self.bullet_starts,
            projectile_starts: &self.projectile_starts,
            alpha,
            snapped_tanks: self.snapped_tanks,
            instant_aim: None,
        }
    }

    pub fn frame_f32(&self, alpha: f32) -> RenderFrame<'_> {
        self.frame(f64::from(alpha))
    }
}

fn match_ordinary_bullets_without_lifetimes(
    previous: &[BulletSnapshot],
    current: &[BulletSnapshot],
    next_snapshot: &RenderSnapshot,
    starts: &mut Vec<Point>,
) {
    starts.clear();
    starts.extend(current.iter().map(|b| b.position));
    if previous.is_empty() || current.is_empty() {
        return;
    }
    let mut candidates = Vec::new();
    for (idx, cur) in current.iter().enumerate() {
        if bullet_at_muzzle(cur, next_snapshot) {
            continue;
        }
        for (old_idx, old) in previous.iter().enumerate() {
            if old.owner != cur.owner {
                continue;
            }
            let disp = difference(cur.position, old.position);
            let reach = squared_length(cur.velocity)
                .max(squared_length(old.velocity))
                .sqrt();
            if squared_length(disp) > (reach + POSITION_EPSILON).powi(2) {
                continue;
            }
            let mid = point(old.velocity, cur.velocity, 0.5);
            let err = [old.velocity, mid, cur.velocity]
                .into_iter()
                .map(|v| squared_length(difference(disp, v)))
                .min_by(f64::total_cmp)
                .unwrap_or(0.0);
            candidates.push((err, idx, old_idx));
        }
    }
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut used_cur = vec![false; current.len()];
    let mut used_old = vec![false; previous.len()];
    for (_, idx, old_idx) in candidates {
        if !used_cur[idx] && !used_old[old_idx] {
            starts[idx] = previous[old_idx].position;
            used_cur[idx] = true;
            used_old[old_idx] = true;
        }
    }
}

fn bullet_at_muzzle(bullet: &BulletSnapshot, snapshot: &RenderSnapshot) -> bool {
    let Some(tank) = snapshot.tanks().get(bullet.owner) else {
        return false;
    };
    let pose = tank.pose;
    let (sin, cos) = pose.angle_deg.to_radians().sin_cos();
    let offset = snapshot.scale() * BULLET_MUZZLE_OFFSET;
    let muzzle = Point::new(
        pose.position.x + sin * offset,
        pose.position.y - cos * offset,
    );
    squared_length(difference(bullet.position, muzzle)) <= POSITION_EPSILON.powi(2)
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
    // Explosions append whole batches at a shared, stationary origin. Keep these
    // at that origin even if older fragments from another blast are nearby.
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
    // Resolve the strongest matches across the whole frame first.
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
        // An active fragment spins 25–49 degrees per tick, including its wall contact tick.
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
    // Steering and reflections change the velocity during a tick. Test the
    // endpoint velocities and a midpoint blend, which also covers straight flight.
    let middle = point(old.velocity, current.velocity, 0.5);
    [old.velocity, middle, current.velocity]
        .into_iter()
        .map(|velocity| squared_length(difference(displacement, velocity)))
        .min_by(f64::total_cmp)
}

fn difference(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn squared_length(vector: Point) -> f64 {
    vector.x * vector.x + vector.y * vector.y
}

#[derive(Clone, Copy, Debug)]
pub struct RenderFrame<'a> {
    pub snapshot: &'a RenderSnapshot,
    previous: Option<&'a RenderSnapshot>,
    bullet_starts: &'a [Point],
    projectile_starts: &'a [Option<ProjectileSnapshot>],
    alpha: f64,
    snapped_tanks: u16,
    instant_aim: Option<(usize, f64)>,
}

impl<'a> RenderFrame<'a> {
    pub fn still(snapshot: &'a RenderSnapshot) -> Self {
        Self {
            snapshot,
            previous: None,
            bullet_starts: &[],
            projectile_starts: &[],
            alpha: 1.0,
            snapped_tanks: 0,
            instant_aim: None,
        }
    }

    /// Overrides the rendered visual heading of human-controlled `slot` with `angle_deg` at
    /// display refresh rate (60/120/144 Hz) when the tank is alive, unfrozen, and not control-locked,
    /// eliminating the 40–80 ms linear angular sweep lag under 4399 classic unlimited-angular-velocity
    /// mouse / touch aiming while keeping `(x, y)` position smoothly interpolated.
    pub fn with_instant_aim(mut self, slot: usize, angle_deg: f64) -> Self {
        if angle_deg.is_finite() {
            self.instant_aim = Some((slot, angle_deg));
        }
        self
    }

    pub fn with_instant_aim_opt(mut self, aim: Option<(usize, f64)>) -> Self {
        if let Some((slot, deg)) = aim {
            if deg.is_finite() {
                self.instant_aim = Some((slot, deg));
            }
        }
        self
    }

    pub fn alpha(self) -> f64 {
        self.alpha
    }

    pub fn tank_pose(self, id: usize, current: TankPose) -> TankPose {
        let mut pose = if id < 16 && (self.snapped_tanks & (1u16 << id)) != 0 {
            current
        } else {
            let previous = self.previous.and_then(|s| s.tanks().get(id));
            previous
                .filter(|tank| tank.alive)
                .map_or(current, |tank| TankPose {
                    position: point(tank.pose.position, current.position, self.alpha),
                    angle_deg: angle(tank.pose.angle_deg, current.angle_deg, self.alpha),
                })
        };
        if let Some((aim_slot, live_deg)) = self.instant_aim {
            if aim_slot == id
                && !self.snapshot.frozen()
                && self
                    .snapshot
                    .tanks()
                    .get(id)
                    .is_some_and(|t| t.alive && !t.control_locked)
            {
                pose.angle_deg = live_deg.rem_euclid(360.0);
            }
        }
        pose
    }

    pub fn bullet_position(self, index: usize, current: Point) -> Point {
        self.bullet_starts
            .get(index)
            .map_or(current, |&start| point(start, current, self.alpha))
    }

    pub fn projectile(self, index: usize, current: ProjectileSnapshot) -> ProjectileSnapshot {
        let Some(Some(previous)) = self.projectile_starts.get(index) else {
            return current;
        };
        ProjectileSnapshot {
            position: point(previous.position, current.position, self.alpha),
            angle_deg: angle(previous.angle_deg, current.angle_deg, self.alpha),
            opacity: lerp(previous.opacity, current.opacity, self.alpha),
            ..current
        }
    }

    pub fn crate_scale(self, current: &CrateSnapshot) -> f64 {
        self.previous.map_or(current.scale, |snapshot| {
            let previous = snapshot.crates().iter().find(|item| {
                item.position == current.position && item.angle_deg == current.angle_deg
            });
            lerp(
                previous.map_or(0.0, |item| item.scale),
                current.scale,
                self.alpha,
            )
        })
    }
}

pub fn lerp(from: f64, to: f64, alpha: f64) -> f64 {
    from + (to - from) * alpha
}

pub fn point(from: Point, to: Point, alpha: f64) -> Point {
    Point::new(lerp(from.x, to.x, alpha), lerp(from.y, to.y, alpha))
}

pub fn angle(from: f64, to: f64, alpha: f64) -> f64 {
    (from + angle_delta(from, to) * alpha).rem_euclid(360.0)
}

pub fn angle_delta(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::crate_pickup::CRATE_TARGET_SCALE;
    use tank_core::{BattleSettings, Cell, Maze, TankInput, WeaponKind};

    const IDLE: TankInput = TankInput {
        forward: false,
        backward: false,
        left: false,
        right: false,
        fire: false,
    };
    const FIRE: TankInput = TankInput { fire: true, ..IDLE };

    fn corridor_battle() -> Battle {
        let passages = (1..12)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .chain([(Cell::new(0, 0), Cell::new(0, 1))])
            .collect::<Vec<_>>();
        let maze = Maze::from_passages(12, 2, &passages).unwrap();
        let spawns = [(Cell::new(0, 0), 90.0), (Cell::new(11, 1), 270.0)]
            .map(|(cell, angle)| TankPose::new(maze.cell_center(cell).unwrap(), angle));
        Battle::new(maze, BattleSettings::default(), &spawns).unwrap()
    }

    #[test]
    fn interpolates_the_shortest_arc_and_linear_position() {
        assert_eq!(angle(355.0, 5.0, 0.5), 0.0);
        assert_eq!(angle(5.0, 355.0, 0.25), 2.5);
        assert_eq!(angle(179.0, -179.0, 0.5), 180.0);
        assert_eq!(angle(-179.0, 179.0, 0.75), 179.5);
        let mut last = 177.0;
        for [from, to] in [[177.0, 179.0], [179.0, -179.0], [-179.0, -177.0]] {
            for alpha in [0.25, 0.5, 0.75, 1.0] {
                let heading = angle(from, to, alpha);
                assert_eq!(angle_delta(last, heading), 0.5);
                last = heading;
            }
        }
        assert_eq!(
            point(Point::new(2.0, 6.0), Point::new(10.0, 2.0), 0.25),
            Point::new(4.0, 5.0)
        );
    }

    #[test]
    fn snapshots_interpolate_tanks_and_existing_bullets_then_snap_on_restart_or_rollback() {
        let maze = Maze::from_passages(3, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let spawns = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|cell| TankPose::new(maze.cell_center(cell).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let early_state = battle.to_state_bytes();
        let mut snapshots = Interpolator::new(&battle);
        let idle = TankInput::default();
        battle
            .step(&[
                TankInput {
                    fire: true,
                    forward: true,
                    ..idle
                },
                idle,
            ])
            .unwrap();
        snapshots.advance(&battle);
        let first = snapshots.current().bullets()[0].position;
        assert_eq!(snapshots.frame(0.0).bullet_position(0, first), first);
        battle
            .step(&[
                TankInput {
                    backward: true,
                    ..idle
                },
                idle,
            ])
            .unwrap();
        snapshots.advance(&battle);
        let frame = snapshots.frame(0.5);
        let last = frame.snapshot.bullets()[0].position;
        assert_ne!(first, last);
        assert_eq!(frame.bullet_position(0, last), point(first, last, 0.5));
        let pose = frame.snapshot.tanks()[0].pose;
        assert!(frame.tank_pose(0, pose).position.x > pose.position.x);
        let crate_view = CrateSnapshot {
            position: first,
            angle_deg: 8.0,
            scale: 0.6,
            landed: false,
        };
        assert_eq!(frame.crate_scale(&crate_view), 0.3);
        assert_eq!(snapshots.frame(-0.5).bullet_position(0, last), first);
        for alpha in [1.5, f64::NAN] {
            assert_eq!(snapshots.frame(alpha).bullet_position(0, last), last);
        }

        // Tick rollback resets previous state cleanly without ghost interpolation.
        let rewound = Battle::from_state_bytes(&early_state).unwrap();
        snapshots.advance(&rewound);
        assert_eq!(snapshots.current().tick(), 0);
        assert!(snapshots.frame(0.5).previous.is_none());

        battle.restart_round().unwrap();
        snapshots.refresh_sandbox(&battle);
        let frame = snapshots.frame(0.0);
        let pose = frame.snapshot.tanks()[0].pose;
        assert_eq!(frame.tank_pose(0, pose), pose);
        assert_eq!(frame.crate_scale(&crate_view), 0.6);
    }

    #[test]
    fn automatic_round_change_discards_tank_projectile_and_crate_history() {
        let passages = (1..64)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect::<Vec<_>>();
        let maze = Maze::from_passages(64, 1, &passages).unwrap();
        let spawn = TankPose::new(maze.cell_center(Cell::new(26, 0)).unwrap(), 90.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[spawn]).unwrap();
        let mut snapshots = Interpolator::new(&battle);
        for _ in 0..tank_core::battle::AFTERMATH_TICKS - 3 {
            battle.step(&[IDLE]).unwrap();
            snapshots.advance(&battle);
        }
        assert!(battle.debug_spawn_crate());
        snapshots.refresh_sandbox(&battle);
        battle.step(&[FIRE]).unwrap();
        snapshots.advance(&battle);
        assert!(battle.debug_set_weapon(0, WeaponKind::Homing));
        snapshots.refresh_sandbox(&battle);
        battle.step(&[IDLE]).unwrap();
        snapshots.advance(&battle);
        battle.step(&[FIRE]).unwrap();
        snapshots.advance(&battle);
        let frozen = snapshots.current().clone();
        assert!(frozen.frozen());
        assert!(!frozen.bullets().is_empty());
        assert!(!frozen.projectiles().is_empty());
        assert!(frozen.crates()[0].scale > 0.0);

        while battle.round_number() == frozen.round_number() {
            battle.step(&[IDLE]).unwrap();
            if battle.round_number() != frozen.round_number() {
                assert!(battle.debug_spawn_crate());
            }
            snapshots.advance(&battle);
        }
        let fresh = battle.snapshot();
        assert_ne!(frozen.tanks()[0].pose, fresh.tanks()[0].pose);
        assert!(snapshots.bullet_lifetimes.is_empty());
        assert!(snapshots.bullet_starts.is_empty());
        assert!(snapshots.projectile_starts.is_empty());
        for alpha in [0.0, 0.5, 1.0] {
            let frame = snapshots.frame(alpha);
            assert_eq!(frame.snapshot, &fresh);
            assert!(frame.previous.is_none());
            assert_eq!(
                frame.tank_pose(0, fresh.tanks()[0].pose),
                fresh.tanks()[0].pose
            );
            assert_eq!(
                frame.crate_scale(&fresh.crates()[0]),
                fresh.crates()[0].scale
            );
            assert!(frame.snapshot.bullets().is_empty());
            assert!(frame.snapshot.projectiles().is_empty());
        }
    }

    #[test]
    fn regular_bullets_keep_their_own_start_as_older_shots_expire() {
        let mut battle = corridor_battle();
        let mut snapshots = Interpolator::new(&battle);
        for input in [FIRE, IDLE, FIRE, IDLE, FIRE] {
            battle.step(&[input, IDLE]).unwrap();
            snapshots.advance(&battle);
            if input.fire {
                let index = battle.bullets().len() - 1;
                let shot = &battle.bullets()[index];
                assert_eq!(shot.ticks_left(), BULLET_LIFETIME);
                assert_eq!(
                    snapshots.frame(0.0).bullet_position(index, shot.position()),
                    shot.position()
                );
            }
        }
        for _ in 0..9 {
            battle
                .step(&[
                    TankInput {
                        right: true,
                        ..IDLE
                    },
                    IDLE,
                ])
                .unwrap();
            snapshots.advance(&battle);
        }
        for _ in 0..13 {
            battle
                .step(&[
                    TankInput {
                        forward: true,
                        ..IDLE
                    },
                    IDLE,
                ])
                .unwrap();
            snapshots.advance(&battle);
        }
        while battle.tick() < u64::from(BULLET_LIFETIME) + 5 {
            let old = battle.bullets().to_vec();
            let retained: Vec<_> = old.iter().filter(|shot| shot.ticks_left() > 1).collect();
            battle.step(&[IDLE; 2]).unwrap();
            snapshots.advance(&battle);
            assert_eq!(battle.bullets().len(), retained.len());
            for (index, (current, previous)) in battle.bullets().iter().zip(retained).enumerate() {
                assert_eq!(current.ticks_left() + 1, previous.ticks_left());
                assert_eq!(
                    snapshots
                        .frame(0.0)
                        .bullet_position(index, current.position()),
                    previous.position()
                );
                assert_eq!(
                    snapshots
                        .frame(1.0)
                        .bullet_position(index, current.position()),
                    current.position()
                );
            }
        }
        assert!(battle.bullets().is_empty());
        assert!(battle.tanks().iter().all(|tank| tank.is_alive()));
    }

    #[test]
    fn special_flights_hold_the_muzzle_on_birth_and_interpolate_the_first_step() {
        for (weapon, kind) in [
            (WeaponKind::Frag, ProjectileKind::FragBomb),
            (WeaponKind::Gatling, ProjectileKind::Gatling),
            (WeaponKind::Homing, ProjectileKind::Homing),
            (WeaponKind::RcMissile, ProjectileKind::RcMissile),
        ] {
            let mut battle = corridor_battle();
            battle.debug_set_weapon(0, weapon);
            let mut snapshots = Interpolator::new(&battle);
            let born = (0..20)
                .find_map(|_| {
                    battle.step(&[FIRE, IDLE]).unwrap();
                    snapshots.advance(&battle);
                    snapshots.current().projectiles().first().copied()
                })
                .expect("weapon produces a flight");
            assert_eq!(born.kind, kind);
            let muzzle =
                battle.tanks()[0].pose().position.x + battle.maze().scale() * BULLET_MUZZLE_OFFSET;
            assert!((born.position.x - muzzle).abs() < POSITION_EPSILON);
            assert_eq!(snapshots.frame(0.0).projectile(0, born), born);

            battle
                .step(&[
                    TankInput {
                        right: true,
                        ..FIRE
                    },
                    IDLE,
                ])
                .unwrap();
            snapshots.advance(&battle);
            let next = snapshots.current().projectiles()[0];
            assert_ne!(born.position, next.position);
            assert_eq!(
                snapshots.frame(0.0).projectile(0, next).position,
                born.position
            );
            assert_eq!(
                snapshots.frame(0.5).projectile(0, next).position,
                point(born.position, next.position, 0.5)
            );
            assert_eq!(snapshots.frame(1.0).projectile(0, next), next);
        }
    }

    #[test]
    fn rapid_gatling_births_do_not_take_an_earlier_shots_start() {
        let mut battle = corridor_battle();
        assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
        let mut snapshots = Interpolator::new(&battle);
        for _ in 0..40 {
            let previous = snapshots.current().projectiles().to_vec();
            battle.step(&[FIRE, IDLE]).unwrap();
            snapshots.advance(&battle);
            let start = snapshots.frame(0.0);
            for (index, &shot) in start.snapshot.projectiles().iter().enumerate() {
                let expected = previous
                    .get(index)
                    .map_or(shot.position, |old| old.position);
                assert_eq!(start.projectile(index, shot).position, expected);
                assert_eq!(
                    snapshots.frame(0.5).projectile(index, shot).position,
                    point(expected, shot.position, 0.5)
                );
            }
            if start.snapshot.projectiles().len() == 4 {
                return;
            }
        }
        panic!("expected four overlapping shots from one burst");
    }

    #[test]
    fn a_laser_only_draws_a_trace_after_its_birth_tick() {
        let mut battle = corridor_battle();
        battle.debug_set_weapon(0, WeaponKind::Laser);
        let mut snapshots = Interpolator::new(&battle);
        battle.step(&[FIRE, IDLE]).unwrap();
        snapshots.advance(&battle);
        assert!(snapshots.frame(0.5).snapshot.lasers()[0].points.is_empty());
        battle.step(&[IDLE; 2]).unwrap();
        snapshots.advance(&battle);
        assert!(snapshots.frame(0.0).snapshot.lasers()[0].points.len() > 1);
    }

    #[test]
    fn sandbox_removal_keeps_the_other_flights_original_start() {
        let mut battle = corridor_battle();
        battle.debug_set_weapon(0, WeaponKind::RcMissile);
        battle.debug_set_weapon(1, WeaponKind::Homing);
        let mut snapshots = Interpolator::new(&battle);
        battle.step(&[FIRE; 2]).unwrap();
        snapshots.advance(&battle);
        let born = snapshots.current().projectiles()[1];
        assert_eq!(born.kind, ProjectileKind::Homing);
        battle.step(&[IDLE; 2]).unwrap();
        snapshots.advance(&battle);
        let moved = snapshots.current().projectiles()[1];
        assert_ne!(moved.position, born.position);

        assert!(battle.debug_set_weapon(0, WeaponKind::Bullet));
        snapshots.refresh_sandbox(&battle);
        let frame = snapshots.frame(0.0);
        assert_eq!(frame.snapshot.projectiles(), &[moved]);
        assert_eq!(frame.projectile(0, moved).position, born.position);
    }

    #[test]
    fn special_projectile_matching_rejects_unrelated_shots_and_consumes_matches() {
        let shot = ProjectileSnapshot {
            kind: ProjectileKind::Gatling,
            owner: 0,
            position: Point::new(10.0, 9.0),
            velocity: Point::new(4.0, 0.0),
            angle_deg: 90.0,
            opacity: 1.0,
            homing_active: false,
            homing_target: None,
        };
        let previous = [shot, ProjectileSnapshot { owner: 1, ..shot }];
        let next = ProjectileSnapshot {
            position: Point::new(14.0, 9.0),
            ..shot
        };
        let too_far = ProjectileSnapshot {
            owner: 1,
            position: Point::new(15.0, 9.0),
            ..next
        };
        let near = ProjectileSnapshot {
            position: Point::new(13.0, 9.0),
            ..next
        };
        let mut starts = [None; 3];
        match_projectiles(&previous, &[near, next, too_far], &mut starts, 4.0, |_| {
            false
        });
        assert_eq!(starts, [None, Some(shot), None]);
    }

    #[test]
    fn steering_and_fragment_fades_interpolate_but_new_blasts_stay_at_the_origin() {
        let old = ProjectileSnapshot {
            kind: ProjectileKind::Homing,
            owner: 0,
            position: Point::new(4.0, 2.0),
            velocity: Point::new(2.0, 0.0),
            angle_deg: 179.0,
            opacity: 1.0,
            homing_active: true,
            homing_target: None,
        };
        let steered = ProjectileSnapshot {
            position: Point::new(7.0, 3.0),
            velocity: Point::new(2.0, 2.0),
            angle_deg: -179.0,
            ..old
        };
        let settled = ProjectileSnapshot {
            kind: ProjectileKind::Fragment,
            position: Point::new(8.0, 2.0),
            angle_deg: 31.0,
            ..old
        };
        let faded = ProjectileSnapshot {
            opacity: 0.95,
            ..settled
        };
        let mut current = vec![steered, faded];
        current.extend(
            [ProjectileSnapshot {
                angle_deg: 60.0,
                ..settled
            }; FRAGFRAGMENTS],
        );
        let mut starts = vec![None; current.len()];
        match_projectiles(&[old, settled], &current, &mut starts, 4.0, |_| false);
        assert_eq!(&starts[..2], &[Some(old), Some(settled)]);
        assert!(starts[2..].iter().all(Option::is_none));
    }

    #[test]
    fn crate_samples_follow_the_overshoot_to_landing_and_restart_drops_old_state() {
        let mut battle = corridor_battle();
        let mut snapshots = Interpolator::new(&battle);
        assert!(battle.debug_spawn_crate());
        snapshots.refresh_sandbox(&battle);
        let birth = snapshots.current().crates()[0];
        assert_eq!(snapshots.frame(0.5).crate_scale(&birth), 0.0);
        let target = battle.maze().scale() * CRATE_TARGET_SCALE / 100.0;
        let mut overshot = false;
        for _ in 0..40 {
            let old = snapshots.current().crates()[0];
            battle.step(&[IDLE; 2]).unwrap();
            snapshots.advance(&battle);
            let current = snapshots.current().crates()[0];
            for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
                assert_eq!(
                    snapshots.frame(alpha).crate_scale(&current),
                    lerp(old.scale, current.scale, alpha)
                );
            }
            overshot |= current.scale > target;
        }
        let landed = snapshots.current().crates()[0];
        assert!(overshot && landed.landed);
        assert_eq!(landed.scale, target);
        battle.restart_round().unwrap();
        snapshots.advance(&battle);
        assert_eq!(
            snapshots.prev_snapshot.round_number(),
            battle.round_number()
        );
        let fresh = snapshots.frame(0.0);
        assert!(fresh.snapshot.crates().is_empty());
        assert!(fresh.snapshot.bullets().is_empty());
        assert!(fresh.snapshot.projectiles().is_empty());
    }

    #[test]
    fn instant_aim_snaps_live_heading_while_interpolating_position_and_respecting_lock() {
        let mut battle = corridor_battle();
        let mut snapshots = Interpolator::new(&battle);
        battle
            .step(&[
                TankInput {
                    forward: true,
                    right: true,
                    ..IDLE
                },
                IDLE,
            ])
            .unwrap();
        snapshots.advance(&battle);
        let prev_pose = snapshots.previous().tanks()[0].pose;
        let curr_pose = snapshots.current().tanks()[0].pose;
        assert_ne!(prev_pose.position, curr_pose.position);
        assert_ne!(prev_pose.angle_deg, curr_pose.angle_deg);

        // Without instant aim, angle interpolates linearly at alpha = 0.5; with instant aim,
        // angle snaps immediately to live cursor (e.g. 247.5 deg) while position stays interpolated.
        let base_frame = snapshots.frame(0.5);
        let aim_frame = snapshots.frame(0.5).with_instant_aim(0, -112.5);
        let pose0 = aim_frame.tank_pose(0, curr_pose);
        assert_eq!(pose0.position, point(prev_pose.position, curr_pose.position, 0.5));
        assert!((pose0.angle_deg - 247.5).abs() < 1e-9);
        assert_ne!(pose0.angle_deg, base_frame.tank_pose(0, curr_pose).angle_deg);

        // Non-targeted tank slot 1 is unaffected.
        let curr_pose_1 = snapshots.current().tanks()[1].pose;
        assert_eq!(
            aim_frame.tank_pose(1, curr_pose_1),
            base_frame.tank_pose(1, curr_pose_1)
        );

        // When tank 0 is control-locked (e.g. Death Ray firing/charging), instant_aim does not override lock.
        assert!(battle.debug_set_weapon(0, WeaponKind::DeathRay));
        battle.step(&[FIRE, IDLE]).unwrap();
        snapshots.advance(&battle);
        assert!(snapshots.current().tanks()[0].control_locked);
        let locked_curr = snapshots.current().tanks()[0].pose;
        let locked_frame = snapshots.frame(0.5).with_instant_aim(0, 12.0);
        assert_eq!(
            locked_frame.tank_pose(0, locked_curr),
            snapshots.frame(0.5).tank_pose(0, locked_curr)
        );
    }
}
