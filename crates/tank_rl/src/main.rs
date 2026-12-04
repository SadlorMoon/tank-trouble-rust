//! `tank_rl` CLI: high-throughput RL benchmark, ES self-play trainer, evaluator,
//! Python JSON-line `VecEnv` IPC bridge, and SDK v2 neural policy bot server.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

use serde_json::Value;
use tank_rl::trainer::{evaluate_policy, train_es_self_play_with_progress};
use tank_rl::{
    decode_discrete_action, MlpPolicy, OpponentMode, TrainConfig, VecEnv, VecEnvConfig,
    RL_ACTION_COUNT, RL_FEAT_DIM,
};

fn print_usage() {
    println!(
        "\
tank_rl — TankTrouble Rust RL Engine & Neural Policy CLI

USAGE:
  tank_rl <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  bench      Run VecEnv throughput benchmark
             [--envs 32] [--threads 4] [--ticks 300] [--seed 2026] [--opponent laika|idle]

  train      Train MLP policy with antithetic Evolution Strategies / self-play
             [--generations 5] [--pop 8] [--envs 16] [--threads 2] [--ticks 150]
             [--hidden 48] [--sigma 0.08] [--lr 0.05] [--seed 2026]
             [--opponent laika|selfplay] [--out tank_rl_weights.json]

  eval       Evaluate a saved PolicyWeights JSON against Laika or Idle
             --weights <path.json> [--envs 16] [--threads 2] [--ticks 300]
             [--seed 2026] [--opponent laika|idle]

  bridge     JSON-line stdin/stdout IPC bridge driving Rust VecEnv from Python/PyTorch
             [--envs 16] [--threads 2] [--max-ticks 600] [--seed 2026]
             [--opponent laika|idle]

  serve-bot  Run a saved PolicyWeights JSON as a TankTrouble Bot SDK v2 stdio bot
             --weights <path.json> [--hybrid-safety] [--no-thought]

  --help, -h Show this help message"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        print_usage();
        return;
    }

    let result = match args[0].as_str() {
        "bench" => cmd_bench(&args[1..]),
        "train" => cmd_train(&args[1..]),
        "eval" => cmd_eval(&args[1..]),
        "bridge" => cmd_bridge(&args[1..]),
        "serve-bot" => cmd_serve_bot(&args[1..]),
        other => Err(format!("unknown subcommand '{other}'. Run `tank_rl --help`.")),
    };

    if let Err(err) = result {
        eprintln!("error: {err}");
        process::exit(1);
    }
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    if *i + 1 >= args.len() {
        return Err(format!("missing value for {flag}"));
    }
    *i += 1;
    Ok(&args[*i])
}

fn parse_usize(s: &str, flag: &str) -> Result<usize, String> {
    s.parse::<usize>()
        .map_err(|_| format!("invalid integer for {flag}: '{s}'"))
}

fn parse_u32(s: &str, flag: &str) -> Result<u32, String> {
    s.parse::<u32>()
        .map_err(|_| format!("invalid u32 for {flag}: '{s}'"))
}

fn parse_u64(s: &str, flag: &str) -> Result<u64, String> {
    s.parse::<u64>()
        .map_err(|_| format!("invalid u64 for {flag}: '{s}'"))
}

fn parse_f32(s: &str, flag: &str) -> Result<f32, String> {
    s.parse::<f32>()
        .map_err(|_| format!("invalid float for {flag}: '{s}'"))
}

fn parse_opponent_mode(s: &str) -> Result<OpponentMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "laika" => Ok(OpponentMode::Laika),
        "idle" => Ok(OpponentMode::Idle),
        other => Err(format!(
            "invalid --opponent '{other}' (expected 'laika' or 'idle')"
        )),
    }
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let mut envs = 32usize;
    let mut threads = 4usize;
    let mut ticks = 300usize;
    let mut seed = 2026u64;
    let mut opp_str = "laika".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--envs" => envs = parse_usize(next_val(args, &mut i, "--envs")?, "--envs")?,
            "--threads" => threads = parse_usize(next_val(args, &mut i, "--threads")?, "--threads")?,
            "--ticks" => ticks = parse_usize(next_val(args, &mut i, "--ticks")?, "--ticks")?,
            "--seed" => seed = parse_u64(next_val(args, &mut i, "--seed")?, "--seed")?,
            "--opponent" => opp_str = next_val(args, &mut i, "--opponent")?.to_string(),
            flag => return Err(format!("unknown bench flag '{flag}'")),
        }
        i += 1;
    }

    if envs == 0 || ticks == 0 {
        return Err("--envs and --ticks must be > 0".to_string());
    }

    let opponent = parse_opponent_mode(&opp_str)?;
    let cfg = VecEnvConfig {
        num_envs: envs,
        num_threads: threads.max(1),
        base_seed: seed,
        ..VecEnvConfig::default()
    };
    let mut vec_env = VecEnv::new(cfg, opponent)?;
    let _ = vec_env.reset_all();

    let mut actions = vec![0usize; envs];
    let mut total_kills = 0u64;
    let mut total_wins = 0u64;
    let mut total_deaths = 0u64;

    let start = Instant::now();
    for t in 0..ticks {
        for (e, act) in actions.iter_mut().enumerate() {
            *act = (t + e) % RL_ACTION_COUNT;
        }
        let batch = vec_env.step(&actions)?;
        total_kills += u64::from(batch.total_kills);
        total_wins += u64::from(batch.total_wins);
        total_deaths += u64::from(batch.total_deaths);
    }
    let elapsed_secs = start.elapsed().as_secs_f64().max(1e-9);
    let elapsed_ms = elapsed_secs * 1000.0;
    let total_env_steps = (envs as u64) * (ticks as u64);
    let steps_per_sec = (total_env_steps as f64) / elapsed_secs;
    let us_per_env_step = (elapsed_secs * 1_000_000.0) / (total_env_steps as f64);

    println!(
        "bench: envs={envs} threads={} ticks={ticks} opponent={opp_str} total_env_steps={total_env_steps} elapsed_ms={elapsed_ms:.2} steps_per_sec={steps_per_sec:.1} us_per_env_step={us_per_env_step:.2} kills={total_kills} wins={total_wins} deaths={total_deaths}",
        threads.max(1)
    );
    Ok(())
}

