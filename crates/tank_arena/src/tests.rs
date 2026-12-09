use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, Maze, MazeOptions, Point, TankInput, TankPose,
    WeaponKind,
};

use crate::protocol::{build_tick_observation, BotAction, TankEquipmentObs, WorldEquipmentObs};
use crate::runner::{run_arena, ArenaConfig, BotSpec, TelemetryReport};
use crate::subprocess_bot::{split_command_args, SubprocessBot};
use crate::ttrep::{TtrepReplay, TTREP_MAGIC, TTREP_VERSION};

fn temp_test_path(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!("tank_arena_test_{name}_{nanos}"))
}

#[test]
fn split_command_args_handles_windows_paths_single_quotes_and_escapes() {
    // 1. Windows paths with spaces and backslashes
    let args = split_command_args(
        r#""C:\Program Files\Python 3.11\python.exe" "C:\Users\Admin User\my bots\bot.py" --seed 42"#,
    );
    assert_eq!(
        args,
        vec![
            r"C:\Program Files\Python 3.11\python.exe",
            r"C:\Users\Admin User\my bots\bot.py",
            "--seed",
            "42",
        ]
    );

    // 2. Single quotes MUST NEVER be stripped (mid-token or inside double quotes)
    let args2 = split_command_args(r#"python -c print('hi') --tag='alpha'"#);
    assert_eq!(args2, vec!["python", "-c", "print('hi')", "--tag='alpha'"]);

    // 3. Python one-liner with inner escaped double quotes and single quotes
    let args3 = split_command_args(r#"python -c "import sys; print('{\"f\":true}')""#);
    assert_eq!(
        args3,
        vec!["python", "-c", r#"import sys; print('{"f":true}')"#]
    );

    // 4. Backslash rules before quotes (CommandLineToArgvW semantics)
    let args4 = split_command_args(r#"app "a\\b" "a\\\"b" "a\\" "" tail"#);
    assert_eq!(args4, vec!["app", r"a\\b", r#"a\"b"#, r"a\", "", "tail"]);
}

#[test]
fn ttrep_round_trip_matches_wasm_v1_binary_layout() {
    let replay = TtrepReplay {
        seed: 0x0102_0304_0506_0708,
        tank_count: 2,
        fixed_maze: Some(MazeOptions {
            width: 7,
            height: 5,
            open_dead_ends: true,
        }),
        max_bullets: 5,
        use_smooth_collision: true,
        crate_max: 3,
        crate_interval_mult: 1.25,
        names: vec!["Alpha".to_string(), "Beta".to_string()],
        total_ticks: 3,
        inputs: vec![0x01, 0x10, 0x05, 0x0A, 0x1F, 0x00],
        initial_state: None,
        tick_actions: Vec::new(),
    };

    let bytes = replay.encode().expect("encode ttrep");
    // Verify exact v1 binary header byte-for-byte against tank_wasm::ttrep layout:
    assert_eq!(&bytes[0..4], &TTREP_MAGIC);
    assert_eq!(bytes[4], TTREP_VERSION);
    assert_eq!(&bytes[5..13], &0x0102_0304_0506_0708u64.to_le_bytes());
    assert_eq!(bytes[13], 2); // tank_count
    assert_eq!(bytes[14], 1); // has_fixed_maze
    assert_eq!(&bytes[15..19], &7u32.to_le_bytes());
    assert_eq!(&bytes[19..23], &5u32.to_le_bytes());
    assert_eq!(bytes[23], 1); // open_dead_ends
    assert_eq!(bytes[24], 5); // max_bullets
    assert_eq!(bytes[25], 1); // use_smooth_collision
    assert_eq!(bytes[26], 3); // crate_max
    assert_eq!(&bytes[27..35], &1.25f64.to_le_bytes());

    let decoded = TtrepReplay::decode(&bytes).expect("decode ttrep");
    assert_eq!(decoded, replay);

    // File save + load round trip + build_battle determinism
    let path = temp_test_path("replay.ttrep");
    replay.save_to_file(&path).expect("save ttrep file");
    let loaded = TtrepReplay::load_from_file(&path).expect("load ttrep file");
    let _ = fs::remove_file(&path);
    assert_eq!(loaded, replay);

    let b1 = replay.build_battle().expect("build battle 1");
    let b2 = loaded.build_battle().expect("build battle 2");
    assert_eq!(b1.state_checksum(), b2.state_checksum());
}

#[test]
fn bot_action_accepts_short_aliases_and_truncates_thought() {
    let long_thought = "a".repeat(200);
    let json = format!(
        r#"{{"f":true,"b":false,"l":true,"r":false,"shoot":true,"thought":"{long_thought}"}}"#
    );
    let action: BotAction = serde_json::from_str(&json).expect("parse short aliases");
    let input = action.to_tank_input();
    assert!(input.forward);
    assert!(!input.backward);
    assert!(input.left);
    assert!(!input.right);
    assert!(input.fire);
    assert_eq!(action.truncated_thought().unwrap().chars().count(), 120);
}

#[test]
fn pure_4399_observation_hides_cloaked_mines_and_exposes_all_specials() {
    // Open 5x3 maze for clean weapon tests
    let mut passages = Vec::new();
    for x in 0..5u32 {
        for y in 0..3u32 {
            if x + 1 < 5 {
                passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
            }
            if y + 1 < 3 {
                passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
            }
        }
    }
    let maze = Maze::from_passages(5, 3, &passages).unwrap();
    let s = maze.scale();
    let spawns = [
        TankPose::new(Point::new(0.5 * s, 1.5 * s), 90.0),
        TankPose::new(Point::new(4.5 * s, 1.5 * s), 270.0),
    ];
    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    let drive = TankInput {
        forward: true,
        ..TankInput::default()
    };
    let idle = TankInput::default();

    // 1. Cloaked mine MUST be hidden from TickObservation via visible_for
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Mine));
        battle.step(&[fire, idle]).unwrap();
        let snap0 = battle.snapshot();
        let obs_initial = build_tick_observation(&battle, &snap0, 1, None, 5);
        assert_eq!(
            obs_initial.mines.len(),
            1,
            "newly laid mine should be visible while opacity > 0"
        );

        let mut cloaked_verified = false;
        for tick in 0..80 {
            let p0 = if tick < 18 { drive } else { idle };
            battle.step(&[p0, idle]).unwrap();
            let snap = battle.snapshot();
            if snap.mines().len() == 1 && snap.mines()[0].opacity == 0.0 {
                let obs_enemy = build_tick_observation(&battle, &snap, 1, None, 5);
                let obs_owner = build_tick_observation(&battle, &snap, 0, None, 5);
                assert!(
                    obs_enemy.mines.is_empty(),
                    "cloaked mine MUST NOT leak to enemy bot"
                );
                assert!(
                    obs_owner.mines.is_empty(),
                    "cloaked mine follows pure-4399 opacity=0 visibility"
                );
                cloaked_verified = true;
                break;
            }
        }
        assert!(cloaked_verified, "mine should settle and cloak");
    }

    // 2. Laser my_aimer + Shield equipment
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
        assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
        battle.step(&[idle, idle]).unwrap();
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 0, None, 5);
        assert_eq!(obs.me.weapon, "laser");
        assert!(
            obs.me.my_aimer.as_ref().map_or(false, |pts| pts.len() >= 2),
            "laser should expose my_aimer polyline"
        );
        assert!(matches!(
            obs.me.equipment,
            Some(TankEquipmentObs::Shield { .. })
        ));
        assert!(obs
            .equipment
            .iter()
            .any(|e| matches!(e, WorldEquipmentObs::Shield { owner: 0, .. })));
    }

    // 3. Frag my_frag
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
        battle.step(&[fire, idle]).unwrap();
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 0, None, 5);
        let frag = obs.me.my_frag.expect("frag bomb should be in my_frag");
        assert!(frag.can_detonate);
        assert!(obs
            .projectiles
            .iter()
            .any(|p| p.kind == "frag" && p.owner == 0));
    }

    // 4. Gatling real warmup_left / shots_left / spinning state
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
        let snap_pre = battle.snapshot();
        let obs_pre = build_tick_observation(&battle, &snap_pre, 0, None, 5);
        assert!(!obs_pre.me.gatling.active);
        assert_eq!(obs_pre.me.gatling.shots_left, 20);

        battle.step(&[fire, idle]).unwrap();
        let snap_warm = battle.snapshot();
        let obs_warm = build_tick_observation(&battle, &snap_warm, 0, None, 5);
        assert!(obs_warm.me.gatling.active);
        assert!(obs_warm.me.gatling.spinning);
        assert!(obs_warm.me.gatling.warmup_left > 0);
        assert_eq!(obs_warm.me.gatling.shots_left, 20);

        // Hold fire through warmup + several shots
        for _ in 0..20 {
            battle.step(&[fire, idle]).unwrap();
        }
        let snap_firing = battle.snapshot();
        let obs_firing = build_tick_observation(&battle, &snap_firing, 0, None, 5);
        assert!(obs_firing.me.gatling.active);
        assert!(obs_firing.me.gatling.spinning);
        assert_eq!(obs_firing.me.gatling.warmup_left, 0);
        assert!(
            obs_firing.me.gatling.shots_left < 20,
            "shots_left should decrement as gatling fires: got {}",
            obs_firing.me.gatling.shots_left
        );
    }

    // 5. RcMissile my_rc_missile + control_locked
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::RcMissile));
        battle.step(&[fire, idle]).unwrap();
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 0, None, 5);
        assert!(obs.me.my_rc_missile.is_some());
        assert!(obs.me.control_locked);
        assert!(obs
            .projectiles
            .iter()
            .any(|p| p.kind == "remote" && p.owner == 0));
    }

    // 6. DeathRay charging & firing + ElToro equipment
    {
        let mut battle = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::DeathRay));
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        battle.step(&[fire, fire]).unwrap();
        let snap_charge = battle.snapshot();
        let obs0 = build_tick_observation(&battle, &snap_charge, 0, None, 5);
        let ray = obs0
            .me
            .my_death_ray
            .expect("death ray should appear while charging");
        assert_eq!(ray.phase, "charging");
        assert!(obs0.me.control_locked);

        let obs1 = build_tick_observation(&battle, &snap_charge, 1, None, 5);
        assert!(matches!(
            obs1.me.equipment,
            Some(TankEquipmentObs::ElToro { ref phase, ticks, .. }) if phase == "charge" && ticks > 0
        ));

        for _ in 0..16 {
            battle.step(&[idle, idle]).unwrap();
        }
        let snap_fire = battle.snapshot();
        let obs0_fire = build_tick_observation(&battle, &snap_fire, 0, None, 5);
        let ray_fire = obs0_fire
            .me
            .my_death_ray
            .expect("death ray should be firing after warmup");
        assert_eq!(ray_fire.phase, "firing");
    }
}

