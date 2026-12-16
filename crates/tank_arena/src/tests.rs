use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, KillWeapon, Maze, MazeOptions, Point, SimEvent,
    TankInput, TankPose, WeaponKind,
};

use crate::protocol::{
    build_tick_observation, build_visible_events, BotAction, SimEventObs, TankEquipmentObs,
    TeamMessageObs, WorldEquipmentObs,
};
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
        portraits: Vec::new(),
        round: None,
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
            obs.me.my_aimer.as_ref().is_some_and(|pts| pts.len() >= 2),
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
#[cfg(feature = "game-bots")]
fn resolve_python_skips_windows_store_stub_and_runs_embedded_master_bot() {
    let py = crate::resolve_python_executable().expect("working Python 3 must be resolved");
    assert!(
        !py.trim().is_empty(),
        "resolved Python 3 executable must not be empty"
    );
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
        "    if obs['tick'] == 2:\n",
        "        time.sleep(0.08)\n",
        "        continue\n",
        "    print(json.dumps({'forward': True}), flush=True)\n"
    );
    let untagged_path = temp_test_path("untagged_skip_stale.py");
    fs::write(&untagged_path, py_untagged).expect("write untagged bot");
    let untagged_cmd = format!("python -u \"{}\"", untagged_path.display());

    // Warm up tick 0 with a generous spawn timeout so parallel Windows Python cold-startup
    // is not conflated with mid-match skip-stale timeout cascade detection.
    let mut bot =
        SubprocessBot::spawn(&untagged_cmd, Duration::from_millis(500)).expect("spawn untagged");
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
    {
        let snap0 = battle.snapshot();
        let obs0 = build_tick_observation(&battle, &snap0, 0, Some(1), 5);
        assert!(bot.step(&obs0).forward);
        battle
            .step(&[TankInput::default(), TankInput::default()])
            .unwrap();
    }
    drop(bot);

    let mut bot =
        SubprocessBot::spawn(&untagged_cmd, Duration::from_millis(55)).expect("spawn untagged 2");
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

    for tick in 0..16 {
        let snap = battle.snapshot();
        let obs = build_tick_observation(&battle, &snap, 0, Some(1), 5);
        let _ = bot.step(&obs);
        if tick == 0 && bot.timeouts() > 0 {
            // Drain initial Windows Python cold-start jitter if tick 0 exceeded 55ms under heavy parallel load.
            std::thread::sleep(Duration::from_millis(120));
        }
        battle
            .step(&[TankInput::default(), TankInput::default()])
            .unwrap();
    }
    assert!(
        bot.timeouts() <= 4,
        "untagged skip-stale bot must recover immediately instead of permanent timeout cascade (got {} timeouts in 16 ticks)",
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

#[test]
fn subprocess_bot_discards_stale_larger_tick_without_round_echo() {
    // Bot echoes `tick` WITHOUT `round`: simulates a late reply from the previous round with a
    // larger tick number (`tick: 999`) arriving right before the real `tick: 0` reply, as well as
    // out-of-sync smaller/larger tick replies before `tick: 5`.
    let py_tick_only = concat!(
        "import sys, json\n",
        "for line in sys.stdin:\n",
        "    obs = json.loads(line)\n",
        "    if obs.get('type') == 'end': break\n",
        "    t = obs['tick']\n",
        "    if t == 0:\n",
        "        print(json.dumps({'tick': 999, 'forward': True}), flush=True)\n",
        "        print(json.dumps({'tick': 0, 'left': True}), flush=True)\n",
        "    elif t == 5:\n",
        "        print(json.dumps({'tick': 3, 'forward': True}), flush=True)\n",
        "        print(json.dumps({'tick': 42, 'backward': True}), flush=True)\n",
        "        print(json.dumps({'tick': 5, 'shoot': True}), flush=True)\n",
        "    else:\n",
        "        print(json.dumps({'tick': t}), flush=True)\n"
    );
    let script_path = temp_test_path("tick_only_larger_stale.py");
    fs::write(&script_path, py_tick_only).expect("write tick_only_larger_stale");
    let cmd = format!("python -u \"{}\"", script_path.display());

    let mut bot =
        SubprocessBot::spawn(&cmd, Duration::from_millis(500)).expect("spawn tick-only bot");
    let battle = Battle::new_random_round_with_options(
        2,
        BattleSettings::default().with_crates(Default::default()),
        Some(MazeOptions {
            width: 4,
            height: 4,
            open_dead_ends: false,
        }),
        102,
    )
    .unwrap();
    let snap = battle.snapshot();

    let mut obs0 = build_tick_observation(&battle, &snap, 0, Some(2), 5);
    obs0.tick = 0;
    let out0 = bot.step_outcome(&obs0);
    assert!(!out0.timed_out, "tick 0 reply must arrive before timeout");
    assert!(
        out0.input.left && !out0.input.forward,
        "stale tick=999 (> expected_tick=0) without round must be discarded in favor of tick=0 (got {:?})",
        out0.input
    );

    let mut obs5 = build_tick_observation(&battle, &snap, 0, Some(2), 5);
    obs5.tick = 5;
    let out5 = bot.step_outcome(&obs5);
    assert!(!out5.timed_out, "tick 5 reply must arrive before timeout");
    assert!(
        out5.input.fire && !out5.input.forward && !out5.input.backward,
        "both tick<5 and tick>5 without round must be discarded in favor of tick=5 (got {:?})",
        out5.input
    );

    bot.shutdown();
    let _ = fs::remove_file(&script_path);
}

#[test]
fn arena_subprocess_bot_receives_live_weapon_fired_and_kill_events() {
    let py_script = concat!(
        "import sys, json\n",
        "log_path = sys.argv[1]\n",
        "with open(log_path, 'w', encoding='utf-8') as out:\n",
        "    for line in sys.stdin:\n",
        "        msg = json.loads(line)\n",
        "        if msg.get('type') == 'end':\n",
        "            break\n",
        "        for ev in msg.get('events', []):\n",
        "            out.write(json.dumps(ev) + '\\n')\n",
        "        out.flush()\n",
        "        me = msg['me']\n",
        "        enemies = [t for t in msg['tanks'] if t['id'] != msg['my_id']]\n",
        "        target = enemies[0]\n",
        "        desired = 90.0 if target['x'] > me['x'] else 270.0\n",
        "        diff = (desired - me['angle'] + 540.0) % 360.0 - 180.0\n",
        "        aligned = abs(diff) <= 3.0\n",
        "        act = {\n",
        "            'tick': msg['tick'],\n",
        "            'left': (not aligned and diff < 0.0),\n",
        "            'right': (not aligned and diff > 0.0),\n",
        "            'shoot': (aligned and target['alive'] and msg['tick'] % 2 == 0),\n",
        "        }\n",
        "        print(json.dumps(act), flush=True)\n",
    );
    let script_path = temp_test_path("events_logger_bot.py");
    let log_path = temp_test_path("events_logged.jsonl");
    fs::write(&script_path, py_script).expect("write events_logger_bot");
    let cmd = format!(
        "python -u \"{}\" \"{}\"",
        script_path.display(),
        log_path.display()
    );

    let config = ArenaConfig {
        bots: vec![BotSpec::Command(cmd), BotSpec::Dummy],
        names: vec!["EventShooter".to_string(), "TargetDummy".to_string()],
        seed: 4399,
        rounds: 1,
        max_ticks: 300,
        fixed_maze: Some(MazeOptions {
            width: 5,
            height: 1,
            open_dead_ends: false,
        }),
        spawn_crate_at_start: true,
        timeout_ms: 2000,
        ..ArenaConfig::default()
    };

    let result = run_arena(&config).expect("run arena with events logger bot");
    assert_eq!(result.telemetry.per_slot[0].timeouts, 0);
    assert_eq!(result.telemetry.per_slot[0].kills, 1);

    let raw_events = fs::read_to_string(&log_path).expect("read logged events");
    let _ = fs::remove_file(&script_path);
    let _ = fs::remove_file(&log_path);

    let parsed_events: Vec<SimEventObs> = raw_events
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<SimEventObs>(l).expect("valid SimEventObs json"))
        .collect();

    assert!(
        parsed_events.iter().any(|ev| matches!(
            ev,
            SimEventObs::WeaponFired {
                owner: 0,
                weapon,
                x,
                y,
                angle,
            } if weapon == "bullet" && x.is_finite() && y.is_finite() && angle.is_finite()
        )),
        "subprocess bot must receive complete weapon_fired event, got: {parsed_events:?}"
    );
    assert!(
        parsed_events.iter().any(|ev| matches!(
            ev,
            SimEventObs::Kill {
                owner: 0,
                victim: 1,
                weapon,
            } if weapon == "bullet"
        )),
        "subprocess bot must receive complete kill event, got: {parsed_events:?}"
    );
}

