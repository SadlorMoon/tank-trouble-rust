//! 无头 AI 竞技场 CLI：支持 2..=16 车大地图斗蛐蛐、挂载外部战斗程序、
//! 导出 .ttrep 回放与 .telemetry.json 复盘摘要，以及多 Seed 原生多线程批量对局。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::replay_io::{ArenaReplay, MatchTelemetry};
use tank_arena::subprocess::{decide_batch_with_pings, SubprocessBot};
use tank_core::{Battle, BattleOptions, Hit, MazeOptions, TankInput, TeamPingBoard, MAX_TANKS};

struct MatchConfig {
    tank_count: usize,
    rounds: u64,
    delay_ticks: usize,
    timeout_ms: u64,
    bot_cmds: Vec<String>,
    teams: [Option<u8>; MAX_TANKS],
}

struct MatchOutcome {
    seed: u64,
    ticks: usize,
    scores: Vec<u64>,
    bot_names: Vec<String>,
    telemetry: MatchTelemetry,
    replay: Option<ArenaReplay>,
}

fn run_match(cfg: &MatchConfig, seed: u64, record_replay: bool) -> MatchOutcome {
    let maze_opts = MazeOptions::for_arena(cfg.tank_count);
    let mut battle_opts = BattleOptions::arena(cfg.tank_count);
    battle_opts.teams = cfg.teams;
    let mut battle = Battle::new_random_round_with_options(
        cfg.tank_count,
        battle_opts,
        Some(maze_opts),
        seed,
    )
    .expect("create arena battle");

    let mut laika_bots: Vec<Option<Box<LaikaBot>>> = Vec::with_capacity(cfg.tank_count);
    let mut ext_bots: Vec<Option<SubprocessBot>> = Vec::with_capacity(cfg.tank_count);
    let mut bot_names = Vec::with_capacity(cfg.tank_count);
    for slot in 0..cfg.tank_count {
        if let Some(cmd) = cfg.bot_cmds.get(slot) {
            let label = format!("ExtBot-{}", slot + 1);
            let bot = SubprocessBot::spawn(&label, slot, cmd, cfg.timeout_ms, cfg.delay_ticks)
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

    let mut replay =
        record_replay.then(|| ArenaReplay::new(seed, cfg.tank_count, maze_opts, bot_names.clone()));
    let mut telemetry = MatchTelemetry::new(bot_names.clone());
    let max_ticks = cfg.rounds * 2000;

    // 双缓冲复用 RenderSnapshot、WorldThreats、TeamPingBoard、inputs 与 hits，消除无头主循环稳态堆分配
    let mut snapshot = battle.snapshot();
    let mut next_snapshot = battle.snapshot();
    let mut world_threats = WorldThreats::new();
    let mut ping_board = TeamPingBoard::new();
    let has_laika = laika_bots.iter().any(Option::is_some);
    let mut inputs = vec![TankInput::default(); cfg.tank_count];
    let mut hits: Vec<Hit> = Vec::new();
    let mut total_ticks = 0usize;

    for _ in 0..max_ticks {
        if battle.round_number() > cfg.rounds {
            break;
        }
        ping_board.sync(snapshot.round_number(), snapshot.tick());
        let active_pings = ping_board.all().to_vec();
        let ext_inputs =
            decide_batch_with_pings(&mut ext_bots, &snapshot, cfg.timeout_ms, &active_pings);
        if has_laika {
            world_threats.update(battle.maze(), &snapshot);
        }
        for slot in 0..cfg.tank_count {
            inputs[slot] = if let Some(inp) = ext_inputs[slot] {
                if let Some(ext) = ext_bots[slot].as_mut() {
                    if let Some(ping) = ext.take_pending_ping(&snapshot) {
                        ping_board.push(ping);
                    }
                }
                inp
            } else if let Some(bot) = laika_bots[slot].as_mut() {
                let inp = bot.input_with_world_and_pings(
                    battle.maze(),
                    &snapshot,
                    Some(&world_threats),
                    &active_pings,
                );
                if let Some(ping) = bot.pending_ping() {
                    ping_board.push(ping);
                }
                inp
            } else {
                TankInput::default()
            };
        }
        if let Some(rep) = replay.as_mut() {
            rep.push_tick(&inputs);
        }
        total_ticks += 1;
        battle.step_into(&inputs, &mut hits).expect("step arena");
        battle.snapshot_into(&mut next_snapshot);
        telemetry.observe_with_inputs(&snapshot, &inputs, &next_snapshot, &hits);
        std::mem::swap(&mut snapshot, &mut next_snapshot);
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

    MatchOutcome {
        seed,
        ticks: total_ticks,
        scores: battle.scores().to_vec(),
        bot_names,
        telemetry,
        replay,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut tank_count = 8usize;
    let mut rounds = 3u64;
    let mut seed = 2026u64;
    let mut batch_seeds: Vec<u64> = Vec::new();
    let mut jobs = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut delay_ticks = 0usize;
    let mut timeout_ms = 25u64;
    let mut bot_cmds: Vec<String> = Vec::new();
    let mut teams: [Option<u8>; MAX_TANKS] = [None; MAX_TANKS];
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
            "--batch-seeds" if i + 1 < args.len() => {
                batch_seeds = args[i + 1]
                    .split(',')
                    .filter_map(|s| s.trim().parse::<u64>().ok())
                    .collect();
                i += 2;
            }
            "--jobs" if i + 1 < args.len() => {
                jobs = args[i + 1].parse().unwrap_or(jobs).max(1);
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
            "--teams" if i + 1 < args.len() => {
                for (slot, part) in args[i + 1].split(',').take(MAX_TANKS).enumerate() {
                    teams[slot] = match part.trim().parse::<u8>() {
                        Ok(t) if (1..=4).contains(&t) => Some(t),
                        _ => None,
                    };
                }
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

    let cfg = MatchConfig {
        tank_count,
        rounds,
        delay_ticks,
        timeout_ms,
        bot_cmds,
        teams,
    };

    if !batch_seeds.is_empty() {
        let workers = jobs.min(batch_seeds.len()).max(1);
        let next_idx = AtomicUsize::new(0);
        let t0 = Instant::now();
        let outcomes: Vec<MatchOutcome> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for _ in 0..workers {
                handles.push(scope.spawn(|| {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= batch_seeds.len() {
                            break;
                        }
                        local.push(run_match(&cfg, batch_seeds[idx], false));
                    }
                    local
                }));
            }
            let mut all = Vec::with_capacity(batch_seeds.len());
            for h in handles {
                all.extend(h.join().expect("worker thread"));
            }
            all
        });
        let secs = t0.elapsed().as_secs_f64();
        let total_ticks: usize = outcomes.iter().map(|o| o.ticks).sum();
        let mut agg_scores = vec![0u64; tank_count];
        let mut agg_kills = vec![0u64; tank_count];
        let mut agg_deaths = vec![0u64; tank_count];
        let mut agg_suicides = vec![0u64; tank_count];
        let mut agg_timeouts = vec![0u64; tank_count];
        let names = outcomes
            .first()
            .map(|o| o.bot_names.clone())
            .unwrap_or_default();
        for o in &outcomes {
            for s in 0..tank_count {
                agg_scores[s] += o.scores[s];
                agg_kills[s] += o.telemetry.kills[s] as u64;
                agg_deaths[s] += o.telemetry.deaths[s] as u64;
                agg_suicides[s] += o.telemetry.suicides[s] as u64;
                agg_timeouts[s] += o.telemetry.timeouts[s];
            }
        }
        println!(
            "Batch finished: {} seeds ({} rounds/seed, {} tanks, {} jobs) | {} ticks in {:.2}s ({:.0} ticks/s, {:.1} matches/s)",
            outcomes.len(),
            rounds,
            tank_count,
            workers,
            total_ticks,
            secs,
            total_ticks as f64 / secs.max(1e-6),
            outcomes.len() as f64 / secs.max(1e-6),
        );
        for s in 0..tank_count {
            println!(
                "  [{:2}] {:12} | score={:3} kills={:3} deaths={:3} suicides={:3} timeouts={}",
                s + 1,
                names[s],
                agg_scores[s],
                agg_kills[s],
                agg_deaths[s],
                agg_suicides[s],
                agg_timeouts[s]
            );
        }
        let _ = outcomes.iter().map(|o| o.seed).count();
        return;
    }

    let maze_opts = MazeOptions::for_arena(tank_count);
    let outcome = run_match(&cfg, seed, replay_path.is_some());
    println!(
        "Arena finished: {} tanks, {}x{} maze, {} ticks ({} rounds)",
        tank_count, maze_opts.width, maze_opts.height, outcome.ticks, rounds
    );
    for (slot, name) in outcome.bot_names.iter().enumerate() {
        println!(
            "  [{:2}] {:12} | score={:2} kills={:2} deaths={:2} suicides={:2} shots={:3} crates={:2} idle={:4} timeouts={:3} alive_ticks={}",
            slot + 1,
            name,
            outcome.scores[slot],
            outcome.telemetry.kills[slot],
            outcome.telemetry.deaths[slot],
            outcome.telemetry.suicides[slot],
            outcome.telemetry.shots_fired[slot],
            outcome.telemetry.crates_picked[slot],
            outcome.telemetry.idle_ticks[slot],
            outcome.telemetry.timeouts[slot],
            outcome.telemetry.alive_ticks[slot]
        );
        if let Some(code) = outcome.telemetry.exit_codes[slot] {
            eprintln!("       [WARN] {name} exited early with code {code}");
        }
        for err_line in &outcome.telemetry.stderr_tails[slot] {
            eprintln!("       [stderr] {err_line}");
        }
    }
    if let (Some(path), Some(replay)) = (replay_path, outcome.replay) {
        replay.save_to_file(&path).expect("save replay");
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!("Saved replay: {} ({} bytes)", path.display(), bytes);
    }
    if let Some(path) = telemetry_path {
        outcome
            .telemetry
            .save_json(&path, &outcome.scores)
            .expect("save telemetry");
        println!("Saved telemetry: {}", path.display());
    }
}