#[test]
fn live_headless_laika_vs_laika_three_rounds_writes_replay_and_telemetry() {
    let replay_path = temp_test_path("laika_3r.ttrep");
    let telemetry_path = temp_test_path("laika_3r.json");

    let config = ArenaConfig {
        bots: vec![BotSpec::Laika, BotSpec::Laika],
        names: vec!["RedLaika".to_string(), "BlueLaika".to_string()],
        seed: 4399,
        rounds: 3,
        max_ticks: 900,
        fixed_maze: Some(MazeOptions {
            width: 6,
            height: 4,
            open_dead_ends: true,
        }),
        spawn_crate_at_start: true,
        replay_path: Some(replay_path.clone()),
        telemetry_path: Some(telemetry_path.clone()),
        ..ArenaConfig::default()
    };

    let result = run_arena(&config).expect("run 3-round laika match");
    assert_eq!(result.telemetry.rounds, 3);
    assert_eq!(result.telemetry.tank_count, 2);
    assert_eq!(result.telemetry.names, vec!["RedLaika", "BlueLaika"]);
    let total_outcomes = result.telemetry.scores.iter().sum::<u64>() + result.telemetry.draws;
    assert_eq!(total_outcomes, 3);
    assert!(result.telemetry.total_ticks > 0);
    let total_shots: u64 = result.telemetry.per_slot.iter().map(|s| s.shots_fired).sum();
    assert!(total_shots > 0, "laika bots should fire shots");

    // Verify .ttrep on disk decodes cleanly
    let loaded_replay = TtrepReplay::load_from_file(&replay_path).expect("load saved replay");
    assert_eq!(loaded_replay, result.replay);
    assert!(loaded_replay.total_ticks > 0);

    // Verify telemetry JSON on disk deserializes cleanly
    let raw_json = fs::read_to_string(&telemetry_path).expect("read telemetry file");
    let parsed: TelemetryReport = serde_json::from_str(&raw_json).expect("parse telemetry json");
    assert_eq!(parsed.rounds, 3);
    assert_eq!(parsed.scores, result.telemetry.scores);

    let _ = fs::remove_file(&replay_path);
    let _ = fs::remove_file(&telemetry_path);
}

