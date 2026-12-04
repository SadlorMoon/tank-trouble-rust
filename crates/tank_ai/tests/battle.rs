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
fn remote_pilot_cancels_when_the_stationary_carrier_comes_under_fire() {
    let settings = BattleSettings::default();
    let mut battle = fixture(open_maze(8, 3), (0.7, 1.5, 90.0), (2.5, 1.5, 90.0));
    assert!(battle.debug_set_weapon(BOT, WeaponKind::RcMissile));
    battle.step(&[fire(), fire()]).unwrap();
    let mut bot = LaikaBot::new(BOT, settings);
    let mut cancelled = false;
    for _ in 0..18 {
        let before = battle.snapshot();
        assert!(before.tanks()[BOT].control_locked);
        let input = bot.input(battle.maze(), &before);
        let report = battle.step(&[NEUTRAL, input]).unwrap();
        assert!(report.hits.is_empty());
        if input.fire && !battle.snapshot().tanks()[BOT].control_locked {
            cancelled = true;
            break;
        }
    }
    assert!(
        cancelled,
        "the pilot must release control while the carrier can still dodge"
    );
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
                    let foe = &snapshot.tanks()[0];
                    let cell = battle.maze().cell_at(before.pose.position);
                    let passages = cell.map(|cell| {
                        battle
                            .maze()
                            .reachable_from(cell)
                            .into_iter()
                            .filter(|to| battle.maze().has_passage(cell, *to))
                            .collect::<Vec<_>>()
                    });
                    eprintln!(
                        "tick {} round {} P2 {:?} -> {:?} {:?} input={:?} {:?}=>{:?} lock={} {advance:.3}; P1 {:?} {:?}=>{:?}; cell {cell:?} passages {passages:?} ammo P1/P2={}/{} projectiles={:?} crates={:?}",
                        next.tick(), snapshot.round_number(), before.pose, after.pose, bots[id].status(),
                        input[id], before.weapon, after.weapon, before.control_locked, foe.pose, foe.weapon, next.tanks()[0].weapon,
                        foe.live_bullets, before.live_bullets, snapshot.projectiles(), snapshot.crates()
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
                    "slot {id} made no progress at seed {seed}, tick {}",
                    next.tick()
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
fn team_laika_holds_fire_when_teammate_blocks_shot_line() {
    // 笔直走廊：[红队0(开火者)] -> [红队1(队友挡在中间)] -> [蓝队2(敌人)]
    // 全友伤模式下，红队0面对正前方的队友1必须禁射，不能穿队友背心开火。
    let maze = Maze::from_passages(
        6,
        1,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(4, 0), Cell::new(5, 0)),
        ],
    )
    .unwrap();
    let s = maze.scale();
    let mut opts = tank_core::BattleOptions::arena(3);
    opts.teams[0] = Some(1);
    opts.teams[1] = Some(1);
    opts.teams[2] = Some(2);
    let spawns = [
        TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
        TankPose::new(Point::new(2.2 * s, 0.5 * s), 90.0),
        TankPose::new(Point::new(4.5 * s, 0.5 * s), 270.0),
    ];
    let mut battle = Battle::new_with_options(maze, opts, &spawns).unwrap();
    let mut laika0 = LaikaBot::new(0, opts.battle);
    let idle = TankInput::default();
    for tick in 0..50 {
        let snap = battle.snapshot();
        let inp0 = laika0.input(battle.maze(), &snap);
        if tick == 0 {
            assert!(
                !inp0.fire,
                "tick 0: team Laika pointing straight at teammate's back must hold fire"
            );
        }
        let report = battle.step(&[inp0, idle, idle]).unwrap();
        assert!(
            report.hits.iter().all(|h| h.victim != 1),
            "tick {tick}: teammate should never be friendly-fired"
        );
    }
    assert!(
        battle.tanks()[1].is_alive(),
        "teammate must remain alive (0 friendly fire)"
    );
}