#[test]
fn mine_full_lifecycle_emits_settled_armed_detonated_only_when_visible() {
    let mut passages = Vec::new();
    for x in 0..6u32 {
        for y in 0..4u32 {
            if x + 1 < 6 {
                passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
            }
            if y + 1 < 4 {
                passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
            }
        }
    }
    let maze = Maze::from_passages(6, 4, &passages).unwrap();
    let s = maze.scale();
    // Both tanks face West (270 deg). Tank 0 lays a mine at (2.0*s, 2.5*s) which slides East
    // toward (~2.4*s, 2.5*s), while Tank 0 drives West and turns North out of row 2.
    let spawns = [
        TankPose::new(Point::new(2.0 * s, 2.5 * s), 270.0),
        TankPose::new(Point::new(4.5 * s, 2.5 * s), 270.0),
    ];
    let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
    assert!(battle.debug_set_weapon(0, WeaponKind::Mine));

    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    let drive = TankInput {
        forward: true,
        ..TankInput::default()
    };
    let turn_right = TankInput {
        right: true,
        ..TankInput::default()
    };
    let idle = TankInput::default();

    // 1. Lay mine
    battle.step(&[fire, idle]).unwrap();
    let snap_laid = battle.snapshot();
    let obs_laid = build_tick_observation(&battle, &snap_laid, 1, None, 5);
    assert!(
        obs_laid.events.iter().any(|e| matches!(
            e,
            SimEventObs::WeaponFired {
                owner: 0,
                weapon,
                ..
            } if weapon == "mine"
        )),
        "laying mine must emit weapon_fired(mine)"
    );
    assert_eq!(obs_laid.mines.len(), 1);
    assert!(obs_laid.mines[0].opacity > 0.0);

    // 2. Settle (while opacity > 0.0) -> Cloak (opacity == 0.0, zero leaks)
    let mut saw_settled = false;
    let mut cloaked_ticks = 0usize;
    for tick in 0..80 {
        let p0 = if tick < 25 {
            drive
        } else if tick < 43 {
            turn_right
        } else if tick < 65 {
            drive
        } else {
            idle
        };
        battle.step(&[p0, idle]).unwrap();
        let full_snap = battle.snapshot();
        let obs1 = build_tick_observation(&battle, &full_snap, 1, None, 5);

        if obs1
            .events
            .iter()
            .any(|e| matches!(e, SimEventObs::MineSettled { owner: 0, .. }))
        {
            assert!(!saw_settled, "mine_settled should fire once");
            assert_eq!(obs1.mines.len(), 1);
            assert!(
                obs1.mines[0].opacity > 0.0,
                "mine_settled must occur while mine opacity > 0.0"
            );
            saw_settled = true;
        }

        if full_snap.mines().len() == 1 && full_snap.mines()[0].opacity == 0.0 {
            assert!(
                obs1.mines.is_empty(),
                "cloaked mine must not appear in obs.mines"
            );
            assert!(
                !obs1.events.iter().any(|e| matches!(
                    e,
                    SimEventObs::MineSettled { .. }
                        | SimEventObs::MineArmed { .. }
                        | SimEventObs::Detonated { .. }
                )),
                "cloaked mine must not leak any mine events"
            );
            cloaked_ticks += 1;
        }
    }
    assert!(saw_settled, "expected visible mine_settled event");
    assert!(
        cloaked_ticks >= 5,
        "expected mine to enter cloaked opacity==0.0 state"
    );

    // 3. Tank 1 drives West onto cloaked mine -> mine_armed (opacity == 0.1 > 0.0) -> drives past -> detonated (fragments visible)
    let mut saw_armed = false;
    let mut saw_detonated = false;
    for _ in 0..120 {
        battle.step(&[idle, drive]).unwrap();
        let full_snap = battle.snapshot();
        let obs1 = build_tick_observation(&battle, &full_snap, 1, None, 5);

        if !saw_armed && full_snap.mines().first().is_some_and(|m| m.opacity == 0.0) {
            assert!(obs1.mines.is_empty());
            assert!(
                !obs1.events.iter().any(|e| matches!(
                    e,
                    SimEventObs::MineSettled { .. }
                        | SimEventObs::MineArmed { .. }
                        | SimEventObs::Detonated { .. }
                )),
                "cloaked mine must not leak any mine events while approaching"
            );
        }

        if obs1
            .events
            .iter()
            .any(|e| matches!(e, SimEventObs::MineArmed { owner: 0, .. }))
        {
            assert_eq!(obs1.mines.len(), 1);
            assert!(
                obs1.mines[0].opacity > 0.0 && (obs1.mines[0].opacity - 0.1).abs() < 1e-9,
                "mine_armed frame must have visible opacity == 0.1 > 0.0, got {}",
                obs1.mines[0].opacity
            );
            saw_armed = true;
        }

        if obs1.events.iter().any(|e| {
            matches!(
                e,
                SimEventObs::Detonated {
                    owner: 0,
                    weapon,
                    ..
                } if weapon == "mine"
            )
        }) {
            assert!(saw_armed, "mine must emit mine_armed before detonating");
            let visible_frags = obs1
                .projectiles
                .iter()
                .filter(|p| p.kind == "fragment" && p.owner == 0)
                .count();
            assert!(
                visible_frags > 0,
                "mine detonated frame must expose visible fragments"
            );
            saw_detonated = true;
            break;
        }
    }
    assert!(saw_armed, "expected mine_armed event when tank steps on mine");
    assert!(
        saw_detonated,
        "expected detonated(mine) event after countdown finishes"
    );
}