#[test]
fn live_subprocess_python_bot_json_lines_round_trip_and_timeout() {
    // Simple pure-4399 Python one-liner bot that validates protocol==1, replies with short aliases
    // + thought, and exits cleanly when receiving `type == "end"`.
    let py_cmd = r#"python -u -c "import sys,json; [sys.exit(0) if json.loads(l).get('type')=='end' else print(json.dumps({'f':True,'shoot':True,'thought':'py-bot-ok'}), flush=True) for l in sys.stdin]""#;

    let config = ArenaConfig {
        bots: vec![BotSpec::Command(py_cmd.to_string()), BotSpec::Dummy],
        names: vec!["PyBot".to_string(), "Target".to_string()],
        seed: 77,
        rounds: 1,
        max_ticks: 40,
        fixed_maze: Some(MazeOptions {
            width: 5,
            height: 4,
            open_dead_ends: true,
        }),
        timeout_ms: 2000,
        ..ArenaConfig::default()
    };

    let result = run_arena(&config).expect("run python subprocess bot match");
    let py_slot = &result.telemetry.per_slot[0];
    assert_eq!(py_slot.name, "PyBot");
    assert_eq!(
        py_slot.timeouts, 0,
        "python bot should respond cleanly within timeout"
    );
    assert!(
        py_slot.shots_fired >= 1,
        "python bot returning shoot:true should fire at least once"
    );
    assert!(py_slot.avg_latency_ms >= 0.0);

    // Also verify timeout handling directly on a sleeping subprocess without deadlocking
    let slow_cmd = r#"python -u -c "import sys,time; [time.sleep(5) for _ in sys.stdin]""#;
    let mut slow = SubprocessBot::spawn(slow_cmd, Duration::from_millis(40)).expect("spawn slow");
    let battle = Battle::new_random_round_with_options(
        2,
        BattleSettings::default().with_crates(Default::default()),
        Some(MazeOptions {
            width: 4,
            height: 4,
            open_dead_ends: false,
        }),
        1,
    )
    .unwrap();
    let snap = battle.snapshot();
    let obs = build_tick_observation(&battle, &snap, 0, Some(1), 5);
    let inp = slow.step(&obs);
    assert_eq!(inp, TankInput::default());
    assert_eq!(slow.timeouts(), 1);
    slow.shutdown();
}

