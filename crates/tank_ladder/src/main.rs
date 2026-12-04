//! TankTrouble AI 竞技场天梯 CLI：
//! - `tank_ladder verify <file.ttrep> [--checksum <hex>] [--track <slug>] [--store <ladder.json>] [--record]`
//! - `tank_ladder gatekeeper --name <BotName> --bot "<cmd>" [--track code-bot-ffa] [--pairs 2] [--seed 2026] [--min-wins 1] [--delay 0] [--timeout-ms 25] [--store <ladder.json>] [--save-replay <out.ttrep>]`
//! - `tank_ladder match --track <slug> --a "<laika|cmd>" --name-a <NameA> --b "<laika|cmd>" --name-b <NameB> [--pairs 2] [--seed 2026] [--delay 0] [--timeout-ms 25] [--store <ladder.json>] [--save-replay <out.ttrep>]`
//! - `tank_ladder show [--store <ladder.json>] [--track <slug>]`

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use tank_ladder::tournament::{
    run_gatekeeper_trial, run_mirrored_duel, BotSpec, GatekeeperConfig, MirroredDuelConfig,
};
use tank_ladder::{verify_ttrep_replay, LadderStore, TrackId};

const DEFAULT_STORE_PATH: &str = "ladder.json";

fn print_usage() {
    println!(
        "TankTrouble AI Ladder CLI (tank_ladder)\n\
\n\
用法:\n\
  tank_ladder <子命令> [选项]\n\
\n\
子命令:\n\
  verify <file.ttrep>      从零逐帧重放并验真 `.ttrep` 回放，可选结算写入天梯\n\
    --checksum <hex>       声称的 64 位 FNV-1a 校验和（支持可选 0x 前缀，大小写不敏感）\n\
    --track <slug>         赛道标识: classic-human | code-bot-ffa | human-ai-mixed | team-arena\n\
    --store <ladder.json>  天梯存储 JSON 路径（默认 ladder.json）\n\
    --record               验真通过后立即结算评分并写入天梯存储\n\
\n\
  gatekeeper               运行官方 1:1 Laika (1500 锚点) 镜像换边守门员试炼\n\
    --name <BotName>       候选 Bot 显示名称（必填）\n\
    --bot \"<cmd|laika>\"    候选 Bot 启动命令（必填，测试时可传 laika）\n\
    --track <slug>         赛道标识（默认 code-bot-ffa）\n\
    --pairs <N>            镜像对数，每对 2 局（默认 2 = BO4）\n\
    --seed <u64>           起始随机种子（默认 2026）\n\
    --min-wins <N>         通过试炼最少需赢 Laika 的回合数（默认 1）\n\
    --delay <ticks>        观测延迟帧数（human-ai-mixed 自动强制 >= 4）\n\
    --timeout-ms <ms>      外部 Bot 单帧硬超时毫秒数（默认 25）\n\
    --store <ladder.json>  天梯存储 JSON 路径（默认 ladder.json）\n\
    --save-replay <path>   保存完整确定性 `.ttrep` 回放到指定路径\n\
\n\
  match                    运行双方镜像换边 BO2N 自动锦标赛对抗\n\
    --track <slug>         赛道标识（默认 code-bot-ffa）\n\
    --a \"<laika|cmd>\"      A 方 Bot 规格（默认 laika）\n\
    --name-a <NameA>       A 方显示名（默认 SeatA）\n\
    --b \"<laika|cmd>\"      B 方 Bot 规格（默认 laika）\n\
    --name-b <NameB>       B 方显示名（默认 SeatB）\n\
    --pairs <N>            镜像对数（默认 2 = BO4）\n\
    --seed <u64>           起始随机种子（默认 2026）\n\
    --delay <ticks>        观测延迟帧数（human-ai-mixed 自动强制 >= 4）\n\
    --timeout-ms <ms>      外部 Bot 单帧硬超时毫秒数（默认 25）\n\
    --store <ladder.json>  若指定，则自动结算写入该天梯存储文件\n\
    --save-replay <path>   保存完整确定性 `.ttrep` 回放到指定路径\n\
\n\
  show                     展示当前天梯榜单与近期已验真战绩\n\
    --store <ladder.json>  天梯存储 JSON 路径（默认 ladder.json）\n\
    --track <slug>         仅展示指定赛道（默认展示全部 4 条赛道）\n\
\n\
  -h, --help               显示本帮助并退出"
    );
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    if *i + 1 >= args.len() {
        return Err(format!("参数 `{flag}` 缺少取值"));
    }
    *i += 2;
    Ok(args[*i - 1].as_str())
}

fn parse_track(raw: &str) -> Result<TrackId, String> {
    TrackId::from_slug(raw).ok_or_else(|| {
        format!(
            "未知赛道 `{raw}`，可选值: classic-human | code-bot-ffa | human-ai-mixed | team-arena"
        )
    })
}

