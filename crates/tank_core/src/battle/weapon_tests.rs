use super::*;
use crate::equipment::{ELTOROCHARGETIME, ELTORORUNTIME, ELTOROSPEED};
use crate::special::{
    DEATHRAYLIFETIME, DEATHRAYWARMUPTIME, LASERLIFETIME, MINEDEADLY, MINEDETONATETIME, MINENUMBER,
    MINESPEED, REMOTEDEADLY, REMOTEHITCHECKINTERVALS, REMOTELIFETIME, REMOTESPEED, REMOTETURNSPEED,
};
use crate::{EquipmentSnapshot, ProjectileKind, ToroPhase};

const IDLE: TankInput = TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
};
const FIRE: TankInput = TankInput { fire: true, ..IDLE };

fn corridor() -> Maze {
    let edges: Vec<_> = (1..64)
        .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
        .collect();
    Maze::from_passages(64, 1, &edges).unwrap()
}

fn at(maze: &Maze, x: u32, angle: f64) -> TankPose {
    TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), angle)
}

fn line_battle(owner: TankPose, target: TankPose, maze: Maze) -> Battle {
    Battle::new(maze, BattleSettings::default(), &[owner, target]).unwrap()
}

fn arena() -> Battle {
    let maze = corridor();
    line_battle(at(&maze, 10, 90.0), at(&maze, 62, 90.0), maze)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn frag_frame_seven_matches_the_seeded_as1_replay() {
    let edges: Vec<_> = (1..16)
        .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
        .collect();
    let maze = Maze::from_passages(16, 1, &edges).unwrap();
    let scale = maze.scale();
    let mut battle = line_battle(
        TankPose::new(Point::new(6.7 * scale, 0.5 * scale), 90.0),
        TankPose::new(Point::new(15.0 * scale, 0.5 * scale), 270.0),
        maze,
    );
    assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
    for tick in 1..=7 {
        let input = if tick == 1 || tick == 5 { FIRE } else { IDLE };
        let report = battle.step(&[input, IDLE]).unwrap();
        let frame = battle.snapshot();
        if tick == 5 {
            let fragments = frame.projectiles();
            assert_eq!(fragments.len(), 40);
            assert!(fragments.iter().all(|p| {
                p.kind == ProjectileKind::Fragment && p.position == fragments[0].position
            }));
            close(
                fragments[0].position.x,
                (6.7 + 4.5 / 16.0 + 3.0 * 4.5 / 50.0) * scale,
            );
        }
        if tick < 7 {
            assert!(report.hits.is_empty());
        } else {
            assert_eq!(
                report.hits,
                [Hit {
                    owner: 0,
                    victim: 0
                }]
            );
            assert_eq!(frame.projectiles().len(), 39);
            assert_eq!(frame.tanks()[0].live_bullets, 39);
            let shard = frame.projectiles()[0];
            close(shard.position.x, 322.289_043_932_305);
            close(shard.position.y, 16.280_981_591_369_677);
            close(shard.velocity.x, 5.551_808_787_858_121);
            close(shard.velocity.y, -2.588_191_374_857_802_7);
            assert_eq!(shard.angle_deg, 238.0);
        }
    }
    for _ in 0..4 {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    let frame = battle.snapshot();
    assert!(frame.projectiles().iter().any(|shard| shard.opacity < 1.0));
    assert_eq!(frame.tanks()[0].live_bullets, frame.projectiles().len());
}

#[test]
fn laser_holds_the_chassis_until_it_switches_back_to_bullet() {
    let mut battle = arena();
    battle.tanks[0].set_weapon(WeaponKind::Laser);
    let start = battle.tanks[0].pose();
    assert!(!battle.snapshot().tanks()[0].control_locked);
    battle.step(&[FIRE, IDLE]).unwrap();
    let mut destroyed = battle.clone();
    destroyed.tanks[0].alive = false;
    assert!(destroyed.snapshot().tanks()[0].control_locked);
    for _ in 0..LASERLIFETIME {
        destroyed.step(&[IDLE, IDLE]).unwrap();
    }
    assert!(!destroyed.snapshot().tanks()[0].control_locked);

    let steer = TankInput {
        right: true,
        forward: true,
        ..IDLE
    };
    for _ in 0..LASERLIFETIME {
        let frame = battle.snapshot();
        assert!(frame.tanks()[0].control_locked);
        assert_eq!(frame.tanks()[0].pose, start);
        battle.step(&[steer, IDLE]).unwrap();
    }
    let released = battle.snapshot();
    assert!(!released.tanks()[0].control_locked);
    assert_eq!(released.tanks()[0].weapon, WeaponKind::Bullet);
    assert_eq!(released.tanks()[0].pose, start);
    assert!(!released.lasers()[0].points.is_empty());
    assert_eq!(released.tanks()[0].live_bullets, 1);
    battle.step(&[steer, IDLE]).unwrap();
    assert_ne!(battle.tanks[0].pose(), start);
}

#[test]
fn laser_locks_on_fire_even_when_the_muzzle_is_inside_a_wall() {
    let maze = Maze::from_passages(1, 1, &[]).unwrap();
    let center = maze.cell_center(Cell::new(0, 0)).unwrap();
    let mut battle = line_battle(
        TankPose::new(center, 0.0),
        TankPose::new(center, 180.0),
        maze,
    );
    let scale = battle.maze.scale();
    let pose = TankPose::new(Point::new(center.x, scale * 0.30), 0.0);
    battle.tanks[0] = Tank::new(0, pose, scale);
    assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
    assert!(crate::bullet::clear_muzzle(&battle.tanks[0], &battle.maze).is_none());
    battle.step(&[FIRE, IDLE]).unwrap();
    let fired = battle.snapshot();
    assert!(fired.tanks()[0].control_locked);
    assert!(fired.lasers()[0].points.is_empty());
    assert!(fired.aimers().is_empty());
    battle.step(&[IDLE, IDLE]).unwrap();
    assert!(!battle.snapshot().lasers()[0].points.is_empty());
}

#[test]
fn crate_snapshot_keeps_the_weapon_drawn_at_spawn() {
    let mut battle = arena();
    battle.set_enabled_specials(&[WeaponKind::Mine]);
    assert!(battle.debug_spawn_crate());
    battle.set_enabled_specials(&[WeaponKind::Laser]);
    assert!(battle.debug_spawn_crate());
    let frame = battle.snapshot();
    assert_eq!(frame.crates().len(), 2);
    assert_eq!(
        frame.crate_weapons(),
        &[WeaponKind::Mine, WeaponKind::Laser]
    );
    assert_eq!(frame.crate_weapon(0), Some(WeaponKind::Mine));
    assert_eq!(frame.crate_weapon(2), None);

    battle.tanks[0] = Tank::new(
        0,
        TankPose::new(frame.crates()[0].position, 90.0),
        battle.maze.scale(),
    );
    battle.step(&[IDLE, IDLE]).unwrap();
    assert_eq!(battle.tanks[0].weapon(), WeaponKind::Mine);
    assert_eq!(battle.snapshot().crate_weapons(), &[WeaponKind::Laser]);
}

#[test]
fn remote_locks_the_chassis_steers_by_keys_or_logic_coordinates_and_ignores_second_press() {
    assert_eq!(
        (
            REMOTESPEED,
            REMOTETURNSPEED,
            REMOTELIFETIME,
            REMOTEHITCHECKINTERVALS,
            REMOTEDEADLY
        ),
        (4.5, 15.0, 250, 5, 0)
    );
    let mut battle = arena();
    battle.tanks[0].set_weapon(WeaponKind::RcMissile);
    let start = battle.tanks[0].pose();
    let scale = battle.maze().scale();
    battle.step(&[FIRE, IDLE]).unwrap();
    let launched = battle.snapshot();
    let missile = launched.projectiles()[0];
    assert_eq!(missile.kind, ProjectileKind::RcMissile);
    close(missile.position.x - start.position.x, scale * 4.5 / 16.0);
    assert_eq!(launched.tanks()[0].collision_points.len(), 20);
    assert!(launched.tanks()[0].control_locked);
    assert_eq!(launched.remote_signals()[0].source, start.position);
    assert_eq!(launched.remote_signals()[0].target, missile.position);
    assert_eq!(launched.tanks()[0].live_bullets, 1);

    let right = TankInput {
        right: true,
        forward: true,
        ..IDLE
    };
    battle.step(&[right, IDLE]).unwrap();
    let steered = battle.snapshot().projectiles()[0];
    close(steered.angle_deg, 105.0);
    close(
        steered.velocity.x.hypot(steered.velocity.y),
        4.5 * scale / 50.0,
    );
    assert!(steered.velocity.y.is_sign_positive());
    assert_eq!(battle.tanks[0].pose(), start);
    battle
        .step(&[
            TankInput {
                left: true,
                right: true,
                ..IDLE
            },
            IDLE,
        ])
        .unwrap();
    close(battle.snapshot().projectiles()[0].angle_deg, 105.0);

    let current = battle.snapshot().projectiles()[0].position;
    assert!(!battle.set_remote_aim(0, Some(Point::new(f64::NAN, 0.0))));
    assert!(!battle.set_remote_aim(2, None));
    assert!(battle.set_remote_aim(0, Some(Point::new(current.x, current.y - scale))));
    battle.step(&[right, IDLE]).unwrap();
    let aim_angle = battle.snapshot().projectiles()[0].angle_deg;
    assert!(
        aim_angle.min(360.0 - aim_angle) < 1e-4,
        "f32-quantized north remote aim should be ~0 deg, got {aim_angle}"
    );
    assert!(battle.set_remote_aim(0, None));
    battle
        .step(&[TankInput { left: true, ..IDLE }, IDLE])
        .unwrap();
    let turned_angle = battle.snapshot().projectiles()[0].angle_deg;
    assert!(
        (turned_angle - 345.0).abs() < 1e-4,
        "expected ~345 deg after 15 deg left turn, got {turned_angle}"
    );

    // 原版 4399：再次按开火不会取消飞行中的遥控弹，车身保持锁定且导弹继续飞行。
    battle.step(&[FIRE, IDLE]).unwrap();
    let still_flying = battle.snapshot();
    assert_eq!(still_flying.projectiles().len(), 1);
    assert_eq!(still_flying.projectiles()[0].kind, ProjectileKind::RcMissile);
    assert_eq!(still_flying.tanks()[0].weapon, WeaponKind::RcMissile);
    assert!(still_flying.tanks()[0].control_locked);
}

#[test]
fn remote_expires_after_250_moving_frames_and_keeps_flying_unsteered_if_owner_dies() {
    let mut battle = arena();
    battle.tanks[0].set_weapon(WeaponKind::RcMissile);
    battle.step(&[FIRE, IDLE]).unwrap();

    // 原版 4399：发射者阵亡后不再接收转向输入，但导弹继续飞行并仍可击杀敌车。
    let mut owner_dies = battle.clone();
    owner_dies.tanks[0].alive = false;
    let angle_before = owner_dies.snapshot().projectiles()[0].angle_deg;
    owner_dies
        .step(&[TankInput { left: true, ..IDLE }, IDLE])
        .unwrap();
    let after = owner_dies.snapshot();
    assert_eq!(after.projectiles().len(), 1, "missile must survive owner death");
    close(after.projectiles()[0].angle_deg, angle_before);
    assert!(
        after.remote_signals().is_empty(),
        "dead owner should not emit radio rings"
    );

    for tick in 2..=REMOTELIFETIME + 1 {
        battle.step(&[IDLE, IDLE]).unwrap();
        assert_eq!(
            battle.snapshot().projectiles().len(),
            usize::from(tick <= REMOTELIFETIME)
        );
    }
    assert_eq!(battle.tanks[0].weapon(), WeaponKind::Bullet);

    // 遥控弹穿过普通护盾（不触发普通盾 repulseBullet）并击杀目标，即便发射者中途阵亡也能命中。
    let maze = corridor();
    let mut head_on = line_battle(at(&maze, 10, 90.0), at(&maze, 11, 270.0), maze);
    assert!(head_on.set_equipment(1, Some(crate::EquipmentKind::Shield)));
    for _ in 0..35 {
        head_on.step(&[IDLE, IDLE]).unwrap();
    }
    head_on.tanks[0].set_weapon(WeaponKind::RcMissile);
    head_on.step(&[FIRE, IDLE]).unwrap();
    head_on.tanks[0].alive = false;
    let hit = (0..15).find_map(|_| head_on.step(&[IDLE, IDLE]).unwrap().hits.first().copied());
    assert_eq!(
        hit,
        Some(Hit {
            owner: 0,
            victim: 1
        })
    );
    assert_eq!(head_on.tanks[0].weapon(), WeaponKind::Bullet);
    assert!(head_on.snapshot().remote_signals().is_empty());
}

#[test]
fn remote_wall_bounce_mirrors_heading_and_can_immediately_hit_owner() {
    let maze = corridor();
    let scale = maze.scale();
    let owner = TankPose::new(Point::new(scale * 0.5, scale * 0.34), 0.0);
    let mut battle = line_battle(owner, at(&maze, 62, 0.0), maze);
    battle.tanks[0].set_weapon(WeaponKind::RcMissile);
    assert!(battle.step(&[FIRE, IDLE]).unwrap().hits.is_empty());
    assert!(battle.step(&[IDLE, IDLE]).unwrap().hits.is_empty());
    let bounced = battle.snapshot().projectiles()[0];
    close(bounced.angle_deg, 180.0);
    assert!(bounced.velocity.y > 0.0);
    let hit = (0..5).find_map(|_| battle.step(&[IDLE, IDLE]).unwrap().hits.first().copied());
    assert_eq!(
        hit,
        Some(Hit {
            owner: 0,
            victim: 0
        })
    );
    assert_eq!(battle.tanks[0].weapon(), WeaponKind::Bullet);
}

#[test]
fn death_ray_charges_then_hits_through_walls_and_unlocks_after_its_fade() {
    assert_eq!((DEATHRAYWARMUPTIME, DEATHRAYLIFETIME), (15, 30));
    let maze = Maze::from_passages(4, 2, &[]).unwrap();
    let owner = at(&maze, 0, 90.0);
    let mut battle = line_battle(owner, at(&maze, 2, 90.0), maze);
    battle.tanks[0].set_weapon(WeaponKind::DeathRay);
    battle.step(&[FIRE, IDLE]).unwrap();
    for ticks_left in (1..=DEATHRAYWARMUPTIME).rev() {
        let frame = battle.snapshot();
        let ray = &frame.death_rays()[0];
        assert_eq!(ray.warmup_left, ticks_left);
        assert!(ray.points.is_empty());
        assert_eq!(ray.charge_radius > 0.0, ticks_left < DEATHRAYWARMUPTIME);
        assert!(frame.tanks()[0].control_locked);
        let steer = TankInput {
            backward: true,
            left: true,
            ..IDLE
        };
        assert!(battle.step(&[steer, IDLE]).unwrap().hits.is_empty());
        assert_eq!(battle.tanks[0].pose(), owner);
    }
    let points = battle.snapshot().death_rays()[0].points.clone();
    assert!(points.len() > 32);
    assert!(points.iter().any(|p| battle.maze.hit_wall(p.x, p.y)));
    assert_eq!(
        battle.step(&[IDLE, IDLE]).unwrap().hits,
        [Hit {
            owner: 0,
            victim: 1
        }]
    );
    assert!(battle.tanks[0].is_alive());
    for ticks_left in (0..=DEATHRAYLIFETIME - 2).rev() {
        let frame = battle.snapshot();
        assert_eq!(frame.death_rays()[0].active_left, ticks_left);
        assert_eq!(frame.death_rays()[0].points, points);
        assert!(frame.tanks()[0].control_locked);
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    assert!(battle.snapshot().death_rays()[0].thickness > 0.0);
    battle.step(&[IDLE, IDLE]).unwrap();
    assert!(battle.snapshot().death_rays().is_empty());
    assert!(!battle.snapshot().tanks()[0].control_locked);
    assert_eq!(battle.tanks[0].weapon(), WeaponKind::Bullet);
}

#[test]
fn death_ray_freezes_and_owner_death_interrupts_warmup_or_active_beam() {
    let mut battle = arena();
    battle.tanks[0].set_weapon(WeaponKind::DeathRay);
    battle.step(&[FIRE, IDLE]).unwrap();
    let mut warming = battle.clone();
    warming.tanks[0].alive = false;
    warming.step(&[IDLE, IDLE]).unwrap();
    assert!(warming.snapshot().death_rays().is_empty());
    assert_eq!(warming.tanks[0].weapon(), WeaponKind::Bullet);

    for _ in 0..DEATHRAYWARMUPTIME {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    let active = battle.snapshot();
    battle.tanks[0].alive = false;
    battle.step(&[IDLE, IDLE]).unwrap();
    assert!(!active.death_rays()[0].points.is_empty());
    assert!(battle.snapshot().death_rays().is_empty());

    let mut frozen = arena();
    frozen.tanks[0].set_weapon(WeaponKind::DeathRay);
    frozen.step(&[FIRE, IDLE]).unwrap();
    frozen.phase = RoundPhase::Frozen { ticks_left: 4 };
    let before = frozen.snapshot();
    frozen.step(&[IDLE, FIRE]).unwrap();
    assert_eq!(frozen.snapshot().death_rays(), before.death_rays());
    assert_eq!(frozen.snapshot().tanks(), before.tanks());
}

#[test]
fn mine_pickup_provides_three_edge_triggered_deployments_and_round_reset_clears_mines() {
    let mut battle = arena();
    assert_eq!(battle.enabled_specials(), &WeaponKind::IMPLEMENTED_SPECIALS);
    battle.tanks[0].set_weapon(WeaponKind::Mine);
    assert_eq!(battle.snapshot().tanks()[0].mines_left, MINENUMBER);
    let center = battle.tanks[0].pose().position;
    for count in 1..=3 {
        battle.step(&[FIRE, IDLE]).unwrap();
        let frame = battle.snapshot();
        let mine = frame.mines().last().unwrap();
        assert_eq!(mine.position, center);
        assert_eq!(mine.deadly_delay, MINEDEADLY);
        assert_eq!(frame.tanks()[0].mines_left, 3 - count);
        assert_eq!(
            frame.tanks()[0].weapon,
            if count == 3 {
                WeaponKind::Bullet
            } else {
                WeaponKind::Mine
            }
        );
        battle.step(&[FIRE, IDLE]).unwrap();
        let moved = battle.snapshot();
        assert_eq!(moved.mines().len(), count as usize);
        let mine = moved.mines().last().unwrap();
        close(
            center.x - mine.position.x,
            MINESPEED * battle.maze.scale() / 50.0,
        );
        assert_eq!(mine.deadly_delay, MINEDEADLY - 1);
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    battle.restart_round().unwrap();
    assert!(battle.snapshot().mines().is_empty());
    assert_eq!(battle.snapshot().tanks()[0].mines_left, 0);
}

#[test]
fn mine_is_hidden_after_settling_and_counts_only_after_the_last_tank_leaves() {
    let mut battle = arena();
    battle.tanks[0].set_weapon(WeaponKind::Mine);
    battle.step(&[FIRE, IDLE]).unwrap();
    let scale = battle.maze.scale();
    battle.tanks[0] = Tank::new(0, at(&battle.maze, 12, 90.0), scale);
    for _ in 1..30 {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    let mine = battle.snapshot().mines()[0];
    assert!(mine.settled);
    assert_eq!(mine.opacity, 0.0);
    assert!(!mine.armed);
    battle.tanks[1] = Tank::new(1, TankPose::new(mine.position, 90.0), scale);
    for _ in 0..10 {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    let armed = battle.snapshot().mines()[0];
    assert!(armed.armed);
    assert_eq!(armed.opacity, 1.0);
    assert_eq!(armed.detonation_left, None);
    battle.tanks[0] = Tank::new(0, TankPose::new(mine.position, 90.0), scale);
    battle.tanks[1] = Tank::new(1, at(&battle.maze, 62, 90.0), scale);
    battle.step(&[IDLE, IDLE]).unwrap();
    assert_eq!(battle.snapshot().mines()[0].detonation_left, None);
    battle.tanks[0].alive = false;
    for remaining in (1..MINEDETONATETIME).rev() {
        battle.step(&[IDLE, IDLE]).unwrap();
        assert_eq!(
            battle.snapshot().mines()[0].detonation_left,
            Some(remaining)
        );
        assert!(battle.snapshot().projectiles().is_empty());
    }
    let mut frozen = battle.clone();
    frozen.phase = RoundPhase::Frozen { ticks_left: 4 };
    frozen.step(&[IDLE, IDLE]).unwrap();
    assert_eq!(frozen.snapshot().mines(), battle.snapshot().mines());
    battle.step(&[IDLE, IDLE]).unwrap();
    let frame = battle.snapshot();
    assert!(frame.mines().is_empty());
    assert_eq!(frame.projectiles().len(), 40);
    assert!(frame.projectiles().iter().all(|shard| {
        shard.kind == ProjectileKind::Fragment
            && shard.owner == 0
            && shard.position == mine.position
    }));
}

#[test]
fn toro_uses_ten_charge_ticks_then_fifteen_forced_ticks_with_fading_trail() {
    assert_eq!(
        (ELTOROCHARGETIME, ELTORORUNTIME, ELTOROSPEED),
        (10, 15, 8.0)
    );
    let mut battle = arena();
    assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
    assert_eq!(battle.tanks[0].collision_points().len(), 22);
    let tank = &battle.tanks[0];
    let probes = tank.collision_points();
    let probe_y = -74.45 * 11.0 / 16.0;
    assert_eq!(probes[5], tank.local_to_global(Point::new(-35.8, probe_y)));
    assert_eq!(probes[6], tank.local_to_global(Point::new(35.8, probe_y)));
    let start = battle.tanks[0].pose();
    let throttle = TankInput {
        backward: true,
        left: true,
        ..IDLE
    };
    battle.step(&[FIRE, IDLE]).unwrap();
    for ticks_left in (1..ELTOROCHARGETIME).rev() {
        assert!(
            matches!(battle.snapshot().equipment()[0], EquipmentSnapshot::ElToro {
            phase: ToroPhase::Charging { ticks_left: left }, ..
        } if left == ticks_left)
        );
        assert_eq!(battle.tanks[0].pose(), start);
        battle.step(&[throttle, IDLE]).unwrap();
    }
    let unit = battle.maze.scale() / 50.0;
    close(
        battle.tanks[0].pose().position.x - start.position.x,
        ELTOROSPEED * unit,
    );
    assert_eq!(battle.snapshot().toro_trails().len(), 1);
    let frame = battle.snapshot();
    let [a, b, c, d] = frame.toro_trails()[0].corners;
    assert_eq!([a, d], [b, c]);
    let expected_horn_x = battle.tanks[0].pose().position.x + battle.maze.scale() * 4.5 / 16.0;
    let expected_radius = (battle.maze.scale() * 0.14).max(5.0);
    assert!(matches!(frame.equipment()[0], EquipmentSnapshot::ElToro {
        horns, radius, ..
    } if (horns[0].x - expected_horn_x).abs() < 1e-9 && (radius - expected_radius).abs() < 1e-9));
    for _ in 1..ELTORORUNTIME {
        battle.step(&[throttle, IDLE]).unwrap();
    }
    close(
        battle.tanks[0].pose().position.x - start.position.x,
        f64::from(ELTORORUNTIME) * ELTOROSPEED * unit,
    );
    assert_eq!(battle.tanks[0].pose().angle_deg, 90.0);
    assert_eq!(battle.tanks[0].equipment(), None);
    assert!(battle.bullets().is_empty());
    for _ in 0..4 {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    assert!(battle.snapshot().toro_trails().is_empty());
    battle.step(&[FIRE, IDLE]).unwrap();
    assert_eq!(battle.bullets().len(), 1);
}

#[test]
fn toro_charge_rams_enemy_and_stops_cleanly_at_a_wall() {
    let maze = corridor();
    let mut battle = line_battle(at(&maze, 10, 90.0), at(&maze, 11, 270.0), maze);
    let start_x = battle.tanks[0].pose().position.x;
    assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
    battle.step(&[FIRE, IDLE]).unwrap();
    // 升级版蛮牛冲锋可撞毁路径上的敌方坦克，且撞墙后稳稳停在墙边不闪现回起点。
    let mut ram_hits = Vec::new();
    for _ in 0..15 {
        ram_hits.extend(battle.step(&[IDLE, IDLE]).unwrap().hits);
    }
    assert!(battle.tanks[0].pose().position.x > start_x);
    assert_eq!(ram_hits, vec![Hit { owner: 0, victim: 1 }]);
    assert!(!battle.tanks[1].is_alive());

    let maze = Maze::from_passages(4, 1, &[]).unwrap();
    let mut wall = line_battle(at(&maze, 1, 90.0), at(&maze, 2, 270.0), maze);
    assert!(wall.set_equipment(0, Some(EquipmentKind::ElToro)));
    wall.step(&[FIRE, IDLE]).unwrap();
    for _ in 0..ELTOROCHARGETIME + 2 {
        assert!(wall.step(&[IDLE, IDLE]).unwrap().hits.is_empty());
    }
    assert!(wall.tanks[1].is_alive());
    assert_eq!(wall.tanks[0].equipment(), None);
    assert!(wall.tanks[0].pose().position.x < 2.0 * wall.maze.scale());
}

#[test]
fn shield_api_follows_its_tank_freezes_and_does_not_join_the_crate_pool() {
    let mut battle = arena();
    assert!(!battle.set_equipment(2, Some(EquipmentKind::Shield)));
    assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
    for _ in 0..35 {
        battle.step(&[IDLE, IDLE]).unwrap();
    }
    let moving = TankInput {
        forward: true,
        ..IDLE
    };
    battle.step(&[moving, IDLE]).unwrap();
    let frame = battle.snapshot();
    assert!(matches!(frame.equipment()[0], EquipmentSnapshot::Shield {
        center, radius, impacts_left: 2, ..
    } if center == battle.tanks[0].pose().position && (radius - 35.0 * battle.maze.scale() / 50.0).abs() < 1e-9));
    assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
    assert_eq!(frame.equipment(), battle.snapshot().equipment());
    assert_eq!(battle.enabled_specials(), &WeaponKind::IMPLEMENTED_SPECIALS);
    battle.phase = RoundPhase::Frozen { ticks_left: 3 };
    battle.step(&[moving, IDLE]).unwrap();
    assert_eq!(frame.equipment(), battle.snapshot().equipment());
    battle.restart_round().unwrap();
    assert!(battle.snapshot().equipment().is_empty());
}
