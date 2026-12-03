//! 无头 AI 竞技场 CLI：支持 2..=16 车大地图斗蛐蛐、挂载外部战斗程序、导出 .ttrep 回放与 .telemetry.json 复盘摘要。

use std::path::PathBuf;

use tank_ai::LaikaBot;
use tank_arena::replay_io::{ArenaReplay, MatchTelemetry};
use tank_arena::subprocess::{decide_batch, SubprocessBot};
use tank_core::{Battle, BattleOptions, MazeOptions, TankInput, MAX_TANKS};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut tank_count = 8usize;
    let mut rounds = 3u64;
    let mut seed = 2026u64;
    let mut delay_ticks = 0usize;
    let mut timeout_ms = 25u64;
    let mut bot_cmds: Vec<String> = Vec::new();
    let mut replay_path: Option<PathBuf> = None;
    let mut telemetry_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tanks" if i + 1 < args.len() => {
                tank_count = args[i + 1].parse().unwrap_or(8).clamp(2, MAX_TANKS);
                i += 2;
            }
            "--rounds" if i + 1 < args.len() => {
                rounds = args[i + 1].parse().unwrap_or(3).max(1);
                i += 2;
            }
            "--seed" if i + 1 < args.len() => {
                seed = args[i + 1].parse().unwrap_or(2026);
                i += 2;
            }
            "--delay" if i + 1 < args.len() => {
                delay_ticks = args[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "--timeout-ms" if i + 1 < args.len() => {
                timeout_ms = args[i + 1].parse().unwrap_or(25);
                i += 2;
            }
            "--bot" if i + 1 < args.len() => {
                bot_cmds.push(args[i + 1].clone());
                i += 2;
            }
            "--replay" if i + 1 < args.len() => {
                replay_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--telemetry" if i + 1 < args.len() => {
                telemetry_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    let maze_opts = MazeOptions::for_arena(tank_count);
    let battle_opts = BattleOptions::arena(tank_count);
    let mut battle =
        Battle::new_random_round_with_options(tank_count, battle_opts, Some(maze_opts), seed)
            .expect("create arena battle");

    let mut laika_bots: Vec<Option<Box<LaikaBot>>> = Vec::with_capacity(tank_count);
    let mut ext_bots: Vec<Option<SubprocessBot>> = Vec::with_capacity(tank_count);
    let mut bot_names = Vec::with_capacity(tank_count);
    for slot in 0..tank_count {
        if let Some(cmd) = bot_cmds.get(slot) {
            let label = format!("ExtBot-{}", slot + 1);
            let bot = SubprocessBot::spawn(&label, slot, cmd, timeout_ms, delay_ticks)
                .unwrap_or_else(|e| panic!("{e}"));
            bot_names.push(bot.name().to_string());
            laika_bots.push(None);
            ext_bots.push(Some(bot));
        } else {
            bot_names.push(format!("Laika-{}", slot + 1));
            laika_bots.push(Some(Box::new(
                LaikaBot::new(slot, battle_opts.battle).with_round_start_pause(),
            )));
            ext_bots.push(None);
        }
    }

    let mut replay = ArenaReplay::new(seed, tank_count, maze_opts, bot_names.clone());
    let mut telemetry = MatchTelemetry::new(bot_names.clone());
    let max_ticks = rounds * 2000;

    // 每 tick 仅构造一份快照：上一帧步进后的快照直接复用为下一帧输入快照
    let mut snapshot = battle.snapshot();
    for _ in 0..max_ticks {
        if battle.round_number() > rounds {
            break;
        }
        // 所有外部 Bot 共享同一个帧截止时间并行决策
        let ext_inputs = decide_batch(&mut ext_bots, &snapshot, timeout_ms);
        let mut inputs = vec![TankInput::default(); tank_count];
        for slot in 0..tank_count {
            if let Some(inp) = ext_inputs[slot] {
                inputs[slot] = inp;
            } else if let Some(bot) = laika_bots[slot].as_mut() {
                inputs[slot] = bot.input(battle.maze(), &snapshot);
            }
        }
        replay.push_tick(&inputs);
        let prev_snapshot = snapshot;
        let report = battle.step(&inputs).expect("step arena");
        snapshot = battle.snapshot();
        telemetry.observe_with_inputs(&prev_snapshot, &inputs, &snapshot, &report.hits);
    }

    for (slot, bot_opt) in ext_bots.iter_mut().enumerate() {
        if let Some(bot) = bot_opt.as_mut() {
            telemetry.set_bot_diagnostics(
                slot,
                bot.timeouts,
                bot.exited_early(),
                bot.stderr_tail(),
            );
        }
    }

    let scores = battle.scores();
    println!(
        "Arena finished: {} tanks, {}x{} maze, {} ticks ({} rounds)",
        tank_count,
        maze_opts.width,
        maze_opts.height,
        replay.tick_count(),
        rounds
    );
    for (slot, name) in bot_names.iter().enumerate() {
        println!(
            "  [{:2}] {:12} | score={:2} kills={:2} deaths={:2} suicides={:2} shots={:3} crates={:2} idle={:4} timeouts={:3} alive_ticks={}",
            slot + 1,
            name,
            scores[slot],
            telemetry.kills[slot],
            telemetry.deaths[slot],
            telemetry.suicides[slot],
            telemetry.shots_fired[slot],
            telemetry.crates_picked[slot],
            telemetry.idle_ticks[slot],
            telemetry.timeouts[slot],
            telemetry.alive_ticks[slot]
        );
        if let Some(code) = telemetry.exit_codes[slot] {
            eprintln!("       [WARN] {name} exited early with code {code}");
        }
        for err_line in &telemetry.stderr_tails[slot] {
            eprintln!("       [stderr] {err_line}");
        }
    }
    if let Some(path) = replay_path {
        replay.save_to_file(&path).expect("save replay");
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!("Saved replay: {} ({} bytes)", path.display(), bytes);
    }
    if let Some(path) = telemetry_path {
        telemetry
            .save_json(&path, scores)
            .expect("save telemetry");
        println!("Saved telemetry: {}", path.display());
    }
}
