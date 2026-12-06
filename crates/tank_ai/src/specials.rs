use tank_core::bullet::BULLET_MUZZLE_OFFSET;
use tank_core::equipment::{ELTOROCHARGETIME, ELTORORUNTIME, ELTOROSPEED};
use tank_core::math::direction_from_angle_deg;
use tank_core::special::{DEATHRAYWARMUPTIME, DEATHRAY_MIN_RADIUS, MINESPEED, REMOTETURNSPEED};
use tank_core::tank::TURN_SPEED_DEG;
use tank_core::{
    Maze, Point, ProjectileKind, RenderSnapshot, TankInput, TankPose, TankSnapshot, ToroPhase,
    WeaponKind,
};

use crate::evasion::Threats;
use crate::motion::{
    angle_error, clear, cross, delta, distance, dot, heading, offset, turn_to, Motion,
};
use crate::navigation::Navigation;
use crate::trajectory::Target;

#[allow(clippy::too_many_arguments)]
pub(crate) fn attack(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    motion: &Motion<'_>,
    threats: &Threats,
    toro: Option<ToroPhase>,
    planned: TankInput,
    clear_mines: bool,
) -> Option<TankInput> {
    match (toro, tank.weapon) {
        (Some(ToroPhase::Ready), _) => ram(maze, tank, targets, motion, threats),
        (None, WeaponKind::Mine) => {
            lay_mine(maze, snapshot, tank, targets, motion, planned, clear_mines)
        }
        (None, WeaponKind::RcMissile | WeaponKind::DeathRay) => {
            aimed_launch(maze, snapshot, tank, targets, motion, threats)
        }
        _ => None,
    }
}

fn lay_mine(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    motion: &Motion<'_>,
    planned: TankInput,
    clear_mines: bool,
) -> Option<TankInput> {
    if tank.mines_left == 0 || planned.backward {
        return None;
    }
    let scale = maze.scale();
    let run = TankInput {
        forward: true,
        ..TankInput::default()
    };
    let drive_plan = if planned.forward { planned } else { run };
    let (pose, blocked) = motion.step(tank.pose, drive_plan);
    let forward = direction_from_angle_deg(pose.angle_deg);
    // The ejection speed decays by 0.75, so a clear rear line bounds the landing area.
    let landing = offset(pose.position, forward, -scale * MINESPEED / (50.0 * 0.25));
    let ally_near_landing = snapshot.tanks().iter().any(|other| {
        snapshot.is_ally(tank.id, other.id)
            && other.alive
            && distance(landing, other.pose.position) < scale * 1.25
    });
    if blocked
        || ally_near_landing
        || !clear(maze, pose.position, landing)
        || snapshot
            .mines()
            .iter()
            .any(|mine| distance(landing, mine.position) < scale * 0.95)
    {
        return None;
    }
    let mut escape = pose;
    for _ in 0..if clear_mines { 3 } else { 6 } {
        let (next, blocked) = motion.step(escape, run);
        if blocked {
            return None;
        }
        escape = next;
    }
    let enemy_in_trap_zone = targets.iter().any(|target| {
        let enemy = target.tank.pose.position;
        let forecast = predict(maze, target, 12.0);
        let dist = distance(landing, forecast);
        dist < scale * 3.1
            && (clear(maze, landing, forecast) || clear(maze, pose.position, enemy))
            && distance(pose.position, enemy) > scale * 0.45
    });
    (clear_mines || enemy_in_trap_zone).then_some(TankInput {
        fire: true,
        ..drive_plan
    })
}

fn predict(maze: &Maze, target: &Target<'_>, lead: f64) -> Point {
    let origin = target.tank.pose.position;
    [lead, lead * 0.5]
        .into_iter()
        .map(|t| offset(origin, target.velocity, t))
        .find(|&point| clear(maze, origin, point))
        .unwrap_or(origin)
}

