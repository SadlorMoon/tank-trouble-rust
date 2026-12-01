use tank_ai::{LaikaBot, LaikaStatus};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, Maze, MazeOptions, Point,
    ProjectileKind, TankInput, TankPose, ToroPhase, WeaponKind,
};

const P1: usize = 0;
const BOT: usize = 1;
const NEUTRAL: TankInput = TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
};

fn open_maze(width: u32, height: u32) -> Maze {
    let mut passages = Vec::new();
    for y in 0..height {
        for x in 0..width {
            for neighbor in [Cell::new(x + 1, y), Cell::new(x, y + 1)] {
                if neighbor.x < width && neighbor.y < height {
                    passages.push((Cell::new(x, y), neighbor));
                }
            }
        }
    }
    Maze::from_passages(width, height, &passages).unwrap()
}

fn fixture(maze: Maze, player: (f64, f64, f64), bot: (f64, f64, f64)) -> Battle {
    with_spawns(maze, BattleSettings::default(), &[player, bot])
}

fn with_spawns(maze: Maze, settings: BattleSettings, spawns: &[(f64, f64, f64)]) -> Battle {
    let (width, height) = maze.dimensions();
    let scale = maze.scale();
    let poses: Vec<_> = spawns
        .iter()
        .map(|&(x, y, angle)| {
            assert!(x < f64::from(width) && y < f64::from(height));
            TankPose::new(Point::new(scale * x, scale * y), angle)
        })
        .collect();
    Battle::new(maze, settings, &poses).unwrap()
}

fn fire() -> TankInput {
    TankInput {
        fire: true,
        ..NEUTRAL
    }
}

#[test]
fn fires_directly_and_hits_a_stationary_enemy() {
    let mut battle = fixture(open_maze(5, 1), (3.5, 0.5, 0.0), (0.5, 0.5, 90.0));
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert!(input.fire);
    assert_eq!(bot.status(), LaikaStatus::Firing);
    battle.step(&[NEUTRAL, input]).unwrap();
    let hit = (0..45)
        .flat_map(|_| battle.step(&[NEUTRAL; 2]).unwrap().hits)
        .any(|hit| hit.owner == BOT && hit.victim == P1);
    assert!(hit, "the actual core bullet must hit the stationary enemy");
}

#[test]
fn sees_one_bank_shot_and_core_bullet_reflects_before_impact() {
    let maze = open_maze(4, 1);
    let y = 0.64;
    let from_x = 0.65;
    let wall_edge = maze.wall_thickness() / (2.0 * maze.scale());
    let target_x = from_x + 2.0 * (y - wall_edge) / 30.0_f64.to_radians().tan();
    let mut battle = fixture(maze, (target_x, y, 90.0), (from_x, y, 60.0));
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert!(input.fire, "Laika must accept this safe ricochet");
    battle.step(&[NEUTRAL, input]).unwrap();
    assert!(battle.bullets()[0].velocity().y < 0.0);
    let mut reflected = false;
    for _ in 0..50 {
        let result = battle.step(&[NEUTRAL; 2]).unwrap();
        reflected |= battle
            .bullets()
            .iter()
            .any(|bullet| bullet.velocity().y > 0.0);
        if result
            .hits
            .iter()
            .any(|hit| hit.owner == BOT && hit.victim == P1)
        {
            assert!(reflected, "the hit must follow an observed wall reflection");
            return;
        }
    }
    panic!("the accepted bank shot missed");
}