fn save_replay_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("创建回放目录失败: {e}"))?;
        }
    }
    fs::write(path, text).map_err(|e| format!("写入回放失败 ({}): {e}", path.display()))
}

fn cmd_verify(args: &[String]) -> Result<i32, String> {
    let mut file_path: Option<PathBuf> = None;
    let mut checksum: Option<String> = None;
    let mut track = TrackId::CodeBotFfa;
    let mut store_path = PathBuf::from(DEFAULT_STORE_PATH);
    let mut record = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(0);
            }
            "--checksum" => checksum = Some(next_val(args, &mut i, "--checksum")?.to_string()),
            "--track" => track = parse_track(next_val(args, &mut i, "--track")?)?,
            "--store" => store_path = PathBuf::from(next_val(args, &mut i, "--store")?),
            "--record" => {
                record = true;
                i += 1;
            }
            other if !other.starts_with('-') && file_path.is_none() => {
                file_path = Some(PathBuf::from(other));
                i += 1;
            }
            other => return Err(format!("verify 未知参数: `{other}`")),
        }
    }

    let path = file_path.ok_or_else(|| "verify 需要指定 `<file.ttrep>` 路径".to_string())?;
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("读取回放文件 `{}` 失败: {e}", path.display()))?;

    let verified = verify_ttrep_replay(&text, checksum.as_deref());
    println!(
        "VERIFY: {} | reason={} | tanks={} rounds={} ticks={} checksum={}",
        if verified.valid { "VALID" } else { "INVALID" },
        verified.reason,
        verified.tank_count,
        verified.rounds,
        verified.total_ticks,
        verified.final_checksum
    );
    for (idx, name) in verified.participants.iter().enumerate() {
        let score = verified.scores.get(idx).copied().unwrap_or(0);
        let team = verified
            .teams
            .get(idx)
            .copied()
            .flatten()
            .map_or_else(|| "FFA".to_string(), |t| format!("T{t}"));
        println!("  [{idx}] {name} ({team}): score={score}");
    }

    if !verified.valid {
        return Ok(1);
    }

    if record {
        let mut store = LadderStore::load_or_default(&store_path);
        let replay_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_string);
        let rec = store.record_verified_replay(track, &verified, replay_name)?;
        store
            .save(&store_path)
            .map_err(|e| format!("保存天梯存储失败 ({}): {e}", store_path.display()))?;
        println!(
            "RECORDED: match_id={} track={} store={}",
            rec.id,
            track.slug(),
            store_path.display()
        );
        for (name, delta) in &rec.rating_deltas {
            println!("  delta {name}: {delta:+.2}");
        }
    }

    Ok(0)
}