fn cmd_train(args: &[String]) -> Result<(), String> {
    let mut cfg = TrainConfig {
        env: VecEnvConfig {
            num_envs: 16,
            num_threads: 2,
            ..VecEnvConfig::default()
        },
        hidden_dim: 48,
        generations: 5,
        population: 8,
        rollouts_ticks: 150,
        sigma: 0.08,
        lr: 0.05,
        seed: 2026,
        opponent_laika: true,
    };
    let mut out_path = PathBuf::from("tank_rl_weights.json");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--generations" => {
                cfg.generations =
                    parse_usize(next_val(args, &mut i, "--generations")?, "--generations")?
            }
            "--pop" | "--population" => {
                cfg.population = parse_usize(next_val(args, &mut i, "--pop")?, "--pop")?
            }
            "--envs" => {
                cfg.env.num_envs = parse_usize(next_val(args, &mut i, "--envs")?, "--envs")?
            }
            "--threads" => {
                cfg.env.num_threads =
                    parse_usize(next_val(args, &mut i, "--threads")?, "--threads")?.max(1)
            }
            "--ticks" => {
                cfg.rollouts_ticks = parse_usize(next_val(args, &mut i, "--ticks")?, "--ticks")?
            }
            "--hidden" => {
                cfg.hidden_dim = parse_usize(next_val(args, &mut i, "--hidden")?, "--hidden")?
            }
            "--sigma" => cfg.sigma = parse_f32(next_val(args, &mut i, "--sigma")?, "--sigma")?,
            "--lr" => cfg.lr = parse_f32(next_val(args, &mut i, "--lr")?, "--lr")?,
            "--seed" => {
                cfg.seed = parse_u64(next_val(args, &mut i, "--seed")?, "--seed")?;
                cfg.env.base_seed = cfg.seed;
            }
            "--opponent" => {
                let opp = next_val(args, &mut i, "--opponent")?;
                match opp.to_ascii_lowercase().as_str() {
                    "laika" => cfg.opponent_laika = true,
                    "selfplay" | "self-play" | "self" => cfg.opponent_laika = false,
                    other => {
                        return Err(format!(
                            "invalid train --opponent '{other}' (expected 'laika' or 'selfplay')"
                        ))
                    }
                }
            }
            "--out" => out_path = PathBuf::from(next_val(args, &mut i, "--out")?),
            flag => return Err(format!("unknown train flag '{flag}'")),
        }
        i += 1;
    }

    println!(
        "train: start gens={} pop={} envs={} threads={} ticks={} hidden={} sigma={:.3} lr={:.3} seed={} opponent={}",
        cfg.generations,
        cfg.population,
        cfg.env.num_envs,
        cfg.env.num_threads,
        cfg.rollouts_ticks,
        cfg.hidden_dim,
        cfg.sigma,
        cfg.lr,
        cfg.seed,
        if cfg.opponent_laika { "laika" } else { "selfplay" }
    );

    let report = train_es_self_play_with_progress(&cfg, |p| {
        println!(
            "  gen {}/{} | gen_mean={:.4} base_mean={:.4} best={:.4} win_rate={:.1}% steps={} elapsed={:.2}s",
            p.generation,
            p.total_generations,
            p.gen_mean_reward,
            p.base_mean_reward,
            p.best_mean_reward,
            p.base_win_rate * 100.0,
            p.total_env_steps,
            p.elapsed_secs
        );
    })?;

    report.policy.save_json(&out_path)?;
    println!(
        "train: done best_mean_reward={:.4} final_mean_reward={:.4} eval_win_rate={:.1}% total_env_steps={} elapsed_secs={:.2} saved={}",
        report.best_mean_reward,
        report.final_mean_reward,
        report.policy.weights.eval_win_rate * 100.0,
        report.total_env_steps,
        report.elapsed_secs,
        out_path.display()
    );
    Ok(())
}