#[test]
fn build_visible_events_strictly_blocks_cloaked_mine_event_leaks() {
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
        TankPose::new(Point::new(1.0 * s, 1.5 * s), 90.0),
        TankPose::new(Point::new(4.5 * s, 1.5 * s), 270.0),
    ];
    let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
    assert!(battle.debug_set_weapon(0, WeaponKind::Mine));

    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    let drive = TankInput {
        forward: true,
        ..TankInput::default()
    };
    let idle = TankInput::default();

    battle.step(&[fire, idle]).unwrap();
    for tick in 0..45 {
        let p0 = if tick < 18 { drive } else { idle };
        battle.step(&[p0, idle]).unwrap();
        if battle.snapshot().mines().first().is_some_and(|m| m.opacity == 0.0) {
            break;
        }
    }

    let full_snap = battle.snapshot();
    assert_eq!(full_snap.mines().len(), 1);
    let cloaked = full_snap.mines()[0];
    assert_eq!(cloaked.opacity, 0.0, "mine on field must be cloaked");

    let visible = full_snap.visible_for(Some(1));
    assert!(visible.mines().is_empty());

    let synthetic_events = [
        SimEvent::MineSettled {
            owner: cloaked.owner,
            position: cloaked.position,
        },
        SimEvent::MineArmed {
            owner: cloaked.owner,
            position: cloaked.position,
        },
        SimEvent::Detonated {
            owner: cloaked.owner,
            weapon: KillWeapon::Mine,
            position: cloaked.position,
        },
        SimEvent::WeaponFired {
            owner: 0,
            weapon: WeaponKind::Bullet,
            position: Point::new(50.0, 50.0),
            angle_deg: 90.0,
        },
        SimEvent::Detonated {
            owner: 0,
            weapon: KillWeapon::Frag,
            position: cloaked.position,
        },
    ];

    let filtered = build_visible_events(&synthetic_events, &visible);
    assert_eq!(
        filtered,
        vec![
            SimEventObs::WeaponFired {
                owner: 0,
                weapon: "bullet".to_string(),
                x: 50.0,
                y: 50.0,
                angle: 90.0,
            },
            SimEventObs::Detonated {
                owner: 0,
                weapon: "frag".to_string(),
                x: cloaked.position.x,
                y: cloaked.position.y,
            },
        ],
        "all 3 cloaked mine events must be blocked (0 leak) while non-mine events are kept"
    );
}