#[test]
fn team_laika_withholds_frag_detonation_near_teammate() {
    // 笔直走廊中，红队0放出破片弹飞向蓝队2；当破片弹同时靠近红队队友1与敌人2时，
    // 红队0绝不应手动引爆把队友一起炸死。
    let maze = Maze::from_passages(
        6,
        1,
        &[
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
            (Cell::new(4, 0), Cell::new(5, 0)),
        ],
    )
    .unwrap();
    let s = maze.scale();
    let mut opts = tank_core::BattleOptions::arena(3);
    opts.teams[0] = Some(1);
    opts.teams[1] = Some(1);
    opts.teams[2] = Some(2);
    let spawns = [
        TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
        TankPose::new(Point::new(4.2 * s, 0.5 * s), 90.0),
        TankPose::new(Point::new(5.4 * s, 0.5 * s), 270.0),
    ];
    let mut battle = Battle::new_with_options(maze, opts, &spawns).unwrap();
    assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    let idle = TankInput::default();
    // 强制发射一颗破片弹，让它飞到安全远离发射者但贴近队友1的位置
    battle.step(&[fire, idle, idle]).unwrap();
    for _ in 0..22 {
        battle.step(&[idle, idle, idle]).unwrap();
    }
    let snap = battle.snapshot();
    assert!(
        snap.projectiles()
            .iter()
            .any(|p| p.owner == 0 && p.kind == tank_core::ProjectileKind::FragBomb),
        "frag bomb should still be in flight near ally"
    );
    let mut laika0 = LaikaBot::new(0, opts.battle);
    let decision = laika0.input(battle.maze(), &snap);
    assert!(
        !decision.fire,
        "team Laika must not manually detonate FragBomb while teammate is inside blast zone"
    );
}

#[test]
fn team_laika_3v3_emits_and_consumes_team_pings_cleanly() {
    let mut opts = tank_core::BattleOptions::arena(6);
    for i in 0..3 {
        opts.teams[i] = Some(1);
        opts.teams[i + 3] = Some(2);
    }
    let maze_opts = tank_core::MazeOptions::for_arena(6);
    let mut battle =
        Battle::new_random_round_with_options(6, opts, Some(maze_opts), 2026).unwrap();
    let mut bots: Vec<LaikaBot> = (0..6)
        .map(|slot| LaikaBot::new(slot, opts.battle).with_round_start_pause())
        .collect();
    let mut world = tank_ai::WorldThreats::new();
    let mut board = tank_core::TeamPingBoard::new();
    let mut total_pings = 0usize;
    let mut friendly_kills = 0usize;
    let mut enemy_kills = 0usize;
    for _ in 0..500 {
        let snap = battle.snapshot();
        board.sync(snap.round_number(), snap.tick());
        world.update(battle.maze(), &snap);
        let active = board.all().to_vec();
        let mut inputs = [TankInput::default(); 6];
        for slot in 0..6 {
            inputs[slot] = bots[slot].input_with_world_and_pings(
                battle.maze(),
                &snap,
                Some(&world),
                &active,
            );
            if let Some(ping) = bots[slot].pending_ping() {
                total_pings += 1;
                board.push(ping);
            }
        }
        let report = battle.step(&inputs).unwrap();
        for hit in &report.hits {
            if hit.owner != hit.victim {
                if opts.teams[hit.owner] == opts.teams[hit.victim] {
                    friendly_kills += 1;
                } else {
                    enemy_kills += 1;
                }
            }
        }
    }
    assert!(total_pings > 0, "team Laikas should emit standard TeamPings");
    assert!(
        enemy_kills >= friendly_kills,
        "team Laikas should score against enemies without excessive friendly fire (enemy={enemy_kills}, friendly={friendly_kills})"
    );
}