fn cmd_eval(args: &[String]) -> Result<(), String> {
    let mut weights_path: Option<PathBuf> = None;
    let mut envs = 16usize;
    let mut threads = 2usize;
    let mut ticks = 300usize;
    let mut seed = 2026u64;
    let mut opp_str = "laika".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--weights" => {
                weights_path = Some(PathBuf::from(next_val(args, &mut i, "--weights")?))
            }
            "--envs" => envs = parse_usize(next_val(args, &mut i, "--envs")?, "--envs")?,
            "--threads" => threads = parse_usize(next_val(args, &mut i, "--threads")?, "--threads")?,
            "--ticks" => ticks = parse_usize(next_val(args, &mut i, "--ticks")?, "--ticks")?,
            "--seed" => seed = parse_u64(next_val(args, &mut i, "--seed")?, "--seed")?,
            "--opponent" => opp_str = next_val(args, &mut i, "--opponent")?.to_string(),
            flag => return Err(format!("unknown eval flag '{flag}'")),
        }
        i += 1;
    }

    let path = weights_path.ok_or_else(|| "eval requires --weights <path.json>".to_string())?;
    let policy = MlpPolicy::load_json(Path::new(&path))?;
    let opponent = parse_opponent_mode(&opp_str)?;
    let cfg = VecEnvConfig {
        num_envs: envs.max(1),
        num_threads: threads.max(1),
        base_seed: seed,
        ..VecEnvConfig::default()
    };
    let mut vec_env = VecEnv::new(cfg, opponent)?;

    let start = Instant::now();
    let stats = evaluate_policy(&policy, &mut vec_env, ticks.max(1))?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    println!(
        "eval: weights={} name={} envs={} ticks={} opponent={} mean_reward={:.4} kills={} wins={} deaths={} win_rate={:.1}% elapsed_ms={:.2}",
        path.display(),
        policy.weights.name,
        cfg.num_envs,
        ticks.max(1),
        opp_str,
        stats.mean_reward_per_env,
        stats.total_kills,
        stats.total_wins,
        stats.total_deaths,
        stats.win_rate() * 100.0,
        elapsed_ms
    );
    Ok(())
}

fn write_obs_2d_json(out: &mut String, obs: &[f32], num_envs: usize) {
    out.push('[');
    for e in 0..num_envs {
        if e > 0 {
            out.push(',');
        }
        out.push('[');
        let base = e * RL_FEAT_DIM;
        for f in 0..RL_FEAT_DIM {
            if f > 0 {
                out.push(',');
            }
            let v = obs.get(base + f).copied().unwrap_or(0.0);
            let clean = if v.is_finite() { v } else { 0.0 };
            let _ = write!(out, "{clean:.5}");
        }
        out.push(']');
    }
    out.push(']');
}

fn cmd_bridge(args: &[String]) -> Result<(), String> {
    let mut envs = 16usize;
    let mut threads = 2usize;
    let mut max_ticks = 600u32;
    let mut seed = 2026u64;
    let mut opp_str = "laika".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--envs" => envs = parse_usize(next_val(args, &mut i, "--envs")?, "--envs")?,
            "--threads" => threads = parse_usize(next_val(args, &mut i, "--threads")?, "--threads")?,
            "--max-ticks" | "--ticks" => {
                max_ticks = parse_u32(next_val(args, &mut i, "--max-ticks")?, "--max-ticks")?
            }
            "--seed" => seed = parse_u64(next_val(args, &mut i, "--seed")?, "--seed")?,
            "--opponent" => opp_str = next_val(args, &mut i, "--opponent")?.to_string(),
            flag => return Err(format!("unknown bridge flag '{flag}'")),
        }
        i += 1;
    }

    if envs == 0 {
        return Err("--envs must be > 0".to_string());
    }

    let opponent = parse_opponent_mode(&opp_str)?;
    let cfg = VecEnvConfig {
        num_envs: envs,
        num_threads: threads.max(1),
        max_episode_ticks: max_ticks.max(1),
        base_seed: seed,
        ..VecEnvConfig::default()
    };
    let mut vec_env = VecEnv::new(cfg, opponent)?;

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::new();
    let mut out_buf = String::with_capacity(envs * RL_FEAT_DIM * 8 + 256);
    let mut actions = vec![0usize; envs];

    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                writeln!(
                    writer,
                    "{{\"error\":{}}}",
                    serde_json::to_string(&format!("invalid JSON: {err}")).unwrap_or_default()
                )
                .map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                continue;
            }
        };

        let cmd = msg.get("cmd").and_then(Value::as_str).unwrap_or("");
        match cmd {
            "reset" => {
                let obs = vec_env.reset_all();
                out_buf.clear();
                out_buf.push_str("{\"obs\":");
                write_obs_2d_json(&mut out_buf, &obs, envs);
                let _ = write!(
                    out_buf,
                    ",\"num_envs\":{envs},\"feat_dim\":{RL_FEAT_DIM},\"action_count\":{RL_ACTION_COUNT}}}\n"
                );
                writer
                    .write_all(out_buf.as_bytes())
                    .map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
            }
            "step" => {
                let Some(arr) = msg.get("actions").and_then(Value::as_array) else {
                    writeln!(writer, "{{\"error\":\"step requires actions array\"}}")
                        .map_err(|e| e.to_string())?;
                    writer.flush().map_err(|e| e.to_string())?;
                    continue;
                };
                if arr.len() != envs {
                    writeln!(
                        writer,
                        "{{\"error\":\"expected {envs} actions, got {}\"}}",
                        arr.len()
                    )
                    .map_err(|e| e.to_string())?;
                    writer.flush().map_err(|e| e.to_string())?;
                    continue;
                }
                for (dst, v) in actions.iter_mut().zip(arr.iter()) {
                    let a = v.as_u64().unwrap_or(0) as usize;
                    *dst = if a < RL_ACTION_COUNT { a } else { 0 };
                }
                match vec_env.step(&actions) {
                    Ok(batch) => {
                        out_buf.clear();
                        out_buf.push_str("{\"obs\":");
                        write_obs_2d_json(&mut out_buf, &batch.obs, envs);
                        out_buf.push_str(",\"rewards\":[");
                        for (idx, &r) in batch.rewards.iter().take(envs).enumerate() {
                            if idx > 0 {
                                out_buf.push(',');
                            }
                            let clean = if r.is_finite() { r } else { 0.0 };
                            let _ = write!(out_buf, "{clean:.5}");
                        }
                        out_buf.push_str("],\"dones\":[");
                        for (idx, &d) in batch.dones.iter().take(envs).enumerate() {
                            if idx > 0 {
                                out_buf.push(',');
                            }
                            out_buf.push_str(if d { "true" } else { "false" });
                        }
                        let _ = write!(
                            out_buf,
                            "],\"kills\":{},\"wins\":{},\"deaths\":{}}}\n",
                            batch.total_kills, batch.total_wins, batch.total_deaths
                        );
                        writer
                            .write_all(out_buf.as_bytes())
                            .map_err(|e| e.to_string())?;
                        writer.flush().map_err(|e| e.to_string())?;
                    }
                    Err(err) => {
                        writeln!(
                            writer,
                            "{{\"error\":{}}}",
                            serde_json::to_string(&err).unwrap_or_default()
                        )
                        .map_err(|e| e.to_string())?;
                        writer.flush().map_err(|e| e.to_string())?;
                    }
                }
            }
            "info" => {
                writeln!(
                    writer,
                    "{{\"num_envs\":{envs},\"feat_dim\":{RL_FEAT_DIM},\"action_count\":{RL_ACTION_COUNT}}}"
                )
                .map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
            }
            "quit" => {
                writeln!(writer, "{{\"ok\":true}}").map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                break;
            }
            other => {
                writeln!(
                    writer,
                    "{{\"error\":{}}}",
                    serde_json::to_string(&format!("unknown cmd '{other}'")).unwrap_or_default()
                )
                .map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
            }
        }
    }

    Ok(())
}