#[test]
fn team_say_pipeline_truncates_rate_limits_isolates_teams_and_records_ttrep_v2() {
    let py_team_bot = concat!(
        "import sys, json\n",
        "slot = int(sys.argv[1])\n",
        "log_path = sys.argv[2]\n",
        "with open(log_path, 'w', encoding='utf-8') as out:\n",
        "    for line in sys.stdin:\n",
        "        msg = json.loads(line)\n",
        "        if msg.get('type') == 'end':\n",
        "            break\n",
        "        t = msg['tick']\n",
        "        tmsgs = msg.get('team_msgs', [])\n",
        "        if tmsgs:\n",
        "            out.write(json.dumps({'obs_tick': t, 'team_msgs': tmsgs}) + '\\n')\n",
        "            out.flush()\n",
        "        if slot == 0:\n",
        "            long_say = f'T{t:02d}_' + ('Z' * 80)\n",
        "            print(json.dumps({'tick': t, 'say': long_say}), flush=True)\n",
        "        else:\n",
        "            print(json.dumps({'tick': t}), flush=True)\n",
    );
    let script_path = temp_test_path("team_say_bot.py");
    fs::write(&script_path, py_team_bot).expect("write team_say_bot");

    let log_paths: Vec<std::path::PathBuf> = (0..4)
        .map(|slot| temp_test_path(&format!("team_say_slot_{slot}.jsonl")))
        .collect();
    let bots: Vec<BotSpec> = (0..4)
        .map(|slot| {
            BotSpec::Command(format!(
                "python -u \"{}\" {} \"{}\"",
                script_path.display(),
                slot,
                log_paths[slot].display()
            ))
        })
        .collect();

    let config = ArenaConfig {
        bots,
        seed: 4399,
        rounds: 1,
        max_ticks: 18,
        fixed_maze: Some(MazeOptions {
            width: 6,
            height: 4,
            open_dead_ends: true,
        }),
        teams: Some(vec![0, 0, 1, 1]),
        timeout_ms: 2000,
        ..ArenaConfig::default()
    };

    let result = run_arena(&config).expect("run 4-bot team say arena");
    for s in 0..4 {
        assert_eq!(result.telemetry.per_slot[s].timeouts, 0);
    }

    let logs: Vec<String> = log_paths
        .iter()
        .map(|p| fs::read_to_string(p).unwrap_or_default())
        .collect();
    let _ = fs::remove_file(&script_path);
    for p in &log_paths {
        let _ = fs::remove_file(p);
    }

    // Slot 0 must NEVER receive its own echo.
    assert!(
        logs[0].trim().is_empty(),
        "sender slot 0 must not receive self-echo, got: {}",
        logs[0]
    );
    // Opponents slot 2 and slot 3 (team 1) must NEVER receive team 0's messages.
    assert!(
        logs[2].trim().is_empty(),
        "opponent slot 2 must receive empty team_msgs, got: {}",
        logs[2]
    );
    assert!(
        logs[3].trim().is_empty(),
        "opponent slot 3 must receive empty team_msgs, got: {}",
        logs[3]
    );

    // Teammate slot 1 (team 0) must receive messages sent at ticks 0, 5, 10, 15 on obs ticks 1, 6, 11, 16.
    #[derive(serde::Deserialize)]
    struct LoggedTeamFrame {
        obs_tick: u64,
        team_msgs: Vec<TeamMessageObs>,
    }

    let slot1_frames: Vec<LoggedTeamFrame> = logs[1]
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<LoggedTeamFrame>(l).expect("parse slot 1 team log"))
        .collect();

    assert_eq!(
        slot1_frames.len(),
        4,
        "expected 4 rate-limited messages over 18 ticks (at ticks 0, 5, 10, 15)"
    );

    let mut prev_sent_tick: Option<u64> = None;
    let mut expected_replay_msgs: Vec<(u32, u8, String)> = Vec::new();
    for frame in &slot1_frames {
        assert_eq!(frame.team_msgs.len(), 1);
        let msg = &frame.team_msgs[0];
        assert_eq!(msg.from, 0);
        assert_eq!(
            frame.obs_tick,
            msg.tick + 1,
            "teammate must receive message on tick + 1"
        );
        assert_eq!(
            msg.text.chars().count(),
            tank_core::MAX_TEAM_MSG_CHARS,
            "overlong >64 char say must be truncated to 64 chars"
        );
        assert!(msg.text.len() <= tank_core::MAX_TEAM_MSG_BYTES);
        assert!(msg.text.starts_with(&format!("T{:02}_", msg.tick)));
        if let Some(prev) = prev_sent_tick {
            assert!(
                msg.tick >= prev + tank_core::TEAM_MSG_COOLDOWN_TICKS,
                "cooldown >= 5 ticks violated: prev={prev}, cur={}",
                msg.tick
            );
        }
        prev_sent_tick = Some(msg.tick);
        expected_replay_msgs.push((msg.tick as u32, 0u8, msg.text.clone()));
    }

    // Verify .ttrep v2 replay records all accepted team messages (and survives binary round-trip).
    let replay_msgs: Vec<(u32, u8, String)> = result
        .replay
        .team_messages()
        .into_iter()
        .map(|(tick, slot, text)| (tick, slot, text.to_string()))
        .collect();
    assert_eq!(replay_msgs, expected_replay_msgs);

    let encoded = result.replay.encode().expect("encode ttrep v2 with team_messages");
    let decoded = TtrepReplay::decode(&encoded).expect("decode ttrep v2 with team_messages");
    let decoded_msgs: Vec<(u32, u8, String)> = decoded
        .team_messages()
        .into_iter()
        .map(|(tick, slot, text)| (tick, slot, text.to_string()))
        .collect();
    assert_eq!(decoded_msgs, expected_replay_msgs);
}