fn cmd_gatekeeper(args: &[String]) -> Result<i32, String> {
    let mut name: Option<String> = None;
    let mut bot_cmd: Option<String> = None;
    let mut track = TrackId::CodeBotFfa;
    let mut pairs = 2usize;
    let mut seed = 2026u64;
    let mut min_wins = 1u64;
    let mut delay_ticks = 0usize;
    let mut timeout_ms = 25u64;
    let mut store_path = PathBuf::from(DEFAULT_STORE_PATH);
    let mut save_replay: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(0);
            }
            "--name" => name = Some(next_val(args, &mut i, "--name")?.to_string()),
            "--bot" => bot_cmd = Some(next_val(args, &mut i, "--bot")?.to_string()),
            "--track" => track = parse_track(next_val(args, &mut i, "--track")?)?,
            "--pairs" => {
                let raw = next_val(args, &mut i, "--pairs")?;
                pairs = raw
                    .parse::<usize>()
                    .map_err(|_| format!("无效 --pairs: `{raw}`"))?
                    .max(1);
            }
            "--seed" => {
                let raw = next_val(args, &mut i, "--seed")?;
                seed = raw
                    .parse::<u64>()
                    .map_err(|_| format!("无效 --seed: `{raw}`"))?;
            }
            "--min-wins" => {
                let raw = next_val(args, &mut i, "--min-wins")?;
                min_wins = raw
                    .parse::<u64>()
                    .map_err(|_| format!("无效 --min-wins: `{raw}`"))?;
            }
            "--delay" => {
                let raw = next_val(args, &mut i, "--delay")?;
                delay_ticks = raw
                    .parse::<usize>()
                    .map_err(|_| format!("无效 --delay: `{raw}`"))?;
            }
            "--timeout-ms" => {
                let raw = next_val(args, &mut i, "--timeout-ms")?;
                timeout_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("无效 --timeout-ms: `{raw}`"))?
                    .max(1);
            }
            "--store" => store_path = PathBuf::from(next_val(args, &mut i, "--store")?),
            "--save-replay" => {
                save_replay = Some(PathBuf::from(next_val(args, &mut i, "--save-replay")?));
            }
            other => return Err(format!("gatekeeper 未知参数: `{other}`")),
        }
    }

    let bot_name = name.ok_or_else(|| "gatekeeper 缺少必填参数 `--name <BotName>`".to_string())?;
    let cmd = bot_cmd.ok_or_else(|| "gatekeeper 缺少必填参数 `--bot \"<cmd>\"`".to_string())?;
    let candidate = BotSpec::parse(&cmd, &bot_name);

    let replay_file = save_replay
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .map(str::to_string);

    let mut store = LadderStore::load_or_default(&store_path);
    let cfg = GatekeeperConfig {
        candidate,
        track,
        pairs,
        base_seed: seed,
        min_wins,
        max_timeout_rate: 0.10,
        delay_ticks,
        timeout_ms,
        replay_file,
    };

    let outcome = run_gatekeeper_trial(&mut store, &cfg)?;

    if let Some(ref replay_path) = save_replay {
        save_replay_file(replay_path, &outcome.match_outcome.ttrep_text)?;
        println!("Saved replay: {}", replay_path.display());
    }
    store
        .save(&store_path)
        .map_err(|e| format!("保存天梯存储失败 ({}): {e}", store_path.display()))?;

    let stats = &outcome.match_outcome.seat_a_stats;
    let lat_str = stats
        .avg_latency_ms
        .map_or_else(|| "n/a".to_string(), |ms| format!("{ms:.2}ms"));
    println!(
        "GATEKEEPER {}: {} | track={} | score={}W-{}L-{}D ({} rounds, delay={}) | timeout_rate={:.2}% | avg_lat={} | checksum={}",
        if outcome.passed { "PASS" } else { "FAIL" },
        bot_name,
        track.slug(),
        outcome.match_outcome.wins_a,
        outcome.match_outcome.wins_b,
        outcome.match_outcome.draws,
        outcome.match_outcome.rounds_played,
        outcome.match_outcome.delay_ticks,
        stats.timeout_rate * 100.0,
        lat_str,
        outcome.match_outcome.verified.final_checksum
    );
    println!("  reason: {}", outcome.reason);
    println!(
        "  updated rating: {:.1} (RD {:.1}, gatekeeper_passed={}) | store={}",
        outcome.candidate_rating_after.rating,
        outcome.candidate_rating_after.rd,
        outcome.candidate_rating_after.gatekeeper_passed,
        store_path.display()
    );

    Ok(if outcome.passed { 0 } else { 1 })
}

fn cmd_match(args: &[String]) -> Result<i32, String> {
    let mut track = TrackId::CodeBotFfa;
    let mut spec_a = "laika".to_string();
    let mut name_a = "SeatA".to_string();
    let mut spec_b = "laika".to_string();
    let mut name_b = "SeatB".to_string();
    let mut pairs = 2usize;
    let mut seed = 2026u64;
    let mut delay_ticks = 0usize;
    let mut timeout_ms = 25u64;
    let mut store_path: Option<PathBuf> = None;
    let mut save_replay: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(0);
            }
            "--track" => track = parse_track(next_val(args, &mut i, "--track")?)?,
            "--a" => spec_a = next_val(args, &mut i, "--a")?.to_string(),
            "--name-a" => name_a = next_val(args, &mut i, "--name-a")?.to_string(),
            "--b" => spec_b = next_val(args, &mut i, "--b")?.to_string(),
            "--name-b" => name_b = next_val(args, &mut i, "--name-b")?.to_string(),
            "--pairs" => {
                let raw = next_val(args, &mut i, "--pairs")?;
                pairs = raw
                    .parse::<usize>()
                    .map_err(|_| format!("无效 --pairs: `{raw}`"))?
                    .max(1);
            }
            "--seed" => {
                let raw = next_val(args, &mut i, "--seed")?;
                seed = raw
                    .parse::<u64>()
                    .map_err(|_| format!("无效 --seed: `{raw}`"))?;
            }
            "--delay" => {
                let raw = next_val(args, &mut i, "--delay")?;
                delay_ticks = raw
                    .parse::<usize>()
                    .map_err(|_| format!("无效 --delay: `{raw}`"))?;
            }
            "--timeout-ms" => {
                let raw = next_val(args, &mut i, "--timeout-ms")?;
                timeout_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("无效 --timeout-ms: `{raw}`"))?
                    .max(1);
            }
            "--store" => store_path = Some(PathBuf::from(next_val(args, &mut i, "--store")?)),
            "--save-replay" => {
                save_replay = Some(PathBuf::from(next_val(args, &mut i, "--save-replay")?));
            }
            other => return Err(format!("match 未知参数: `{other}`")),
        }
    }

    let cfg = MirroredDuelConfig {
        seat_a: BotSpec::parse(&spec_a, &name_a),
        seat_b: BotSpec::parse(&spec_b, &name_b),
        pairs,
        base_seed: seed,
        track,
        delay_ticks,
        timeout_ms,
    };

    let outcome = run_mirrored_duel(&cfg)?;
    if let Some(ref replay_path) = save_replay {
        save_replay_file(replay_path, &outcome.ttrep_text)?;
        println!("Saved replay: {}", replay_path.display());
    }

    println!(
        "MATCH FINISHED: {} vs {} | track={} | score={} - {} (draws={}, rounds={}, ticks={}, delay={}) | checksum={}",
        name_a,
        name_b,
        track.slug(),
        outcome.wins_a,
        outcome.wins_b,
        outcome.draws,
        outcome.rounds_played,
        outcome.total_ticks,
        outcome.delay_ticks,
        outcome.verified.final_checksum
    );
    for stats in [&outcome.seat_a_stats, &outcome.seat_b_stats] {
        let lat = stats
            .avg_latency_ms
            .map_or_else(|| "n/a".to_string(), |ms| format!("{ms:.2}ms"));
        println!(
            "  bot {}: timeouts={} ({:.2}%) avg_lat={} crashed={}",
            stats.name,
            stats.timeouts,
            stats.timeout_rate * 100.0,
            lat,
            stats.crashed
        );
    }

    if let Some(ref path) = store_path {
        let mut store = LadderStore::load_or_default(path);
        let replay_file = save_replay
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(str::to_string);
        let rec = store.record_verified_replay(track, &outcome.verified, replay_file)?;
        store
            .save(path)
            .map_err(|e| format!("保存天梯存储失败 ({}): {e}", path.display()))?;
        println!("RECORDED: match_id={} store={}", rec.id, path.display());
        for (pname, delta) in &rec.rating_deltas {
            println!("  delta {pname}: {delta:+.2}");
        }
    }

    Ok(0)
}