// ============================================================================
// SDK v2 Neural Policy Bot (`tank_rl serve-bot`)
// ============================================================================

struct FastMaze {
    w: usize,
    h: usize,
    scale: f64,
    inv_scale: f64,
    ht: f64,
    map_w: f64,
    map_h: f64,
    grid_aligned: bool,
    wall_n: Vec<bool>,
    wall_s: Vec<bool>,
    wall_e: Vec<bool>,
    wall_w: Vec<bool>,
    h_walls: Vec<(f64, f64, f64)>,
    v_walls: Vec<(f64, f64, f64)>,
}

impl FastMaze {
    fn from_json(maze: &Value) -> Self {
        let w = maze.get("width").and_then(Value::as_u64).unwrap_or(8).max(1) as usize;
        let h = maze.get("height").and_then(Value::as_u64).unwrap_or(6).max(1) as usize;
        let scale = maze
            .get("scale")
            .and_then(Value::as_f64)
            .unwrap_or(50.0)
            .max(1.0);
        let inv_scale = 1.0 / scale;
        let wt = maze
            .get("wall_thickness")
            .and_then(Value::as_f64)
            .unwrap_or(scale * 0.1);
        let ht = wt * 0.5;
        let map_w = (w as f64) * scale;
        let map_h = (h as f64) * scale;

        let mut h_walls = Vec::new();
        let mut v_walls = Vec::new();
        let mut grid_aligned = true;

        if let Some(walls) = maze.get("walls").and_then(Value::as_array) {
            for seg in walls {
                let Some(arr) = seg.as_array() else {
                    continue;
                };
                if arr.len() < 4 {
                    continue;
                }
                let x1 = arr[0].as_f64().unwrap_or(0.0);
                let y1 = arr[1].as_f64().unwrap_or(0.0);
                let x2 = arr[2].as_f64().unwrap_or(0.0);
                let y2 = arr[3].as_f64().unwrap_or(0.0);
                if (y1 - y2).abs() <= (x1 - x2).abs() {
                    let wy = 0.5 * (y1 + y2);
                    let (lo, hi) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
                    h_walls.push((wy, lo, hi));
                    if (wy * inv_scale - (wy * inv_scale).round()).abs() > 0.12 {
                        grid_aligned = false;
                    }
                } else {
                    let wx = 0.5 * (x1 + x2);
                    let (lo, hi) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
                    v_walls.push((wx, lo, hi));
                    if (wx * inv_scale - (wx * inv_scale).round()).abs() > 0.12 {
                        grid_aligned = false;
                    }
                }
            }
        }

        let n = w * h;
        let mut wall_n = vec![false; n];
        let mut wall_s = vec![false; n];
        let mut wall_e = vec![false; n];
        let mut wall_w = vec![false; n];

        for c in 0..w {
            wall_n[c] = true;
            wall_s[(h - 1) * w + c] = true;
        }
        for r in 0..h {
            wall_w[r * w] = true;
            wall_e[r * w + (w - 1)] = true;
        }

        for &(wy, x1, x2) in &h_walls {
            let row = (wy * inv_scale).round() as isize;
            let c0 = (((x1 + 0.15 * scale) * inv_scale).floor() as isize).max(0) as usize;
            let c1 = (((x2 - 0.15 * scale) * inv_scale).floor() as isize)
                .clamp(0, (w - 1) as isize) as usize;
            if row > 0 && (row as usize) < h && c0 <= c1 {
                let row_u = row as usize;
                for c in c0..=c1 {
                    wall_s[(row_u - 1) * w + c] = true;
                    wall_n[row_u * w + c] = true;
                }
            }
        }
        for &(wx, y1, y2) in &v_walls {
            let col = (wx * inv_scale).round() as isize;
            let r0 = (((y1 + 0.15 * scale) * inv_scale).floor() as isize).max(0) as usize;
            let r1 = (((y2 - 0.15 * scale) * inv_scale).floor() as isize)
                .clamp(0, (h - 1) as isize) as usize;
            if col > 0 && (col as usize) < w && r0 <= r1 {
                let col_u = col as usize;
                for r in r0..=r1 {
                    wall_e[r * w + (col_u - 1)] = true;
                    wall_w[r * w + col_u] = true;
                }
            }
        }

        Self {
            w,
            h,
            scale,
            inv_scale,
            ht,
            map_w,
            map_h,
            grid_aligned,
            wall_n,
            wall_s,
            wall_e,
            wall_w,
            h_walls,
            v_walls,
        }
    }

