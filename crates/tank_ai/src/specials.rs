use tank_core::bullet::BULLET_MUZZLE_OFFSET;
use tank_core::equipment::{ELTORORUNTIME, ELTOROSPEED};
use tank_core::math::direction_from_angle_deg;
use tank_core::special::REMOTETURNSPEED;
use tank_core::{
    Maze, ProjectileKind, RenderSnapshot, TankInput, TankSnapshot, ToroPhase, WeaponKind,
};

use crate::motion::{angle_error, clear, delta, distance, heading, offset, turn_to, Motion};
use crate::navigation::Navigation;
use crate::trajectory::Target;

pub(crate) fn attack(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    tank: &TankSnapshot,
    targets: &[Target<'_>],
    motion: &Motion<'_>,
    toro: Option<ToroPhase>,
    planned: TankInput,
) -> Option<TankInput> {
    let position = tank.pose.position;
    let scale = maze.scale();
    if tank.weapon == WeaponKind::Mine {
        // The mine ejects backward. Lay one while driving away from its landing area.
        let run = TankInput {
            forward: true,
            ..planned
        };
        let (pose, blocked) = motion.step(tank.pose, run);
        let rear = offset(
            pose.position,
            direction_from_angle_deg(pose.angle_deg),
            -scale * 0.36,
        );
        let enough_space = !blocked && clear(maze, pose.position, rear);
        let enemy_nearby = targets
            .iter()
            .any(|target| distance(position, target.tank.pose.position) < scale * 3.0);
        let already_mined = snapshot
            .mines()
            .iter()
            .any(|mine| distance(rear, mine.position) < scale * 0.9);
        return (tank.mines_left > 0
            && planned.forward
            && enough_space
            && enemy_nearby
            && !already_mined)
            .then_some(TankInput { fire: true, ..run });
    }

    let (range, lead, tolerance) = match (toro, tank.weapon) {
        (Some(ToroPhase::Ready), _) => (f64::from(ELTORORUNTIME) * ELTOROSPEED / 50.0, 13.0, 4.0),
        (None, WeaponKind::RcMissile) => (5.0, 6.0, 5.0),
        (None, WeaponKind::DeathRay) => (7.0, 4.0, 7.0),
        _ => return None,
    };
    let target = targets
        .iter()
        .filter_map(|enemy| {
            let current = enemy.tank.pose.position;
            let predicted = offset(current, enemy.velocity, lead);
            let predicted = if clear(maze, current, predicted) {
                predicted
            } else {
                current
            };
            let range_to_target = distance(position, predicted);
            let eligible = range_to_target <= range * scale
                && (tank.weapon == WeaponKind::DeathRay || clear(maze, position, predicted));
            eligible.then_some((range_to_target, predicted))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    let bearing = heading(delta(target, position));
    let error = angle_error(bearing, tank.pose.angle_deg);
    if error.abs() > tolerance {
        let turn = turn_to(bearing, tank.pose);
        return (!motion.step(tank.pose, turn).1).then_some(turn);
    }
    let muzzle = offset(
        position,
        direction_from_angle_deg(tank.pose.angle_deg),
        scale * BULLET_MUZZLE_OFFSET,
    );
    clear(maze, position, muzzle).then_some(TankInput {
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
            && toward_owner
            && distance(missile.position, own_position) < maze.scale() * 0.55,
        ..TankInput::default()
    }
}