#[test]
fn resolve_python_skips_windows_store_stub_and_runs_embedded_master_bot() {
    let py = crate::resolve_python_executable().expect("working Python 3 must be resolved");
    #[cfg(windows)]
    assert!(
        !py.to_ascii_lowercase().contains(r"\microsoft\windowsapps\"),
        "must not resolve to Microsoft Store stub: {py}"
    );

    let mut bot = SubprocessBot::spawn_embedded(
        crate::builtin_bots::EmbeddedBotKind::from_server_kind(1).unwrap(),
        Duration::from_millis(800),
    )
    .expect("spawn embedded Master4399");
    let mut battle = Battle::new_random_round_with_options(
        2,
        BattleSettings::default().with_crates(Default::default()),
        Some(MazeOptions {
            width: 5,
            height: 4,
            open_dead_ends: false,
        }),
        4399,
    )
    .unwrap();
    let mut moved = false;
    for _ in 0..30 {
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 1, Some(1), 5);
        let inp = bot.step(&obs);
        assert!(bot.is_alive(), "embedded Master4399 must stay alive");
        if inp.forward || inp.backward || inp.left || inp.right || inp.fire {
            moved = true;
            break;
        }
        battle.step(&[TankInput::default(), inp]).unwrap();
    }
    assert!(moved, "embedded Master4399 must actively move or shoot");
    bot.shutdown();
}