    fn raycast(&self, ox: f64, oy: f64, dx: f64, dy: f64, max_dist: f64) -> (f64, u8) {
        if !self.grid_aligned {
            return self.raycast_segments(ox, oy, dx, dy, max_dist);
        }

        let s = self.scale;
        let w = self.w as isize;
        let h = self.h as isize;
        let mut c = ((ox * self.inv_scale) as isize).clamp(0, w - 1);
        let mut r = ((oy * self.inv_scale) as isize).clamp(0, h - 1);

        let (step_c, t_delta_x, mut t_max_x, east) = if dx > 1e-8 {
            (1isize, s / dx, (((c + 1) as f64) * s - ox) / dx, true)
        } else if dx < -1e-8 {
            (-1isize, -s / dx, ((c as f64) * s - ox) / dx, false)
        } else {
            (0isize, 1e18, 1e18, true)
        };

        let (step_r, t_delta_y, mut t_max_y, south) = if dy > 1e-8 {
            (1isize, s / dy, (((r + 1) as f64) * s - oy) / dy, true)
        } else if dy < -1e-8 {
            (-1isize, -s / dy, ((r as f64) * s - oy) / dy, false)
        } else {
            (0isize, 1e18, 1e18, true)
        };

        let max_steps = (self.w + self.h + 2) as usize;
        for _ in 0..max_steps {
            let idx = (r as usize) * self.w + (c as usize);
            if t_max_x < t_max_y {
                let t_edge = t_max_x;
                if t_edge > max_dist {
                    return (max_dist, 0);
                }
                let hit_wall = if east {
                    self.wall_e[idx]
                } else {
                    self.wall_w[idx]
                };
                if hit_wall {
                    let t_face = t_edge - self.ht / dx.abs();
                    let t_hit = if t_face > 0.5 { t_face } else { t_edge };
                    if t_hit > max_dist {
                        return (max_dist, 0);
                    }
                    return (t_hit, 2);
                }
                c += step_c;
                if c < 0 || c >= w {
                    return (t_edge.min(max_dist), 2);
                }
                t_max_x += t_delta_x;
            } else {
                let t_edge = t_max_y;
                if t_edge > max_dist {
                    return (max_dist, 0);
                }
                let hit_wall = if south {
                    self.wall_s[idx]
                } else {
                    self.wall_n[idx]
                };
                if hit_wall {
                    let t_face = t_edge - self.ht / dy.abs();
                    let t_hit = if t_face > 0.5 { t_face } else { t_edge };
                    if t_hit > max_dist {
                        return (max_dist, 0);
                    }
                    return (t_hit, 1);
                }
                r += step_r;
                if r < 0 || r >= h {
                    return (t_edge.min(max_dist), 1);
                }
                t_max_y += t_delta_y;
            }
        }
        (max_dist, 0)
    }

    fn raycast_segments(&self, ox: f64, oy: f64, dx: f64, dy: f64, max_dist: f64) -> (f64, u8) {
        let mut best_t = max_dist;
        let mut hit_kind = 0u8;
        let pad = self.ht + 0.5;
        if dy.abs() > 1e-8 {
            let inv_dy = 1.0 / dy;
            let shift = if dy > 0.0 { -self.ht } else { self.ht };
            for &(wy, x1, x2) in &self.h_walls {
                let mut t = (wy + shift - oy) * inv_dy;
                if t <= 0.5 {
                    t = (wy - oy) * inv_dy;
                }
                if t > 1e-4 && t < best_t {
                    let hx = ox + dx * t;
                    if hx >= x1 - pad && hx <= x2 + pad {
                        best_t = t;
                        hit_kind = 1;
                    }
                }
            }
        }
        if dx.abs() > 1e-8 {
            let inv_dx = 1.0 / dx;
            let shift = if dx > 0.0 { -self.ht } else { self.ht };
            for &(wx, y1, y2) in &self.v_walls {
                let mut t = (wx + shift - ox) * inv_dx;
                if t <= 0.5 {
                    t = (wx - ox) * inv_dx;
                }
                if t > 1e-4 && t < best_t {
                    let hy = oy + dy * t;
                    if hy >= y1 - pad && hy <= y2 + pad {
                        best_t = t;
                        hit_kind = 2;
                    }
                }
            }
        }
        (best_t, hit_kind)
    }

    fn has_los(&self, x1: f64, y1: f64, x2: f64, y2: f64) -> bool {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let dist = dx.hypot(dy);
        if dist < 1e-5 {
            return true;
        }
        let (t, hit) = self.raycast(x1, y1, dx / dist, dy / dist, dist);
        hit == 0 || t >= dist - 2.0
    }
}

fn weapon_index_str(w: &str) -> usize {
    match w {
        "bullet" => 0,
        "laser" => 1,
        "frag" => 2,
        "gatling" => 3,
        "homing" => 4,
        "rc_missile" => 5,
        "death_ray" => 6,
        "mine" => 7,
        _ => 0,
    }
}

#[inline]
fn to_local_norm(
    ox: f64,
    oy: f64,
    sin: f64,
    cos: f64,
    tx: f64,
    ty: f64,
    range: f64,
) -> (f32, f32) {
    let dx = tx - ox;
    let dy = ty - oy;
    let lx = ((dx * cos + dy * sin) / range).clamp(-1.0, 1.0) as f32;
    let ly = ((dx * sin - dy * cos) / range).clamp(-1.0, 1.0) as f32;
    (lx, ly)
}

