use tank_core::{Battle, CrateSnapshot, Point, ProjectileSnapshot, RenderSnapshot, TankPose};

/// Simulation snapshots and correspondences computed once per tick.
pub struct Snapshots {
    prev_snapshot: RenderSnapshot,
    curr_snapshot: RenderSnapshot,
    bullet_lifetimes: Vec<u32>,
    bullet_starts: Vec<Point>,
    projectile_starts: Vec<Option<ProjectileSnapshot>>,
    used_projectiles: Vec<bool>,
}

impl Snapshots {
    pub fn new(battle: &Battle) -> Self {
        let curr_snapshot = battle.snapshot();
        Self {
            prev_snapshot: curr_snapshot.clone(),
            curr_snapshot,
            bullet_lifetimes: battle.bullets().iter().map(|b| b.ticks_left()).collect(),
            bullet_starts: Vec::new(),
            projectile_starts: Vec::new(),
            used_projectiles: Vec::new(),
        }
    }

    pub fn current(&self) -> &RenderSnapshot {
        &self.curr_snapshot
    }

    pub fn refresh_sandbox(&mut self, battle: &Battle) {
        self.curr_snapshot = battle.snapshot();
        self.match_projectiles();
    }

    pub fn advance(&mut self, battle: &Battle) {
        self.bullet_starts.clear();
        let next = battle.snapshot();
        let last = &self.curr_snapshot;
        if last.round_number() == next.round_number() {
            for (bullet, view) in battle.bullets().iter().zip(next.bullets()) {
                // Per owner, a regular bullet is fired at most once per tick. Its
                // remaining lifetime identifies it even when older bullets disappear.
                let previous_lifetime = bullet.ticks_left() + u32::from(!last.frozen());
                let start = last
                    .bullets()
                    .iter()
                    .zip(&self.bullet_lifetimes)
                    .find(|(previous, lifetime)| {
                        previous.owner == view.owner && **lifetime == previous_lifetime
                    })
                    .map_or(view.position, |(previous, _)| previous.position);
                self.bullet_starts.push(start);
            }
        }
        self.bullet_lifetimes.clear();
        self.bullet_lifetimes
            .extend(battle.bullets().iter().map(|b| b.ticks_left()));
        self.prev_snapshot = std::mem::replace(&mut self.curr_snapshot, next);
        self.match_projectiles();
    }

    fn match_projectiles(&mut self) {
        self.projectile_starts.clear();
        if self.prev_snapshot.round_number() != self.curr_snapshot.round_number() {
            return;
        }
        let previous = self.prev_snapshot.projectiles();
        self.used_projectiles.clear();
        self.used_projectiles.resize(previous.len(), false);
        for projectile in self.curr_snapshot.projectiles() {
            let start = match_projectile(projectile, previous, &mut self.used_projectiles);
            self.projectile_starts.push(start);
        }
    }

    pub fn frame(&self, alpha: f64) -> RenderFrame<'_> {
        let previous = (self.prev_snapshot.round_number() == self.curr_snapshot.round_number()
            && self.prev_snapshot.tick() != self.curr_snapshot.tick())
        .then_some(&self.prev_snapshot);
        RenderFrame {
            snapshot: &self.curr_snapshot,
            previous,
            bullet_starts: &self.bullet_starts,
            projectile_starts: &self.projectile_starts,
            alpha: alpha.clamp(0.0, 1.0),
        }
    }
}

fn match_projectile(
    current: &ProjectileSnapshot,
    previous: &[ProjectileSnapshot],
    used: &mut [bool],
) -> Option<ProjectileSnapshot> {
    // Special-projectile snapshots have no IDs. Only pair the same owner and kind
    // within one tick's travel, preferring the predicted position and consuming each match once.
    let velocity = current.velocity;
    let candidate = previous
        .iter()
        .enumerate()
        .filter(|&(index, old)| {
            if used[index] || old.owner != current.owner || old.kind != current.kind {
                return false;
            }
            let dx = current.position.x - old.position.x;
            let dy = current.position.y - old.position.y;
            let reach = velocity
                .x
                .hypot(velocity.y)
                .max(old.velocity.x.hypot(old.velocity.y));
            dx.hypot(dy) <= reach + 1e-6
        })
        .map(|(index, old)| {
            let dx = current.position.x - old.position.x - velocity.x;
            let dy = current.position.y - old.position.y - velocity.y;
            (dx * dx + dy * dy, index, *old)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    candidate.map(|(_, index, old)| {
        used[index] = true;
        old
    })
}

#[derive(Clone, Copy)]
pub struct RenderFrame<'a> {
    pub snapshot: &'a RenderSnapshot,
    previous: Option<&'a RenderSnapshot>,
    bullet_starts: &'a [Point],
    projectile_starts: &'a [Option<ProjectileSnapshot>],
    alpha: f64,
}

impl<'a> RenderFrame<'a> {
    #[cfg(test)]
    pub fn still(snapshot: &'a RenderSnapshot) -> Self {
        Self {
            snapshot,
            previous: None,
            bullet_starts: &[],
            projectile_starts: &[],
            alpha: 1.0,
        }
    }

    pub fn tank_pose(self, id: usize, current: TankPose) -> TankPose {
        let previous = self.previous.and_then(|s| s.tanks().get(id));
        previous
            .filter(|tank| tank.alive)
            .map_or(current, |tank| TankPose {
                position: point(tank.pose.position, current.position, self.alpha),
                angle_deg: angle(tank.pose.angle_deg, current.angle_deg, self.alpha),
            })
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

fn lerp(from: f64, to: f64, alpha: f64) -> f64 {
    from + (to - from) * alpha
}

fn point(from: Point, to: Point, alpha: f64) -> Point {
    Point::new(lerp(from.x, to.x, alpha), lerp(from.y, to.y, alpha))
}

fn angle(from: f64, to: f64, alpha: f64) -> f64 {
    let delta = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    (from + delta * alpha).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{BattleSettings, Cell, Maze, ProjectileKind, TankInput};

    #[test]
    fn interpolates_the_shortest_arc_and_linear_position() {
        assert_eq!(angle(355.0, 5.0, 0.5), 0.0);
        assert_eq!(angle(5.0, 355.0, 0.25), 2.5);
        assert_eq!(
            point(Point::new(2.0, 6.0), Point::new(10.0, 2.0), 0.25),
            Point::new(4.0, 5.0)
        );
    }

    #[test]
    fn snapshots_interpolate_tanks_and_existing_bullets_then_snap_on_restart() {
        let maze = Maze::from_passages(3, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let spawns = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|cell| TankPose::new(maze.cell_center(cell).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut snapshots = Snapshots::new(&battle);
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

        battle.restart_round().unwrap();
        snapshots.advance(&battle);
        let frame = snapshots.frame(0.0);
        let pose = frame.snapshot.tanks()[0].pose;
        assert_eq!(frame.tank_pose(0, pose), pose);
        assert_eq!(frame.crate_scale(&crate_view), 0.6);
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
        };
        let previous = [shot, ProjectileSnapshot { owner: 1, ..shot }];
        let mut used = [false; 2];
        let next = ProjectileSnapshot {
            position: Point::new(14.0, 9.0),
            ..shot
        };
        assert_eq!(match_projectile(&next, &previous, &mut used), Some(shot));
        assert_eq!(match_projectile(&next, &previous, &mut used), None);
        let next = ProjectileSnapshot {
            owner: 1,
            position: Point::new(15.0, 9.0),
            ..next
        };
        assert_eq!(match_projectile(&next, &previous, &mut used), None);
    }
}