#[test]
fn leads_a_crossing_target_using_consecutive_snapshots() {
    let mut battle = fixture(open_maze(5, 5), (2.7, 1.08, 180.0), (0.75, 2.5, 90.0));
    let scale = battle.maze().scale();
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    let running = TankInput {
        forward: true,
        ..NEUTRAL
    };

    // Observe the initial position, then let P1 establish visible motion.
    assert!(!bot.input(battle.maze(), &battle.snapshot()).fire);
    battle.step(&[running, NEUTRAL]).unwrap();
    assert!(battle.tanks()[P1].pose().position.y < 1.3 * scale);
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert!(
        input.fire,
        "the moving enemy is still well outside the shot line"
    );
    battle.step(&[running, input]).unwrap();

    for _ in 0..27 {
        let before = battle.tanks()[P1].pose().position;
        let result = battle.step(&[running, NEUTRAL]).unwrap();
        if result
            .hits
            .iter()
            .any(|hit| hit.owner == BOT && hit.victim == P1)
        {
            assert!(battle.tanks()[P1].pose().position.y - before.y > 0.05 * scale);
            return;
        }
    }
    panic!("the shot missed the moving enemy");
}

#[test]
fn holds_fire_when_a_near_wall_would_return_the_shot_into_its_muzzle() {
    let mut battle = fixture(open_maze(3, 1), (1.5, 0.65, 90.0), (1.5, 0.40, 0.0));
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    assert!(!bot.input(battle.maze(), &battle.snapshot()).fire);
    let hits = (0..5)
        .flat_map(|tick| {
            battle
                .step(&[NEUTRAL, if tick == 0 { fire() } else { NEUTRAL }])
                .unwrap()
                .hits
        })
        .collect::<Vec<_>>();
    assert!(hits.iter().any(|hit| hit.owner == BOT && hit.victim == BOT));
}

#[test]
fn dodges_an_incoming_bullet_that_hits_a_stationary_control() {
    let setup = || fixture(open_maze(5, 3), (0.55, 1.5, 90.0), (2.5, 1.5, 0.0));
    let mut control = setup();
    let mut battle = setup();
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    for fight in [&mut control, &mut battle] {
        fight.step(&[fire(), NEUTRAL]).unwrap();
    }
    let mut dodged = false;
    for _ in 0..30 {
        let input = bot.input(battle.maze(), &battle.snapshot());
        dodged |= bot.status() == LaikaStatus::Dodging && (input.forward || input.backward);
        battle.step(&[NEUTRAL, input]).unwrap();
        control.step(&[NEUTRAL; 2]).unwrap();
    }
    assert!(dodged, "Laika never drove out of the incoming flight line");
    assert!(battle.tanks()[BOT].is_alive());
    assert!(!control.tanks()[BOT].is_alive());
}

#[test]
fn anticipates_an_incoming_ricochet_before_it_touches_the_wall() {
    let maze = open_maze(5, 2);
    let y = 0.72;
    let from_x = 0.65;
    let wall_edge = maze.wall_thickness() / (2.0 * maze.scale());
    let target_x = from_x + 2.0 * (y - wall_edge) / 30.0_f64.to_radians().tan();
    let setup = || fixture(maze.clone(), (from_x, y, 60.0), (target_x, y, 180.0));
    let mut control = setup();
    let mut battle = setup();
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    for fight in [&mut control, &mut battle] {
        fight.step(&[fire(), NEUTRAL]).unwrap();
    }
    let mut preempted_reflection = false;
    for _ in 0..33 {
        let before_reflection = battle
            .bullets()
            .iter()
            .any(|bullet| bullet.owner() == P1 && bullet.velocity().y < 0.0);
        let input = bot.input(battle.maze(), &battle.snapshot());
        preempted_reflection |= before_reflection
            && bot.status() == LaikaStatus::Dodging
            && (input.forward || input.backward);
        battle.step(&[NEUTRAL, input]).unwrap();
        control.step(&[NEUTRAL; 2]).unwrap();
    }
    assert!(preempted_reflection);
    assert!(battle.tanks()[BOT].is_alive());
    assert!(!control.tanks()[BOT].is_alive());
}