#[inline]
fn to_local_vel_norm(sin: f64, cos: f64, vx: f64, vy: f64, max_speed: f64) -> (f32, f32) {
    let lx = ((vx * cos + vy * sin) / max_speed).clamp(-1.0, 1.0) as f32;
    let ly = ((vx * sin - vy * cos) / max_speed).clamp(-1.0, 1.0) as f32;
    (lx, ly)
}

struct ObsSummary {
    alive: bool,
    nearest_enemy_cells: Option<f64>,
    nearest_threat_cells: Option<f64>,
    front_wall_cells: f64,
}

fn encode_sdk_tick_obs(
    maze: Option<&FastMaze>,
    msg: &Value,
    default_slot: usize,
    out: &mut [f32; RL_FEAT_DIM],
) -> ObsSummary {
    out.fill(0.0);

    let self_id = msg
        .get("self_id")
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .unwrap_or(default_slot);

    let tanks = msg
        .get("tanks")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let me = tanks
        .iter()
        .find(|t| t.get("id").and_then(Value::as_u64) == Some(self_id as u64));

    let Some(me) = me else {
        return ObsSummary {
            alive: false,
            nearest_enemy_cells: None,
            nearest_threat_cells: None,
            front_wall_cells: 0.0,
        };
    };

    let alive = me.get("alive").and_then(Value::as_bool).unwrap_or(false);
    let my_x = me.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let my_y = me.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    let my_angle = me.get("angle").and_then(Value::as_f64).unwrap_or(0.0);
    let my_team = me.get("team").and_then(Value::as_u64);
    let my_weapon = me.get("weapon").and_then(Value::as_str).unwrap_or("bullet");
    let my_live_bullets = me
        .get("live_bullets")
        .and_then(Value::as_u64)
        .unwrap_or(0) as f32;
    let my_locked = me.get("locked").and_then(Value::as_bool).unwrap_or(false);
    let my_lives = me.get("lives").and_then(Value::as_u64).unwrap_or(1) as f32;

    let scale = maze.map_or(50.0, |m| m.scale);
    let arena_w = maze.map_or(400.0, |m| m.map_w).max(1.0);
    let arena_h = maze.map_or(300.0, |m| m.map_h).max(1.0);
    let norm_range = 6.0 * scale;
    let max_speed = 6.0 * (scale / 50.0);

    let rad = my_angle.to_radians();
    let (sin, cos) = rad.sin_cos();

    // Lookup equipment per owner.
    let mut my_equip_val = 0.0f32;
    let mut shielded_owners: Vec<u64> = Vec::new();
    if let Some(equip_arr) = msg.get("equipment").and_then(Value::as_array) {
        for eq in equip_arr {
            let owner = eq.get("owner").and_then(Value::as_u64).unwrap_or(u64::MAX);
            let kind = eq.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "shield" || kind == "electro_shield" {
                shielded_owners.push(owner);
            }
            if owner == self_id as u64 {
                my_equip_val = match kind {
                    "shield" => 1.0,
                    "electro_shield" => 0.5,
                    "el_toro" => -0.5,
                    _ => 0.0,
                };
            }
        }
    }

    // 1. Self state [0..16]
    out[0] = if alive { 1.0 } else { 0.0 };
    out[1] = (my_x / arena_w).clamp(0.0, 1.0) as f32;
    out[2] = (my_y / arena_h).clamp(0.0, 1.0) as f32;
    out[3] = sin as f32;
    out[4] = cos as f32;
    out[5] = (my_live_bullets / 5.0).clamp(0.0, 1.0);
    out[6] = if my_locked { 1.0 } else { 0.0 };
    out[7 + weapon_index_str(my_weapon)] = 1.0;
    out[15] = my_equip_val;

    // 2. 16 ego-centric wall raycasts [16..32]
    let mut front_wall_cells = 6.0;
    for r in 0..16usize {
        let deg = my_angle + (r as f64) * 22.5;
        let dr = deg.to_radians();
        let dx = dr.sin();
        let dy = -dr.cos();
        let dist = match maze {
            Some(m) => m.raycast(my_x, my_y, dx, dy, norm_range).0,
            None => norm_range,
        };
        if r == 0 {
            front_wall_cells = dist / scale;
        }
        out[16 + r] = (dist / norm_range).clamp(0.0, 1.0) as f32;
    }

    // 3. Nearest 4 alive enemies [32..64] (4 * 8)
    let mut enemies: Vec<(f64, &Value)> = Vec::new();
    for t in tanks {
        let tid = t.get("id").and_then(Value::as_u64).unwrap_or(u64::MAX);
        if tid == self_id as u64 || !t.get("alive").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let other_team = t.get("team").and_then(Value::as_u64);
        if my_team.is_some() && my_team == other_team {
            continue;
        }
        let tx = t.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let ty = t.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        let d2 = (tx - my_x).powi(2) + (ty - my_y).powi(2);
        enemies.push((d2, t));
    }
    enemies.sort_by(|a, b| a.0.total_cmp(&b.0));

    let nearest_enemy_cells = enemies.first().map(|(d2, _)| d2.sqrt() / scale);

    for (k, &(d2, e)) in enemies.iter().take(4).enumerate() {
        let base = 32 + k * 8;
        let ex = e.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let ey = e.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        let ea = e.get("angle").and_then(Value::as_f64).unwrap_or(0.0);
        let eid = e.get("id").and_then(Value::as_u64).unwrap_or(u64::MAX);
        let ew = e.get("weapon").and_then(Value::as_str).unwrap_or("bullet");
        let (lx, ly) = to_local_norm(my_x, my_y, sin, cos, ex, ey, norm_range);
        let (rsin, rcos) = (ea - my_angle).to_radians().sin_cos();
        let clear = maze.map_or(true, |m| m.has_los(my_x, my_y, ex, ey));

        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = rsin as f32;
        out[base + 3] = rcos as f32;
        out[base + 4] = if ew != "bullet" { 1.0 } else { 0.0 };
        out[base + 5] = if shielded_owners.contains(&eid) {
            1.0
        } else {
            0.0
        };
        out[base + 6] = if clear { 1.0 } else { 0.0 };
        out[base + 7] = (d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
    }

    // 4. Nearest 8 flying threats [64..104] (8 * 5)
    let mut threats: Vec<(f64, f64, f64, f64, f64, f32)> = Vec::new();
    if let Some(bullets) = msg.get("bullets").and_then(Value::as_array) {
        for b in bullets {
            let bx = b.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let by = b.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let vx = b.get("vx").and_then(Value::as_f64).unwrap_or(0.0);
            let vy = b.get("vy").and_then(Value::as_f64).unwrap_or(0.0);
            let d2 = (bx - my_x).powi(2) + (by - my_y).powi(2);
            threats.push((d2, bx, by, vx, vy, 0.5));
        }
    }
    if let Some(projs) = msg.get("projectiles").and_then(Value::as_array) {
        for p in projs {
            let px = p.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let py = p.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let vx = p.get("vx").and_then(Value::as_f64).unwrap_or(0.0);
            let vy = p.get("vy").and_then(Value::as_f64).unwrap_or(0.0);
            let kind = p.get("kind").and_then(Value::as_str).unwrap_or("");
            let danger = match kind {
                "homing" | "rc_missile" => 1.0,
                "frag_bomb" => 0.9,
                "fragment" => 0.7,
                "gatling" => 0.6,
                _ => 0.5,
            };
            let d2 = (px - my_x).powi(2) + (py - my_y).powi(2);
            threats.push((d2, px, py, vx, vy, danger));
        }
    }
    threats.sort_by(|a, b| a.0.total_cmp(&b.0));

    let nearest_threat_cells = threats.first().map(|t| t.0.sqrt() / scale);

    for (k, &(_, tx, ty, vx, vy, danger)) in threats.iter().take(8).enumerate() {
        let base = 64 + k * 5;
        let (lx, ly) = to_local_norm(my_x, my_y, sin, cos, tx, ty, norm_range);
        let (lvx, lvy) = to_local_vel_norm(sin, cos, vx, vy, max_speed);
        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = lvx;
        out[base + 3] = lvy;
        out[base + 4] = danger;
    }

    // 5. Nearest 3 visible items (crates / airdrops / mines) [104..122] (3 * 6)
    let mut items: Vec<(f64, f64, f64, f32, f32)> = Vec::new();
    if let Some(crates) = msg.get("crates").and_then(Value::as_array) {
        for c in crates {
            let cx = c.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let cy = c.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let landed = if c.get("landed").and_then(Value::as_bool).unwrap_or(true) {
                1.0
            } else {
                0.0
            };
            let d2 = (cx - my_x).powi(2) + (cy - my_y).powi(2);
            items.push((d2, cx, cy, 1.0, landed));
        }
    }
    if let Some(airdrops) = msg.get("airdrops").and_then(Value::as_array) {
        for a in airdrops {
            let ax = a.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let ay = a.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let landed = if a.get("landed").and_then(Value::as_bool).unwrap_or(false) {
                1.0
            } else {
                0.0
            };
            let d2 = (ax - my_x).powi(2) + (ay - my_y).powi(2);
            items.push((d2, ax, ay, 0.5, landed));
        }
    }
    if let Some(mines) = msg.get("mines").and_then(Value::as_array) {
        for m in mines {
            let mx = m.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let my = m.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let armed = if m.get("armed").and_then(Value::as_bool).unwrap_or(false) {
                1.0
            } else {
                0.0
            };
            let d2 = (mx - my_x).powi(2) + (my - my_y).powi(2);
            items.push((d2, mx, my, -1.0, armed));
        }
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (k, &(d2, ix, iy, kind, active)) in items.iter().take(3).enumerate() {
        let base = 104 + k * 6;
        let (lx, ly) = to_local_norm(my_x, my_y, sin, cos, ix, iy, norm_range);
        let clear = maze.map_or(true, |m| m.has_los(my_x, my_y, ix, iy));
        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = kind;
        out[base + 3] = active;
        out[base + 4] = (d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
        out[base + 5] = if clear { 1.0 } else { 0.0 };
    }

    // 6. Storm & lives summary [122..128]
    if let Some(storm) = msg.get("storm").and_then(Value::as_object) {
        let sx = storm.get("x").and_then(Value::as_f64).unwrap_or(arena_w * 0.5);
        let sy = storm.get("y").and_then(Value::as_f64).unwrap_or(arena_h * 0.5);
        let radius = storm.get("radius").and_then(Value::as_f64).unwrap_or(arena_w);
        let max_radius = storm
            .get("max_radius")
            .and_then(Value::as_f64)
            .unwrap_or(radius)
            .max(1.0);
        let active = storm.get("active").and_then(Value::as_bool).unwrap_or(false);
        let diag = arena_w.hypot(arena_h).max(1.0);
        let (slx, sly) = to_local_norm(my_x, my_y, sin, cos, sx, sy, diag);
        let dist_c = (my_x - sx).hypot(my_y - sy);
        out[122] = if active { 1.0 } else { 0.25 };
        out[123] = slx;
        out[124] = sly;
        out[125] = (radius / max_radius).clamp(0.0, 1.0) as f32;
        out[126] = ((radius - dist_c) / norm_range).clamp(-1.0, 1.0) as f32;
    } else {
        out[122] = 0.0;
        out[123] = 0.0;
        out[124] = 0.0;
        out[125] = 1.0;
        out[126] = 1.0;
    }
    out[127] = (my_lives / 5.0).clamp(0.0, 1.0);

    ObsSummary {
        alive,
        nearest_enemy_cells,
        nearest_threat_cells,
        front_wall_cells,
    }
}

fn softmax_prob(logits: &[f32; RL_ACTION_COUNT], idx: usize) -> f32 {
    let max_v = logits
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0f32;
    for &v in logits {
        sum += (v - max_v).exp();
    }
    if sum <= 0.0 || !sum.is_finite() {
        1.0 / (RL_ACTION_COUNT as f32)
    } else {
        ((logits[idx] - max_v).exp() / sum).clamp(0.0, 1.0)
    }
}

fn cmd_serve_bot(args: &[String]) -> Result<(), String> {
    let mut weights_path: Option<PathBuf> = None;
    let mut hybrid_safety = false;
    let mut emit_thought = true;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--weights" => {
                weights_path = Some(PathBuf::from(next_val(args, &mut i, "--weights")?))
            }
            "--hybrid-safety" => hybrid_safety = true,
            "--no-thought" => emit_thought = false,
            flag => return Err(format!("unknown serve-bot flag '{flag}'")),
        }
        i += 1;
    }

    let path =
        weights_path.ok_or_else(|| "serve-bot requires --weights <path.json>".to_string())?;
    let policy = MlpPolicy::load_json(Path::new(&path))?;

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = BufWriter::new(stdout.lock());

    let mut line = String::new();
    let mut maze: Option<FastMaze> = None;
    let mut my_slot = 0usize;
    let mut obs = [0.0f32; RL_FEAT_DIM];
    let mut logits = [0.0f32; RL_ACTION_COUNT];

    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        match msg.get("type").and_then(Value::as_str).unwrap_or("") {
            "round_start" => {
                my_slot = msg.get("slot").and_then(Value::as_u64).unwrap_or(0) as usize;
                maze = msg.get("maze").map(FastMaze::from_json);
            }
            "round_end" => {}
            "tick" => {
                let tick = msg.get("tick").and_then(Value::as_u64).unwrap_or(0);
                let phase = msg
                    .get("phase")
                    .and_then(Value::as_str)
                    .unwrap_or("playing");
                let frozen = msg.get("frozen").and_then(Value::as_bool).unwrap_or(false);

                if frozen || phase != "playing" {
                    writeln!(
                        writer,
                        "{{\"tick\":{tick},\"forward\":false,\"backward\":false,\"left\":false,\"right\":false,\"fire\":false}}"
                    )
                    .map_err(|e| e.to_string())?;
                    writer.flush().map_err(|e| e.to_string())?;
                    continue;
                }

                let summary = encode_sdk_tick_obs(maze.as_ref(), &msg, my_slot, &mut obs);
                if !summary.alive {
                    writeln!(
                        writer,
                        "{{\"tick\":{tick},\"forward\":false,\"backward\":false,\"left\":false,\"right\":false,\"fire\":false}}"
                    )
                    .map_err(|e| e.to_string())?;
                    writer.flush().map_err(|e| e.to_string())?;
                    continue;
                }

                let action = policy.select_action_greedy(&obs);
                policy.forward_logits(&obs, &mut logits);
                let conf = softmax_prob(&logits, action.min(RL_ACTION_COUNT - 1));
                let mut inp = decode_discrete_action(action);

                let mut safety_note = "";
                if hybrid_safety {
                    // Prevent point-blank wall self-kill and ramming straight into walls.
                    if inp.fire && summary.front_wall_cells < 0.72 {
                        inp.fire = false;
                        safety_note = " safe:hold";
                    }
                    if inp.forward && summary.front_wall_cells < 0.34 {
                        inp.forward = false;
                        if !inp.left && !inp.right {
                            if obs[18] >= obs[30] {
                                inp.right = true;
                            } else {
                                inp.left = true;
                            }
                        }
                        safety_note = " safe:wall";
                    }
                }

                if emit_thought {
                    let e_txt = summary
                        .nearest_enemy_cells
                        .map_or_else(|| "-".to_string(), |d| format!("{d:.1}c"));
                    let t_txt = summary
                        .nearest_threat_cells
                        .map_or_else(|| "-".to_string(), |d| format!("{d:.1}c"));
                    writeln!(
                        writer,
                        "{{\"tick\":{tick},\"forward\":{},\"backward\":{},\"left\":{},\"right\":{},\"fire\":{},\"thought\":\"MLP a={action} p={conf:.2} e={e_txt} thr={t_txt}{safety_note}\"}}",
                        inp.forward, inp.backward, inp.left, inp.right, inp.fire
                    )
                    .map_err(|e| e.to_string())?;
                } else {
                    writeln!(
                        writer,
                        "{{\"tick\":{tick},\"forward\":{},\"backward\":{},\"left\":{},\"right\":{},\"fire\":{}}}",
                        inp.forward, inp.backward, inp.left, inp.right, inp.fire
                    )
                    .map_err(|e| e.to_string())?;
                }
                writer.flush().map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }

    Ok(())
}