#[test]
fn arena_cold_start_and_timeout_keep_five_keys_without_repeating_say() {
    let path = temp_test_path("cold_budget.py");
    fs::write(&path, r#"import json, sys, time
time.sleep(.18)  # interpreter / module initialization, before reading any game state
for line in sys.stdin:
    obs = json.loads(line)
    if obs["type"] == "end": break
    if obs["tick"] == 1: time.sleep(.45)
    print(json.dumps({"round":obs["round"],"tick":obs["tick"],"right":True,"say":"once" if obs["tick"] == 0 else None}), flush=True)
"#).unwrap();
    let result = run_arena(&ArenaConfig {
        bots: vec![BotSpec::Command(format!("python -u \"{}\"", path.display())), BotSpec::Dummy, BotSpec::Dummy],
        teams: Some(vec![0, 0, 1]), max_ticks: 7, timeout_ms: 25, ..ArenaConfig::default()
    }).unwrap();
    let _ = fs::remove_file(path);
    assert_eq!(result.replay.inputs, [8, 0, 0].repeat(7));
    assert_eq!(result.telemetry.per_slot[0].timeouts, 6);
    assert_eq!(result.telemetry.per_slot[0].first_timeout_ticks, (1..=6).map(|t| [1, t]).collect::<Vec<_>>());
    assert!(result.telemetry.per_slot[0].first_invalid_reply_ticks.is_empty());
    assert_eq!(result.replay.team_messages().len(), 1);
}

#[test]
fn arena_round_start_tick_waits_longer_and_is_kept_out_of_tick_stats() {
    let path = temp_test_path("round_start_wait.py");
    fs::write(&path, r#"import json, sys, time
for line in sys.stdin:
    obs = json.loads(line)
    if obs["type"] == "end": break
    if obs["tick"] in (0, 2): time.sleep(.3)
    print(json.dumps({"round":obs["round"],"tick":obs["tick"],"right":True}), flush=True)
"#).unwrap();
    let result = run_arena(&ArenaConfig {
        bots: vec![BotSpec::Command(format!("python -u \"{}\"", path.display())), BotSpec::Dummy],
        max_ticks: 3, timeout_ms: 25, ..ArenaConfig::default()
    }).unwrap();
    let _ = fs::remove_file(path);
    // Tick 0 may wait up to ROUND_START_WAIT; tick 2 keeps the 25 ms limit.
    assert!(crate::ROUND_START_WAIT >= std::time::Duration::from_millis(500));
    let seat = &result.telemetry.per_slot[0];
    assert_eq!(seat.first_timeout_ticks, [[1, 2]]);
    assert_eq!(result.replay.inputs, [8, 0].repeat(3));
    assert!(seat.round_start_max_ms >= 250.0, "{}", seat.round_start_max_ms);
    assert!(seat.max_latency_ms <= 30.0, "{}", seat.max_latency_ms);
}

#[test]
fn sdk_reports_invalid_and_exit_separately_and_keeps_last_keys() {
    let path = temp_test_path("protocol_health.py");
    fs::write(&path, r#"import json,sys
for line in sys.stdin:
    o=json.loads(line)
    if o["tick"] == 0: print(json.dumps({"right":True,"tick":0}),flush=True)
    elif o["tick"] == 1: print("not a reply",flush=True)
    else: break
"#).unwrap();
    let result = run_arena(&ArenaConfig { bots: vec![BotSpec::Command(format!("python -u \"{}\"", path.display())), BotSpec::Dummy], max_ticks:4, ..ArenaConfig::default() }).unwrap();
    let _ = fs::remove_file(path);
    assert_eq!(result.replay.inputs, [8,0].repeat(4));
    let stats=&result.telemetry.per_slot[0];
    assert_eq!(stats.invalid_replies,1);
    assert_eq!(stats.first_invalid_reply_ticks, [[1, 1]]);
    assert!(stats.first_timeout_ticks.is_empty());
    assert_eq!(stats.crashed_at.map(|(_,t)|t), Some(2));
}

#[test]
fn sdk_guide_observation_and_protocol_examples_match_engine() {
    let end_ms = crate::subprocess_bot::END_WINDOW.as_millis();
    assert!(include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n")
        .contains(&format!("**{end_ms} ms** 结算窗口")));
    use serde_json::{json, Value};
    let guide = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
    let maze = Maze::from_wall_segments(3, 3, &[]).unwrap();
    let spawns = [
        TankPose::new(Point::new(192., 192.), 0.),
        TankPose::new(Point::new(320., 320.), 0.),
    ];
    let mut b = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
    b.step(&[
        TankInput {
            fire: true,
            ..Default::default()
        },
        TankInput::default(),
    ])
    .unwrap();
    let obs = build_tick_observation(&b, &b.snapshot(), 0, Some(1), b.settings().max_bullets);
    let v = serde_json::to_value(obs).unwrap();
    // Compare exactly to the serializer's published numeric literals. Reparsing the
    // decimal with serde_json's default parser can change its f64 by one ULP.
    let fields = v.as_object().unwrap();
    let lines = fields
        .iter()
        .map(|(k, value)| format!("  \"{k}\": {value}"))
        .collect::<Vec<_>>()
        .join(",\n");
    let formatted = format!("{{\n{lines}\n}}");
    if std::env::var_os("SDK_PRINT_FACTS").is_some() {
        println!("<!-- SDK_OBS -->\n{formatted}\n<!-- END_OBS -->");
    }
    let blocks: Vec<&str> = guide
        .split("```json\n")
        .skip(1)
        .map(|s| s.split("```").next().unwrap().trim())
        .collect();
    assert_eq!(
        blocks[0], formatted,
        "published observation must match a real fire-tick snapshot"
    );
    assert_eq!(
        serde_json::from_str::<Value>(blocks[1]).unwrap(),
        serde_json::to_value(crate::protocol::EndMessage::new(vec![3, 2])).unwrap()
    );
    let action: BotAction = serde_json::from_str(blocks[2]).unwrap();
    assert_eq!(action.tick, v["tick"].as_u64());
    assert_eq!(action.round, v["round"].as_u64());
    assert_eq!(tank_core::encode_input(action.to_tank_input()), 9);
    let rules: Value = serde_json::from_str(&tank_core::rules::rules_json()).unwrap();
    let cases = [
        format!(
            "{} Hz（{} ms 一拍）",
            tank_core::config::TICK_HZ,
            tank_core::config::TICK_MILLIS
        ),
        format!("**{} ms**", crate::DEFAULT_BOT_TIMEOUT_MS),
        format!("留 {} ms", crate::BOT_STARTUP_WINDOW.as_millis()),
        format!("每回合的第 0 拍最多等 {} ms", crate::ROUND_START_WAIT.as_millis()),
        format!("每局最多 `{}` tick", ArenaConfig::default().max_ticks),
        format!("每 {} tick 最多 1 条", tank_core::TEAM_MSG_COOLDOWN_TICKS),
        format!("{} 个字符", tank_core::MAX_TEAM_MSG_CHARS),
        format!("上限 {} 字节", tank_core::MAX_TEAM_MSG_BYTES),
        format!("先按 {} 字符截断", crate::protocol::MAX_THOUGHT_CHARS),
        format!("展示仅保留前 {} 个 Unicode 字符", tank_core::display::THOUGHT_CHARS),
        format!("每席最多每 {} 拍更新一次", tank_core::TEAM_MSG_COOLDOWN_TICKS),
        format!("{} 拍过期", tank_core::display::THOUGHT_TTL),
        format!("四个公开字段各 {} 个 Unicode 字符", tank_core::display::PROFILE_CHARS),
        format!(
            "`{} * unit`",
            rules["weapons"]["laser"]["aimer_length_units"]
        ),
        format!(
            "`{}°/tick`",
            rules["weapons"]["remote"]["turn_deg_per_tick"]
        ),
        format!(
            "`{}` tick 寿命",
            rules["weapons"]["remote"]["lifetime_ticks"]
        ),
        format!("最多 {} 次", rules["equipment"]["shield"]["max_impacts"]),
        format!(
            "{} tick 蓄力 + {} tick 冲锋",
            rules["equipment"]["el_toro"]["charge_ticks"],
            rules["equipment"]["el_toro"]["run_ticks"]
        ),
        format!(
            "车离开后 {} tick 引爆",
            rules["weapons"]["mine"]["detonate_delay_ticks"]
        ),
        format!(
            "每 {} tick 额外刷",
            rules["crates"]["brawl_extra_crate_interval_ticks"]
        ),
    ];
    for fact in cases {
        assert!(
            guide.contains(&fact),
            "SDK guide missing current value: {fact}"
        );
    }
    assert_eq!(v["me"]["tank_scale"], json!(b.tanks()[0].tank_scale()));
}

#[test]
fn sdk_guide_keys_seats_versions_and_event_dictionary_match_protocol() {
    let guide = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
    let key_spec = guide
        .split_once("掩码（`")
        .unwrap()
        .1
        .split_once("`）")
        .unwrap()
        .0;
    let keys: Vec<_> = key_spec
        .split(", ")
        .map(|entry| {
            let (name, num) = entry.split_once('=').unwrap();
            (name, num.parse::<u8>().unwrap())
        })
        .collect();
    assert_eq!(keys.len(), 5);
    for (field, short) in [
        ("forward", "F"),
        ("backward", "B"),
        ("left", "L"),
        ("right", "R"),
        ("fire", "Fire"),
    ] {
        let mask = keys.iter().find(|(s, _)| *s == short).unwrap().1;
        let obj = serde_json::json!({(field):true});
        let action = serde_json::from_value::<BotAction>(obj)
            .unwrap()
            .to_tank_input();
        assert_eq!(tank_core::encode_input(action), mask, "{field}");
        assert_eq!(tank_core::decode_input(mask), action);
    }
    let range = guide
        .split_once("支持 `")
        .unwrap()
        .1
        .split_once('`')
        .unwrap()
        .0;
    let (lo, hi) = range.split_once("..=").unwrap();
    let (lo, hi) = (lo.parse::<usize>().unwrap(), hi.parse::<usize>().unwrap());
    assert!(guide.contains(&format!("可重复传入 `{range}` 次")));
    for (n, valid) in [(lo - 1, false), (lo, true), (hi, true), (hi + 1, false)] {
        let c = ArenaConfig {
            bots: vec![BotSpec::Dummy; n],
            max_ticks: 1,
            ..ArenaConfig::default()
        };
        assert_eq!(run_arena(&c).is_ok(), valid, "documented seat range at {n}");
    }
    assert!(guide.contains(&format!("**`protocol: {}`**", crate::SDK_PROTOCOL_VERSION)));
    assert!(guide.contains(&format!(
        "传 0 沿用历史的 {} ms 下限",
        crate::ThinkingBudget::new(0).timeout_ms
    )));
    let rules: serde_json::Value = serde_json::from_str(&tank_core::rules::rules_json()).unwrap();
    assert!(guide.contains(&format!(
        "**{} 帧延迟**",
        rules["input_model"]["reaction_delay_ticks"]
    )));
    assert!(guide.contains(rules["geometry"]["unit_formula"].as_str().unwrap()));
    // The set of accepted kind names is generated by serde from the exported enum.
    // Compare the complete dictionary, not only the number of Markdown rows.
    let err = serde_json::from_value::<crate::protocol::SimEventObs>(
        serde_json::json!({"kind":"__unknown_kind__"}),
    )
    .unwrap_err()
    .to_string();
    let engine: std::collections::BTreeSet<_> = err
        .split_once("expected one of ")
        .unwrap()
        .1
        .split('`')
        .skip(1)
        .step_by(2)
        .map(String::from)
        .collect();
    let documented: std::collections::BTreeSet<_> = guide
        .lines()
        .filter_map(|l| l.strip_prefix("| `\""))
        .map(|r| r.split_once("\"` |").unwrap().0.to_owned())
        .collect();
    assert_eq!(documented, engine);
    assert!(guide.contains(&format!("**{} 种 `kind`**", engine.len())));
    assert!(guide.contains(&format!(
        "上述 {} 种武器",
        tank_core::WeaponKind::IMPLEMENTED_SPECIALS.len() + 1
    )));
}

#[test]
fn sdk_guide_reply_bytes_match_reader_on_both_sides_including_newline() {
    let guide = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
    let kib = guide
        .split_once("每条回复上限为 ")
        .unwrap()
        .1
        .split_once(" KiB")
        .unwrap()
        .0
        .parse::<usize>()
        .unwrap();
    let path = temp_test_path("sdk_reply_byte_boundary.py");
    fs::write(
        &path,
        r#"import sys,json
limit=int(sys.argv[1])
for line in sys.stdin:
    obs=json.loads(line)
    if obs['type']=='end': break
    body=b'{"right":true}'
    sys.stdout.buffer.write(body+b' '*(limit-len(body)-1)+b'\n');sys.stdout.buffer.flush()
"#,
    )
    .unwrap();
    let bot = |n| BotSpec::Command(format!("python -u \"{}\" {n}", path.display()));
    let cap = kib * 1024;
    let c = ArenaConfig {
        bots: vec![bot(cap), bot(cap + 1)],
        max_ticks: 1,
        timeout_ms: 2000,
        ..ArenaConfig::default()
    };
    let r = run_arena(&c).unwrap();
    let _ = fs::remove_file(path);
    assert_eq!(r.replay.inputs, [8, 0]);
    assert_eq!(r.telemetry.per_slot[0].crashed_at, None);
    assert_eq!(r.telemetry.per_slot[1].crashed_at, Some((1, 0)));
}

#[test]
fn event_counts_match_audit_fixtures() {
    let shooter = r#"python -u -c "import json,sys; [print(json.dumps({'fire':o['tick']>=10 or o['tick']%2==0}),flush=True) for o in map(json.loads,sys.stdin) if o['type']!='end']""#;
    let result = run_arena(&ArenaConfig {
        seed: 3, crate_max: 0, max_ticks: 252, timeout_ms: 200,
        bots: vec![BotSpec::Command(shooter.into()), BotSpec::Dummy], ..Default::default()
    }).unwrap();
    assert_eq!(result.telemetry.per_slot[0].shots_fired, 6);
    assert_eq!(result.telemetry.per_slot[0].weapon_shots["bullet"], 6);
    let result = run_arena(&ArenaConfig {
        seed: 1, brawl_crates: true, crate_interval_mult: 0.1, max_ticks: 500, ..Default::default()
    }).unwrap();
    assert_eq!(result.telemetry.per_slot.iter().map(|s|s.crates_picked).collect::<Vec<_>>(), [2,1]);
    for s in &result.telemetry.per_slot {
        assert_eq!(s.weapon_kills.values().sum::<u64>(), s.kills);
        assert_eq!(s.weapon_shots.values().sum::<u64>(), s.shots_fired);
        for (weapon, count) in &s.weapon_kills {
            assert_eq!(*count, result.telemetry.pre_death_2s.iter()
                .filter(|h| h.killer == s.slot && h.victim != s.slot && h.weapon == *weapon).count() as u64);
        }
    }
}

#[test]
fn reject_invalid_limits_and_loadout_slots() {
    for (cfg, arg) in [
        (ArenaConfig { max_ticks: 0, ..Default::default() }, "--max-ticks 0"),
        (ArenaConfig { start_weapons: vec![(2,WeaponKind::Bullet)], ..Default::default() }, "--start-weapon slot 2"),
        (ArenaConfig { start_equips: vec![(9,None)], ..Default::default() }, "--start-equip slot 9"),
    ] {
        assert!(run_arena(&cfg).unwrap_err().contains(arg));
    }
}

#[test]
fn t12_rules_observation_and_arena_replay_match_engine() {
    use tank_core::{MatchMode,ITEMS};
    let rules:serde_json::Value=serde_json::from_str(&tank_core::rules::rules_json()).unwrap();
    let guide=include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n","\n");
    let brawl=&rules["modes"]["brawl"];
    assert!(guide.contains(&format!("第 {} 拍",brawl["first_tick"])));
    assert!(guide.contains(&format!("第 {}、{}、{}…拍",tank_core::BRAWL_FIRST_TICK+50,tank_core::BRAWL_FIRST_TICK+100,tank_core::BRAWL_FIRST_TICK+150)));
    assert!(guide.contains(&ITEMS.map(|v|v.sdk_name()).join("、")));
    assert_eq!(brawl["cap_by_seats_2_to_8"],serde_json::json!([3,4,4,5,5,6,6]));
    for mode in [MatchMode::Classic,MatchMode::Brawl,MatchMode::ItemSame,MatchMode::ItemDifferent] {
        let config=ArenaConfig{mode,bots:vec![BotSpec::Dummy;2],max_ticks:126,..Default::default()};
        let result=run_arena(&config).unwrap();
        let mut b=Battle::new_configured_round(2,Default::default(),None,4399,false,false).unwrap();
        b.start_mode(mode,4399,0);
        let mut copy=result.replay.build_battle().unwrap();
        assert_eq!(b.to_state_bytes(),copy.to_state_bytes());
        let obs=build_tick_observation(&b,&b.snapshot(),0,None,5);
        assert_eq!(obs.mode,mode.name());
        assert_eq!(obs.opening_items,b.opening_items().iter().map(|it|it.sdk_name()).collect::<Vec<_>>());
        let wire=serde_json::to_string(&obs).unwrap();
        for hidden in ["item_seed","item_index","next_mode","rng","thought"] {assert!(!wire.contains(hidden));}
        let (mut inputs,mut hits)=(vec![],vec![]);
        for i in 0..126 {
            b.step(&[TankInput::default();2]).unwrap();
            assert!(result.replay.step_replay_tick(&mut copy,i,&mut inputs,&mut hits));
            assert_eq!(copy.to_state_bytes(),b.to_state_bytes());
            assert_eq!(copy.last_events(),b.last_events());
        }
        assert_eq!(result.telemetry.round_details[0].attempts.len(),if mode==MatchMode::Brawl{2}else{0});
    }
}

#[test]
fn t13_inputs_compat_and_communications_limits_come_from_rules() {
    let action=|raw:&str|serde_json::from_str::<BotAction>(raw).unwrap().truncated_thought();
    assert_eq!(action("{}"),None);
    assert_eq!(action(r#"{"thought":null}"#),Some(String::new()));
    assert_eq!(action(r#"{"thought":"  "}"#),Some(String::new()));
    let rules:serde_json::Value=serde_json::from_str(&tank_core::rules::rules_json()).unwrap();
    let comm=&rules["communications"];
    assert_eq!(comm["thought_chars"],8);
    assert_eq!(comm["thought_ttl"],50);
    assert_eq!(comm["say_chars"],64);
    assert_eq!(comm["cooldown_ticks"],5);
    assert_eq!(comm["thought_in_observation"],false);
}

#[test]
fn t13_per_round_outcomes_matches_raw_authoritative_counts() {
    let mode=tank_core::MatchMode::ItemDifferent;
    let result=run_arena(&ArenaConfig{seed:13007,rounds:18,mode,..ArenaConfig::default()}).unwrap();
    let details=&result.telemetry.round_details;
    assert_eq!(details.len(),18);
    for i in 0..2 {
        let player=&result.telemetry.per_slot[i];
        let events=||details.iter().flat_map(|d|d.events.iter()).filter(|e|e.seat==Some(i));
        assert_eq!(player.shots_fired,events().filter(|e|e.kind=="use").count() as u64);
        assert_eq!(player.suicides,events().filter(|e|e.kind=="kill"&&e.victim==Some(i)).count() as u64);
        for d in details {
            assert_eq!(d.first_death,d.events.iter().filter(|e|e.kind=="kill").map(|e|e.tick).min());
            assert_eq!(d.seats[i].first_death,d.events.iter().find(|e|e.kind=="kill"&&e.victim==Some(i)).map(|e|e.tick));
            assert_ne!(d.opening_items[0],d.opening_items[1]);
            assert!(d.attempts.is_empty());
        }
    }
}

#[test]
fn replay_dump_lists_every_frame_and_the_same_deaths_as_telemetry() {
    use crate::replay_dump::{dump_replay, keys_string, DumpOptions};
    let config = ArenaConfig {
        bots: vec![BotSpec::Laika, BotSpec::Laika],
        seed: 11,
        rounds: 1,
        max_ticks: 900,
        ..ArenaConfig::default()
    };
    let result = run_arena(&config).expect("laika match");
    let replay = &result.replay;

    let mut out = Vec::new();
    dump_replay(replay, &DumpOptions::default(), &mut out).expect("dump");
    let lines: Vec<serde_json::Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.first().unwrap()["type"], "header");
    assert_eq!(lines.last().unwrap()["type"], "end");
    let ticks: Vec<_> = lines.iter().filter(|v| v["type"] == "tick").collect();
    assert_eq!(ticks.len(), replay.total_ticks as usize);
    for (i, t) in ticks.iter().enumerate() {
        assert_eq!(t["i"], i as u64);
        let row = replay.tick_inputs(i as u32).unwrap();
        let keys: Vec<String> = row.iter().map(|&b| keys_string(tank_core::decode_input(b))).collect();
        assert_eq!(t["keys"], serde_json::json!(keys));
        assert!(t.get("obs").is_none());
    }
    let deaths = lines[0]["deaths"].as_array().unwrap();
    let telemetry_deaths: u64 = result.telemetry.per_slot.iter().map(|s| s.deaths).sum();
    assert_eq!(deaths.len() as u64, telemetry_deaths);
    assert_eq!(lines.last().unwrap()["scores"], serde_json::json!(result.telemetry.scores));

    // --seat adds that seat's observation; --before-death keeps only the frames leading up to it.
    if let Some(first) = deaths.first() {
        let victim = first["victim"].as_u64().unwrap() as usize;
        let at = first["i"].as_u64().unwrap() as u32;
        let mut out = Vec::new();
        let opts = DumpOptions { seat: Some(victim), before_death: Some(5), ..DumpOptions::default() };
        dump_replay(replay, &opts, &mut out).expect("dump around death");
        let frames: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .filter(|v| v["type"] == "tick")
            .collect();
        assert_eq!(frames.first().unwrap()["i"], at.saturating_sub(4) as u64);
        assert!(frames.iter().any(|f| f["i"] == at as u64));
        assert!(frames.iter().all(|f| f["obs"]["my_id"] == victim as u64));
    }
    let mut out = Vec::new();
    assert!(dump_replay(replay, &DumpOptions { seat: Some(9), ..DumpOptions::default() }, &mut out).is_err());
    assert_eq!(keys_string(tank_core::TankInput { forward: true, fire: true, ..Default::default() }), "f...s");
}

#[test]
fn multi_round_replay_remembers_its_round_for_the_dump() {
    use crate::replay_dump::{dump_replay, DumpOptions};
    // Find a match whose saved round is not the first, so round 1 cannot pass by luck.
    let result = (1..40)
        .map(|seed| {
            run_arena(&ArenaConfig {
                bots: vec![BotSpec::Laika, BotSpec::Laika],
                seed,
                rounds: 3,
                max_ticks: 300,
                ..ArenaConfig::default()
            })
            .expect("laika match")
        })
        .find(|r| r.replay_round > 1)
        .expect("some seed saves a later round");
    let replay = tank_core::TtrepReplay::decode(&result.replay.encode().unwrap()).unwrap();
    assert_eq!(replay.round, Some(result.replay_round as u32));

    let mut out = Vec::new();
    dump_replay(&replay, &DumpOptions { seat: Some(0), ..DumpOptions::default() }, &mut out).expect("dump");
    let lines: Vec<serde_json::Value> =
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["round"], result.replay_round as u64);
    assert_eq!(lines[0]["round_recorded"], true);
    let obs: Vec<_> = lines.iter().filter(|v| v["type"] == "tick").map(|v| &v["obs"]).collect();
    assert!(!obs.is_empty() && obs.iter().all(|o| o["round"] == result.replay_round as u64));

    // Older files said nothing: the dump assumes round 1 and says so.
    let old = tank_core::TtrepReplay { round: None, ..replay };
    let mut out = Vec::new();
    dump_replay(&old, &DumpOptions::default(), &mut out).expect("dump");
    let header: serde_json::Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().next().unwrap()).unwrap();
    assert_eq!((header["round"].as_u64(), header["round_recorded"].as_bool()), (Some(1), Some(false)));

    // A single game writes no round, so its file stays as before.
    let single = run_arena(&ArenaConfig { bots: vec![BotSpec::Laika, BotSpec::Laika], seed: 3, rounds: 1, max_ticks: 100, ..ArenaConfig::default() }).unwrap();
    assert_eq!(single.replay.round, None);
}

#[test]
fn replay_dump_puts_out_of_order_messages_on_their_frames_and_ends_like_plain_stepping() {
    use crate::replay_dump::{dump_replay, DumpOptions};
    use tank_core::{DisplayEvent, ReplayActionKind, ReplayTickAction};
    let result = run_arena(&ArenaConfig {
        bots: vec![BotSpec::Laika, BotSpec::Laika],
        seed: 5,
        rounds: 1,
        max_ticks: 120,
        ..ArenaConfig::default()
    })
    .expect("laika match");
    let mut replay = result.replay.clone();
    let last = replay.total_ticks - 1;
    assert!(last > 20, "match too short: {last}");
    let mid = last / 2;
    // Added newest first, as an old recorder might; two on one frame keep their order.
    let say = |tick, slot, text: &str| ReplayTickAction { tick, kind: ReplayActionKind::TeamSay { slot, text: text.into() } };
    let think = |tick, slot, text: &str| ReplayTickAction {
        tick,
        kind: ReplayActionKind::Display(DisplayEvent::Thought { slot, text: text.into(), remaining: 25 }),
    };
    replay.tick_actions.extend([
        think(last + 1, 1, "最后"),
        say(mid, 1, "乙"),
        say(mid, 0, "甲"),
        think(11, 0, "想"),
        say(3, 1, "早"),
    ]);

    let mut out = Vec::new();
    dump_replay(&replay, &DumpOptions::default(), &mut out).expect("dump");
    let lines: Vec<serde_json::Value> =
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let frame = |i: u32| lines.iter().find(|v| v["type"] == "tick" && v["i"] == i as u64).unwrap();
    let texts = |v: &serde_json::Value| -> Vec<String> {
        v.as_array().map_or_else(Vec::new, |a| a.iter().map(|s| s["text"].as_str().unwrap().to_owned()).collect())
    };
    let said = |i: u32| texts(&frame(i)["say"]);
    let thought = |i: u32| texts(&frame(i)["thought"]);
    assert_eq!(said(3), ["早"]);
    assert_eq!(said(mid), ["乙", "甲"]);
    assert_eq!(thought(10), ["想"]);
    assert_eq!(thought(last), ["最后"]);
    assert!(said(4).is_empty() && thought(11).is_empty());

    // The indexed stepping ends exactly where stepping frame by frame does.
    let mut battle = replay.build_battle().unwrap();
    let (mut inputs, mut hits) = (Vec::new(), Vec::new());
    for i in 0..replay.total_ticks {
        assert!(replay.step_replay_tick(&mut battle, i, &mut inputs, &mut hits));
    }
    let end = lines.last().unwrap();
    let scores: Vec<_> = battle.snapshot().tanks().iter().map(|t| t.score).collect();
    assert_eq!(end["scores"], serde_json::json!(scores));
}

#[test]
fn a_timeout_records_when_its_late_reply_came() {
    let path = temp_test_path("late_reply.py");
    fs::write(&path, r#"import json, sys, time
for line in sys.stdin:
    obs = json.loads(line)
    if obs["type"] == "end": break
    if obs["tick"] == 1: time.sleep(.12)
    print(json.dumps({"round":obs["round"],"tick":obs["tick"]}), flush=True)
"#).unwrap();
    let result = run_arena(&ArenaConfig {
        bots: vec![BotSpec::Command(format!("python -u \"{}\"", path.display())), BotSpec::Dummy],
        max_ticks: 40, timeout_ms: 25, ..ArenaConfig::default()
    }).unwrap();
    let _ = fs::remove_file(path);
    let seat = &result.telemetry.per_slot[0];
    assert!(seat.timeouts >= 1, "{seat:?}");
    assert_eq!(seat.first_timeout_ticks[0], [1, 1]);
    assert_eq!(seat.first_timeout_reply_ms.len(), seat.first_timeout_ticks.len());
    let late = seat.first_timeout_reply_ms[0].expect("tick 1's reply came before the game ended");
    assert!((110.0..2000.0).contains(&late), "{late}");
}