fn aimed_launch(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    motion: &Motion<'_>,
    threats: &Threats,
) -> Option<TankInput> {
    let position = tank.pose.position;
    let scale = maze.scale();
    let ray = tank.weapon == WeaponKind::DeathRay;
    let lead = if ray {
        f64::from(DEATHRAYWARMUPTIME) + 2.0
    } else {
        6.0
    };
    let selected = targets
        .iter()
        .filter_map(|target| {
            let point = predict(maze, target, lead);
            let range = distance(position, point) / scale;
            let visible = clear(maze, position, point);
            (range <= if ray { 7.0 } else { 5.0 } && (ray || visible))
                .then_some((range, point, target, visible))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let (_, point, target, visible) = selected;
    let bearing = heading(delta(point, position));
    let firing = |angle| {
        let dir = direction_from_angle_deg(angle);
        let muzzle = offset(position, dir, scale * BULLET_MUZZLE_OFFSET);
        if !clear(maze, position, muzzle) {
            return false;
        }
        let travel = delta(point, muzzle);
        let along = dot(dir, travel);
        let across = cross(dir, travel).abs();
        if ray {
            let radius = DEATHRAY_MIN_RADIUS * scale / 50.0;
            // Never fire Death Ray straight through a vulnerable teammate!
            let hits_ally = snapshot.tanks().iter().any(|other| {
                other.alive
                    && snapshot.is_ally(tank.id, other.id)
                    && !snapshot.is_friendly_fire_immune(tank.id, other.id)
                    && {
                        let at = delta(other.pose.position, muzzle);
                        let aa = dot(dir, at);
                        let ac = cross(dir, at).abs();
                        aa > 0.0 && aa < along + scale * 0.5 && ac < scale * 0.45
                    }
            });
            !hits_ally && along > 0.0 && across <= dot(travel, travel) / (2.0 * radius) + scale * 0.16
        } else {
            along > 0.0
                && angle_error(bearing, angle).abs() <= TURN_SPEED_DEG / 2.0
                && clear(maze, muzzle, offset(muzzle, dir, along.min(scale * 0.5)))
        }
    };
    let warmup = if ray {
        DEATHRAYWARMUPTIME as usize + 2
    } else {
        14
    };
    let exposed = !ray
        && visible
        && distance(position, target.tank.pose.position) < scale * 2.4
        && matches!(target.tank.weapon, WeaponKind::Bullet | WeaponKind::Laser)
        && angle_error(bearing + 180.0, target.tank.pose.angle_deg).abs() < 24.0;
    if exposed || !threats.safe_while_still(maze, tank, warmup) {
        return None;
    }
    if firing(tank.pose.angle_deg) {
        return Some(TankInput {
            fire: true,
            ..TankInput::default()
        });
    }
    let turn = turn_to(bearing, tank.pose);
    (turn != TankInput::default() && !motion.step(tank.pose, turn).1).then_some(turn)
}

fn ram(
    maze: &Maze,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    motion: &Motion<'_>,
    threats: &Threats,
) -> Option<TankInput> {
    let scale = maze.scale();
    let stride = scale * ELTOROSPEED / 50.0;
    let center = tank.pose.position;
    let mut best = None;
    for steps in [
        0_i32, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8, -8, 9, -9,
    ] {
        let angle = tank.pose.angle_deg + f64::from(steps) * TURN_SPEED_DEG;
        let direction = direction_from_angle_deg(angle);
        let mut pose = TankPose::new(center, angle);
        for advance in 1..=ELTORORUNTIME {
            let next = TankPose::new(offset(pose.position, direction, stride), angle);
            if !motion.fits(pose, next) {
                break;
            }
            let intercept = targets.iter().any(|target| {
                let point = predict(maze, target, f64::from(ELTOROCHARGETIME + advance));
                let relative = delta(point, next.position);
                let along = dot(direction, relative);
                (-scale * 0.14..=scale * 0.55).contains(&along)
                    && cross(direction, relative).abs() < scale * 0.36
                    && clear(maze, next.position, point)
            });
            if intercept {
                let cost = advance + steps.unsigned_abs() * 2;
                if best.map_or(true, |(_, previous)| cost < previous) {
                    best = Some((angle, cost));
                }
                break;
            }
            pose = next;
        }
    }
    let (angle, _) = best?;
    let turn = turn_to(angle, tank.pose);
    if turn != TankInput::default() {
        return (!motion.step(tank.pose, turn).1).then_some(turn);
    }
    threats
        .safe_while_still(maze, tank, ELTOROCHARGETIME as usize)
        .then_some(TankInput {
            fire: true,
            ..TankInput::default()
        })
}

pub(crate) fn steer_remote(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    navigation: &mut Navigation,
    trigger_held: bool,
    owner_under_fire: bool,
) -> TankInput {
    let Some(missile) = snapshot
        .projectiles()
        .iter()
        .find(|shot| shot.owner == tank.id && shot.kind == ProjectileKind::RcMissile)
    else {
        return TankInput::default();
    };
    let Some(start) = maze.cell_at(missile.position) else {
        return TankInput {
            fire: !trigger_held,
            ..TankInput::default()
        };
    };
    let target = targets
        .iter()
        .filter_map(|enemy| {
            let position = enemy.tank.pose.position;
            let cell = maze.cell_at(position)?;
            Some((navigation.distance(start, cell)?, cell, position))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, cell, position)) = target else {
        return TankInput {
            fire: !trigger_held,
            ..TankInput::default()
        };
    };
    let waypoint = if clear(maze, missile.position, position) {
        position
    } else {
        let path = navigation.path_to(maze, start, cell);
        path.into_iter()
            .skip(1)
            .filter_map(|cell| maze.cell_center(cell))
            .take_while(|&point| clear(maze, missile.position, point))
            .last()
            .or_else(|| maze.cell_center(start))
            .unwrap_or(position)
    };
    let error = angle_error(
        heading(delta(waypoint, missile.position)),
        missile.angle_deg,
    );
    let own_position = tank.pose.position;
    let to_owner = delta(own_position, missile.position);
    let toward_owner = missile.velocity.x * to_owner.x + missile.velocity.y * to_owner.y > 0.0;
    TankInput {
        left: error < -REMOTETURNSPEED / 2.0,
        right: error > REMOTETURNSPEED / 2.0,
        fire: !trigger_held
            && ((toward_owner && distance(missile.position, own_position) < maze.scale() * 0.61)
                || (owner_under_fire
                    && distance(missile.position, position) > maze.scale() * 0.90)),
        ..TankInput::default()
    }
}
