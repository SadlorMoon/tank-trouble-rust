use tank_ai::{LaikaBot, LaikaStatus};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, Maze, MazeOptions, Point,
    ProjectileKind, SplitMix64, TankInput, TankPose, ToroPhase, WeaponKind,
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
fn leaves_the_retreat_dead_end_even_when_its_bullet_quota_is_full() {
    let settings = BattleSettings {
        max_bullets: 1,
        ..BattleSettings::default()
    };
    let mut battle = with_spawns(
        open_maze(6, 1),
        settings,
        &[(0.5, 0.5, 90.0), (5.5, 0.5, 270.0)],
    );
    let mut bot = LaikaBot::new(BOT, settings);
    battle.step(&[NEUTRAL, fire()]).unwrap();
    for _ in 0..20 {
        let snapshot = battle.snapshot();
        assert_eq!(snapshot.tanks()[BOT].live_bullets, 1);
        let input = bot.input(battle.maze(), &snapshot);
        battle.step(&[NEUTRAL, input]).unwrap();
        if battle.tanks()[BOT].pose().position.x < 5.0 * battle.maze().scale() {
            return;
        }
    }
    panic!("the bot waited at the retreat dead end");
}

#[test]
fn turns_to_the_seeded_opening_heading_after_fifteen_idle_frames() {
    let options = MazeOptions {
        width: 6,
        height: 4,
        open_dead_ends: false,
    };
    let settings = BattleSettings::default();
    let maze = Maze::generate(options, &mut SplitMix64::new(17)).unwrap();
    let mut battle = with_spawns(maze, settings, &[(3.5, 1.5, -90.0), (1.5, 1.5, 90.0)]);
    let mut bots = [0, 1].map(|id| LaikaBot::new(id, settings).with_round_start_seed(17));
    for _ in 0..15 {
        let snapshot = battle.snapshot();
        assert!(bots
            .iter_mut()
            .all(|bot| bot.input(battle.maze(), &snapshot) == NEUTRAL));
        battle.step(&[NEUTRAL; 2]).unwrap();
    }
    let snapshot = battle.snapshot();
    assert_eq!(
        bots[0].input(battle.maze(), &snapshot),
        TankInput {
            right: true,
            ..NEUTRAL
        }
    );
    assert_eq!(
        bots[1].input(battle.maze(), &snapshot),
        TankInput {
            left: true,
            ..NEUTRAL
        }
    );
}