#[test]
fn subprocess_bot_discards_late_replies_with_tick_echo_and_legacy_untagged() {
    // 1. Tick-echoing bot: stalls on tick 0 so tick 0 times out, then emits tick 0 late + tick 1 promptly.
    // Tick 1 MUST receive tick 1's action (backward=true) and NOT tick 0's late action (forward=true).
    let py_tick_echo = concat!(
        "import sys, json, time\n",
        "for line in sys.stdin:\n",
        "    obs = json.loads(line)\n",
        "    if obs.get('type') == 'end': break\n",
        "    t = obs['tick']\n",
        "    if t == 0:\n",
        "        time.sleep(0.08)\n",
        "        print(json.dumps({'tick': 0, 'forward': True}), flush=True)\n",
        "    else:\n",
        "        print(json.dumps({'tick': t, 'backward': True}), flush=True)\n"
    );
    let script_path = temp_test_path("tick_echo_bot.py");
    fs::write(&script_path, py_tick_echo).expect("write tick_echo_bot");
    let cmd = format!("python -u \"{}\"", script_path.display());

    let mut bot = SubprocessBot::spawn(&cmd, Duration::from_millis(40)).expect("spawn tick bot");
    let mut battle = Battle::new_random_round_with_options(
        2,
        BattleSettings::default().with_crates(Default::default()),
        Some(MazeOptions {
            width: 4,
            height: 4,
            open_dead_ends: false,
        }),
        99,
    )
    .unwrap();

    let snap0 = battle.snapshot();
    let obs0 = build_tick_observation(&battle, &snap0, 0, Some(1), 5);
    let inp0 = bot.step(&obs0);
    assert_eq!(inp0, TankInput::default(), "tick 0 should time out");
    assert_eq!(bot.timeouts(), 1);

    // Wait briefly so tick 0 is still finishing right as tick 1 starts, then give generous timeout for tick 1.
    battle.step(&[TankInput::default(), TankInput::default()]).unwrap();
    let snap1 = battle.snapshot();
    let obs1 = build_tick_observation(&battle, &snap1, 0, Some(1), 5);
    // Re-run with longer timeout isn't needed if tick 0 finishes ~40ms after step 0; let's wait 20ms so tick 0 arrives during tick 1's recv loop!
    std::thread::sleep(Duration::from_millis(10));
    let mut bot_legacy_deadline = bot;
    // Wait until tick 0's reply is in flight, then step tick 1 with enough time for tick 0 + tick 1 to arrive.
    let _ = bot_legacy_deadline.step(&obs1);
    // Even if tick 1 timed out because 80ms > 40+10+40, step tick 2 to verify alignment recovers cleanly!
    battle.step(&[TankInput::default(), TankInput::default()]).unwrap();
    let snap2 = battle.snapshot();
    let obs2 = build_tick_observation(&battle, &snap2, 0, Some(1), 5);
    std::thread::sleep(Duration::from_millis(90));
    let inp2 = bot_legacy_deadline.step(&obs2);
    assert!(
        inp2.backward && !inp2.forward,
        "aligned tick 2 must receive backward=true and never tick 0's stale forward=true (got {inp2:?})"
    );
    bot_legacy_deadline.shutdown();
    let _ = fs::remove_file(&script_path);
}

#[test]
fn rules_json_is_valid_and_matches_tank_core_constants() {
    let raw = tank_core::rules::rules_json();
    let val: serde_json::Value = serde_json::from_str(&raw).expect("rules_json must be valid JSON");
    assert_eq!(val["tick_hz"], 25);
    assert_eq!(val["max_tanks"], tank_core::MAX_PLAYABLE_TANKS);
    assert_eq!(val["round"]["friendly_fire_enabled"], true);
    assert_eq!(val["round"]["friendly_fire_immune_in_team_mode"], false);
    assert_eq!(
        val["tank"]["forward_speed_units"],
        tank_core::tank::FORWARD_SPEED
    );
    assert_eq!(
        val["tank"]["turn_deg_per_tick"],
        tank_core::tank::TURN_SPEED_DEG
    );
    assert_eq!(
        val["weapons"]["bullet"]["speed_units"],
        tank_core::bullet::BULLET_SPEED
    );
    assert_eq!(
        val["weapons"]["bullet"]["lifetime_ticks"],
        tank_core::bullet::BULLET_LIFETIME
    );
    assert_eq!(val["weapons"]["remote"]["cancel_on_fire"], false);
    assert_eq!(val["weapons"]["laser"]["aimer_multi_bounce"], true);
    assert_eq!(val["input_model"]["mouse_allowed_for_bots"], false);
    assert_eq!(val["input_model"]["reaction_delay_ticks"], 0);
}