#[test]
fn retaliates_during_evasive_movement_when_the_projected_muzzle_is_safe() {
    let settings = BattleSettings::default();
    let mut battle = with_spawns(
        open_maze(5, 5),
        settings,
        &[(2.5, 0.65, 180.0), (2.5, 2.5, 90.0), (4.15, 2.5, 0.0)],
    );
    let mut bot = LaikaBot::new(BOT, settings);
    battle.step(&[fire(), NEUTRAL, NEUTRAL]).unwrap();
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert_eq!(bot.status(), LaikaStatus::Dodging);
    assert!(input.fire && (input.forward || input.backward));
    battle.step(&[NEUTRAL, input, NEUTRAL]).unwrap();
    let hit = (0..23)
        .flat_map(|_| battle.step(&[NEUTRAL; 3]).unwrap().hits)
        .any(|hit| hit.owner == BOT && hit.victim == 2);
    assert!(hit);
}

#[test]
fn backs_out_of_a_dead_end_with_the_gun_facing_the_wall() {
    let settings = BattleSettings {
        max_bullets: 0,
        ..BattleSettings::default()
    };
    let mut battle = with_spawns(
        open_maze(6, 1),
        settings,
        &[(5.2, 0.5, 0.0), (0.40, 0.42, 270.0)],
    );
    let mut bot = LaikaBot::new(BOT, settings);
    let scale = battle.maze().scale();
    let mut furthest = 0.0_f64;
    for _ in 0..160 {
        let input = bot.input(battle.maze(), &battle.snapshot());
        battle.step(&[NEUTRAL, input]).unwrap();
        furthest = furthest.max(battle.tanks()[BOT].pose().position.x / scale);
    }
    assert!(
        furthest >= 4.0,
        "bot never escaped the corner: x={furthest:.2} cells"
    );
}

#[test]
fn pursues_an_observed_crate_and_collects_its_weapon() {
    let settings = BattleSettings {
        max_bullets: 0,
        ..BattleSettings::default()
    };
    let options = MazeOptions {
        width: 5,
        height: 4,
        open_dead_ends: false,
    };
    let mut battle = Battle::new_random_round(2, settings, Some(options), 132).unwrap();
    battle.set_enabled_specials(&[WeaponKind::Laser]);
    for _ in 0..650 {
        if !battle.snapshot().crates().is_empty() {
            break;
        }
        battle.step(&[NEUTRAL; 2]).unwrap();
    }
    assert!(!battle.snapshot().crates().is_empty());
    let mut bot = LaikaBot::new(BOT, settings);
    let mut collecting = false;
    for _ in 0..240 {
        let input = bot.input(battle.maze(), &battle.snapshot());
        collecting |= bot.status() == LaikaStatus::Collecting;
        battle.step(&[NEUTRAL, input]).unwrap();
        if battle.tanks()[BOT].weapon() == WeaponKind::Laser {
            assert!(collecting);
            assert!(battle
                .snapshot()
                .aimers()
                .iter()
                .any(|aimer| aimer.owner == BOT));
            return;
        }
    }
    panic!("Laika did not collect an available crate");
}

#[test]
fn dodges_a_visible_laser_aimer_before_the_player_pulls_the_trigger() {
    let settings = BattleSettings {
        max_bullets: 0,
        ..BattleSettings::default()
    };
    let mut battle = with_spawns(
        open_maze(6, 1),
        settings,
        &[(0.5, 0.5, 90.0), (5.45, 0.5, 0.0)],
    );
    battle.set_enabled_specials(&[WeaponKind::Laser]);
    for _ in 0..650 {
        if !battle.snapshot().crates().is_empty() {
            break;
        }
        battle.step(&[NEUTRAL; 2]).unwrap();
    }
    let forward = TankInput {
        forward: true,
        ..NEUTRAL
    };
    for _ in 0..60 {
        let snapshot = battle.snapshot();
        if let Some(aimer) = snapshot.aimers().iter().find(|aimer| aimer.owner == P1) {
            let target = &snapshot.tanks()[BOT];
            assert!(aimer.points.windows(2).any(|segment| {
                target
                    .hit_fraction_at(target.pose, segment[0], segment[1])
                    .is_some()
            }));
            assert!(snapshot.lasers().is_empty());
            let mut bot = LaikaBot::new(BOT, settings);
            let input = bot.input(battle.maze(), &snapshot);
            assert_eq!(bot.status(), LaikaStatus::Dodging);
            assert_ne!(input, NEUTRAL);
            return;
        }
        battle.step(&[forward, NEUTRAL]).unwrap();
    }
    panic!("the player did not pick up the laser");
}