#[test]
fn laser_carrier_can_move_before_its_first_aimer_sample() {
    let mut battle = fixture(open_maze(6, 1), (5.5, 0.5, 270.0), (0.5, 0.5, 270.0));
    assert!(battle.debug_set_weapon(BOT, WeaponKind::Laser));
    let snapshot = battle.snapshot();
    assert!(snapshot.aimers().is_empty());
    assert!(snapshot.lasers().is_empty());
    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    let input = bot.input(battle.maze(), &snapshot);
    assert!(input.backward && !input.fire);
    battle.step(&[NEUTRAL, input]).unwrap();
    assert!(battle.tanks()[BOT].pose().position.x > snapshot.tanks()[BOT].pose.position.x);
    assert!(battle
        .snapshot()
        .aimers()
        .iter()
        .any(|aimer| aimer.owner == BOT));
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
    for _ in 0..2000 {
        if !battle.snapshot().crates().is_empty() {
            break;
        }
        battle.step(&[NEUTRAL; 2]).unwrap();
    }
    assert!(
        !battle.snapshot().crates().is_empty(),
        "laser crate did not spawn"
    );
    let mut bot = LaikaBot::new(BOT, settings);
    let mut collecting = false;
    for _ in 0..240 {
        let input = bot.input(battle.maze(), &battle.snapshot());
        collecting |= bot.status() == LaikaStatus::Collecting;
        battle.step(&[NEUTRAL, input]).unwrap();
        if battle.tanks()[BOT].weapon() == WeaponKind::Laser {
            assert!(collecting);
            assert!(!battle
                .snapshot()
                .aimers()
                .iter()
                .any(|aimer| aimer.owner == BOT));
            battle.step(&[NEUTRAL; 2]).unwrap();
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
    for _ in 0..2000 {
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
        let mut running = false;
        for _ in 0..60 {
            let snapshot = battle.snapshot();
            charging |= snapshot.equipment().iter().any(|gear| {
                matches!(gear, EquipmentSnapshot::ElToro { owner, phase: ToroPhase::Charging { .. }, .. } if *owner == id)
            });
            running |= snapshot.equipment().iter().any(|gear| {
                matches!(gear, EquipmentSnapshot::ElToro { owner, phase: ToroPhase::Running { .. }, .. } if *owner == id)
            });
            let mut inputs = [NEUTRAL; 2];
            inputs[id] = laika.input(battle.maze(), &snapshot);
            battle.step(&inputs).unwrap();
        }
        assert!(
            charging && running,
            "slot {id} did not finish its El Toro charge"
        );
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
fn seeded_laser_stops_steering_for_the_trigger_and_beam() {
    let settings = BattleSettings::default();
    let mut battle = fixture(open_maze(6, 3), (4.5, 1.5, 0.0), (1.5, 1.5, 60.0));
    assert!(battle.debug_set_weapon(BOT, WeaponKind::Laser));
    let mut bot = LaikaBot::new(BOT, settings).with_round_start_seed(42);
    let mut fired = false;
    for _ in 0..55 {
        let before = battle.snapshot();
        let input = bot.input(battle.maze(), &before);
        let beam_active = before.lasers().iter().any(|beam| beam.owner == BOT);
        if !fired && input.fire {
            assert_eq!(input, fire());
            fired = true;
        }
        if beam_active && before.tanks()[BOT].weapon == WeaponKind::Laser {
            assert_eq!(input, NEUTRAL);
        }
        battle.step(&[NEUTRAL, input]).unwrap();
    }
    assert!(fired);
}

#[test]
fn remote_pilot_keeps_steering_without_second_press_cancel_under_4399_rules() {
    let settings = BattleSettings::default();
    let mut battle = fixture(open_maze(8, 3), (0.7, 1.5, 90.0), (2.5, 1.5, 90.0));
    assert!(battle.debug_set_weapon(BOT, WeaponKind::RcMissile));
    battle.step(&[NEUTRAL, fire()]).unwrap();
    let mut bot = LaikaBot::new(BOT, settings);
    for _ in 0..10 {
        let before = battle.snapshot();
        assert!(before.tanks()[BOT].control_locked);
        let input = bot.input(battle.maze(), &before);
        assert!(
            !input.fire,
            "original 4399 RC missile has no second-press cancel; pilot should steer instead"
        );
        battle.step(&[NEUTRAL, input]).unwrap();
    }
}

#[test]
fn shield_carrier_accepts_a_single_intercept_when_the_shield_covers_the_hull() {
    let settings = BattleSettings::default();
    let mut battle = fixture(open_maze(7, 3), (1.5, 1.5, 90.0), (4.5, 1.5, 270.0));
    assert!(battle.set_equipment(BOT, Some(EquipmentKind::Shield)));
    for _ in 0..25 {
        battle.step(&[NEUTRAL; 2]).unwrap();
    }
    let mut bot = LaikaBot::new(BOT, settings);
    battle.step(&[fire(), NEUTRAL]).unwrap();
    for _ in 0..45 {
        let state = battle.snapshot();
        if state.equipment().iter().any(|gear| {
            matches!(
                gear,
                EquipmentSnapshot::Shield {
                    owner: BOT,
                    impacts_left: 1,
                    ..
                }
            )
        }) {
            assert!(state.tanks()[BOT].alive);
            return;
        }
        let input = bot.input(battle.maze(), &state);
        battle.step(&[NEUTRAL, input]).unwrap();
    }
    panic!("the incoming cannon round never reached the shield");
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
    let diagnose = std::env::var_os("TANK_AI_TRACE_STALL").is_some();
    for seed in [17, 42, 119] {
        let mut battle = Battle::new_random_round(2, settings, Some(options), seed).unwrap();
        battle.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
        assert!(battle.debug_spawn_crate());
        let mut bots = [0, 1].map(|id| LaikaBot::new(id, settings).with_round_start_pause());
        let mut snapshot = battle.snapshot();
        let mut stalled = [0; 2];
        let mut stationary = [0; 2];
        let mut longest_stall = [0; 2];
        let mut longest_stationary = [0; 2];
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
            let mut next = battle.snapshot();
            let restarted = next.round_number() != snapshot.round_number();
            restarts += usize::from(restarted);
            if restarted {
                stalled = [0; 2];
                stationary = [0; 2];
            }
            if (restarted || next.tick() % 90 == 0) && !next.frozen() && battle.debug_spawn_crate()
            {
                next = battle.snapshot();
            }
            if snapshot.tanks().is_empty() || next.tanks().is_empty() {
                snapshot = next;
                continue;
            }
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
                if diagnose && seed == 119 && id == 1 && (2500..=2815).contains(&next.tick()) {
                    eprintln!(
                        "tick {} r={} status={:?} input={:?} pos={:?} foe_pos={:?} eq={:?} crates={:?} w={:?} fw={:?}",
                        next.tick(),
                        snapshot.round_number(),
                        bots[id].status(),
                        input[id],
                        before.pose,
                        snapshot.tanks()[0].pose,
                        snapshot.equipment(),
                        snapshot.crate_rewards(),
                        before.weapon,
                        snapshot.tanks()[0].weapon
                    );
                }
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
                longest_stall[id] = longest_stall[id].max(stalled[id]);
                longest_stationary[id] = longest_stationary[id].max(stationary[id]);
                assert!(
                    stationary[id] < 300,
                    "slot {id} made no progress at seed {seed}, tick {}: round={} frozen={} phase={:?} status={:?} weapon={:?} pose={:?} cell={:?} foe_alive={} foe_cell={:?} reachable={:?} input={:?} eq={:?} crates={:?}",
                    next.tick(),
                    snapshot.round_number(),
                    snapshot.frozen(),
                    snapshot.phase(),
                    bots[id].status(),
                    before.weapon,
                    before.pose,
                    battle.maze().cell_at(before.pose.position),
                    snapshot.tanks()[1 - id].alive,
                    battle.maze().cell_at(snapshot.tanks()[1 - id].pose.position),
                    battle.maze().cell_at(before.pose.position).zip(battle.maze().cell_at(snapshot.tanks()[1 - id].pose.position)).map(|(a, b)| battle.maze().reachable_from(a).contains(&b)),
                    input[id],
                    snapshot.equipment(),
                    snapshot.crate_rewards()
                );
            }
            snapshot = next;
        }
        if diagnose {
            eprintln!(
                "seed {seed} longest stalled movement {longest_stall:?}, longest stationary {longest_stationary:?}, restarts {restarts}"
            );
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

#[test]
fn laser_laikas_do_not_freeze_dodging_through_a_wall() {
    // 复现两辆激光 Laika 在窄走廊隔着实墙面对面互瞄的场景：
    // 隔墙瞄准线打不到对方，双方都不应卡死在 Dodging，而应继续绕路机动。
    let maze = Maze::from_passages(
        5,
        3,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(4, 0), Cell::new(4, 1)),
            (Cell::new(4, 1), Cell::new(4, 2)),
            (Cell::new(4, 2), Cell::new(3, 2)),
            (Cell::new(3, 2), Cell::new(2, 2)),
            (Cell::new(2, 2), Cell::new(1, 2)),
            (Cell::new(1, 2), Cell::new(0, 2)),
        ],
    )
    .unwrap();
    let settings = BattleSettings::default();
    let mut battle = with_spawns(maze, settings, &[(1.5, 0.5, 180.0), (1.5, 2.5, 0.0)]);
    assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
    assert!(battle.debug_set_weapon(1, WeaponKind::Laser));
    let mut bots = [LaikaBot::new(0, settings), LaikaBot::new(1, settings)];
    let start0 = battle.tanks()[0].pose().position;
    let start1 = battle.tanks()[1].pose().position;
    let mut moved0 = 0.0_f64;
    let mut moved1 = 0.0_f64;
    for _ in 0..45 {
        let snapshot = battle.snapshot();
        let inputs = [
            bots[0].input(battle.maze(), &snapshot),
            bots[1].input(battle.maze(), &snapshot),
        ];
        assert_ne!(bots[0].status(), LaikaStatus::Dodging);
        assert_ne!(bots[1].status(), LaikaStatus::Dodging);
        battle.step(&inputs).unwrap();
        let p0 = battle.tanks()[0].pose().position;
        let p1 = battle.tanks()[1].pose().position;
        moved0 = moved0.max((p0.x - start0.x).hypot(p0.y - start0.y));
        moved1 = moved1.max((p1.x - start1.x).hypot(p1.y - start1.y));
    }
    let scale = battle.maze().scale();
    assert!(
        moved0 > scale * 0.5 && moved1 > scale * 0.5,
        "laser Laikas stalled across a wall: moved0={moved0:.1}, moved1={moved1:.1}, scale={scale:.1}"
    );
}

#[test]
fn laika_respects_custom_teams_2v2v2_and_never_shoots_teammate() {
    // Part 1: 6P 2v2v2 [0,0,1,1,2,2], Slot 0 (Laika, team 0) directly faces Slot 1 (teammate, team 0)
    // in a sealed corridor while enemies (teams 1 & 2) are in a separate sealed row.
    // Laika must NEVER fire at its own teammate Slot 1.
    let sealed_maze = Maze::from_passages(
        4,
        2,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(0, 1), Cell::new(1, 1)),
            (Cell::new(1, 1), Cell::new(2, 1)),
            (Cell::new(2, 1), Cell::new(3, 1)),
        ],
    )
    .unwrap();
    let settings = BattleSettings::default();
    let mut battle = with_spawns(
        sealed_maze,
        settings,
        &[
            (0.5, 0.5, 0.0),
            (1.5, 0.5, 180.0),
            (0.5, 1.5, 0.0),
            (1.5, 1.5, 0.0),
            (2.5, 1.5, 0.0),
            (3.5, 1.5, 0.0),
        ],
    );
    battle.set_custom_teams(&[0, 0, 1, 1, 2, 2]).unwrap();
    let mut laika = LaikaBot::new(0, settings);
    let mut fired_at_teammate = false;
    for _ in 0..80 {
        let snap = battle.snapshot();
        let input0 = laika.input(battle.maze(), &snap);
        if input0.fire {
            fired_at_teammate = true;
            break;
        }
        battle
            .step(&[
                input0,
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
            ])
            .unwrap();
    }
    assert!(
        !fired_at_teammate,
        "Laika must never shoot its teammate in custom 2v2v2"
    );
    assert!(battle.tanks()[1].is_alive(), "teammate Slot 1 must stay alive");

    // Part 2: In 6P 2v2v2 [0,0,1,1,2,2], Slot 2 is Team 1 (enemy of Slot 0, NOT legacy 3v3 teammate).
    // Laika on Slot 0 directly facing Slot 2 must fire and eliminate Slot 2.
    let open_maze = Maze::from_passages(
        6,
        2,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(4, 0), Cell::new(5, 0)),
            (Cell::new(0, 1), Cell::new(1, 1)),
            (Cell::new(1, 1), Cell::new(2, 1)),
            (Cell::new(2, 1), Cell::new(3, 1)),
            (Cell::new(3, 1), Cell::new(4, 1)),
            (Cell::new(4, 1), Cell::new(5, 1)),
        ],
    )
    .unwrap();
    let mut battle2 = with_spawns(
        open_maze,
        settings,
        &[
            (0.5, 0.5, 0.0),   // Slot 0: Laika (Team 0)
            (0.5, 1.5, 0.0),   // Slot 1: Teammate (Team 0)
            (2.5, 0.5, 180.0), // Slot 2: Enemy (Team 1) right in front of Slot 0
            (2.5, 1.5, 0.0),   // Slot 3: Enemy (Team 1)
            (4.5, 1.5, 0.0),   // Slot 4: Enemy (Team 2)
            (5.5, 1.5, 0.0),   // Slot 5: Enemy (Team 2)
        ],
    );
    battle2.set_custom_teams(&[0, 0, 1, 1, 2, 2]).unwrap();
    let mut laika2 = LaikaBot::new(0, settings);
    let mut killed_slot2 = false;
    for _ in 0..100 {
        let snap = battle2.snapshot();
        let input0 = laika2.input(battle2.maze(), &snap);
        battle2
            .step(&[
                input0,
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
            ])
            .unwrap();
        if !battle2.tanks()[2].is_alive() {
            killed_slot2 = true;
            break;
        }
    }
    assert!(
        killed_slot2,
        "Laika (Slot 0, Team 0) must target and eliminate Slot 2 (Team 1) in 6P 2v2v2"
    );
}