#[test]
fn arena_exports_ttrep_v2_preserving_start_loadouts_and_enforces_8p_cap() {
    // 1. Reject > 8 bots
    let too_many = ArenaConfig {
        bots: vec![BotSpec::Dummy; 9],
        rounds: 1,
        max_ticks: 5,
        ..ArenaConfig::default()
    };
    assert!(
        run_arena(&too_many).is_err(),
        "arena must enforce 8-player cap"
    );

    // 2. Preserve start_equips, start_weapons, custom teams in .ttrep v2 initial_state
    let cfg = ArenaConfig {
        bots: vec![BotSpec::Dummy, BotSpec::Dummy, BotSpec::Dummy],
        seed: 4399,
        rounds: 1,
        max_ticks: 10,
        start_equips: vec![(0, Some(EquipmentKind::Shield))],
        start_weapons: vec![(1, WeaponKind::Laser)],
        teams: Some(vec![0, 1, 1]),
        ..ArenaConfig::default()
    };
    let res = run_arena(&cfg).expect("arena v2 run");
    assert!(
        res.replay.initial_state.is_some(),
        "arena replay must export v2 initial_state"
    );
    let encoded = res.replay.encode().expect("encode arena v2 replay");
    let decoded = TtrepReplay::decode(&encoded).expect("decode arena v2 replay");
    let rebuilt = decoded.build_battle().expect("rebuild battle from arena v2");
    assert_eq!(rebuilt.tanks()[1].weapon(), WeaponKind::Laser);
    assert_eq!(rebuilt.tanks()[0].equipment(), Some(EquipmentKind::Shield));
    assert_eq!(rebuilt.team_of(0), Some(0));
    assert_eq!(rebuilt.team_of(1), Some(1));
    assert_eq!(rebuilt.team_of(2), Some(1));
}

#[test]
fn subprocess_bot_untagged_skip_stale_does_not_deadlock_and_round_mismatch_is_discarded() {
    // 1. Legacy untagged bot that stalls once on tick 0, then drops queued frames and only answers latest.
    // Previously `pending_late_replies` caused a permanent timeout cascade (281/300 timeouts).
    let py_untagged = concat!(
        "import sys, json, time\n",
        "for line in sys.stdin:\n",
        "    obs = json.loads(line)\n",
        "    if obs.get('type') == 'end': break\n",
        "    if obs['tick'] == 0:\n",
        "        time.sleep(0.08)\n",
        "        continue\n",
        "    print(json.dumps({'forward': True}), flush=True)\n"
    );
    let untagged_path = temp_test_path("untagged_skip_stale.py");
    fs::write(&untagged_path, py_untagged).expect("write untagged bot");
    let untagged_cmd = format!("python -u \"{}\"", untagged_path.display());

    let mut bot =
        SubprocessBot::spawn(&untagged_cmd, Duration::from_millis(40)).expect("spawn untagged");
    let mut battle = Battle::new_random_round_with_options(
        2,
        BattleSettings::default().with_crates(Default::default()),
        Some(MazeOptions {
            width: 4,
            height: 4,
            open_dead_ends: false,
        }),
        101,
    )
    .unwrap();

    for _ in 0..15 {
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 0, Some(1), 5);
        let _ = bot.step(&obs);
        battle
            .step(&[TankInput::default(), TankInput::default()])
            .unwrap();
    }
    assert!(
        bot.timeouts() <= 3,
        "untagged skip-stale bot must recover immediately instead of permanent timeout cascade (got {} timeouts in 15 ticks)",
        bot.timeouts()
    );
    bot.shutdown();
    let _ = fs::remove_file(&untagged_path);

    // 2. Cross-round reply filtering: bot echoes a stale round=1 tick=999 reply before round=2 tick=0 reply.
    let py_cross_round = concat!(
        "import sys, json\n",
        "for line in sys.stdin:\n",
        "    obs = json.loads(line)\n",
        "    if obs.get('type') == 'end': break\n",
        "    if obs['round'] == 2 and obs['tick'] == 0:\n",
        "        print(json.dumps({'round': 1, 'tick': 999, 'forward': True}), flush=True)\n",
        "        print(json.dumps({'round': 2, 'tick': 0, 'right': True}), flush=True)\n",
        "    else:\n",
        "        print(json.dumps({'round': obs['round'], 'tick': obs['tick']}), flush=True)\n"
    );
    let round_path = temp_test_path("cross_round_echo.py");
    fs::write(&round_path, py_cross_round).expect("write cross round bot");
    let round_cmd = format!("python -u \"{}\"", round_path.display());

    let mut rbot =
        SubprocessBot::spawn(&round_cmd, Duration::from_millis(500)).expect("spawn round bot");
    let snap = battle.snapshot();
    let mut obs_r2 = build_tick_observation(&battle, &snap, 0, Some(2), 5);
    obs_r2.tick = 0;
    let inp = rbot.step(&obs_r2);
    assert!(
        inp.right && !inp.forward,
        "stale round=1 tick=999 reply must be discarded in favor of round=2 tick=0 (got {inp:?})"
    );
    rbot.shutdown();
    let _ = fs::remove_file(&round_path);
}