#[test]
fn two_bots_on_seeded_maze_are_independent_of_call_order() {
    let settings = BattleSettings::default();
    let mut battle = Battle::new_random_round(3, settings, None, 119).unwrap();
    let mut bots = [LaikaBot::new(1, settings), LaikaBot::new(2, settings)];
    let mut reverse_order = [LaikaBot::new(1, settings), LaikaBot::new(2, settings)];
    let starts = [
        battle.tanks()[1].pose().position,
        battle.tanks()[2].pose().position,
    ];
    let mut moved = [false; 2];
    for _ in 0..380 {
        let snapshot = battle.snapshot();
        let maze = battle.maze();
        let first = bots[0].input(maze, &snapshot);
        let second = bots[1].input(maze, &snapshot);
        assert_eq!(second, reverse_order[1].input(maze, &snapshot));
        assert_eq!(first, reverse_order[0].input(maze, &snapshot));
        assert_eq!(first, bots[0].input(maze, &snapshot));
        assert_eq!(second, bots[1].input(maze, &snapshot));
        if snapshot.round_number() == 1 {
            for (index, start) in starts.into_iter().enumerate() {
                let position = snapshot.tanks()[index + 1].pose.position;
                moved[index] |=
                    (start.x - position.x).hypot(start.y - position.y) > maze.scale() * 0.5;
            }
        }
        battle.step(&[NEUTRAL, first, second]).unwrap();
    }
    assert_eq!(moved, [true, true]);
}

#[test]
fn seeded_one_player_match_scores_restarts_and_runs_for_two_thousand_ticks() {
    let settings = BattleSettings::default();
    let options = MazeOptions {
        width: 6,
        height: 5,
        open_dead_ends: false,
    };
    let mut battle = Battle::new_random_round(2, settings, Some(options), 0x4419).unwrap();
    let mut bot = LaikaBot::new(BOT, settings);
    let mut scored_round = None;
    let mut saw_bot_hit = false;
    let mut automatic_restarts = 0;
    for tick in 0..2000 {
        let side = battle.snapshot();
        let before_score = battle.scores().iter().sum::<u64>();
        let p1 = TankInput {
            fire: tick % 41 == 0,
            ..NEUTRAL
        };
        let input = bot.input(battle.maze(), &side);
        if side.frozen() {
            assert_eq!(input, NEUTRAL);
        }
        let result = battle.step(&[p1, input]).unwrap();
        saw_bot_hit |= result
            .hits
            .iter()
            .any(|hit| hit.owner == BOT && hit.victim == P1);
        let after_score = battle.scores().iter().sum::<u64>();
        if after_score > before_score {
            assert_eq!(after_score, before_score + 1);
            scored_round = Some(side.round_number());
        }
        if battle.round_number() > side.round_number() {
            assert_eq!(after_score, before_score);
            assert!(battle.tanks().iter().all(|tank| tank.is_alive()));
            assert!(battle.bullets().is_empty());
            automatic_restarts += 1;
        }
    }
    assert_eq!(battle.tick(), 2000);
    assert!(saw_bot_hit);
    assert!(scored_round.is_some(), "the match never settled a score");
    assert!(
        automatic_restarts > 0,
        "the match never restarted automatically"
    );
    let scores = battle.scores().to_vec();
    let round = battle.round_number();
    battle.restart_round().unwrap();
    assert_eq!(battle.scores(), scores);
    assert_eq!(battle.round_number(), round + 1);
    let snapshot = battle.snapshot();
    let mut fresh = LaikaBot::new(BOT, settings);
    assert_eq!(
        bot.input(battle.maze(), &snapshot),
        fresh.input(battle.maze(), &snapshot)
    );
}