#[test]
fn laika_team_holds_fire_through_ally_in_2v2_and_ignores_immune_ally_fire_in_3v3() {
    // Part 1 (2v2 friendly-fire ON): Slot 0 (Laika, Team 0) aims East straight through
    // teammate Slot 1 (Team 0) toward enemy Slot 2 (Team 1) in a straight corridor.
    // Laika MUST hold fire instead of shooting through its own teammate!
    let corridor_maze = Maze::from_passages(
        5,
        2,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(0, 1), Cell::new(1, 1)),
            (Cell::new(1, 1), Cell::new(2, 1)),
            (Cell::new(2, 1), Cell::new(3, 1)),
            (Cell::new(3, 1), Cell::new(4, 1)),
        ],
    )
    .unwrap();
    let settings = BattleSettings::default();
    let mut b2v2 = with_spawns(
        corridor_maze,
        settings,
        &[
            (0.5, 0.5, 90.0),  // Slot 0: Team 0 Laika facing East
            (1.5, 0.5, 90.0),  // Slot 1: Team 0 teammate right in front of Slot 0
            (3.5, 0.5, 270.0), // Slot 2: Team 1 enemy behind teammate Slot 1
            (3.5, 1.5, 270.0), // Slot 3: Team 1 enemy in sealed row 1
        ],
    );
    b2v2.set_custom_teams(&[0, 0, 1, 1]).unwrap();
    let mut laika0 = LaikaBot::new(0, settings);
    for tick in 0..60 {
        let snap = b2v2.snapshot();
        let in0 = laika0.input(b2v2.maze(), &snap);
        if tick == 0 {
            assert!(
                !in0.fire,
                "Laika must hold fire on tick 0 when aiming straight through its teammate"
            );
        }
        b2v2.step(&[in0, NEUTRAL, NEUTRAL, NEUTRAL]).unwrap();
        assert!(
            b2v2.tanks()[1].is_alive(),
            "Laika must never team-kill teammate Slot 1 in 2v2 (died at tick {tick})"
        );
    }

    // Part 2 (explicit 6P 3v3 with friendly-fire ON): Slot 0 (Team 0) fires straight East
    // toward teammate Slot 1 (Laika, Team 0). Because 6P no longer has implicit friendly-fire
    // immunity, Slot 1 treats incoming lethal friendly bullets as real threats and dodges!
    let maze3v3 = Maze::from_passages(
        5,
        2,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(4, 0), Cell::new(4, 1)),
            (Cell::new(3, 1), Cell::new(4, 1)),
            (Cell::new(2, 1), Cell::new(3, 1)),
            (Cell::new(1, 1), Cell::new(2, 1)),
            (Cell::new(0, 1), Cell::new(1, 1)),
        ],
    )
    .unwrap();
    let mut b3v3 = with_spawns(
        maze3v3,
        settings,
        &[
            (0.5, 0.5, 90.0),  // Slot 0: Team 0 shooter facing East
            (2.5, 0.5, 270.0), // Slot 1: Team 0 Laika
            (3.5, 0.5, 90.0),  // Slot 2: Team 0 ally
            (0.5, 1.5, 90.0),  // Slot 3: Team 1 enemy
            (1.5, 1.5, 90.0),  // Slot 4: Team 1 enemy
            (2.5, 1.5, 90.0),  // Slot 5: Team 1 enemy
        ],
    );
    b3v3.set_custom_teams(&[0, 0, 0, 1, 1, 1]).unwrap();
    assert!(!b3v3.snapshot().is_friendly_fire_immune(0, 1));
    b3v3.step(&[
        TankInput {
            fire: true,
            ..NEUTRAL
        },
        NEUTRAL,
        NEUTRAL,
        NEUTRAL,
        NEUTRAL,
        NEUTRAL,
    ])
    .unwrap();
    let mut laika1 = LaikaBot::new(1, settings);
    let mut dodged = false;
    for _ in 0..15 {
        let snap = b3v3.snapshot();
        let in1 = laika1.input(b3v3.maze(), &snap);
        if laika1.status() == LaikaStatus::Dodging {
            dodged = true;
            break;
        }
        b3v3.step(&[NEUTRAL, in1, NEUTRAL, NEUTRAL, NEUTRAL, NEUTRAL])
            .unwrap();
    }
    assert!(
        dodged,
        "Laika must dodge lethal incoming bullets in explicit 6P 3v3"
    );
}