fn cmd_show(args: &[String]) -> Result<i32, String> {
    let mut store_path = PathBuf::from(DEFAULT_STORE_PATH);
    let mut filter_track: Option<TrackId> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(0);
            }
            "--store" => store_path = PathBuf::from(next_val(args, &mut i, "--store")?),
            "--track" => filter_track = Some(parse_track(next_val(args, &mut i, "--track")?)?),
            other => return Err(format!("show 未知参数: `{other}`")),
        }
    }

    let store = LadderStore::load_or_default(&store_path);
    let tracks: Vec<TrackId> = match filter_track {
        Some(t) => vec![t],
        None => TrackId::ALL.to_vec(),
    };

    println!(
        "TankTrouble Ladder (store={}, version={}, updated_unix={})",
        store_path.display(),
        store.snapshot().version,
        store.snapshot().updated_unix
    );

    for track in tracks {
        println!("\n=== {} [{}] ===", track.display_name(), track.slug());
        println!(
            "  {:>4}  {:<24} {:>8} {:>6} {:>10} {:>7}  {}",
            "Rank", "Name", "Rating", "RD", "W-L-D", "Matches", "Flags"
        );
        let players = store.players_for_track(track);
        for (idx, p) in players.iter().enumerate() {
            let mut flags = Vec::new();
            if p.is_anchor {
                flags.push("ANCHOR");
            }
            if p.gatekeeper_passed {
                flags.push("GK_PASS");
            }
            let wld = format!("{}-{}-{}", p.wins, p.losses, p.draws);
            println!(
                "  {:>4}  {:<24} {:>8.1} {:>6.1} {:>10} {:>7}  {}",
                idx + 1,
                p.name,
                p.rating,
                p.rd,
                wld,
                p.matches,
                flags.join(",")
            );
        }
    }

    let recent: Vec<_> = store
        .snapshot()
        .recent_matches
        .iter()
        .filter(|m| filter_track.map_or(true, |t| m.track == t))
        .take(10)
        .collect();
    if !recent.is_empty() {
        println!("\n=== Recent Verified Matches ({}) ===", recent.len());
        for m in recent {
            println!(
                "  {} [{}] {:?} scores={:?} rounds={} ticks={} checksum={}",
                m.id,
                m.track.slug(),
                m.participants,
                m.scores,
                m.rounds,
                m.total_ticks,
                m.verified_checksum
            );
        }
    }

    Ok(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return;
    }

    let res = match args[0].as_str() {
        "verify" => cmd_verify(&args[1..]),
        "gatekeeper" => cmd_gatekeeper(&args[1..]),
        "match" => cmd_match(&args[1..]),
        "show" => cmd_show(&args[1..]),
        other => Err(format!("未知子命令 `{other}`（使用 --help 查看帮助）")),
    };

    match res {
        Ok(code) => {
            if code != 0 {
                process::exit(code);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    }
}