#[test]
fn mirrored_slots_can_launch_each_special_and_ram() {
    for id in [0, 1] {
        for weapon in WeaponKind::IMPLEMENTED_SPECIALS {
            let target_x = if weapon == WeaponKind::Frag {
                5.65
            } else {
                3.65
            };
            let mut spawns = [(1.5, 1.5, 90.0), (target_x, 1.5, 270.0)];
            if id == 1 {
                spawns.reverse();
            }
            let settings = BattleSettings::default();
            let mut battle = with_spawns(open_maze(6, 3), settings, &spawns);
            battle.set_enabled_specials(&[]);
            assert!(battle.debug_set_weapon(id, weapon));
            let mut laika = LaikaBot::new(id, settings);
            let activated = (0..120).any(|_| {
                let mut inputs = [NEUTRAL; 2];
                inputs[id] = laika.input(battle.maze(), &battle.snapshot());
                let report = battle.step(&inputs).unwrap();
                assert!(!report.hits.iter().any(|hit| hit.victim == id));
                let state = battle.snapshot();
                match weapon {
                    WeaponKind::Laser => state.lasers().iter().any(|p| p.owner == id),
                    WeaponKind::DeathRay => state.death_rays().iter().any(|p| p.owner == id),
                    WeaponKind::Mine => state.mines().iter().any(|p| p.owner == id),
                    _ => {
                        let kind = match weapon {
                            WeaponKind::Frag => ProjectileKind::FragBomb,
                            WeaponKind::Gatling => ProjectileKind::Gatling,
                            WeaponKind::Homing => ProjectileKind::Homing,
                            WeaponKind::RcMissile => ProjectileKind::RcMissile,
                            _ => unreachable!(),
                        };
                        state
                            .projectiles()
                            .iter()
                            .any(|p| p.owner == id && p.kind == kind)
                    }
                }
            });
            assert!(activated, "slot {id} did not activate {weapon:?}");
        }

        let settings = BattleSettings::default();
        let mut spawns = [(1.5, 1.5, 90.0), (2.9, 1.5, 270.0)];
        if id == 1 {
            spawns.reverse();
        }
        let mut battle = with_spawns(open_maze(5, 3), settings, &spawns);
        assert!(battle.set_equipment(id, Some(EquipmentKind::ElToro)));
        assert!(battle.set_equipment(1 - id, Some(EquipmentKind::Shield)));
        let mut laika = LaikaBot::new(id, settings);
        let mut charging = false;
        let hit = (0..60).any(|_| {
            let snapshot = battle.snapshot();
            charging |= snapshot.equipment().iter().any(|gear| {
                matches!(gear, EquipmentSnapshot::ElToro { owner, phase: ToroPhase::Charging { .. }, .. } if *owner == id)
            });
            let mut inputs = [NEUTRAL; 2];
            inputs[id] = laika.input(battle.maze(), &snapshot);
            battle.step(&inputs).unwrap().hits.iter().any(|hit| hit.owner == id && hit.victim == 1 - id)
        });
        assert!(charging && hit, "slot {id} did not finish its ram");
    }
}

#[test]
fn both_slots_detonate_frag_only_with_a_clear_enemy_and_safe_owner() {
    for id in [0, 1] {
        let settings = BattleSettings::default();
        let mut spawns = [(1.5, 1.5, 90.0), (6.2, 2.35, 270.0)];
        if id == 1 {
            spawns.reverse();
        }
        let mut battle = with_spawns(open_maze(8, 3), settings, &spawns);
        assert!(battle.debug_set_weapon(id, WeaponKind::Frag));
        let mut inputs = [NEUTRAL; 2];
        inputs[id] = fire();
        battle.step(&inputs).unwrap();
        battle.step(&[NEUTRAL; 2]).unwrap();
        let mut laika = LaikaBot::new(id, settings);
        assert!(!laika.input(battle.maze(), &battle.snapshot()).fire);
        for _ in 0..32 {
            battle.step(&[NEUTRAL; 2]).unwrap();
        }
        inputs[id] = laika.input(battle.maze(), &battle.snapshot());
        assert!(inputs[id].fire, "slot {id} missed the detonation window");
        battle.step(&inputs).unwrap();
        let snapshot = battle.snapshot();
        assert!(snapshot
            .projectiles()
            .iter()
            .any(|p| p.owner == id && p.kind == ProjectileKind::Fragment));
        assert!(snapshot.tanks()[id].alive);
    }
}