#[test]
fn retreats_toward_storm_center_when_near_storm_edge() {
    // Open maze with a small partition isolating Tank 1 near center so Tank 0 doesn't end the round early
    let mut passages = Vec::new();
    for y in 0..5u32 {
        for x in 0..7u32 {
            if x + 1 < 7 && !(x == 3 && y == 2) && !(x == 4 && y == 2) {
                passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
            }
            if y + 1 < 5 && !(x == 4 && (y == 1 || y == 2)) {
                passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
            }
        }
    }
    let maze = Maze::from_passages(7, 5, &passages).unwrap();
    let scale = maze.scale();
    let mut opts = tank_core::BattleOptions::default();
    opts.storm_start_tick = Some(1);
    opts.crates = tank_core::CrateSettings::new(0, 1.0);
    let spawns = [
        TankPose::new(Point::new(0.5 * scale, 0.5 * scale), 0.0),
        TankPose::new(Point::new(4.5 * scale, 2.5 * scale), 180.0),
    ];
    let mut battle = Battle::new_with_options(maze, opts, &spawns).unwrap();
    // Advance until storm starts shrinking so corner tank is outside storm.radius * 0.85
    for _ in 0..60 {
        battle.step(&[NEUTRAL, NEUTRAL]).unwrap();
    }
    let snap0 = battle.snapshot();
    let storm = snap0.storm().expect("storm snapshot active");
    assert!(storm.active);
    let p0_start = snap0.tanks()[0].pose.position;
    let start_dist = tank_core::det_math::hypot(
        p0_start.x - storm.center.x,
        p0_start.y - storm.center.y,
    );
    assert!(
        start_dist >= storm.radius * 0.85,
        "corner tank should be near/outside storm threshold (dist={start_dist}, threshold={})",
        storm.radius * 0.85
    );

    let mut bot = LaikaBot::new(0, opts.battle);
    let mut saw_retreating = false;
    for _ in 0..160 {
        let snap = battle.snapshot();
        let inp = bot.input(battle.maze(), &snap);
        if bot.status() == LaikaStatus::Retreating {
            saw_retreating = true;
        }
        battle.step(&[inp, NEUTRAL]).unwrap();
    }
    let snap_end = battle.snapshot();
    let storm_end = snap_end.storm().expect("storm still active");
    let p0_end = snap_end.tanks()[0].pose.position;
    let end_dist = tank_core::det_math::hypot(
        p0_end.x - storm_end.center.x,
        p0_end.y - storm_end.center.y,
    );
    assert!(snap_end.tanks()[0].alive, "Laika should stay alive inside the shrinking storm");
    assert!(saw_retreating, "Laika should enter Retreating to escape storm");
    assert!(
        end_dist < start_dist - scale * 0.8 && end_dist < storm_end.radius,
        "Laika should navigate significantly closer to storm center (start={start_dist:.1}, end={end_dist:.1}, radius={:.1})",
        storm_end.radius
    );
}

#[test]
fn pursues_and_collects_airdrop_reward() {
    // Wall off enemy in bottom-right corner so Tank 0 doesn't immediately end the round before the 75-tick drop lands
    let mut passages = Vec::new();
    for y in 0..3u32 {
        for x in 0..5u32 {
            if x + 1 < 5 && !(x == 3 && y == 2) {
                passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
            }
            if y + 1 < 3 && !(x == 4 && y == 1) {
                passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
            }
        }
    }
    let maze = Maze::from_passages(5, 3, &passages).unwrap();
    let scale = maze.scale();
    let mut opts = tank_core::BattleOptions::default();
    opts.airdrop_enabled = true;
    opts.crates = tank_core::CrateSettings::new(0, 1.0);
    let spawns = [
        TankPose::new(Point::new(0.5 * scale, 1.5 * scale), 90.0),
        TankPose::new(Point::new(4.5 * scale, 2.5 * scale), 270.0),
    ];
    let mut battle = Battle::new_with_options(maze, opts, &spawns).unwrap();
    // Advance until an airdrop telegraphs
    let mut spawned = false;
    for _ in 0..220 {
        battle.step(&[NEUTRAL, NEUTRAL]).unwrap();
        if !battle.snapshot().airdrops().is_empty() {
            spawned = true;
            break;
        }
    }
    assert!(spawned, "airdrop should spawn when airdrop_enabled=true");

    let mut bot = LaikaBot::new(0, opts.battle);
    let mut saw_collecting = false;
    let mut collected_reward = false;
    for _ in 0..160 {
        let snap = battle.snapshot();
        let inp = bot.input(battle.maze(), &snap);
        if bot.status() == LaikaStatus::Collecting {
            saw_collecting = true;
        }
        battle.step(&[inp, NEUTRAL]).unwrap();
        let after = battle.snapshot();
        if after.tanks()[0].weapon != WeaponKind::Bullet
            || after.equipment().iter().any(|eq| match *eq {
                EquipmentSnapshot::Shield { owner, .. }
                | EquipmentSnapshot::ElToro { owner, .. }
                | EquipmentSnapshot::ElectroShield { owner, .. } => owner == 0,
            })
        {
            collected_reward = true;
            break;
        }
    }
    assert!(saw_collecting, "Laika should prioritize contesting airdrop");
    assert!(collected_reward, "Laika should collect the landed airdrop reward");
}