#[test]
fn laika_shield_still_dodges_piercing_laser_aimer() {
    // Pure 4399 Shield only reflects Bullets & RC Missiles — Laser pierces Shield!
    // Verify Laika carrying a full 2-hit Shield STILL dodges an enemy Laser aimer.
    let maze = Maze::from_passages(
        4,
        2,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(2, 0), Cell::new(2, 1)),
            (Cell::new(1, 1), Cell::new(2, 1)),
        ],
    )
    .unwrap();
    let settings = BattleSettings::default();
    let mut battle = with_spawns(maze, settings, &[(0.5, 0.5, 90.0), (2.5, 0.5, 180.0)]);
    assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
    assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
    // Expand shield fully (35 ticks).
    for _ in 0..36 {
        battle.step(&[NEUTRAL, NEUTRAL]).unwrap();
    }
    let mut laika1 = LaikaBot::new(1, settings);
    let snap = battle.snapshot();
    assert!(!snap.aimers().is_empty(), "Laser aimer should be visible");
    let input1 = laika1.input(battle.maze(), &snap);
    assert_eq!(
        laika1.status(),
        LaikaStatus::Dodging,
        "Shielded Laika must dodge shield-piercing Laser aimer (input={input1:?})"
    );
    assert!(
        input1.forward || input1.backward,
        "Shielded Laika should move off the Laser aimer line"
    );
}