#[test]
fn sandbox_gatling_reequip_releases_the_old_trigger() {
    let settings = BattleSettings::default();
    let mut battle = fixture(open_maze(6, 2), (1.5, 0.5, 90.0), (4.5, 0.5, 270.0));
    assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
    let mut bot = LaikaBot::new(0, settings);
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert!(input.fire);
    battle.step(&[input, NEUTRAL]).unwrap();
    assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
    bot.reset_loadout();
    let input = bot.input(battle.maze(), &battle.snapshot());
    assert!(!input.fire);
    battle.step(&[input, NEUTRAL]).unwrap();
    assert!((0..25).any(|_| {
        let input = bot.input(battle.maze(), &battle.snapshot());
        battle.step(&[input, NEUTRAL]).unwrap();
        battle
            .snapshot()
            .projectiles()
            .iter()
            .any(|p| p.owner == 0 && p.kind == ProjectileKind::Gatling)
    }));
}

#[test]
fn p0_and_p1_duel_for_three_thousand_ticks_with_all_crate_weapons() {
    let settings = BattleSettings::default();
    let options = MazeOptions {
        width: 6,
        height: 5,
        open_dead_ends: false,
    };
    let mut kills = [0; 2];
    let mut pickups = [0; 2];
    for seed in [17, 42, 119] {
        let mut battle = Battle::new_random_round(2, settings, Some(options), seed).unwrap();
        battle.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
        let mut bots = [0, 1].map(|id| LaikaBot::new(id, settings).with_round_start_pause());
        let mut snapshot = battle.snapshot();
        let mut stalled = [0; 2];
        let mut stationary = [0; 2];
        let mut restarts = 0;
        for _ in 0..3000 {
            let input: [TankInput; 2] =
                std::array::from_fn(|id| bots[id].input(battle.maze(), &snapshot));
            if snapshot.frozen() {
                assert_eq!(input, [NEUTRAL; 2]);
            }
            for hit in battle.step(&input).unwrap().hits {
                if hit.owner != hit.victim {
                    kills[hit.owner] += 1;
                }
            }
            let next = battle.snapshot();
            let restarted = next.round_number() != snapshot.round_number();
            restarts += usize::from(restarted);
            for id in [0, 1] {
                let before = &snapshot.tanks()[id];
                let after = &next.tanks()[id];
                if !restarted
                    && before.weapon == WeaponKind::Bullet
                    && after.weapon != WeaponKind::Bullet
                {
                    pickups[id] += 1;
                }
                let advance = (after.pose.position.x - before.pose.position.x)
                    .hypot(after.pose.position.y - before.pose.position.y);
                let no_progress = !restarted
                    && before.alive
                    && after.alive
                    && !before.control_locked
                    && advance < next.scale() * 0.018;
                if no_progress && (input[id].forward || input[id].backward) {
                    stalled[id] += 1;
                } else {
                    stalled[id] = 0;
                }
                assert!(
                    stalled[id] < 40,
                    "slot {id} stuck at seed {seed}, tick {}",
                    next.tick()
                );
                stationary[id] = if no_progress { stationary[id] + 1 } else { 0 };
                assert!(
                    stationary[id] < 300,
                    "slot {id} made no progress at seed {seed}, tick {}",
                    next.tick()
                );
            }
            snapshot = next;
        }
        assert_eq!(battle.tick(), 3000);
        assert!(
            restarts > 0 && battle.scores().iter().sum::<u64>() > 0,
            "seed {seed}"
        );
    }
    assert!(kills.iter().all(|&count| count > 0), "kills {kills:?}");
    assert!(
        pickups.iter().all(|&count| count > 0),
        "pickups {pickups:?}"
    );
}