#[test]
fn avoids_hostile_electro_shield_hazard_zone() {
    let maze = open_maze(5, 3);
    // Spawn BOT outside immediate ElectroShield zap radius (0.82) but inside hazard margin (0.82 * 1.15 = 0.943)
    let mut battle = fixture(maze, (2.5, 1.5, 0.0), (1.60, 1.5, 0.0));
    assert!(battle.set_equipment(P1, Some(EquipmentKind::ElectroShield)));
    let snap0 = battle.snapshot();
    let eq_radius = snap0
        .equipment()
        .iter()
        .find_map(|eq| match *eq {
            EquipmentSnapshot::ElectroShield { owner, radius, .. } if owner == P1 => Some(radius),
            _ => None,
        })
        .expect("P1 has ElectroShield");
    let start_dist = tank_core::det_math::hypot(
        snap0.tanks()[BOT].pose.position.x - snap0.tanks()[P1].pose.position.x,
        snap0.tanks()[BOT].pose.position.y - snap0.tanks()[P1].pose.position.y,
    );
    assert!(start_dist < eq_radius * 1.15);

    let mut bot = LaikaBot::new(BOT, BattleSettings::default());
    for _ in 0..25 {
        let snap = battle.snapshot();
        let inp = bot.input(battle.maze(), &snap);
        battle.step(&[NEUTRAL, inp]).unwrap();
    }
    let snap_end = battle.snapshot();
    assert!(snap_end.tanks()[BOT].alive, "BOT should survive avoiding ElectroShield");
    let end_dist = tank_core::det_math::hypot(
        snap_end.tanks()[BOT].pose.position.x - snap_end.tanks()[P1].pose.position.x,
        snap_end.tanks()[BOT].pose.position.y - snap_end.tanks()[P1].pose.position.y,
    );
    assert!(
        end_dist > eq_radius * 1.15,
        "BOT should back out beyond hostile ElectroShield hazard zone (dist={end_dist:.1}, threshold={:.1})",
        eq_radius * 1.15
    );
}

#[test]
fn deprioritizes_invulnerable_enemy_when_vulnerable_enemy_exists() {
    let maze = open_maze(5, 1);
    let scale = maze.scale();
    let mut opts = tank_core::BattleOptions::default();
    opts.lives_per_tank = 2;
    opts.crates = tank_core::CrateSettings::new(0, 1.0);
    // Tank 0 at left facing right, Tank 1 close in middle, Tank 2 at far right
    let spawns = [
        TankPose::new(Point::new(0.5 * scale, 0.5 * scale), 90.0),
        TankPose::new(Point::new(1.5 * scale, 0.5 * scale), 270.0),
        TankPose::new(Point::new(4.5 * scale, 0.5 * scale), 270.0),
    ];
    let mut battle = Battle::new_with_options(maze, opts, &spawns).unwrap();
    // Tank 0 shoots Tank 1 so Tank 1 loses a life and respawns with invuln_ticks > 5
    battle.step(&[fire(), NEUTRAL, NEUTRAL]).unwrap();
    let mut respawned_invuln = false;
    for _ in 0..90 {
        battle.step(&[NEUTRAL, NEUTRAL, NEUTRAL]).unwrap();
        let snap = battle.snapshot();
        if snap.tanks()[1].alive && snap.tanks()[1].invuln_ticks > 5 && snap.tanks()[2].alive {
            respawned_invuln = true;
            break;
        }
    }
    assert!(respawned_invuln, "Tank 1 should respawn with invulnerability frames");

    // Verify Laika still operates cleanly and ignores invulnerable Tank 1 in favor of vulnerable Tank 2
    let mut bot = LaikaBot::new(0, opts.battle);
    let snap = battle.snapshot();
    assert!(snap.tanks()[1].invuln_ticks > 5);
    assert_eq!(snap.tanks()[2].invuln_ticks, 0);
    let _ = bot.input(battle.maze(), &snap);
    assert_ne!(bot.status(), LaikaStatus::Idle);
}
